//! Euro Truck Simulator 2 / American Truck Simulator (#93): states from
//! our SCS game module's telemetry, commands through its *semantical*
//! input device (SDK 1.14+: inputs named after the game's controls, so
//! the player binds nothing). Action ids are the game's control names
//! (`controls.sii` mixes), state ids ours.

use padboard_protocol::Category::{Blue, Grey, Orange, Pink, Red, Teal, Violet};

use super::{ActionDecl, Declaration};

pub const ID: &str = "trucks";

const fn press(
    id: &'static str,
    state: Option<&'static str>,
    icon: &'static str,
    color: padboard_protocol::Category,
) -> ActionDecl {
    ActionDecl {
        id,
        display: false,
        holdable: false,
        state,
        value: None,
        icon,
        color,
    }
}

const fn held(
    id: &'static str,
    icon: &'static str,
    color: padboard_protocol::Category,
) -> ActionDecl {
    ActionDecl {
        holdable: true,
        ..press(id, None, icon, color)
    }
}

const fn shows(id: &'static str, value: &'static str, icon: &'static str) -> ActionDecl {
    ActionDecl {
        id,
        display: true,
        holdable: false,
        state: None,
        value: Some(value),
        icon,
        color: Grey,
    }
}

pub static DECLARATION: Declaration = Declaration {
    id: ID,
    actions: &[
        press("lblinker", Some("lblinker"), "ArrowBigLeft", Orange),
        press("flasher4way", Some("hazard"), "TriangleAlert", Red),
        press("rblinker", Some("rblinker"), "ArrowBigRight", Orange),
        press("light", Some("low_beam"), "Lightbulb", Blue),
        press("hblight", Some("high_beam"), "Sun", Blue),
        held("lighthorn", "Zap", Blue),
        held("horn", "Megaphone", Pink),
        held("airhorn", "Volume2", Pink),
        press("wipers", Some("wipers"), "CloudRain", Teal),
        press("beacon", Some("beacon"), "Siren", Orange),
        press("cruiectrl", Some("cruise"), "Gauge", Violet),
        press("engine", Some("engine"), "Power", Teal),
        press("parkingbrake", Some("parking_brake"), "CircleParking", Red),
        press("attach", Some("trailer"), "Link", Violet),
        press("navmap", None, "Map", Grey),
        press("screenshot", None, "Camera", Grey),
        shows("speed", "speed", "Gauge"),
        shows("speed_limit", "speed_limit", "OctagonAlert"),
        shows("fuel", "fuel", "Fuel"),
        shows("navigation", "navigation", "Navigation"),
    ],
};
