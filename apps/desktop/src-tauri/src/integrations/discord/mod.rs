//! Discord (#92): the microphone and the sound of the Discord client,
//! through its local RPC API with the user's **own** Discord application
//! (decided by Hugo, no keyboard shortcut at all). Discord grants the
//! voice scopes to an application's owner without review: checked with
//! the trial on Hugo's PC (2026-12-08) before this code.
//!
//! The user creates the application (guided in the card), gives its id
//! and secret (`discord.json`, owner-only, never shown again), and
//! authorizes it once in Discord's own dialog; the tokens are kept and
//! renewed, so the dialog is not shown at each launch.
//!
//! Discord links the two: while the sound is off the microphone is off
//! too, and turning the microphone on turns the sound back on. The
//! buttons follow that (`muted` is on while deafened) and every change is
//! checked against what Discord answers.

use std::sync::Arc;
use std::time::Duration;

use padboard_actions::ActionError;
use padboard_protocol::Category::Pink;
use padboard_protocol::REDACTED;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot, watch};

use super::{ActionDecl, BoxFuture, Declaration, Integration, StatePublisher, StateValue, States};
use crate::appearance::Observed;
use crate::storage::Document;

pub mod ipc;
pub mod oauth;

use ipc::{CallError, Conn, OP_HANDSHAKE, Pipe};
use oauth::{ExchangeError, Grant, TokenEndpoint, Tokens};

pub const ID: &str = "discord";

pub static DECLARATION: Declaration = Declaration {
    id: ID,
    actions: &[
        ActionDecl {
            id: "mute",
            display: false,
            holdable: false,
            state: Some("muted"),
            value: None,
            icon: "MicOff",
            color: Pink,
        },
        ActionDecl {
            id: "deafen",
            display: false,
            holdable: false,
            state: Some("deafened"),
            value: None,
            icon: "HeadphoneOff",
            color: Pink,
        },
    ],
};

/// The scopes voice control needs.
const SCOPES: [&str; 3] = ["rpc", "rpc.voice.read", "rpc.voice.write"];
/// Between two looks for a running Discord (as OBS).
const RETRY: Duration = Duration::from_secs(3);
/// Discord answers a command within this.
const ANSWER: Duration = if cfg!(test) {
    Duration::from_millis(400)
} else {
    Duration::from_secs(10)
};
/// The user answers Discord's dialog within this.
const DIALOG: Duration = if cfg!(test) {
    Duration::from_millis(600)
} else {
    Duration::from_secs(120)
};
/// After a connection that ended without the user (Discord starting,
/// closing): as long as when Discord is not running.
const AGAIN: Duration = RETRY;

/// `discord.json` (owner-only: the application's secret and the tokens).
/// `Debug` redacts both.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordSettings {
    #[serde(default)]
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Tokens>,
}

impl std::fmt::Debug for DiscordSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiscordSettings")
            .field("client_id", &self.client_id)
            .field("secret", &self.secret.as_ref().map(|_| REDACTED))
            .field("tokens", &self.tokens)
            .finish()
    }
}

impl Document for DiscordSettings {
    const FILE: &'static str = "discord.json";
    const VERSION: u32 = 1;
    const PRIVATE: bool = true;
}

impl DiscordSettings {
    #[must_use]
    pub fn configured(&self) -> bool {
        valid_client_id(&self.client_id) && self.secret.is_some()
    }

    /// What a session depends on: a change ends it.
    fn key(&self) -> (String, Option<String>) {
        (self.client_id.clone(), self.secret.clone())
    }
}

/// An application id: a Discord snowflake, digits only.
#[must_use]
pub fn valid_client_id(id: &str) -> bool {
    (15..=25).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// Why Padboard needs the user to authorize it (again).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AuthProblem {
    /// The user closed Discord's dialog.
    Cancelled,
    /// Nobody answered Discord's dialog in time.
    TimedOut,
    /// Discord refused the application's secret.
    Secret,
    /// Discord does not know this application id.
    ClientId,
    /// discord.com could not be reached.
    Network,
    /// The saved authorization is no longer valid.
    Expired,
    /// Discord refused for another reason (logged).
    Refused,
}

