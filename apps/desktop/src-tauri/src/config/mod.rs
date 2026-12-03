//! Editable configuration: model, invariants, first-launch content, and what
//! the server derives from it (the layout sent to tablets and the action of
//! each button).

pub mod edit;
mod model;
pub mod presets;
pub mod seed;
mod svg_path;
mod validate;

use std::collections::HashMap;

use padboard_actions::Action;
use padboard_protocol::{ButtonIcon, ButtonView, Folder, Layout, Page, ProfileInfo};

use crate::storage::{ConfigDir, Document};

pub use model::{
    ActiveLook, ButtonConfig, Config, PageConfig, ProfileApp, ProfileConfig, SecondaryGesture,
};
pub use validate::EditError;

impl Document for Config {
    const FILE: &'static str = "profiles.json";
    /// 2: folders (phase 4).
    const VERSION: u32 = 2;

    fn migrate(
        from: u32,
        mut fields: serde_json::Map<String, serde_json::Value>,
    ) -> Result<serde_json::Map<String, serde_json::Value>, String> {
        match from {
            1 => {
                let profiles = fields
                    .get_mut("profiles")
                    .and_then(serde_json::Value::as_array_mut)
                    .ok_or("no profiles array")?;
                for profile in profiles {
                    let profile = profile.as_object_mut().ok_or("profile is not an object")?;
                    profile
                        .entry("folders")
                        .or_insert_with(|| serde_json::Value::Array(Vec::new()));
                }
                Ok(fields)
            }
            _ => Err(format!("no migration from version {from}")),
        }
    }
}

/// Loads `profiles.json`, creating it with the [`seed`] at first launch. A
/// file that breaks the invariants (edited by hand…) is moved aside and
/// replaced by the seed, like an unreadable one.
#[must_use]
pub fn load(dir: &ConfigDir) -> Config {
    let config = dir.load_or_init(seed::config);
    match config.validate() {
        Ok(()) => {
            log_unsupported(&config);
            config
        }
        Err(e) => {
            tracing::error!("{}: {e}", Config::FILE);
            dir.move_raw_aside(Config::FILE);
            let fresh = seed::config();
            if let Err(e) = dir.save(&fresh) {
                tracing::error!("cannot save {}: {e}", Config::FILE);
            }
            fresh
        }
    }
}

/// Buttons whose action was written by a newer Padboard: kept as they are,
/// refused when pressed.
fn log_unsupported(config: &Config) {
    for profile in &config.profiles {
        for page in profile.pages.iter().chain(&profile.folders) {
            for button in &page.buttons {
                if let Action::Unsupported(u) = &button.action {
                    tracing::warn!(
                        button = %button.id,
                        kind = %u.kind,
                        "action not supported by this version of Padboard: kept as is"
                    );
                }
            }
        }
    }
}

/// What the server needs from the active profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveLayout {
    pub layout: Layout,
    pub actions: HashMap<String, Action>,
    /// Second actions (#36), by button.
    pub long_presses: HashMap<String, Action>,
    pub double_taps: HashMap<String, Action>,
    /// Custom looks while active, by button.
    pub looks: HashMap<String, ActiveLook>,
}

impl Config {
    /// Every action of every button: its own, its second actions, and the
    /// steps of the multi actions among them.
    pub fn all_actions(&self) -> impl Iterator<Item = &Action> {
        self.profiles
            .iter()
            .flat_map(|p| p.pages.iter().chain(&p.folders))
            .flat_map(|p| &p.buttons)
            .flat_map(|b| {
                std::iter::once(&b.action)
                    .chain(&b.long_press)
                    .chain(&b.double_tap)
            })
            .flat_map(|a| {
                let steps: Vec<&Action> = match a {
                    Action::Multi(m) => m.steps.iter().map(|s| &s.action).collect(),
                    _ => Vec::new(),
                };
                std::iter::once(a).chain(steps)
            })
    }

    /// The secret values the HTTP actions refer to (#37).
    #[must_use]
    pub fn secret_ids(&self) -> std::collections::HashSet<String> {
        self.all_actions()
            .filter_map(|a| match a {
                Action::Http(h) => Some(h.headers.iter().filter_map(|h| h.secret_id.clone())),
                _ => None,
            })
            .flatten()
            .collect()
    }

