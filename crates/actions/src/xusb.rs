//! The Xbox 360 report the ViGEmBus driver takes (#41, Windows): which
//! bit or trigger each [`GamepadButton`] sets. Pure, so tested on every
//! system; used by `win::gamepad`.
//!
//! Layout and values from ViGEmClient's public header `BusShared.h`
//! (MIT), the same as XInput's `XINPUT_GAMEPAD` (`XINPUT_GAMEPAD_A`…).

use std::collections::BTreeSet;

use crate::GamepadButton;

/// `XUSB_REPORT`: natural alignment, no packing pragma in the header.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XusbReport {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

const _: () = assert!(size_of::<XusbReport>() == 12);

/// A trigger pushed all the way.
const TRIGGER_MAX: u8 = 255;

/// How a button reaches the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Bit(u16),
    LeftTrigger,
    RightTrigger,
}

const fn control(button: GamepadButton) -> Control {
    use GamepadButton as B;
    match button {
        B::DpadUp => Control::Bit(0x0001),
        B::DpadDown => Control::Bit(0x0002),
        B::DpadLeft => Control::Bit(0x0004),
        B::DpadRight => Control::Bit(0x0008),
        B::Start => Control::Bit(0x0010),
        B::Back => Control::Bit(0x0020),
        B::LeftStick => Control::Bit(0x0040),
        B::RightStick => Control::Bit(0x0080),
        B::LeftBumper => Control::Bit(0x0100),
        B::RightBumper => Control::Bit(0x0200),
        B::Guide => Control::Bit(0x0400),
        B::A => Control::Bit(0x1000),
        B::B => Control::Bit(0x2000),
        B::X => Control::Bit(0x4000),
        B::Y => Control::Bit(0x8000),
        B::LeftTrigger => Control::LeftTrigger,
        B::RightTrigger => Control::RightTrigger,
    }
}

/// The report with exactly `down` pressed (sticks centred).
#[must_use]
pub fn report(down: &BTreeSet<GamepadButton>) -> XusbReport {
    let mut report = XusbReport::default();
    for button in down {
        match control(*button) {
            Control::Bit(bit) => report.buttons |= bit,
            Control::LeftTrigger => report.left_trigger = TRIGGER_MAX,
            Control::RightTrigger => report.right_trigger = TRIGGER_MAX,
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use GamepadButton as B;

    fn of(buttons: &[B]) -> XusbReport {
        report(&buttons.iter().copied().collect())
    }

    #[test]
    fn buttons_and_triggers() {
        assert_eq!(of(&[]), XusbReport::default());
        assert_eq!(of(&[B::A]).buttons, 0x1000);
        assert_eq!(of(&[B::A, B::DpadUp, B::Start]).buttons, 0x1011);
        let triggers = of(&[B::LeftTrigger, B::RightTrigger]);
        assert_eq!(
            (
                triggers.buttons,
                triggers.left_trigger,
                triggers.right_trigger
            ),
            (0, 255, 255)
        );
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