/// What the card shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum DiscordStatus {
    /// No application id or secret yet.
    NotSetUp,
    /// Discord is not running (looked for every 3 s).
    Closed,
    /// Connected to Discord, waiting for « Autoriser ».
    NeedsAuthorization { problem: Option<AuthProblem> },
    /// Discord's dialog is open.
    Authorizing,
    /// The buttons work.
    Connected,
}

/// The microphone and the sound as Discord reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Voice {
    pub mute: bool,
    pub deaf: bool,
}

impl Voice {
    fn from(data: &Value) -> Option<Self> {
        Some(Self {
            mute: data["mute"].as_bool()?,
            deaf: data["deaf"].as_bool()?,
        })
    }
}

/// The buttons' states. The microphone is off while the sound is (as
/// Discord shows it).
#[must_use]
pub fn states(voice: Voice) -> States {
    let mut s = States::new();
    s.insert("muted".into(), StateValue::On(voice.mute || voice.deaf));
    s.insert("deafened".into(), StateValue::On(voice.deaf));
    s
}

/// What a button asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    Mute,
    Deafen,
}

/// The change asked of Discord for `toggle`, and the state expected back.
/// The microphone while the sound is off turns both back on, as
/// Discord's own button (the trial saw `mute: true` refused then).
#[must_use]
pub fn change(voice: Voice, toggle: Toggle) -> (Value, Voice) {
    match toggle {
        Toggle::Mute if voice.deaf => (
            json!({ "mute": false, "deaf": false }),
            Voice {
                mute: false,
                deaf: false,
            },
        ),
        Toggle::Mute => (
            json!({ "mute": !voice.mute }),
            Voice {
                mute: !voice.mute,
                ..voice
            },
        ),
        Toggle::Deafen => (
            json!({ "deaf": !voice.deaf }),
            Voice {
                deaf: !voice.deaf,
                ..voice
            },
        ),
    }
}

enum Request {
    Authorize,
    Toggle(Toggle, oneshot::Sender<Result<(), ActionError>>),
}

/// Opens the connection to the Discord client.
pub type Connect =
    Arc<dyn Fn() -> BoxFuture<'static, Result<(Box<dyn Pipe>, String), String>> + Send + Sync>;

/// Writes `discord.json`.
pub type Save = Box<dyn Fn(&DiscordSettings) + Send + Sync>;

/// The Discord integration while Padboard runs.
pub struct Discord {
    settings: watch::Sender<DiscordSettings>,
    status: watch::Sender<DiscordStatus>,
    requests: mpsc::UnboundedSender<Request>,
    save: Save,
    /// The connection runs (not in simulated test mode).
    live: bool,
}

impl std::fmt::Debug for Discord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Discord")
            .field("status", &*self.status.borrow())
            .finish_non_exhaustive()
    }
}

/// What the card reads (never the secret nor the tokens).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordView {
    /// The connection runs (not in simulated test mode).
    pub live: bool,
    pub client_id: String,
    pub has_secret: bool,
    /// An authorization is saved.
    pub authorized: bool,
    pub status: DiscordStatus,
}

impl Discord {
    /// `connect: None`: settings only, never a connection (simulated
    /// test mode).
    pub fn start(
        settings: DiscordSettings,
        publisher: StatePublisher,
        endpoint: Arc<dyn TokenEndpoint>,
        connect: Option<Connect>,
        save: Save,
    ) -> Arc<Self> {
        let (requests, rx) = mpsc::unbounded_channel();
        let initial = if settings.configured() {
            DiscordStatus::Closed
        } else {
            DiscordStatus::NotSetUp
        };
        let discord = Arc::new(Self {
            settings: watch::channel(settings).0,
            status: watch::channel(initial).0,
            requests,
            save,
            live: connect.is_some(),
        });
        if let Some(connect) = connect {
            publisher.publish(Observed::Unavailable);
            let me = Arc::clone(&discord);
            tauri::async_runtime::spawn(async move {
                me.run(connect, rx, publisher, endpoint).await;
            });
        }
        discord
    }

