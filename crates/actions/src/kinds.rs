//! Parameters of each kind of [`Action`](crate::Action) other than the hotkey.
//!
//! Only "system" actions (hotkey, media, volume, microphone, open, lock) are
//! run by an [`ActionExecutor`](crate::ActionExecutor). Navigation, multi
//! actions and OBS are carried out by the desktop app, which owns the
//! sessions, the timing and the OBS connection.

use serde::{Deserialize, Serialize};
use typeshare::typeshare;

/// Media player command. Sent to the active player (MPRIS on Linux, the
/// system media session on Windows), with the media keys as a fallback.
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaAction {
    pub command: MediaCommand,
}

#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
    Stop,
}

/// Output volume of the default device.
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeAction {
    pub command: VolumeCommand,
    /// Percent: the step for `up` / `down` (1–100), the level for `set` (0–100).
    /// Ignored by `toggle_mute`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u32>,
}

#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeCommand {
    Up,
    Down,
    Set,
    ToggleMute,
}

/// Default step of `volume up` / `volume down`, in percent.
pub const DEFAULT_VOLUME_STEP: u32 = 5;

/// Default input device (microphone).
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrophoneAction {
    pub command: MicrophoneCommand,
}

#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MicrophoneCommand {
    ToggleMute,
    Mute,
    Unmute,
}

/// Opens a URL (`https://…`), a file, a folder or a program with the
/// system's default handler.
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenAction {
    pub target: String,
    /// When the application is already running, bring its window to the
    /// front instead of starting it again (#47; Windows: its window is
    /// looked for; Linux: applications do it themselves). Written only
    /// when on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub activate: bool,
}

/// Longest `open` target, in bytes.
pub const MAX_OPEN_TARGET: usize = 2048;

/// Moves the tablet that pressed the button (desktop app).
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NavigateAction {
    pub to: NavigateTo,
    /// Page or folder id, for `page` and `folder`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavigateTo {
    Page,
    Folder,
    Next,
    Previous,
    Back,
}

/// Several actions in a row (desktop app). Steps cannot be multi actions.
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiAction {
    pub steps: Vec<MultiStep>,
}

#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MultiStep {
    pub action: crate::Action,
    /// Pause after this step, in milliseconds.
    #[serde(default)]
    pub delay_ms: u32,
}

/// Most steps in a multi action.
pub const MAX_MULTI_STEPS: usize = 20;
/// Longest pause between two steps, in milliseconds.
pub const MAX_MULTI_DELAY_MS: u32 = 10_000;

/// OBS Studio, through obs-websocket v5 (desktop app).
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsAction {
    pub command: ObsCommand,
    /// Scene name for `set_scene`, input (source) name for
    /// `toggle_input_mute` and `source_visibility`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// `source_visibility` only: the scene holding the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene: Option<String>,
    /// `source_visibility` only: what a press does (none = toggle).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ObsSourceMode>,
}

#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObsCommand {
    SetScene,
    ToggleRecord,
    ToggleStream,
    ToggleInputMute,
    /// Shows or hides a source in a scene (`SetSceneItemEnabled`, #77).
    SourceVisibility,
}

impl ObsCommand {
    /// Whether the command needs a `target` (scene or input name).
    #[must_use]
    pub const fn needs_target(self) -> bool {
        matches!(
            self,
            Self::SetScene | Self::ToggleInputMute | Self::SourceVisibility
        )
    }
}

/// What a `source_visibility` press does.
#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObsSourceMode {
    Show,
    Hide,
    #[default]
    Toggle,
}

/// Longest scene, input, page or folder name referenced by an action.
pub const MAX_ACTION_NAME: usize = 256;

/// An HTTP request (#37, desktop app): Home Assistant, Voicemeeter's
/// remote API, a webhook… A status outside 200–299 fails.
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpAction {
    pub method: HttpMethod,
    /// `http://` or `https://`.
    pub url: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<HttpHeader>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// None: [`HTTP_DEFAULT_TIMEOUT_MS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u32>,
}

