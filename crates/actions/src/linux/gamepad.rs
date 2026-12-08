//! Virtual game controller (#41): a uinput device laid out like the Linux
//! `xpad` driver's Xbox 360 pad (same buttons, axes and identifiers), so
//! games, SDL, Steam and Proton map it like the pad most of them know.
//!
//! Created at the first gamepad action, not at launch: a controller that
//! is always there would show up in every game. Same `/dev/uinput` access
//! as the virtual keyboard (udev rule of docs/install-linux.md).

use std::collections::BTreeSet;
use std::io;

use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode, AttributeSet, BusType, EventType, InputEvent, InputId, KeyCode,
    UinputAbsSetup,
};

use crate::{ActionError, GamepadButton};

const DEVICE_NAME: &str = "Padboard virtual gamepad";

/// The identifiers `xpad` reports for a wired Xbox 360 controller: SDL's
/// and Steam's mappings for it are built in.
const VENDOR: u16 = 0x045e;
const PRODUCT: u16 = 0x028e;
const VERSION: u16 = 0x0110;

const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_Z: u16 = 0x02;
const ABS_RX: u16 = 0x03;
const ABS_RY: u16 = 0x04;
const ABS_RZ: u16 = 0x05;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;

/// Triggers' full travel (`xpad`: 0–255).
const TRIGGER_MAX: i32 = 255;

/// How a button reaches the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    /// A `BTN_*` key code.
    Key(u16),
    /// A trigger axis, at its maximum while pressed.
    Trigger(u16),
    /// A direction of the hat: axis, value.
    Hat(u16, i32),
}

/// `xpad`'s codes (`BTN_X` / `BTN_Y` are its X and Y, as SDL expects).
const fn control(button: GamepadButton) -> Control {
    use GamepadButton as B;
    match button {
        B::A => Control::Key(0x130),           // BTN_SOUTH
        B::B => Control::Key(0x131),           // BTN_EAST
        B::X => Control::Key(0x133),           // BTN_X
        B::Y => Control::Key(0x134),           // BTN_Y
        B::LeftBumper => Control::Key(0x136),  // BTN_TL
        B::RightBumper => Control::Key(0x137), // BTN_TR
        B::Back => Control::Key(0x13a),        // BTN_SELECT
        B::Start => Control::Key(0x13b),       // BTN_START
        B::Guide => Control::Key(0x13c),       // BTN_MODE
        B::LeftStick => Control::Key(0x13d),   // BTN_THUMBL
        B::RightStick => Control::Key(0x13e),  // BTN_THUMBR
        B::LeftTrigger => Control::Trigger(ABS_Z),
        B::RightTrigger => Control::Trigger(ABS_RZ),
        B::DpadUp => Control::Hat(ABS_HAT0Y, -1),
        B::DpadDown => Control::Hat(ABS_HAT0Y, 1),
        B::DpadLeft => Control::Hat(ABS_HAT0X, -1),
        B::DpadRight => Control::Hat(ABS_HAT0X, 1),
    }
}

/// The virtual pad and which buttons are down (the hat's value depends on
/// both directions of its axis).
pub struct Gamepad {
    device: VirtualDevice,
    down: BTreeSet<GamepadButton>,
}

impl Gamepad {
    /// # Errors
    /// [`ActionError::Unavailable`] without access to `/dev/uinput`.
    pub fn create() -> Result<Self, ActionError> {
        let device = build().map_err(|e| match e.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound => {
                ActionError::Unavailable(format!(
                    "cannot open /dev/uinput ({e}): the virtual game controller is disabled. \
                     Install the udev rule of docs/install-linux.md (section \"Allow keyboard shortcuts\")."
                ))
            }
            _ => ActionError::Failed(format!("cannot create the virtual game controller: {e}")),
        })?;
        Ok(Self {
            device,
            down: BTreeSet::new(),
        })
    }

    /// # Errors
    /// [`ActionError::Failed`] if the device refuses the event.
    pub fn set(&mut self, button: GamepadButton, pressed: bool) -> Result<(), ActionError> {
        if pressed {
            self.down.insert(button);
        } else {
            self.down.remove(&button);
        }
        let event = event(button, pressed, &self.down);
        self.device.emit(&[event]).map_err(|e| {
            ActionError::Failed(format!("uinput write failed for pad {button:?}: {e}"))
        })
    }
}

