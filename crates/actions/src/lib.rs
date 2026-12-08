//! Action execution: the [`ActionExecutor`] trait and its platform implementations.
//!
//! The implementation is selected at compile time:
//! - Linux: keyboard injection through a uinput virtual device (works on X11 and Wayland);
//! - Windows: `SendInput`;
//! - other platforms: every action returns [`ActionError::Unsupported`].
//!
//! Executors are **blocking** (a hotkey holds its keys for a few milliseconds):
//! async callers must run them on a blocking thread (`tokio::task::spawn_blocking`).
//! Executors log failures themselves, and never panic.

use std::collections::HashSet;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use typeshare::typeshare;

pub mod apps;
pub mod audio;
pub mod foreground;
mod keys;
mod kinds;
pub mod state;
mod unsupported_action;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(not(any(target_os = "linux", windows)))]
mod unsupported;
#[cfg(windows)]
mod win;
#[cfg(any(windows, test))]
mod xusb;

pub use keys::{Key, WinKey};
pub use kinds::*;
pub use unsupported_action::{UnsupportedAction, read_lenient};

/// Maximum number of keys in a single hotkey.
pub const MAX_HOTKEY_KEYS: usize = 6;

/// How long the keys of a hotkey stay pressed. Some applications (games
/// especially) ignore key presses shorter than a frame.
const HOTKEY_HOLD: Duration = Duration::from_millis(20);

/// Something a button can do. Stored in the desktop configuration, never sent
/// to the tablet. JSON: `{ "type": "hotkey", "params": { "keys": [...] } }`
/// (adjacently tagged, the form typeshare can generate for the editor).
///
/// [`ActionExecutor`]s run the [system](Action::is_system) kinds; the desktop
/// app carries out the others (navigation, multi actions, OBS).
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "params", rename_all = "camelCase")]
#[non_exhaustive]
pub enum Action {
    /// Press a key combination, e.g. `Ctrl + Alt + T`.
    Hotkey(Hotkey),
    Media(MediaAction),
    Volume(VolumeAction),
    Microphone(MicrophoneAction),
    Open(OpenAction),
    /// Lock the session.
    Lock,
    Navigate(NavigateAction),
    Multi(MultiAction),
    Obs(ObsAction),
    /// An HTTP request (#37), run by the desktop app.
    Http(HttpAction),
    /// A program with its arguments, no shell (#37), run by the desktop
    /// app once approved on the PC.
    Command(CommandAction),
    /// Press a button of the virtual game controller (#41).
    Gamepad(GamepadAction),
    /// An action of an integration (#40), run by the desktop app.
    Integration(IntegrationAction),
    /// Show the PC on the tablet that pressed it (second screen, #20). Run
    /// by the desktop app; never a step of a multi action.
    SecondScreen,
    /// An action this version cannot read (written by a newer Padboard),
    /// kept whole: see [`read_lenient`]. Never run, never a step.
    Unsupported(UnsupportedAction),
}

