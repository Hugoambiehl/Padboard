//! Discord's OAuth2 token endpoint (#92): the code Discord's dialog
//! gives (`AUTHORIZE`) becomes an access token with the user's own
//! application's secret; the refresh token renews it later without
//! asking the user again. Nothing here is ever logged but error codes.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use padboard_protocol::REDACTED;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::integrations::BoxFuture;

pub const TOKEN_URL: &str = "https://discord.com/api/oauth2/token";

/// The tokens kept in `discord.json` (owner-only), so Discord's dialog is
/// shown once, not at each launch.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub access: String,
    pub refresh: Option<String>,
    /// Seconds since the epoch.
    pub expires_at: u64,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tokens")
            .field("access", &REDACTED)
            .field("refresh", &self.refresh.as_ref().map(|_| REDACTED))
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

impl Tokens {
    /// Expired, or within a minute of it.
    #[must_use]
    pub fn expired(&self, now: u64) -> bool {
        now + 60 >= self.expires_at
    }
}

#[must_use]
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Why the endpoint gave no token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExchangeError {
    /// Discord answered with an OAuth2 error (`invalid_client`: a wrong
    /// secret; `invalid_grant`: an old code or refresh token).
    Refused(String),
    /// Discord could not be reached.
    Network(String),
}

impl std::fmt::Display for ExchangeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(code) => write!(f, "Discord refused the token request: {code}"),
            Self::Network(e) => write!(f, "cannot reach Discord: {e}"),
        }
    }
}

/// What is exchanged.
#[derive(Clone, PartialEq, Eq)]
pub enum Grant {
    Code(String),
    Refresh(String),
}

impl std::fmt::Debug for Grant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Code(_) => "Code(…)",
            Self::Refresh(_) => "Refresh(…)",
        })
    }
}

/// The token endpoint (a fake one in tests).
pub trait TokenEndpoint: Send + Sync {
    fn exchange<'a>(
        &'a self,
        client_id: &'a str,
        secret: &'a str,
        grant: &'a Grant,
    ) -> BoxFuture<'a, Result<Tokens, ExchangeError>>;
}

/// `application/x-www-form-urlencoded` (reqwest is built without its
/// form feature).
#[must_use]
pub fn urlencoded(fields: &[(&str, &str)]) -> String {
    let encode = |s: &str| {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Reads the endpoint's answer.
///
/// # Errors
/// No access token in it: its OAuth2 error code.
pub fn tokens_from(body: &Value, now: u64) -> Result<Tokens, ExchangeError> {
    let Some(access) = body["access_token"].as_str() else {
        let code = body["error"].as_str().unwrap_or("no access token");
        return Err(ExchangeError::Refused(code.to_owned()));
    };
    Ok(Tokens {
        access: access.to_owned(),
        refresh: body["refresh_token"].as_str().map(str::to_owned),
        expires_at: now + body["expires_in"].as_u64().unwrap_or(3600),
    })
}

/// discord.com's endpoint.
pub struct Discord {
    /// `None` when TLS could not be set up (every exchange fails).
    pub http: Option<reqwest::Client>,
}

impl TokenEndpoint for Discord {
    fn exchange<'a>(
        &'a self,
        client_id: &'a str,
        secret: &'a str,
        grant: &'a Grant,
    ) -> BoxFuture<'a, Result<Tokens, ExchangeError>> {
        Box::pin(async move {
            let Some(http) = &self.http else {
                return Err(ExchangeError::Network("no HTTP client".into()));
            };
            // A code given to an RPC client may need the redirect address
            // registered for the app (the guide registers
            // http://localhost): tried without, then with it.
            let mut last = ExchangeError::Refused("not tried".into());
            for redirect in [None, Some("http://localhost")] {
                let mut form = vec![("client_id", client_id), ("client_secret", secret)];
                match grant {
                    Grant::Code(code) => {
                        form.push(("grant_type", "authorization_code"));
                        form.push(("code", code));
                        if let Some(r) = redirect {
                            form.push(("redirect_uri", r));
                        }
                    }
                    Grant::Refresh(token) => {
                        form.push(("grant_type", "refresh_token"));
                        form.push(("refresh_token", token));
                    }
                }
                let response = http
                    .post(TOKEN_URL)
                    .header("content-type", "application/x-www-form-urlencoded")
                    .timeout(Duration::from_secs(20))
                    .body(urlencoded(&form))
                    .send()
                    .await
                    .map_err(|e| ExchangeError::Network(e.to_string()))?;
                let bytes = response
                    .bytes()
                    .await
                    .map_err(|e| ExchangeError::Network(e.to_string()))?;
                let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
                match tokens_from(&body, now()) {
                    Ok(tokens) => return Ok(tokens),
                    Err(e) => last = e,
                }
                if matches!(grant, Grant::Refresh(_)) {
                    break;
                }
            }
            Err(last)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_and_secrets() {
        let ok = tokens_from(
            &json!({"access_token": "a", "refresh_token": "r", "expires_in": 604_800}),
            1000,
        )
        .unwrap();
        assert_eq!(ok.expires_at, 605_800);
        assert!(!ok.expired(1000));
        assert!(ok.expired(605_750));
        assert_eq!(
            tokens_from(&json!({"error": "invalid_client"}), 0),
            Err(ExchangeError::Refused("invalid_client".into()))
        );
        let shown = format!("{ok:?} {:?}", Grant::Code("secret-code".into()));
        assert!(
            !shown.contains("\"a\"") && !shown.contains("\"r\"") && !shown.contains("secret-code")
        );
        assert_eq!(urlencoded(&[("a b", "c&d")]), "a%20b=c%26d");
    }
}