/// The event for `button` going down or up, `down` being the buttons
/// down afterwards.
fn event(button: GamepadButton, pressed: bool, down: &BTreeSet<GamepadButton>) -> InputEvent {
    match control(button) {
        Control::Key(code) => InputEvent::new(EventType::KEY.0, code, i32::from(pressed)),
        Control::Trigger(axis) => InputEvent::new(
            EventType::ABSOLUTE.0,
            axis,
            if pressed { TRIGGER_MAX } else { 0 },
        ),
        Control::Hat(axis, _) => {
            let value = down
                .iter()
                .filter_map(|b| match control(*b) {
                    Control::Hat(a, v) if a == axis => Some(v),
                    _ => None,
                })
                .sum::<i32>()
                .clamp(-1, 1);
            InputEvent::new(EventType::ABSOLUTE.0, axis, value)
        }
    }
}

fn build() -> io::Result<VirtualDevice> {
    let mut keys = AttributeSet::<KeyCode>::new();
    for button in GamepadButton::ALL {
        if let Control::Key(code) = control(button) {
            keys.insert(KeyCode(code));
        }
    }
    let stick = AbsInfo::new(0, -32768, 32767, 16, 128, 0);
    let trigger = AbsInfo::new(0, 0, TRIGGER_MAX, 0, 0, 0);
    let hat = AbsInfo::new(0, -1, 1, 0, 0, 0);
    let mut builder = VirtualDevice::builder()?
        .name(DEVICE_NAME)
        .input_id(InputId::new(BusType::BUS_USB, VENDOR, PRODUCT, VERSION))
        .with_keys(&keys)?;
    for (axis, info) in [
        (ABS_X, stick),
        (ABS_Y, stick),
        (ABS_RX, stick),
        (ABS_RY, stick),
        (ABS_Z, trigger),
        (ABS_RZ, trigger),
        (ABS_HAT0X, hat),
        (ABS_HAT0Y, hat),
    ] {
        builder = builder.with_absolute_axis(&UinputAbsSetup::new(AbsoluteAxisCode(axis), info))?;
    }
    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use GamepadButton as B;

    fn value(button: B, pressed: bool, down: &[B]) -> (u16, i32) {
        let down: BTreeSet<B> = down.iter().copied().collect();
        let e = event(button, pressed, &down);
        (e.code(), e.value())
    }

    #[test]
    fn buttons_triggers_and_hat() {
        assert_eq!(value(B::A, true, &[B::A]), (0x130, 1));
        assert_eq!(value(B::A, false, &[]), (0x130, 0));
        assert_eq!(
            value(B::RightTrigger, true, &[B::RightTrigger]),
            (ABS_RZ, 255)
        );
        assert_eq!(value(B::DpadUp, true, &[B::DpadUp]), (ABS_HAT0Y, -1));
        // Left held, right pressed: the hat is centred; left let go: right.
        assert_eq!(
            value(B::DpadRight, true, &[B::DpadLeft, B::DpadRight]),
            (ABS_HAT0X, 0)
        );
        assert_eq!(value(B::DpadLeft, false, &[B::DpadRight]), (ABS_HAT0X, 1));
        // The other axis does not count.
        assert_eq!(value(B::DpadUp, false, &[B::DpadLeft]), (ABS_HAT0Y, 0));
    }

    #[test]
    fn every_button_has_its_own_control() {
        let mut seen = Vec::new();
        for b in GamepadButton::ALL {
            let c = control(b);
            assert!(!seen.contains(&c), "{b:?}");
            seen.push(c);
        }
    }
}
