//! What Padboard and its game module for Euro Truck Simulator 2 and
//! American Truck Simulator (`padboard-scs-plugin`, #93) say to each
//! other.
//!
//! The module, loaded by the game, listens on `127.0.0.1` (a port chosen
//! by the system) and writes [`Session`] to [`SESSION_FILE`] beside
//! itself, in the game's `plugins` folder. Padboard reads it, connects,
//! and sends [`ToGame::Hello`] with the token; the module answers
//! [`FromGame::Welcome`] (or closes), then sends [`FromGame::State`]
//! whenever the truck changes (at most ten times a second) and turns
//! [`ToGame::Input`] into presses of the game's own controls. Every
//! message is one line of JSON.

use serde::{Deserialize, Serialize};

/// Bumped when a message changes in a way the other side cannot read.
pub const WIRE_VERSION: u32 = 1;

/// Written by the module beside itself while the game runs.
pub const SESSION_FILE: &str = "padboard-session.json";

/// The module's file name in the game's `plugins` folder.
#[cfg(windows)]
pub const PLUGIN_FILE: &str = "padboard.dll";
#[cfg(not(windows))]
pub const PLUGIN_FILE: &str = "padboard.so";

/// A line longer than this ends the connection.
pub const MAX_LINE: usize = 16 * 1024;

/// How the running module can be reached.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub port: u16,
    /// 64 hexadecimal digits, new at each game start.
    pub token: String,
    /// The game's process, to tell a file left by a crash.
    pub pid: u32,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("port", &self.port)
            .field("token", &"<redacted>")
            .field("pid", &self.pid)
            .finish()
    }
}

/// Padboard to the module.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ToGame {
    /// First message: anything else, or a wrong token, closes the
    /// connection.
    Hello { token: String, version: u32 },
    /// One of [`INPUTS`] going down or up. The module hands the game at
    /// most one change of an input per frame, so a tap is never lost.
    Input { id: String, down: bool },
}

impl std::fmt::Debug for ToGame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Hello { version, .. } => f
                .debug_struct("Hello")
                .field("token", &"<redacted>")
                .field("version", version)
                .finish(),
            Self::Input { id, down } => f
                .debug_struct("Input")
                .field("id", id)
                .field("down", down)
                .finish(),
        }
    }
}

/// The module to Padboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FromGame {
    Welcome {
        /// The SDK's game id: `eut2` or `ats`.
        game: String,
        /// The module's version (Padboard's).
        plugin: String,
        version: u32,
    },
    State(Telemetry),
}

/// The truck, in the SDK's units.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Telemetry {
    pub paused: bool,
    pub engine: bool,
    pub parking_brake: bool,
    /// The blinker switches (not the blinking lights).
    pub lblinker: bool,
    pub rblinker: bool,
    pub hazard: bool,
    pub low_beam: bool,
    /// Parking lights (the first position of the game's light switch).
    /// Absent from modules before 0.7.0-rc.1: off.
    pub parking_lights: bool,
    pub high_beam: bool,
    pub beacon: bool,
    pub wipers: bool,
    pub trailer: bool,
    /// Metres per second, never negative (reversing counts too).
    pub speed: f32,
    /// Cruise control speed in m/s, 0 when off.
    pub cruise: f32,
    /// Metres per second, 0 when the road has none.
    pub speed_limit: f32,
    /// Litres.
    pub fuel: f32,
    /// Litres, 0 before the truck's configuration is known.
    pub fuel_capacity: f32,
    /// To the navigation's destination, in metres (0 without one).
    pub nav_distance: f32,
    /// Seconds, as estimated by the game.
    pub nav_time: f32,
}

/// The game controls Padboard can press: ids of the game's semantical
/// controls (`controls.sii` mixes), so the player binds nothing. The
/// display names show in the game's controls options (the SDK allows
/// only English letters, digits, `_`, space and dot there; ids are
/// lower-case letters, digits and `_`).
pub const INPUTS: &[(&str, &str)] = &[
    ("lblinker", "Left blinker"),
    ("rblinker", "Right blinker"),
    ("flasher4way", "Hazard warning"),
    ("light", "Light modes"),
    ("hblight", "High beam"),
    ("lighthorn", "Light horn"),
    ("horn", "Horn"),
    ("airhorn", "Air horn"),
    ("wipers", "Wipers"),
    ("beacon", "Beacon"),
    ("cruiectrl", "Cruise control"),
    ("engine", "Engine start stop"),
    ("parkingbrake", "Parking brake"),
    ("attach", "Attach trailer"),
    ("navmap", "Route navigation"),
    ("screenshot", "Screenshot"),
];

/// The index of an input in [`INPUTS`].
#[must_use]
pub fn input_index(id: &str) -> Option<usize> {
    INPUTS.iter().position(|(i, _)| *i == id)
}

/// One message as a line (with its `\n`).
///
/// # Panics
/// Never: these types always serialize.
#[must_use]
pub fn line<T: Serialize>(message: &T) -> String {
    #[expect(clippy::unwrap_used, reason = "plain data always serializes")]
    let mut s = serde_json::to_string(message).unwrap();
    s.push('\n');
    s
}

/// Constant-time comparison of two tokens.
#[must_use]
pub fn same_token(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip() {
        let msgs = [
            line(&ToGame::Hello {
                token: "ab".into(),
                version: WIRE_VERSION,
            }),
            line(&ToGame::Input {
                id: "horn".into(),
                down: true,
            }),
        ];
        assert_eq!(
            msgs[0],
            "{\"type\":\"hello\",\"token\":\"ab\",\"version\":1}\n"
        );
        assert_eq!(
            msgs[1],
            "{\"type\":\"input\",\"id\":\"horn\",\"down\":true}\n"
        );
        for m in &msgs {
            let back: ToGame = serde_json::from_str(m).expect("reads");
            assert_eq!(line(&back), *m);
        }
        let state = FromGame::State(Telemetry {
            speed: 24.5,
            low_beam: true,
            ..Telemetry::default()
        });
        let text = line(&state);
        assert!(
            text.starts_with("{\"type\":\"state\",\"paused\":false"),
            "{text}"
        );
        assert_eq!(
            serde_json::from_str::<FromGame>(&text).expect("reads"),
            state
        );
        // A newer module may add fields.
        let newer: FromGame =
            serde_json::from_str(r#"{"type":"state","speed":3,"turbo":true}"#).expect("reads");
        assert!(matches!(newer, FromGame::State(t) if t.speed == 3.0));
    }

    #[test]
    fn secrets_are_not_printed() {
        let hello = ToGame::Hello {
            token: "secret".into(),
            version: 1,
        };
        let session = Session {
            port: 1,
            token: "secret".into(),
            pid: 2,
        };
        assert!(!format!("{hello:?}{session:?}").contains("secret"));
    }

    #[test]
    fn inputs_are_unique() {
        for (i, (id, _)) in INPUTS.iter().enumerate() {
            assert_eq!(input_index(id), Some(i), "{id}");
        }
        assert!(INPUTS.len() <= 64, "the module keeps them in a u64");
        for (id, name) in INPUTS {
            assert!(
                id.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "{id}"
            );
            assert!(
                name.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_ .".contains(&b)),
                "{name}"
            );
        }
    }

    #[test]
    fn tokens_compare() {
        assert!(same_token("abc", "abc"));
        assert!(!same_token("abc", "abd"));
        assert!(!same_token("abc", "ab"));
    }
}
