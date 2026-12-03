//! The HTTP request action (#37): Home Assistant, Voicemeeter's remote
//! API, webhooks. Secret header values come from [`Secrets`] at the last
//! moment and are never logged; only the status is reported.

use std::time::Duration;

use padboard_actions::{ActionError, HTTP_DEFAULT_TIMEOUT_MS, HttpAction, HttpMethod};

use crate::secrets::Secrets;

/// Sends `action` (already validated); a status outside 200–299 fails.
///
/// # Errors
/// A secret gone, the PC unreachable, a timeout, or the status.
pub async fn send(action: &HttpAction, secrets: &Secrets) -> Result<(), ActionError> {
    // reqwest is built without a crypto provider: ring, like the rest of
    // the app (no-op if already installed).
    let _ = rustls::crypto::ring::default_provider().install_default();
    let timeout = Duration::from_millis(u64::from(
        action.timeout_ms.unwrap_or(HTTP_DEFAULT_TIMEOUT_MS),
    ));
    let client = reqwest::Client::builder()
        .user_agent(concat!("Padboard/", env!("CARGO_PKG_VERSION")))
        .timeout(timeout)
        .build()
        .map_err(|e| ActionError::Failed(format!("cannot create the HTTP client: {e}")))?;
    let method = match action.method {
        HttpMethod::Get => reqwest::Method::GET,
        HttpMethod::Post => reqwest::Method::POST,
        HttpMethod::Put => reqwest::Method::PUT,
        HttpMethod::Patch => reqwest::Method::PATCH,
        HttpMethod::Delete => reqwest::Method::DELETE,
    };
    let url = action.url.trim();
    let mut request = client.request(method, url);
    for header in &action.headers {
        let value = match (&header.value, &header.secret_id) {
            (Some(value), _) => value.clone(),
            (None, Some(id)) => secrets.get(id).ok_or_else(|| {
                ActionError::Invalid(format!(
                    "the secret value of header {} is missing: enter it again",
                    header.name
                ))
            })?,
            (None, None) => String::new(),
        };
        let mut value = reqwest::header::HeaderValue::from_str(&value).map_err(|_| {
            ActionError::Invalid(format!("header {} has an invalid value", header.name))
        })?;
        if header.secret_id.is_some() {
            value.set_sensitive(true);
        }
        request = request.header(header.name.as_str(), value);
    }
    if let Some(body) = &action.body {
        request = request.body(body.clone());
    }
    // The URL may hold a key (`?token=`): logged without its query.
    let shown = url.split(['?', '#']).next().unwrap_or(url).to_owned();
    let response = request.send().await.map_err(|e| {
        let why = if e.is_timeout() {
            format!("no answer from {shown} within {} s", timeout.as_secs_f32())
        } else if e.is_connect() {
            format!("cannot reach {shown}")
        } else if e.is_builder() {
            format!("invalid request to {shown}")
        } else {
            format!("request to {shown} failed")
        };
        tracing::warn!(method = ?action.method, url = %shown, "HTTP action: {why}: {}", e.without_url());
        ActionError::Unavailable(why)
    })?;
    let status = response.status();
    tracing::info!(method = ?action.method, url = %shown, %status, "HTTP action sent");
    if status.is_success() {
        Ok(())
    } else {
        Err(ActionError::HttpStatus(status.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use padboard_actions::HttpHeader;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    /// A server answering `status` once; what it received comes back.
    async fn server(status: &'static str) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!(
            "http://{}/api/services/light/toggle",
            listener.local_addr().unwrap()
        );
        let task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut received = Vec::new();
            let mut buffer = [0u8; 4096];
            // Headers, then the body announced by Content-Length.
            loop {
                let n = stream.read(&mut buffer).await.unwrap();
                received.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&received).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if received.len() >= end + 4 + length || n == 0 {
                        break;
                    }
                }
            }
            let answer =
                format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            stream.write_all(answer.as_bytes()).await.unwrap();
            String::from_utf8(received).unwrap()
        });
        (url, task)
    }

    #[tokio::test]
    async fn sends_the_method_headers_secret_and_body() {
        let secrets = Secrets::default();
        let id = secrets.store("Bearer s3cret".into());
        let (url, received) = server("200 OK").await;
        let action = HttpAction {
            method: HttpMethod::Post,
            url,
            headers: vec![
                HttpHeader {
                    name: "Content-Type".into(),
                    value: Some("application/json".into()),
                    secret_id: None,
                },
                HttpHeader {
                    name: "Authorization".into(),
                    value: None,
                    secret_id: Some(id),
                },
            ],
            body: Some(r#"{"entity_id":"light.desk"}"#.into()),
            timeout_ms: None,
        };
        send(&action, &secrets).await.unwrap();
        let received = received.await.unwrap().to_ascii_lowercase();
        assert!(
            received.starts_with("post /api/services/light/toggle http/1.1"),
            "{received}"
        );
        assert!(
            received.contains("authorization: bearer s3cret"),
            "{received}"
        );
        assert!(
            received.contains("content-type: application/json"),
            "{received}"
        );
        assert!(
            received.ends_with(r#"{"entity_id":"light.desk"}"#),
            "{received}"
        );
    }

    #[tokio::test]
    async fn a_failed_status_a_missing_secret_and_no_server_fail() {
        let secrets = Secrets::default();
        let (url, _received) = server("401 Unauthorized").await;
        let action = HttpAction {
            method: HttpMethod::Get,
            url: format!("{url}?token=abc"),
            headers: vec![],
            body: None,
            timeout_ms: None,
        };
        let err = send(&action, &secrets).await.unwrap_err();
        assert!(
            matches!(&err, ActionError::HttpStatus(s) if s == "401 Unauthorized"),
            "{err}"
        );
        assert!(
            !err.to_string().contains("127.0.0.1") && !err.to_string().contains("abc"),
            "the address is not shown: {err}"
        );

        let missing = HttpAction {
            headers: vec![HttpHeader {
                name: "Authorization".into(),
                value: None,
                secret_id: Some("gone".into()),
            }],
            ..action.clone()
        };
        let err = send(&missing, &secrets).await.unwrap_err();
        assert!(err.to_string().contains("missing"), "{err}");

        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        let nobody = HttpAction {
            url: format!("http://127.0.0.1:{port}/"),
            ..action
        };
        let err = send(&nobody, &secrets).await.unwrap_err();
        assert!(matches!(err, ActionError::Unavailable(_)), "{err}");
    }
}