    pub fn status(&self) -> watch::Receiver<DiscordStatus> {
        self.status.subscribe()
    }

    #[must_use]
    pub fn view(&self) -> DiscordView {
        let s = self.settings.borrow();
        DiscordView {
            live: self.live,
            client_id: s.client_id.clone(),
            has_secret: s.secret.is_some(),
            authorized: s.tokens.is_some(),
            status: self.status.borrow().clone(),
        }
    }

    /// Saves the application. `secret: None` keeps the saved one. Another
    /// application drops the saved authorization.
    ///
    /// # Errors
    /// Not an application id, or an empty or oversized secret.
    pub fn set(&self, client_id: &str, secret: Option<&str>) -> Result<(), String> {
        let client_id = client_id.trim();
        if !valid_client_id(client_id) {
            return Err("invalid application id".into());
        }
        let secret = secret.map(str::trim);
        if secret.is_some_and(|s| s.is_empty() || s.len() > 128 || s.contains(char::is_whitespace))
        {
            return Err("invalid secret".into());
        }
        let mut next = self.settings.borrow().clone();
        if next.client_id != client_id {
            next.tokens = None;
            if secret.is_none() {
                next.secret = None;
            }
        }
        next.client_id = client_id.to_owned();
        if let Some(secret) = secret {
            next.secret = Some(secret.to_owned());
            next.tokens = None;
        }
        self.store(next);
        Ok(())
    }

    /// Forgets the application, its secret and the authorization.
    pub fn forget(&self) {
        self.store(DiscordSettings::default());
    }

    /// Opens Discord's dialog (when connected and waiting for it).
    pub fn authorize(&self) {
        let _ = self.requests.send(Request::Authorize);
    }

    fn store(&self, next: DiscordSettings) {
        (self.save)(&next);
        if !self.live {
            self.status.send_replace(if next.configured() {
                DiscordStatus::Closed
            } else {
                DiscordStatus::NotSetUp
            });
        }
        self.settings.send_replace(next);
    }

    fn set_tokens(&self, tokens: Option<Tokens>) {
        let mut next = self.settings.borrow().clone();
        if next.tokens == tokens {
            return;
        }
        next.tokens = tokens;
        (self.save)(&next);
        self.settings.send_replace(next);
    }

    async fn run(
        self: Arc<Self>,
        connect: Connect,
        mut rx: mpsc::UnboundedReceiver<Request>,
        publisher: StatePublisher,
        endpoint: Arc<dyn TokenEndpoint>,
    ) {
        let mut settings = self.settings.subscribe();
        let mut closed_said = false;
        loop {
            let current = settings.borrow_and_update().clone();
            publisher.publish(Observed::Unavailable);
            if !current.configured() {
                self.status.send_replace(DiscordStatus::NotSetUp);
                self.wait(&mut settings, &mut rx, None).await;
                continue;
            }
            match connect().await {
                Err(e) => {
                    self.status.send_replace(DiscordStatus::Closed);
                    if !closed_said {
                        tracing::info!("Discord is not running ({e}): looked for every 3 s");
                        closed_said = true;
                    }
                    self.wait(&mut settings, &mut rx, Some(RETRY)).await;
                }
                Ok((pipe, endpoint_name)) => {
                    closed_said = false;
                    tracing::info!(endpoint = endpoint_name, "connected to Discord");
                    let end = self
                        .session(
                            Conn::new(pipe),
                            &current,
                            &mut settings,
                            &mut rx,
                            &publisher,
                            &*endpoint,
                        )
                        .await;
                    publisher.publish(Observed::Unavailable);
                    tracing::info!("Discord connection ended: {end}");
                    match end.then {
                        // The card says the new state at once (never
                        // « not running » meanwhile).
                        Then::Now => {}
                        Then::Settings => self.wait(&mut settings, &mut rx, None).await,
                        Then::Again => {
                            self.status.send_replace(DiscordStatus::Closed);
                            self.wait(&mut settings, &mut rx, Some(AGAIN)).await;
                        }
                    }
                }
            }
        }
    }