    #[must_use]
    pub fn active_profile(&self) -> Option<&ProfileConfig> {
        self.profiles
            .iter()
            .find(|p| p.id == self.active_profile_id)
    }

    /// The layout and actions of the active profile (empty if, against the
    /// invariants, there is none).
    #[must_use]
    pub fn active_layout(&self) -> ActiveLayout {
        self.layout_for(None)
    }

    /// The layout of `profile_id` when it exists (a profile brought
    /// forward by its application, #39), else of the active profile.
    #[must_use]
    pub fn layout_for(&self, profile_id: Option<&str>) -> ActiveLayout {
        let chosen = profile_id.and_then(|id| self.profiles.iter().find(|p| p.id == id));
        let Some(profile) = chosen
            .or_else(|| self.active_profile())
            .or_else(|| self.profiles.first())
        else {
            return ActiveLayout {
                layout: Layout {
                    profile: ProfileInfo {
                        id: String::new(),
                        name: String::new(),
                    },
                    grid: padboard_protocol::GridSize { cols: 1, rows: 1 },
                    pages: Vec::new(),
                    folders: Vec::new(),
                },
                actions: HashMap::new(),
                long_presses: HashMap::new(),
                double_taps: HashMap::new(),
                looks: HashMap::new(),
            };
        };
        let buttons = |page: &PageConfig| {
            page.buttons
                .iter()
                .map(|b| ButtonView {
                    id: b.id.clone(),
                    row: b.row,
                    col: b.col,
                    label: b.label.clone(),
                    subtitle: b
                        .subtitle
                        .clone()
                        .filter(|s| !s.is_empty())
                        .or_else(|| folder_subtitle(profile, &b.action)),
                    category: b.color,
                    icon: b.icon.as_ref().map(|i| ButtonIcon {
                        paths: i.paths.clone(),
                    }),
                    active: false,
                    unavailable: false,
                    badge: None,
                })
                .collect()
        };
        ActiveLayout {
            layout: Layout {
                profile: ProfileInfo {
                    id: profile.id.clone(),
                    name: profile.name.clone(),
                },
                grid: profile.grid,
                pages: profile
                    .pages
                    .iter()
                    .map(|page| Page {
                        id: page.id.clone(),
                        buttons: buttons(page),
                    })
                    .collect(),
                folders: profile
                    .folders
                    .iter()
                    .map(|folder| Folder {
                        id: folder.id.clone(),
                        name: folder.name.clone(),
                        buttons: buttons(folder),
                    })
                    .collect(),
            },
            actions: profile
                .pages
                .iter()
                .chain(&profile.folders)
                .flat_map(|p| &p.buttons)
                .map(|b| (b.id.clone(), b.action.clone()))
                .collect(),
            long_presses: profile
                .pages
                .iter()
                .chain(&profile.folders)
                .flat_map(|p| &p.buttons)
                .filter_map(|b| b.long_press.clone().map(|a| (b.id.clone(), a)))
                .collect(),
            double_taps: profile
                .pages
                .iter()
                .chain(&profile.folders)
                .flat_map(|p| &p.buttons)
                .filter_map(|b| b.double_tap.clone().map(|a| (b.id.clone(), a)))
                .collect(),
            looks: profile
                .pages
                .iter()
                .chain(&profile.folders)
                .flat_map(|p| &p.buttons)
                .filter_map(|b| b.active_look.clone().map(|l| (b.id.clone(), l)))
                .collect(),
        }
    }
}

/// "Dossier · 3 boutons" under a button opening a folder (Main.dc.html),
/// unless the user wrote a subtitle, in the PC's language (`locale.rs`).
fn folder_subtitle(profile: &ProfileConfig, action: &Action) -> Option<String> {
    let Action::Navigate(padboard_actions::NavigateAction {
        to: padboard_actions::NavigateTo::Folder,
        id: Some(id),
    }) = action
    else {
        return None;
    };
    let folder = profile.folders.iter().find(|f| &f.id == id)?;
    Some(crate::locale::texts().folder(folder.buttons.len()))
}