impl Action {
    /// Short machine-readable name, used in logs and errors.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Hotkey(_) => "hotkey",
            Self::Media(_) => "media",
            Self::Volume(_) => "volume",
            Self::Microphone(_) => "microphone",
            Self::Open(_) => "open",
            Self::Lock => "lock",
            Self::Navigate(_) => "navigate",
            Self::Multi(_) => "multi",
            Self::Obs(_) => "obs",
            Self::Http(_) => "http",
            Self::Command(_) => "command",
            Self::Gamepad(_) => "gamepad",
            Self::Integration(_) => "integration",
            Self::SecondScreen => "secondScreen",
            Self::Unsupported(_) => "unsupported",
        }
    }

    /// A hotkey or game controller button in hold mode (down while the
    /// button is pressed).
    #[must_use]
    pub const fn is_held(&self) -> bool {
        matches!(
            self,
            Self::Hotkey(Hotkey { hold: true, .. })
                | Self::Gamepad(GamepadAction { hold: true, .. })
                | Self::Integration(IntegrationAction { hold: true, .. })
        )
    }

    /// What a held action keeps down, in pressing order (`None`: not held).
    #[must_use]
    pub fn held_inputs(&self) -> Option<Vec<HeldInput>> {
        match self {
            Self::Hotkey(h) if h.hold => Some(h.keys.iter().copied().map(HeldInput::Key).collect()),
            Self::Gamepad(g) if g.hold => Some(vec![HeldInput::Pad(g.button)]),
            Self::Integration(i) if i.hold => Some(vec![HeldInput::Integration {
                integration: i.integration.clone(),
                action: i.action.clone(),
            }]),
            _ => None,
        }
    }

    /// Run by an [`ActionExecutor`] (blocking, on this PC).
    #[must_use]
    pub const fn is_system(&self) -> bool {
        matches!(
            self,
            Self::Hotkey(_)
                | Self::Media(_)
                | Self::Volume(_)
                | Self::Microphone(_)
                | Self::Open(_)
                | Self::Lock
                | Self::Gamepad(_)
        )
    }

    /// Checks the parameters before running the action: ranges, lengths and
    /// required values. Page and folder ids are resolved by the desktop app.
    ///
    /// # Errors
    /// [`ActionError::Invalid`] describing the first problem found.
    pub fn validate(&self) -> Result<(), ActionError> {
        self.check(false)
    }

    /// Like [`validate`](Self::validate) for an action being edited: values
    /// not filled in yet (no key, no target, no scene…) are accepted, bounds
    /// are still enforced.
    ///
    /// # Errors
    /// [`ActionError::Invalid`] describing the first problem found.
    pub fn validate_draft(&self) -> Result<(), ActionError> {
        self.check(true)
    }

    fn check(&self, draft: bool) -> Result<(), ActionError> {
        let invalid = |m: String| Err(ActionError::Invalid(m));
        // Missing names pass in drafts; present ones are always bounded.
        let name_ok = |n: &Option<String>| match n.as_deref() {
            None | Some("") => draft,
            Some(n) => !n.trim().is_empty() && n.len() <= MAX_ACTION_NAME,
        };
        match self {
            Self::Hotkey(hotkey) if draft && hotkey.keys.is_empty() => Ok(()),
            Self::Hotkey(hotkey) => hotkey.validate(),
            Self::Media(_)
            | Self::Microphone(_)
            | Self::Lock
            | Self::SecondScreen
            | Self::Gamepad(_) => Ok(()),
            Self::Volume(v) => match (v.command, v.value) {
                (VolumeCommand::Up | VolumeCommand::Down, Some(step))
                    if !(1..=100).contains(&step) =>
                {
                    invalid(format!("volume step {step} % is not within 1–100"))
                }
                (VolumeCommand::Set, None) => invalid("volume level is missing".into()),
                (VolumeCommand::Set, Some(level)) if level > 100 => {
                    invalid(format!("volume level {level} % is above 100"))
                }
                _ => Ok(()),
            },
            Self::Open(o) => {
                if o.target.trim().is_empty() && !(draft && o.target.is_empty()) {
                    invalid("nothing to open".into())
                } else if o.target.len() > MAX_OPEN_TARGET {
                    invalid(format!("open target longer than {MAX_OPEN_TARGET} bytes"))
                } else if o.target.contains('\0') {
                    invalid("open target contains a NUL byte".into())
                } else {
                    Ok(())
                }
            }
            Self::Navigate(n) => match n.to {
                NavigateTo::Page | NavigateTo::Folder if !name_ok(&n.id) => {
                    invalid("navigation needs a page or folder".into())
                }
                _ => Ok(()),
            },
            Self::Multi(m) => {
                if m.steps.is_empty() && !draft {
                    return invalid("multi action has no step".into());
                }
                if m.steps.len() > MAX_MULTI_STEPS {
                    return invalid(format!(
                        "multi action has more than {MAX_MULTI_STEPS} steps"
                    ));
                }
                for (i, step) in m.steps.iter().enumerate() {
                    if matches!(step.action, Self::Multi(_)) {
                        return invalid(format!("step {} is a multi action", i + 1));
                    }
                    if matches!(step.action, Self::SecondScreen) {
                        return invalid(format!("step {} is the second screen", i + 1));
                    }
                    if matches!(step.action, Self::Unsupported(_)) {
                        return invalid(format!("step {} is not supported", i + 1));
                    }
                    if step.action.is_held() {
                        return invalid(format!("step {} holds its keys", i + 1));
                    }
                    if step.delay_ms > MAX_MULTI_DELAY_MS {
                        return invalid(format!(
                            "step {} waits more than {MAX_MULTI_DELAY_MS} ms",
                            i + 1
                        ));
                    }
                    step.action
                        .check(draft)
                        .map_err(|e| ActionError::Invalid(format!("step {}: {e}", i + 1)))?;
                }
                Ok(())
            }
            Self::Obs(o) => {
                let visibility = o.command == ObsCommand::SourceVisibility;
                if o.command.needs_target() && !name_ok(&o.target) {
                    invalid("OBS command needs a scene or source name".into())
                } else if visibility && !name_ok(&o.scene) {
                    invalid("OBS source visibility needs a scene".into())
                } else if !visibility && (o.scene.is_some() || o.mode.is_some()) {
                    invalid("only source visibility takes a scene and a mode".into())
                } else {
                    Ok(())
                }
            }
            Self::Http(h) => check_http(h, draft),
            Self::Integration(i) => i.check(draft),
            Self::Command(c) => check_command(c, draft),
            // Kept in the configuration (a draft), refused when pressed.
            Self::Unsupported(_) if draft => Ok(()),
            Self::Unsupported(u) => Err(ActionError::NotSupportedByThisVersion(u.kind.clone())),
        }
    }
}

