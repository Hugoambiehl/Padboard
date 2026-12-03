//! The editable configuration: profiles → pages and folders → buttons. Persisted in
//! `profiles.json` (versioned, `storage.rs`), edited only through the
//! operations of `ops.rs`, and mirrored in TypeScript by typeshare
//! (`apps/desktop/src/generated/types.ts`).
//!
//! Type names end with `Config` so they never clash with the protocol types
//! in the generated TypeScript (`Page`, `ButtonView`…).

use padboard_actions::Action;
use padboard_protocol::{Category, GridSize};
use serde::{Deserialize, Serialize};
use typeshare::typeshare;

#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// The profile shown on the tablets.
    pub active_profile_id: String,
    pub profiles: Vec<ProfileConfig>,
}

#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileConfig {
    pub id: String,
    pub name: String,
    pub grid: GridSize,
    /// At least one. Swiped through on the tablet.
    pub pages: Vec<PageConfig>,
    /// Pages outside the swipe order, opened by a navigation button.
    pub folders: Vec<PageConfig>,
    /// Applications that show this profile on the tablets when they come
    /// to the front (#39, `auto_profile.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<ProfileApp>,
}

/// An application that brings its profile forward (#39).
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileApp {
    /// Shown in the editor.
    pub name: String,
    /// Its program file name (`eurotrucks2.exe`, `firefox`), matched
    /// without case; empty when only `aumid` is known.
    #[serde(default)]
    pub program: String,
    /// Its Windows application id (Store apps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aumid: Option<String>,
}

#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageConfig {
    pub id: String,
    pub name: String,
    pub buttons: Vec<ButtonConfig>,
}

#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ButtonConfig {
    /// Unique across the whole configuration (sent in `button:press`).
    pub id: String,
    pub row: u32,
    pub col: u32,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<IconConfig>,
    pub color: Category,
    /// Read leniently: an action written by a newer Padboard becomes
    /// [`Action::Unsupported`] for this button only, never a reason to move
    /// the whole configuration aside.
    #[serde(deserialize_with = "lenient_action")]
    pub action: Action,
    /// Run when the button is held 500 ms (#36, `gestures.rs`). Never
    /// with a hotkey in hold mode, never the second screen.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_secondary"
    )]
    pub long_press: Option<Action>,
    /// Run on a second tap within 300 ms; the single tap then waits that
    /// long. Same rules as `long_press`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_secondary"
    )]
    pub double_tap: Option<Action>,
    /// Look while the button's state is active (microphone muted, recording,
    /// current scene…). Absent fields keep the automatic look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_look: Option<ActiveLook>,
}

fn lenient_action<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Action, D::Error> {
    serde_json::Value::deserialize(d).map(padboard_actions::read_lenient)
}

fn lenient_secondary<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Action>, D::Error> {
    Option::<serde_json::Value>::deserialize(d).map(|v| v.map(padboard_actions::read_lenient))
}

/// A button's second actions (#36).
#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SecondaryGesture {
    LongPress,
    DoubleTap,
}

/// Overrides of the automatic "active" look (`appearance.rs`).
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveLook {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<IconConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Category>,
}

/// A Lucide icon: its name (for the icon picker) and its SVG path data (what
/// the tablet draws, see the protocol's `ButtonIcon`).
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IconConfig {
    /// Key in the `lucide` package's `icons` export, e.g. `"Mic"`, `"Volume2"`.
    pub name: String,
    pub paths: Vec<String>,
}