    /// Until the settings change (or `timeout`); presses meanwhile are
    /// refused.
    async fn wait(
        &self,
        settings: &mut watch::Receiver<DiscordSettings>,
        rx: &mut mpsc::UnboundedReceiver<Request>,
        timeout: Option<Duration>,
    ) {
        let key = settings.borrow().key();
        let sleep = tokio::time::sleep(timeout.unwrap_or(Duration::from_secs(u64::MAX / 4)));
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                () = &mut sleep => return,
                changed = settings.changed() => {
                    if changed.is_err() || settings.borrow_and_update().key() != key {
                        return;
                    }
                }
                Some(request) = rx.recv() => refuse(request, not_connected()),
            }
        }
    }

    /// One connection, until it ends.
    async fn session(
        &self,
        mut conn: Conn,
        current: &DiscordSettings,
        settings: &mut watch::Receiver<DiscordSettings>,
        rx: &mut mpsc::UnboundedReceiver<Request>,
        publisher: &StatePublisher,
        endpoint: &dyn TokenEndpoint,
    ) -> End {
        let client_id = current.client_id.as_str();
        let secret = current.secret.clone().unwrap_or_default();
        if let Err(e) = conn
            .send(OP_HANDSHAKE, &json!({ "v": 1, "client_id": client_id }))
            .await
        {
            return End::retry(e);
        }
        match tokio::time::timeout(ANSWER, conn.next()).await {
            Ok(Ok(ready)) if ready["evt"] == "READY" => {}
            Ok(Err(e)) if e.contains("4000") || e.to_lowercase().contains("client id") => {
                self.status.send_replace(DiscordStatus::NeedsAuthorization {
                    problem: Some(AuthProblem::ClientId),
                });
                return End::settings(format!("application id refused: {e}"));
            }
            Ok(Ok(other)) => return End::retry(format!("handshake refused: {}", other["evt"])),
            Ok(Err(e)) => return End::retry(e),
            Err(_) => return End::retry("no answer to the handshake".into()),
        }

        // The saved authorization, renewed if needed.
        let mut problem = None;
        let mut authenticated = false;
        if let Some(mut tokens) = current.tokens.clone() {
            if tokens.expired(oauth::now()) {
                match self.renew(endpoint, client_id, &secret, &tokens).await {
                    Ok(t) => tokens = t,
                    Err(p) => problem = Some(p),
                }
            }
            if problem.is_none() {
                match authenticate(&mut conn, &tokens).await {
                    Ok(()) => authenticated = true,
                    Err(AuthEnd::Closed(e)) => return End::retry(e),
                    Err(AuthEnd::Refused) => {
                        // Maybe revoked or expired early: renewed once.
                        match self.renew(endpoint, client_id, &secret, &tokens).await {
                            Ok(t) => match authenticate(&mut conn, &t).await {
                                Ok(()) => authenticated = true,
                                Err(AuthEnd::Closed(e)) => return End::retry(e),
                                Err(AuthEnd::Refused) => problem = Some(AuthProblem::Expired),
                            },
                            Err(p) => problem = Some(p),
                        }
                    }
                }
            }
            if !authenticated {
                self.set_tokens(None);
            }
        }

        // Otherwise wait for « Autoriser ».
        let key = current.key();
        while !authenticated {
            self.status
                .send_replace(DiscordStatus::NeedsAuthorization { problem });
            tokio::select! {
                raw = conn.next_raw() => {
                    match raw {
                        Ok(raw) => if let Err(e) = conn.answer(raw).await { return End::retry(e) },
                        Err(e) => return End::retry(e),
                    }
                }
                changed = settings.changed() => {
                    if changed.is_err() || settings.borrow_and_update().key() != key {
                        return End::changed();
                    }
                }
                Some(request) = rx.recv() => match request {
                    Request::Toggle(_, reply) => {
                        let _ = reply.send(Err(ActionError::Unavailable(
                            "Padboard is not authorized in Discord yet (card « Discord »)".into(),
                        )));
                    }
                    Request::Authorize => {
                        self.status.send_replace(DiscordStatus::Authorizing);
                        match self.authorize_now(&mut conn, endpoint, client_id, &secret).await {
                            Ok(()) => authenticated = true,
                            Err(AuthorizeEnd::Closed(e)) => return End::retry(e),
                            Err(AuthorizeEnd::Problem(p)) => problem = Some(p),
                        }
                    }
                },
            }
        }

        // Connected: the voice settings, then their changes as events
        // (Discord sends them: no polling).
        let mut voice = match conn
            .call("GET_VOICE_SETTINGS", None, json!({}), ANSWER)
            .await
        {
            Ok(data) => match Voice::from(&data) {
                Some(v) => v,
                None => return End::retry("no mute / deaf in the voice settings".into()),
            },
            Err(e) => return End::retry(e.to_string()),
        };
        if let Err(e) = conn
            .call(
                "SUBSCRIBE",
                Some("VOICE_SETTINGS_UPDATE"),
                json!({}),
                ANSWER,
            )
            .await
        {
            return End::retry(e.to_string());
        }
        publisher.publish(Observed::Known(states(voice)));
        self.status.send_replace(DiscordStatus::Connected);
        tracing::info!("Discord: voice control ready");
        loop {
            for event in conn.take_events() {
                voice = on_event(&event, voice, publisher);
            }
            tokio::select! {
                raw = conn.next_raw() => {
                    let frame = match raw {
                        Ok(raw) => conn.answer(raw).await,
                        Err(e) => Err(e),
                    };
                    match frame {
                        Ok(Some(event)) => voice = on_event(&event, voice, publisher),
                        Ok(None) => {}
                        Err(e) => return End::retry(e),
                    }
                }
                changed = settings.changed() => {
                    if changed.is_err() {
                        return End::retry("settings gone".into());
                    }
                    let now = settings.borrow_and_update().clone();
                    if now.key() != key || now.tokens.is_none() {
                        return End::changed();
                    }
                }
                Some(request) = rx.recv() => match request {
                    Request::Authorize => {}
                    Request::Toggle(toggle, reply) => {
                        let result = apply(&mut conn, voice, toggle).await;
                        match result {
                            Ok(next) => {
                                voice = next;
                                publisher.publish(Observed::Known(states(voice)));
                                let _ = reply.send(Ok(()));
                            }
                            Err(Applied::Closed(e)) => {
                                let _ = reply.send(Err(not_connected()));
                                return End::retry(e);
                            }
                            Err(Applied::Failed(e)) => {
                                let _ = reply.send(Err(e));
                            }
                        }
                    }
                },
            }
        }
    }

    /// The refresh token for a new access token; kept.
    async fn renew(
        &self,
        endpoint: &dyn TokenEndpoint,
        client_id: &str,
        secret: &str,
        tokens: &Tokens,
    ) -> Result<Tokens, AuthProblem> {
        let Some(refresh) = tokens.refresh.clone() else {
            return Err(AuthProblem::Expired);
        };
        match endpoint
            .exchange(client_id, secret, &Grant::Refresh(refresh))
            .await
        {
            Ok(t) => {
                tracing::info!("Discord: authorization renewed");
                self.set_tokens(Some(t.clone()));
                Ok(t)
            }
            Err(e) => {
                tracing::warn!("Discord: cannot renew the authorization: {e}");
                Err(problem_of(&e))
            }
        }
    }

    /// Discord's dialog, the code exchanged, the token used and kept.
    async fn authorize_now(
        &self,
        conn: &mut Conn,
        endpoint: &dyn TokenEndpoint,
        client_id: &str,
        secret: &str,
    ) -> Result<(), AuthorizeEnd> {
        tracing::info!("Discord: asking the user to authorize Padboard");
        let data = match conn
            .call(
                "AUTHORIZE",
                None,
                json!({ "client_id": client_id, "scopes": SCOPES }),
                DIALOG,
            )
            .await
        {
            Ok(data) => data,
            Err(CallError::Closed(e)) => return Err(AuthorizeEnd::Closed(e)),
            Err(CallError::Timeout) => {
                tracing::info!(
                    "Discord: authorization not answered within {} s, asked again with « Autoriser »",
                    DIALOG.as_secs()
                );
                return Err(AuthorizeEnd::Problem(AuthProblem::TimedOut));
            }
            Err(CallError::Refused { code, message }) => {
                tracing::info!(code, "Discord: authorization refused: {message}");
                return Err(AuthorizeEnd::Problem(AuthProblem::Cancelled));
            }
        };
        let Some(code) = data["code"].as_str() else {
            return Err(AuthorizeEnd::Problem(AuthProblem::Refused));
        };
        let tokens = endpoint
            .exchange(client_id, secret, &Grant::Code(code.to_owned()))
            .await
            .map_err(|e| {
                tracing::warn!("Discord: {e}");
                AuthorizeEnd::Problem(problem_of(&e))
            })?;
        match authenticate(conn, &tokens).await {
            Ok(()) => {
                self.set_tokens(Some(tokens));
                tracing::info!("Discord: Padboard authorized");
                Ok(())
            }
            Err(AuthEnd::Closed(e)) => Err(AuthorizeEnd::Closed(e)),
            Err(AuthEnd::Refused) => Err(AuthorizeEnd::Problem(AuthProblem::Refused)),
        }
    }

    fn ask(
        &self,
        toggle: Toggle,
    ) -> Result<oneshot::Receiver<Result<(), ActionError>>, ActionError> {
        if *self.status.borrow() != DiscordStatus::Connected {
            return Err(not_connected());
        }
        let (tx, rx) = oneshot::channel();
        self.requests
            .send(Request::Toggle(toggle, tx))
            .map_err(|_| not_connected())?;
        Ok(rx)
    }
}