/// A fresh id for a profile, page or button (12 hex characters).
#[must_use]
pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::validate::{MAX_COLS, MAX_TEXT};

    #[test]
    fn the_seed_gives_a_valid_layout_with_icons() {
        let active = seed::config().active_layout();
        active.layout.validate().unwrap();
        assert_eq!(active.layout.profile.name, "Démo");
        let buttons = &active.layout.pages[0].buttons;
        assert_eq!(buttons.len(), active.actions.len());
        assert!(buttons.iter().all(|b| b.icon.is_some()));
    }

    #[test]
    fn invalid_configurations_are_refused() {
        let base = seed::config();
        fn page(c: &mut Config) -> &mut PageConfig {
            &mut c.profiles[0].pages[0]
        }
        type Mutation = Box<dyn Fn(&mut Config)>;
        let cases: Vec<(&str, Mutation)> = vec![
            ("no profile", Box::new(|c| c.profiles.clear())),
            (
                "unknown active",
                Box::new(|c| c.active_profile_id = "nope".into()),
            ),
            ("no page", Box::new(|c| c.profiles[0].pages.clear())),
            (
                "grid too wide",
                Box::new(|c| c.profiles[0].grid.cols = MAX_COLS + 1),
            ),
            (
                "outside grid",
                Box::new(move |c| page(c).buttons[0].row = 9),
            ),
            (
                "same cell",
                Box::new(move |c| {
                    let p = page(c);
                    p.buttons[1].row = p.buttons[0].row;
                    p.buttons[1].col = p.buttons[0].col;
                }),
            ),
            (
                "duplicate id",
                Box::new(move |c| {
                    let p = page(c);
                    p.buttons[1].id = p.buttons[0].id.clone();
                }),
            ),
            (
                "bad id",
                Box::new(move |c| page(c).buttons[0].id = "a b".into()),
            ),
            (
                "long label",
                Box::new(move |c| page(c).buttons[0].label = "x".repeat(MAX_TEXT + 1)),
            ),
            (
                "empty page name",
                Box::new(move |c| page(c).name = "  ".into()),
            ),
            (
                "bad icon path",
                Box::new(move |c| {
                    page(c).buttons[0].icon.as_mut().unwrap().paths = vec!["M1 2 <x>".into()];
                }),
            ),
            (
                "too many icon paths",
                Box::new(move |c| {
                    page(c).buttons[0].icon.as_mut().unwrap().paths = vec!["M1 2".into(); 33];
                }),
            ),
            (
                "bad icon name",
                Box::new(move |c| {
                    page(c).buttons[0].icon.as_mut().unwrap().name = "../x".into();
                }),
            ),
            (
                "repeated key",
                Box::new(move |c| {
                    page(c).buttons[0].action = Action::Hotkey(padboard_actions::Hotkey::new([
                        padboard_actions::Key::KeyA,
                        padboard_actions::Key::KeyA,
                    ]));
                }),
            ),
        ];
        for (name, mutate) in cases {
            let mut c = base.clone();
            mutate(&mut c);
            assert!(c.validate().is_err(), "{name} should be refused");
        }
    }

    #[test]
    fn json_shape() {
        let json = serde_json::to_value(seed::config()).unwrap();
        let button = &json["profiles"][0]["pages"][0]["buttons"][1];
        assert_eq!(button["color"], "blue");
        assert_eq!(button["action"]["type"], "hotkey");
        assert_eq!(button["action"]["params"]["keys"][0], "ControlLeft");
        assert_eq!(button["icon"]["name"], "Copy");
    }

    #[test]
    fn ids_are_short_and_unique() {
        let a = new_id();
        assert_eq!(a.len(), 12);
        assert_ne!(a, new_id());
    }

    /// A configuration written by a newer Padboard (an OBS command this
    /// version does not know, a new kind of action, a multi action with one
    /// of them): only those buttons become unsupported, the rest is read,
    /// and saving keeps them for the newer version.
    #[test]
    fn actions_from_a_newer_version_only_touch_their_buttons() {
        let dir = tempfile::tempdir().unwrap();
        let mut file = serde_json::to_value(seed::config()).unwrap();
        file["version"] = Config::VERSION.into();
        let buttons = file["profiles"][0]["pages"][0]["buttons"]
            .as_array_mut()
            .unwrap();
        assert!(buttons.len() >= 3);
        let future = [
            serde_json::json!({"type": "obs", "params": {"command": "set_transition",
                "target": "Fondu", "durationMs": 300}}),
            serde_json::json!({"type": "httpRequest", "params": {"url": "https://example.org"}}),
            serde_json::json!({"type": "multi", "params": {"steps": [
                {"action": {"type": "lock"}, "delayMs": 0},
                {"action": {"type": "httpRequest", "params": {}}, "delayMs": 0}
            ]}}),
        ];
        let kept: Vec<_> = buttons[3..].iter().map(|b| b["action"].clone()).collect();
        for (button, action) in buttons.iter_mut().zip(&future) {
            button["action"] = action.clone();
        }
        let ids: Vec<String> = buttons[..3]
            .iter()
            .map(|b| b["id"].as_str().unwrap().to_owned())
            .collect();
        std::fs::write(
            dir.path().join(Config::FILE),
            serde_json::to_vec(&file).unwrap(),
        )
        .unwrap();

        let storage = ConfigDir::open(dir.path()).unwrap();
        let config = load(&storage);
        // Read, not replaced by the seed and not moved aside.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        let page = &config.profiles[0].pages[0];
        for (button, (id, raw)) in page.buttons.iter().zip(ids.iter().zip(&future)) {
            assert_eq!(&button.id, id);
            match &button.action {
                Action::Unsupported(u) => assert_eq!(&u.raw, raw),
                other => panic!("{id}: expected unsupported, got {other:?}"),
            }
        }
        let others: Vec<_> = page.buttons[3..]
            .iter()
            .map(|b| serde_json::to_value(&b.action).unwrap())
            .collect();
        assert_eq!(others, kept);
        assert_eq!(page.buttons[1].action.kind(), "unsupported");

        // Saved by this version, read again: still there, unchanged.
        storage.save(&config).unwrap();
        assert_eq!(load(&storage), config);
    }

    #[test]
    fn second_actions_from_a_newer_version_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut file = serde_json::to_value(seed::config()).unwrap();
        file["version"] = Config::VERSION.into();
        let future = serde_json::json!({"type": "httpRequest", "params": {"url": "x"}});
        let button = &mut file["profiles"][0]["pages"][0]["buttons"][0];
        button["longPress"] = future.clone();
        button["doubleTap"] = serde_json::json!({"type": "lock"});
        std::fs::write(
            dir.path().join(Config::FILE),
            serde_json::to_vec(&file).unwrap(),
        )
        .unwrap();
        let storage = ConfigDir::open(dir.path()).unwrap();
        let config = load(&storage);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        let button = &config.profiles[0].pages[0].buttons[0];
        match &button.long_press {
            Some(Action::Unsupported(u)) => assert_eq!(u.raw, future),
            other => panic!("expected unsupported, got {other:?}"),
        }
        assert_eq!(button.double_tap, Some(Action::Lock));
        let layout = config.active_layout();
        assert!(layout.long_presses.contains_key(&button.id));
        assert!(layout.double_taps.contains_key(&button.id));
        storage.save(&config).unwrap();
        assert_eq!(load(&storage), config);
    }

    #[test]
    fn version_1_files_gain_empty_folders() {
        let dir = tempfile::tempdir().unwrap();
        let mut v1 = serde_json::to_value(seed::config()).unwrap();
        for profile in v1["profiles"].as_array_mut().unwrap() {
            profile.as_object_mut().unwrap().remove("folders");
        }
        v1["version"] = 1.into();
        std::fs::write(
            dir.path().join(Config::FILE),
            serde_json::to_vec(&v1).unwrap(),
        )
        .unwrap();
        let config = load(&ConfigDir::open(dir.path()).unwrap());
        assert_eq!(config.profiles[0].id, "demo");
        assert!(config.profiles[0].folders.is_empty());
    }
}