/// A key combination. Keys are pressed in order and released in reverse
/// order, so modifiers must come first: `[ControlLeft, AltLeft, KeyT]`.
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    /// W3C `KeyboardEvent.code` names. `Key` is generated by a macro, which
    /// typeshare cannot see: the editor gets the list of valid names at runtime.
    #[typeshare(serialized_as = "Vec<String>")]
    pub keys: Vec<Key>,
    /// Hold mode (#36): the keys go down when the button is pressed and up
    /// when it is released. Only on a button's own action, never a multi
    /// action step nor a long press or double tap. Elsewhere (the editor's
    /// test) it is pressed like any hotkey.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hold: bool,
}

impl Hotkey {
    #[must_use]
    pub fn new(keys: impl Into<Vec<Key>>) -> Self {
        Self {
            keys: keys.into(),
            hold: false,
        }
    }

    /// # Errors
    /// [`ActionError::Invalid`] if the hotkey is empty, too long or repeats a key.
    pub fn validate(&self) -> Result<(), ActionError> {
        if self.keys.is_empty() {
            return Err(ActionError::Invalid("hotkey has no key".into()));
        }
        if self.keys.len() > MAX_HOTKEY_KEYS {
            return Err(ActionError::Invalid(format!(
                "hotkey has {} keys, at most {MAX_HOTKEY_KEYS} allowed",
                self.keys.len()
            )));
        }
        let mut seen = HashSet::new();
        if let Some(dup) = self.keys.iter().find(|k| !seen.insert(**k)) {
            return Err(ActionError::Invalid(format!("hotkey repeats {dup}")));
        }
        Ok(())
    }
}

impl std::fmt::Display for Hotkey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, key) in self.keys.iter().enumerate() {
            if i > 0 {
                f.write_str(" + ")?;
            }
            write!(f, "{key}")?;
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ActionError {
    /// The action itself is malformed (empty hotkey…).
    #[error("invalid action: {0}")]
    Invalid(String),
    /// This kind of action has no implementation on this platform.
    #[error("action `{action}` is not supported on {platform}")]
    Unsupported {
        action: &'static str,
        platform: &'static str,
    },
    /// A system facility the action needs is not available (e.g. no access to
    /// `/dev/uinput`). The message tells the user how to fix it.
    #[error("{0}")]
    Unavailable(String),
    /// The action was attempted but the system call failed.
    #[error("action failed: {0}")]
    Failed(String),
    /// An HTTP request answered a status outside 200–299: the status alone
    /// (`404 Not Found`), never the address.
    #[error("the server answered {0}")]
    HttpStatus(String),
    /// Written by a newer Padboard ([`Action::Unsupported`]): its kind.
    #[error("action `{0}` is not supported by this version of Padboard")]
    NotSupportedByThisVersion(String),
    /// The virtual game controller's driver (ViGEmBus, Windows) cannot
    /// be used: not installed, or removed until the next restart (#41).
    #[error("{}", .0.message())]
    GamepadDriver(GamepadDriver),
}

/// Whether the virtual game controller can be made on this PC (#41).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GamepadDriver {
    Ready,
    /// Windows: ViGEmBus is not installed (or not running).
    Missing,
    /// Windows: ViGEmBus was removed and Windows deletes it at the next
    /// restart. Its bus may still run meanwhile: never used, so what the
    /// UI says (« retiré ») and what a press does agree.
    RestartPending,
}