#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

/// One header: its value in the action, or, for a secret (a token), only
/// the id of the value the desktop keeps apart (`secrets.json`,
/// owner-only, never shown again).
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpHeader {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret_id: Option<String>,
}

pub const HTTP_DEFAULT_TIMEOUT_MS: u32 = 5_000;
pub const HTTP_MAX_TIMEOUT_MS: u32 = 30_000;
pub const MAX_HTTP_URL: usize = 2048;
pub const MAX_HTTP_HEADERS: usize = 16;
pub const MAX_HTTP_HEADER: usize = 4096;
/// Longest request body, in bytes.
pub const MAX_HTTP_BODY: usize = 64 * 1024;

/// A program run with its arguments (#37, desktop app): no shell, so no
/// quoting, globbing or variables. Runs only once approved on the PC
/// (the desktop keeps the approved commands); its output goes to the
/// log, never to the tablet. A non-zero exit code fails.
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandAction {
    /// A path, or a name looked up in `PATH`.
    pub program: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Working directory (none: the user's home folder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// How long the press waits for its end (none:
    /// [`COMMAND_DEFAULT_TIMEOUT_MS`]); past it, it is left running.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u32>,
}

pub const COMMAND_DEFAULT_TIMEOUT_MS: u32 = 30_000;
pub const COMMAND_MAX_TIMEOUT_MS: u32 = 600_000;
pub const MAX_COMMAND_ARGS: usize = 64;
/// Longest program, argument or folder, in bytes.
pub const MAX_COMMAND_PART: usize = 4096;

/// A button of the virtual game controller (#41), laid out like the
/// common Xbox-style pad: uinput on Linux, the ViGEmBus driver on
/// Windows (installed on request by the desktop app).
#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GamepadButton {
    A,
    B,
    X,
    Y,
    LeftBumper,
    RightBumper,
    /// An axis on the pad, pushed all the way while pressed.
    LeftTrigger,
    RightTrigger,
    Back,
    Start,
    Guide,
    LeftStick,
    RightStick,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
}

impl GamepadButton {
    pub const ALL: [Self; 17] = [
        Self::A,
        Self::B,
        Self::X,
        Self::Y,
        Self::LeftBumper,
        Self::RightBumper,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::Back,
        Self::Start,
        Self::Guide,
        Self::LeftStick,
        Self::RightStick,
        Self::DpadUp,
        Self::DpadDown,
        Self::DpadLeft,
        Self::DpadRight,
    ];
}

/// Press a button of the virtual game controller (#41).
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamepadAction {
    pub button: GamepadButton,
    /// Hold mode, as for hotkeys (#36): down while the tablet's button is
    /// pressed. Written only when on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hold: bool,
}

/// Longest integration or action id (`[a-z0-9_]`, e.g. `trucks`, `horn`).
pub const MAX_INTEGRATION_ID: usize = 64;

/// An action of an integration built into the desktop app (#40: Discord,
/// ETS2 / ATS…), run by the desktop app. The integration declares its
/// actions; this only names one.
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationAction {
    /// The integration's id (`trucks`).
    pub integration: String,
    /// The action's id within it (`horn`).
    pub action: String,
    /// Hold mode, for the actions the integration says can be held:
    /// down while the tablet's button is pressed. Written only when on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hold: bool,
}

impl IntegrationAction {
    pub(crate) fn check(&self, draft: bool) -> Result<(), crate::ActionError> {
        let valid = |id: &str| {
            id.len() <= MAX_INTEGRATION_ID
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        };
        if !valid(&self.integration) || !valid(&self.action) {
            return Err(crate::ActionError::Invalid(
                "integration and action ids are lowercase letters, digits and _".into(),
            ));
        }
        if !draft && (self.integration.is_empty() || self.action.is_empty()) {
            return Err(crate::ActionError::Invalid(
                "no integration action chosen".into(),
            ));
        }
        Ok(())
    }
}