impl Integration for Discord {
    fn declaration(&self) -> &'static Declaration {
        &DECLARATION
    }

    fn perform<'a>(&'a self, action: &'a str) -> BoxFuture<'a, Result<(), ActionError>> {
        Box::pin(async move {
            let toggle = match action {
                "mute" => Toggle::Mute,
                "deafen" => Toggle::Deafen,
                other => {
                    return Err(ActionError::NotSupportedByThisVersion(format!(
                        "{ID}.{other}"
                    )));
                }
            };
            let rx = self.ask(toggle)?;
            tokio::time::timeout(ANSWER + Duration::from_secs(2), rx)
                .await
                .map_err(|_| ActionError::Failed("Discord did not answer".into()))?
                .map_err(|_| not_connected())?
        })
    }

    fn hold(&self, action: &str, _down: bool) -> Result<(), ActionError> {
        Err(ActionError::Invalid(format!(
            "{ID}.{action} cannot be held"
        )))
    }
}

fn not_connected() -> ActionError {
    ActionError::Unavailable("Discord is not connected".into())
}

fn refuse(request: Request, error: ActionError) {
    if let Request::Toggle(_, reply) = request {
        let _ = reply.send(Err(error));
    }
}

fn problem_of(e: &ExchangeError) -> AuthProblem {
    match e {
        ExchangeError::Network(_) => AuthProblem::Network,
        ExchangeError::Refused(code) if code == "invalid_client" => AuthProblem::Secret,
        ExchangeError::Refused(code) if code == "invalid_grant" => AuthProblem::Expired,
        ExchangeError::Refused(_) => AuthProblem::Refused,
    }
}