impl GamepadDriver {
    fn message(self) -> &'static str {
        match self {
            Self::Ready => "the game controller driver is ready",
            Self::Missing => {
                "the game controller driver (ViGEmBus) is not installed: install it from \
                 Padboard's connections view (card « Manette virtuelle »)"
            }
            Self::RestartPending => {
                "the game controller driver (ViGEmBus) was removed: restart the PC to finish \
                 the removal"
            }
        }
    }
}

/// Set by the desktop app when a removal of ViGEmBus asked for a restart
/// without the service being marked for deletion (Windows).
static GAMEPAD_REMOVAL_PENDING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Records that ViGEmBus was removed and waits for a restart (see
/// [`GamepadDriver::RestartPending`]), until this process ends.
pub fn set_gamepad_removal_pending() {
    GAMEPAD_REMOVAL_PENDING.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Opens a web page in the default browser, outside any [`ActionExecutor`]:
/// the app's own links (help pages, licences), which must open in test
/// mode too, where the executor only records actions. Blocking (starts a
/// program).
///
/// # Errors
/// Not an `https://` address, or the browser could not be started.
pub fn open_link(url: &str) -> Result<(), ActionError> {
    if !url.starts_with("https://") || url.chars().any(char::is_whitespace) {
        return Err(ActionError::Invalid(format!("not a web page: {url}")));
    }
    #[cfg(target_os = "linux")]
    return linux::launch::open(url);
    #[cfg(windows)]
    return win::launch::open(url);
    #[allow(unreachable_code, reason = "other systems open nothing")]
    Err(ActionError::Unsupported {
        action: "open",
        platform: std::env::consts::OS,
    })
}

/// Executes actions on this computer.
pub trait ActionExecutor: Send + Sync + std::fmt::Debug {
    /// Executes the action. Blocking.
    ///
    /// # Errors
    /// See [`ActionError`]. The executor has already logged the error.
    fn execute(&self, action: &Action) -> Result<(), ActionError>;

    /// Presses one key and leaves it down (hotkeys in hold mode, #36: the
    /// desktop app counts who holds which key). Blocking.
    ///
    /// # Errors
    /// See [`ActionError`].
    fn key_down(&self, _key: Key) -> Result<(), ActionError> {
        Err(ActionError::Unsupported {
            action: "hold",
            platform: std::env::consts::OS,
        })
    }

    /// Releases a key pressed by [`key_down`](Self::key_down). Blocking.
    ///
    /// # Errors
    /// See [`ActionError`].
    fn key_up(&self, _key: Key) -> Result<(), ActionError> {
        Err(ActionError::Unsupported {
            action: "hold",
            platform: std::env::consts::OS,
        })
    }

    /// Presses a button of the virtual game controller and leaves it down
    /// (#41). Blocking.
    ///
    /// # Errors
    /// See [`ActionError`].
    fn pad_down(&self, _button: GamepadButton) -> Result<(), ActionError> {
        Err(ActionError::Unsupported {
            action: "gamepad",
            platform: std::env::consts::OS,
        })
    }

    /// Releases a button pressed by [`pad_down`](Self::pad_down). Blocking.
    ///
    /// # Errors
    /// See [`ActionError`].
    fn pad_up(&self, _button: GamepadButton) -> Result<(), ActionError> {
        Err(ActionError::Unsupported {
            action: "gamepad",
            platform: std::env::consts::OS,
        })
    }

    /// Unplugs the virtual game controller if one exists (Windows: before
    /// its driver is removed). The next gamepad action makes a new one.
    fn release_gamepad(&self) {}

    /// [`key_down`](Self::key_down) or [`pad_down`](Self::pad_down).
    ///
    /// # Errors
    /// See [`ActionError`].
    fn input_down(&self, input: &HeldInput) -> Result<(), ActionError> {
        match input {
            HeldInput::Key(key) => self.key_down(*key),
            HeldInput::Pad(button) => self.pad_down(*button),
            HeldInput::Integration { .. } => self.integration_hold(input, true),
        }
    }

    /// [`key_up`](Self::key_up) or [`pad_up`](Self::pad_up).
    ///
    /// # Errors
    /// See [`ActionError`].
    fn input_up(&self, input: &HeldInput) -> Result<(), ActionError> {
        match input {
            HeldInput::Key(key) => self.key_up(*key),
            HeldInput::Pad(button) => self.pad_up(*button),
            HeldInput::Integration { .. } => self.integration_hold(input, false),
        }
    }

    /// An integration's held action going down or up (#40): routed by
    /// the desktop app, which owns the integrations; platform executors
    /// have none.
    ///
    /// # Errors
    /// See [`ActionError`].
    fn integration_hold(&self, _input: &HeldInput, _down: bool) -> Result<(), ActionError> {
        Err(ActionError::Unsupported {
            action: "integration",
            platform: std::env::consts::OS,
        })
    }
}

/// One input a held button keeps down: a key, a game controller button,
/// or an integration's action (#40).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum HeldInput {
    Key(Key),
    Pad(GamepadButton),
    Integration { integration: String, action: String },
}

impl std::fmt::Display for HeldInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Key(key) => write!(f, "{key}"),
            Self::Pad(button) => write!(f, "pad {button:?}"),
            Self::Integration {
                integration,
                action,
            } => write!(f, "{integration}.{action}"),
        }
    }
}

