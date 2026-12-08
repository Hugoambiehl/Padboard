//! Windows implementation.
//!
//! - Keyboard: `SendInput` (below).
//! - Volume and microphone: Core Audio endpoints ([`audio`]).
//! - Media: the system media session ([`media`]), media keys as a fallback.
//! - Open and lock: `ShellExecuteW`, `LockWorkStation` ([`launch`]).
//! - Game controller: an Xbox 360 pad on the ViGEmBus driver ([`gamepad`]),
//!   made at first use (#41).
//!
//! Keys are injected with `SendInput`, as scancodes when possible so the result
//! does not depend on the keyboard layout (and games that read scancodes see
//! them), as virtual-key codes for media keys, Pause and NumLock.
//!
//! Limitation (UIPI): a non-elevated process cannot inject input into an
//! elevated window (e.g. an app run as administrator).

use std::mem::size_of;
use std::sync::{Mutex, PoisonError};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, SendInput, VIRTUAL_KEY,
};

use crate::{
    Action, ActionError, ActionExecutor, GamepadAction, GamepadButton, HOTKEY_HOLD, Hotkey, Key,
    KeyInjector, MediaCommand, PAD_TAP, WinKey, log_outcome, not_yet, run_hotkey,
};

pub mod activate;
pub mod apps;
pub mod audio;
pub mod foreground;
pub mod gamepad;
pub mod launch;
pub mod media;

/// Executes actions on Windows.
#[derive(Debug, Default)]
pub struct WindowsExecutor {
    /// The virtual game controller, plugged in at the first gamepad action.
    gamepad: Mutex<Option<gamepad::Gamepad>>,
}

impl WindowsExecutor {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs `f` on the virtual game controller, plugged in first if
    /// needed. A failure drops it (the driver may be gone): the next
    /// action plugs a new one.
    fn with_gamepad(
        &self,
        f: impl FnOnce(&mut gamepad::Gamepad) -> Result<(), ActionError>,
    ) -> Result<(), ActionError> {
        let mut guard = self.gamepad.lock().unwrap_or_else(PoisonError::into_inner);
        let pad = match guard.as_mut() {
            Some(pad) => pad,
            None => guard.insert(gamepad::Gamepad::create()?),
        };
        let result = f(pad);
        if result.is_err() {
            *guard = None;
        }
        result
    }

    /// A tap: down, [`PAD_TAP`], up.
    fn gamepad_tap(&self, action: &GamepadAction) -> Result<(), ActionError> {
        self.with_gamepad(|pad| {
            pad.set(action.button, true)?;
            std::thread::sleep(PAD_TAP);
            pad.set(action.button, false)
        })
    }
}

impl ActionExecutor for WindowsExecutor {
    fn execute(&self, action: &Action) -> Result<(), ActionError> {
        let result = match action {
            Action::Hotkey(hotkey) => action
                .validate()
                .and_then(|()| run_hotkey(&mut SendInputInjector, hotkey, HOTKEY_HOLD)),
            Action::Media(m) => media_command(m.command),
            Action::Volume(v) => action.validate().and_then(|()| audio::volume(v)),
            Action::Microphone(m) => audio::microphone(m.command),
            Action::Open(o) => action.validate().and_then(|()| open(o)),
            Action::Lock => launch::lock(),
            Action::Gamepad(pad) => self.gamepad_tap(pad),
            other => not_yet(other),
        };
        log_outcome(action, &result);
        result
    }

    fn key_down(&self, key: Key) -> Result<(), ActionError> {
        SendInputInjector
            .key_down(key)
            .inspect_err(|e| tracing::error!(%key, "key down: {e}"))
    }

    fn key_up(&self, key: Key) -> Result<(), ActionError> {
        SendInputInjector
            .key_up(key)
            .inspect_err(|e| tracing::error!(%key, "key up: {e}"))
    }

    fn pad_down(&self, button: GamepadButton) -> Result<(), ActionError> {
        self.with_gamepad(|pad| pad.set(button, true))
            .inspect_err(|e| tracing::error!(?button, "pad down: {e}"))
    }

    fn pad_up(&self, button: GamepadButton) -> Result<(), ActionError> {
        self.with_gamepad(|pad| pad.set(button, false))
            .inspect_err(|e| tracing::error!(?button, "pad up: {e}"))
    }

    fn release_gamepad(&self) {
        let pad = self
            .gamepad
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(pad);
    }
}

/// Opens the target, or brings its running application forward when asked
/// to (#47) and one of its windows is found.
fn open(action: &crate::OpenAction) -> Result<(), ActionError> {
    if action.activate {
        match activate::bring_forward(&action.target) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(e) => tracing::warn!("{e}, starting it instead"),
        }
    }
    launch::open(&action.target)
}

/// The system media session when there is one, else the media key.
fn media_command(command: MediaCommand) -> Result<(), ActionError> {
    match media::command(command) {
        Ok(true) => return Ok(()),
        Ok(false) => {}
        Err(e) => tracing::warn!("{e}, falling back to the media key"),
    }
    let key = match command {
        MediaCommand::PlayPause => Key::MediaPlayPause,
        MediaCommand::Next => Key::MediaTrackNext,
        MediaCommand::Previous => Key::MediaTrackPrevious,
        MediaCommand::Stop => Key::MediaStop,
    };
    run_hotkey(&mut SendInputInjector, &Hotkey::new([key]), HOTKEY_HOLD)
}

struct SendInputInjector;

impl SendInputInjector {
    fn send(key: Key, up: bool) -> Result<(), ActionError> {
        let mut flags = if up {
            KEYEVENTF_KEYUP
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        let (vk, scan) = match key.win() {
            WinKey::Scan { code, extended } => {
                flags |= KEYEVENTF_SCANCODE;
                if extended {
                    flags |= KEYEVENTF_EXTENDEDKEY;
                }
                (VIRTUAL_KEY(0), code)
            }
            WinKey::Vk(code) => (VIRTUAL_KEY(code), 0),
        };
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        let size = size_of::<INPUT>() as i32;
        // SAFETY: `input` is a fully initialized keyboard INPUT and `size`
        // is the size of the INPUT structure, as SendInput requires.
        let sent = unsafe { SendInput(&[input], size) };
        if sent == 1 {
            Ok(())
        } else {
            Err(ActionError::Failed(format!(
                "SendInput rejected {key} ({}): {}",
                if up { "up" } else { "down" },
                windows::core::Error::from_thread()
            )))
        }
    }
}

impl KeyInjector for SendInputInjector {
    fn key_down(&mut self, key: Key) -> Result<(), ActionError> {
        Self::send(key, false)
    }

    fn key_up(&mut self, key: Key) -> Result<(), ActionError> {
        Self::send(key, true)
    }
}