/// How a session ended.
#[derive(Debug)]
struct End {
    why: String,
    then: Then,
}

/// What follows the end of a connection.
#[derive(Debug)]
enum Then {
    /// Connect again at once (new settings).
    Now,
    /// After [`AGAIN`], on a new connection.
    Again,
    /// Nothing changes until the user changes the settings.
    Settings,
}

impl End {
    fn retry(why: String) -> Self {
        Self {
            why,
            then: Then::Again,
        }
    }

    fn changed() -> Self {
        Self {
            why: "settings changed".into(),
            then: Then::Now,
        }
    }

    fn settings(why: String) -> Self {
        Self {
            why,
            then: Then::Settings,
        }
    }
}

impl std::fmt::Display for End {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

enum AuthEnd {
    Closed(String),
    Refused,
}

enum AuthorizeEnd {
    Closed(String),
    Problem(AuthProblem),
}

async fn authenticate(conn: &mut Conn, tokens: &Tokens) -> Result<(), AuthEnd> {
    match conn
        .call(
            "AUTHENTICATE",
            None,
            json!({ "access_token": tokens.access }),
            ANSWER,
        )
        .await
    {
        Ok(_) => Ok(()),
        Err(CallError::Refused { code, message }) => {
            tracing::info!(code, "Discord refused the saved authorization: {message}");
            Err(AuthEnd::Refused)
        }
        Err(e) => Err(AuthEnd::Closed(e.to_string())),
    }
}

enum Applied {
    Closed(String),
    Failed(ActionError),
}

/// Asks Discord for `toggle` and checks what it answers: every field
/// asked must hold its value (Discord may refuse one without an error,
/// as the microphone while the sound is off).
async fn apply(conn: &mut Conn, voice: Voice, toggle: Toggle) -> Result<Voice, Applied> {
    let (args, _) = change(voice, toggle);
    let data = match conn
        .call("SET_VOICE_SETTINGS", None, args.clone(), ANSWER)
        .await
    {
        Ok(data) => data,
        Err(CallError::Refused { code, message }) => {
            return Err(Applied::Failed(ActionError::Failed(format!(
                "Discord refused: {message} ({code})"
            ))));
        }
        Err(CallError::Timeout) => {
            return Err(Applied::Failed(ActionError::Failed(
                "Discord did not answer".into(),
            )));
        }
        Err(CallError::Closed(e)) => return Err(Applied::Closed(e)),
    };
    // The answer is newer than the events read while waiting for it.
    conn.take_events();
    let Some(after) = Voice::from(&data) else {
        return Err(Applied::Failed(ActionError::Failed(
            "Discord's answer has no mute / deaf".into(),
        )));
    };
    let held = |field: &str, now: bool| args[field].as_bool().is_none_or(|v| v == now);
    if held("mute", after.mute) && held("deaf", after.deaf) {
        Ok(after)
    } else {
        tracing::warn!(?voice, %args, ?after, "Discord did not make the change");
        Err(Applied::Failed(ActionError::Failed(format!(
            "Discord kept mute={} deaf={}",
            after.mute, after.deaf
        ))))
    }
}

/// A `VOICE_SETTINGS_UPDATE` (Discord's own buttons, another app…).
fn on_event(event: &Value, voice: Voice, publisher: &StatePublisher) -> Voice {
    if event["evt"] != "VOICE_SETTINGS_UPDATE" {
        return voice;
    }
    match Voice::from(&event["data"]) {
        Some(next) => {
            publisher.publish(Observed::Known(states(next)));
            next
        }
        None => voice,
    }
}

#[cfg(test)]
mod tests;