/// How long a game controller button stays down when tapped: a game reads
/// the pad once a frame, 50 ms covers a frame at 20 fps.
pub const PAD_TAP: Duration = Duration::from_millis(50);

/// Is the ViGEmBus bus there and running (Windows)? Linux: always true
/// (uinput, whose own errors say what to do); elsewhere: false. A bus
/// still running after a removal counts: see [`gamepad_driver`] for
/// whether it may be used.
#[must_use]
pub fn gamepad_driver_present() -> bool {
    #[cfg(target_os = "linux")]
    return true;
    #[cfg(windows)]
    return win::gamepad::bus_present();
    #[cfg(not(any(target_os = "linux", windows)))]
    return false;
}

/// Can the virtual game controller be made on this PC (#41)? Read by the
/// executor before plugging a pad, the library and the driver's card.
#[must_use]
pub fn gamepad_driver() -> GamepadDriver {
    #[cfg(windows)]
    if GAMEPAD_REMOVAL_PENDING.load(std::sync::atomic::Ordering::Relaxed)
        || win::gamepad::service_marked_for_deletion()
    {
        return GamepadDriver::RestartPending;
    }
    if gamepad_driver_present() {
        GamepadDriver::Ready
    } else {
        GamepadDriver::Missing
    }
}

/// The executor for the platform this binary was compiled for.
#[must_use]
pub fn platform_executor() -> Box<dyn ActionExecutor> {
    #[cfg(target_os = "linux")]
    let executor = linux::LinuxExecutor::new();
    #[cfg(windows)]
    let executor = win::WindowsExecutor::new();
    #[cfg(not(any(target_os = "linux", windows)))]
    let executor = unsupported::UnsupportedExecutor;
    Box::new(executor)
}

/// Low-level key injection, implemented per platform. Kept separate from
/// [`ActionExecutor`] so the press/release sequencing is shared and testable.
pub(crate) trait KeyInjector {
    fn key_down(&mut self, key: Key) -> Result<(), ActionError>;
    fn key_up(&mut self, key: Key) -> Result<(), ActionError>;
}

/// Presses the keys in order, holds them, then releases them in reverse order.
/// If a press fails, the keys already pressed are released before returning,
/// so a modifier is never left stuck down.
pub(crate) fn run_hotkey(
    injector: &mut impl KeyInjector,
    hotkey: &Hotkey,
    hold: Duration,
) -> Result<(), ActionError> {
    hotkey.validate()?;

    let mut pressed = Vec::with_capacity(hotkey.keys.len());
    let mut result = Ok(());
    for &key in &hotkey.keys {
        match injector.key_down(key) {
            Ok(()) => pressed.push(key),
            Err(e) => {
                result = Err(e);
                break;
            }
        }
    }
    if result.is_ok() && !hold.is_zero() {
        thread::sleep(hold);
    }
    for &key in pressed.iter().rev() {
        let released = injector.key_up(key);
        if result.is_ok() {
            result = released;
        }
    }
    result
}

/// For the kinds a platform executor does not run (yet, or ever: the desktop
/// app carries out navigation, multi actions and OBS).
#[cfg(any(target_os = "linux", windows))]
pub(crate) fn not_yet(action: &Action) -> Result<(), ActionError> {
    if action.is_system() {
        Err(ActionError::Unsupported {
            action: action.kind(),
            platform: std::env::consts::OS,
        })
    } else {
        Err(ActionError::Invalid(format!(
            "{} actions are carried out by the desktop app",
            action.kind()
        )))
    }
}

/// Logs the outcome of an action. Shared by the platform executors.
pub(crate) fn log_outcome(action: &Action, result: &Result<(), ActionError>) {
    match result {
        Ok(()) => tracing::debug!(kind = action.kind(), ?action, "action executed"),
        Err(e @ ActionError::Unsupported { .. }) => tracing::warn!(kind = action.kind(), "{e}"),
        Err(e) => tracing::error!(kind = action.kind(), ?action, "{e}"),
    }
}

fn check_http(h: &HttpAction, draft: bool) -> Result<(), ActionError> {
    let invalid = |m: String| Err(ActionError::Invalid(m));
    let url = h.url.trim();
    if url.len() > MAX_HTTP_URL {
        return invalid(format!("URL longer than {MAX_HTTP_URL} bytes"));
    }
    if url.is_empty() {
        if !draft {
            return invalid("no URL".into());
        }
    } else if !draft && !(url.starts_with("http://") || url.starts_with("https://")) {
        return invalid("the URL must start with http:// or https://".into());
    }
    if url.chars().any(char::is_control) {
        return invalid("the URL contains a control character".into());
    }
    if h.headers.len() > MAX_HTTP_HEADERS {
        return invalid(format!("more than {MAX_HTTP_HEADERS} headers"));
    }
    for (i, header) in h.headers.iter().enumerate() {
        let n = i + 1;
        let name_ok = !header.name.is_empty()
            && header.name.len() <= 256
            && header
                .name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
        if !name_ok && !(draft && header.name.is_empty()) {
            return invalid(format!("header {n} has an invalid name"));
        }
        if let Some(value) = &header.value
            && (value.len() > MAX_HTTP_HEADER || value.contains(['\r', '\n', '\0']))
        {
            return invalid(format!("header {n} has an invalid value"));
        }
        match (&header.value, &header.secret_id) {
            (Some(_), Some(_)) => {
                return invalid(format!("header {n} has both a value and a secret"));
            }
            (None, None) if !draft => return invalid(format!("header {n} has no value")),
            (_, Some(id)) if id.is_empty() || id.len() > 64 => {
                return invalid(format!("header {n} has an invalid secret"));
            }
            _ => {}
        }
    }
    if h.body.as_ref().is_some_and(|b| b.len() > MAX_HTTP_BODY) {
        return invalid(format!("body longer than {MAX_HTTP_BODY} bytes"));
    }
    if h.timeout_ms
        .is_some_and(|t| !(100..=HTTP_MAX_TIMEOUT_MS).contains(&t))
    {
        return invalid(format!("timeout not within 100–{HTTP_MAX_TIMEOUT_MS} ms"));
    }
    Ok(())
}

fn check_command(c: &CommandAction, draft: bool) -> Result<(), ActionError> {
    let invalid = |m: String| Err(ActionError::Invalid(m));
    let part_ok = |p: &str| p.len() <= MAX_COMMAND_PART && !p.contains('\0');
    if c.program.trim().is_empty() && !(draft && c.program.is_empty()) {
        return invalid("no program".into());
    }
    if !part_ok(&c.program) {
        return invalid("invalid program".into());
    }
    if c.args.len() > MAX_COMMAND_ARGS {
        return invalid(format!("more than {MAX_COMMAND_ARGS} arguments"));
    }
    if let Some(i) = c.args.iter().position(|a| !part_ok(a)) {
        return invalid(format!("argument {} is invalid", i + 1));
    }
    if c.cwd.as_deref().is_some_and(|d| !part_ok(d)) {
        return invalid("invalid working folder".into());
    }
    if c.timeout_ms
        .is_some_and(|t| !(100..=COMMAND_MAX_TIMEOUT_MS).contains(&t))
    {
        return invalid(format!(
            "timeout not within 100–{COMMAND_MAX_TIMEOUT_MS} ms"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn open_link_takes_only_web_pages() {
        for bad in [
            "http://example.org",
            "file:///etc/passwd",
            "/usr/bin/xterm",
            "https://a b",
        ] {
            assert!(
                matches!(super::open_link(bad), Err(super::ActionError::Invalid(_))),
                "{bad}"
            );
        }
    }

    use super::*;

    /// Records calls, optionally failing on a given key press.
    #[derive(Default)]
    struct FakeInjector {
        log: Vec<String>,
        fail_down_on: Option<Key>,
    }

    impl KeyInjector for FakeInjector {
        fn key_down(&mut self, key: Key) -> Result<(), ActionError> {
            if self.fail_down_on == Some(key) {
                return Err(ActionError::Failed(format!("{key} down")));
            }
            self.log.push(format!("down {key}"));
            Ok(())
        }
        fn key_up(&mut self, key: Key) -> Result<(), ActionError> {
            self.log.push(format!("up {key}"));
            Ok(())
        }
    }

    #[test]
    fn hotkey_presses_in_order_and_releases_in_reverse() {
        let mut fake = FakeInjector::default();
        let hk = Hotkey::new([Key::ControlLeft, Key::AltLeft, Key::KeyT]);
        run_hotkey(&mut fake, &hk, Duration::ZERO).unwrap();
        assert_eq!(
            fake.log,
            [
                "down ControlLeft",
                "down AltLeft",
                "down KeyT",
                "up KeyT",
                "up AltLeft",
                "up ControlLeft"
            ]
        );
    }

    #[test]
    fn failed_press_releases_already_pressed_keys() {
        let mut fake = FakeInjector {
            fail_down_on: Some(Key::KeyT),
            ..Default::default()
        };
        let hk = Hotkey::new([Key::ControlLeft, Key::AltLeft, Key::KeyT]);
        let err = run_hotkey(&mut fake, &hk, Duration::ZERO).unwrap_err();
        assert!(matches!(err, ActionError::Failed(_)));
        assert_eq!(
            fake.log,
            [
                "down ControlLeft",
                "down AltLeft",
                "up AltLeft",
                "up ControlLeft"
            ]
        );
    }

    #[test]
    fn a_gamepad_button_reads_writes_and_holds() {
        let tap = Action::Gamepad(GamepadAction {
            button: GamepadButton::DpadUp,
            hold: false,
        });
        let json = serde_json::to_value(&tap).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"type": "gamepad", "params": {"button": "dpadUp"}})
        );
        assert!(tap.is_system() && !tap.is_held() && tap.held_inputs().is_none());
        let held = Action::Gamepad(GamepadAction {
            button: GamepadButton::A,
            hold: true,
        });
        assert_eq!(
            held.held_inputs(),
            Some(vec![HeldInput::Pad(GamepadButton::A)])
        );
        let multi = Action::Multi(MultiAction {
            steps: vec![MultiStep {
                action: held,
                delay_ms: 0,
            }],
        });
        assert!(
            multi.validate_draft().is_err(),
            "a held button is never a step"
        );
    }

    #[test]
    fn hold_mode_is_written_only_when_on_and_never_a_step() {
        let plain = Action::Hotkey(Hotkey::new([Key::KeyW]));
        let json = serde_json::to_value(&plain).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"type": "hotkey", "params": {"keys": ["KeyW"]}})
        );
        let held = Action::Hotkey(Hotkey {
            keys: vec![Key::KeyW],
            hold: true,
        });
        let json = serde_json::to_value(&held).unwrap();
        assert_eq!(json["params"]["hold"], true);
        assert_eq!(serde_json::from_value::<Action>(json).unwrap(), held);
        assert!(held.is_held() && !plain.is_held());
        let multi = Action::Multi(MultiAction {
            steps: vec![MultiStep {
                action: held,
                delay_ms: 0,
            }],
        });
        assert!(
            matches!(multi.validate_draft(), Err(ActionError::Invalid(m)) if m.contains("holds"))
        );
    }

    #[test]
    fn http_and_command_actions_round_trip_and_are_bounded() {
        let http: Action = serde_json::from_value(serde_json::json!({
            "type": "http",
            "params": {"method": "POST", "url": "http://homeassistant.local:8123/api/services/light/toggle",
                "headers": [{"name": "Authorization", "secretId": "abc"},
                            {"name": "Content-Type", "value": "application/json"}],
                "body": "{}"}
        }))
        .unwrap();
        assert!(http.validate().is_ok());
        let json = serde_json::to_value(&http).unwrap();
        assert_eq!(
            serde_json::from_value::<Action>(json.clone()).unwrap(),
            http
        );
        assert_eq!(
            json["params"]["headers"][0],
            serde_json::json!({"name": "Authorization", "secretId": "abc"})
        );

        let Action::Http(base) = http else {
            unreachable!()
        };
        let bad = |change: &dyn Fn(&mut HttpAction)| {
            let mut h = base.clone();
            change(&mut h);
            Action::Http(h).validate().is_err()
        };
        assert!(bad(&|h| h.url = "ftp://x".into()));
        assert!(bad(&|h| h.url = String::new()));
        assert!(bad(&|h| h.headers[1].value = Some("a\r\nX: y".into())));
        assert!(bad(&|h| h.headers[1].name = "Bad Name".into()));
        assert!(
            bad(&|h| h.headers[0].value = Some("x".into())),
            "value and secret"
        );
        assert!(bad(&|h| h.headers[1].value = None), "no value");
        assert!(bad(&|h| h.timeout_ms = Some(60_000)));
        assert!(bad(&|h| h.body = Some("x".repeat(MAX_HTTP_BODY + 1))));
        // Being set up: empty URL and header accepted in a draft only.
        let draft = Action::Http(HttpAction {
            url: String::new(),
            headers: vec![HttpHeader {
                name: String::new(),
                value: None,
                secret_id: None,
            }],
            ..base.clone()
        });
        assert!(draft.validate_draft().is_ok() && draft.validate().is_err());

        let command = Action::Command(CommandAction {
            program: "C:\\Tools\\vm.exe".into(),
            args: vec!["-I".into(), "a b".into()],
            cwd: None,
            timeout_ms: Some(1_000),
        });
        assert!(command.validate().is_ok());
        let json = serde_json::to_value(&command).unwrap();
        assert_eq!(serde_json::from_value::<Action>(json).unwrap(), command);
        let empty = Action::Command(CommandAction {
            program: String::new(),
            args: vec![],
            cwd: None,
            timeout_ms: None,
        });
        assert!(empty.validate_draft().is_ok() && empty.validate().is_err());
        let nul = Action::Command(CommandAction {
            program: "echo".into(),
            args: vec!["a\0b".into()],
            cwd: None,
            timeout_ms: None,
        });
        assert!(nul.validate_draft().is_err());
    }

    #[test]
    fn invalid_hotkey_injects_nothing() {
        let mut fake = FakeInjector::default();
        let hk = Hotkey::new([Key::KeyA, Key::KeyA]);
        assert!(run_hotkey(&mut fake, &hk, Duration::ZERO).is_err());
        assert!(fake.log.is_empty());
    }

    #[test]
    fn hotkey_validation() {
        assert!(Hotkey::new([Key::KeyA]).validate().is_ok());
        assert!(Hotkey::new([]).validate().is_err());
        assert!(
            Hotkey::new([Key::ShiftLeft, Key::KeyA, Key::ShiftLeft])
                .validate()
                .is_err()
        );
        let too_long = [
            Key::KeyA,
            Key::KeyB,
            Key::KeyC,
            Key::KeyD,
            Key::KeyE,
            Key::KeyF,
            Key::KeyG,
        ];
        assert!(Hotkey::new(too_long).validate().is_err());
    }

    #[test]
    fn hotkey_display() {
        let hk = Hotkey::new([Key::ControlLeft, Key::KeyC]);
        assert_eq!(hk.to_string(), "ControlLeft + KeyC");
    }
}
