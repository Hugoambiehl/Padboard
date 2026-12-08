//! The action library of the editor: ready-made shortcuts, adapted to the
//! operating system the desktop runs on (Windows or Linux). Their labels and
//! descriptions are UI text, translated by the frontend from the preset id.
//! Only actions that work are listed; the library grows with phase 4.

use padboard_actions::{
    Action, GamepadAction, GamepadButton, Hotkey, Key, MediaAction, MediaCommand, MicrophoneAction,
    MicrophoneCommand, MultiAction, NavigateAction, NavigateTo, ObsAction, ObsCommand, OpenAction,
    VolumeAction, VolumeCommand,
};
use padboard_protocol::Category;
use serde::Serialize;
use typeshare::typeshare;

#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PresetGroup {
    System,
    Media,
    Navigation,
    Obs,
    /// The virtual game controller (#41): Linux, and Windows with the
    /// ViGEmBus driver.
    Gamepad,
    /// An integration's actions (#40): one library group per integration,
    /// named by [`Preset::integration`].
    Integration,
}

/// Why this PC cannot show a second screen (the library shows the action
/// greyed out, with what to do).
#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ScreenUnavailable {
    /// GStreamer elements missing (Linux): `packages` says which.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "Linux only"))]
    MissingPackages,
    /// No screen sharing on this desktop (no portal, no ScreenCast).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "Linux only"))]
    NoScreenSharing,
    /// No H.264 encoder in Windows (N editions without the Media Feature Pack).
    #[cfg_attr(not(windows), allow(dead_code, reason = "Windows only"))]
    MediaFeaturePack,
}

/// Whether this PC can show a second screen, and how.
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenSupport {
    /// `None`: ready.
    pub unavailable: Option<ScreenUnavailable>,
    /// A mirror of an existing monitor, not an extra screen (Windows until
    /// the extended screen; Linux desktops without virtual monitors).
    pub mirror: bool,
    /// Packages to install, for [`ScreenUnavailable::MissingPackages`].
    pub packages: Vec<String>,
}

impl ScreenSupport {
    #[must_use]
    pub fn ready(mirror: bool) -> Self {
        Self {
            unavailable: None,
            mirror,
            packages: Vec::new(),
        }
    }

    #[must_use]
    pub fn unavailable(reason: ScreenUnavailable, packages: Vec<String>) -> Self {
        Self {
            unavailable: Some(reason),
            mirror: false,
            packages,
        }
    }
}

/// Why the virtual game controller cannot be made on this PC (Windows,
/// #41): the library greys the entry out with the reason.
#[typeshare]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GamepadUnavailable {
    /// ViGEmBus is not installed: the card « Manette virtuelle » installs it.
    NoDriver,
    /// ViGEmBus was removed: Windows finishes at the next restart.
    RestartPending,
}

impl GamepadUnavailable {
    /// From the driver's state (`None`: ready).
    #[must_use]
    pub fn of(state: padboard_actions::GamepadDriver) -> Option<Self> {
        use padboard_actions::GamepadDriver;
        match state {
            GamepadDriver::Ready => None,
            GamepadDriver::Missing => Some(Self::NoDriver),
            GamepadDriver::RestartPending => Some(Self::RestartPending),
        }
    }
}

#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    /// Stable id; also the i18n key of the label and description.
    pub id: String,
    pub group: PresetGroup,
    pub color: Category,
    /// Lucide icon name (the frontend resolves its paths).
    pub icon: String,
    pub action: Action,
    /// The second screen's entry: whether this PC can show it (greyed
    /// out with the reason when it cannot), and whether it is a mirror.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<ScreenSupport>,
    /// The integration of an [`PresetGroup::Integration`] entry (its
    /// library group). Labels: `integrations.<integration>.actions.<action>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub integration: Option<String>,
    /// An integration action that can be held (the inspector offers hold
    /// mode).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holdable: Option<bool>,
    /// An integration action with an on / off state (the inspector offers
    /// the active look).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stateful: Option<bool>,
    /// The game controller's entry on a Windows PC whose ViGEmBus driver
    /// cannot be used (#41): greyed out with the reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gamepad_unavailable: Option<GamepadUnavailable>,
}

fn preset(id: &str, group: PresetGroup, color: Category, icon: &str, keys: &[Key]) -> Preset {
    with_action(id, group, color, icon, Action::Hotkey(Hotkey::new(keys)))
}

fn with_action(
    id: &str,
    group: PresetGroup,
    color: Category,
    icon: &str,
    action: Action,
) -> Preset {
    Preset {
        id: id.to_owned(),
        group,
        color,
        icon: icon.to_owned(),
        action,
        screen: None,
        integration: None,
        holdable: None,
        stateful: None,
        gamepad_unavailable: None,
    }
}

fn media(id: &str, icon: &str, command: MediaCommand) -> Preset {
    with_action(
        id,
        PresetGroup::Media,
        Category::Orange,
        icon,
        Action::Media(MediaAction { command }),
    )
}

fn navigate(id: &str, icon: &str, to: NavigateTo) -> Preset {
    with_action(
        id,
        PresetGroup::Navigation,
        Category::Violet,
        icon,
        Action::Navigate(NavigateAction { to, id: None }),
    )
}

fn obs(id: &str, color: Category, icon: &str, command: ObsCommand) -> Preset {
    with_action(
        id,
        PresetGroup::Obs,
        color,
        icon,
        Action::Obs(ObsAction {
            command,
            target: None,
            scene: None,
            mode: None,
        }),
    )
}

fn volume(id: &str, icon: &str, command: VolumeCommand) -> Preset {
    with_action(
        id,
        PresetGroup::Media,
        Category::Violet,
        icon,
        Action::Volume(VolumeAction {
            command,
            value: None,
        }),
    )
}

/// The library for this operating system.
#[must_use]
/// The library; `second_screen`: what the PC's second screen source can
/// do (`None`: no source here, the entry is left out); `gamepad`: why the
/// virtual game controller cannot be made (`None`: it can).
pub fn presets(
    second_screen: Option<ScreenSupport>,
    gamepad: Option<GamepadUnavailable>,
) -> Vec<Preset> {
    use Category::{Blue, Grey, Red, Teal, Violet};
    use Key::{AltLeft, ControlLeft, KeyC, KeyD, KeyV, KeyX, KeyZ, MetaLeft, ShiftLeft};
    use PresetGroup::{Media, System};

    let windows = cfg!(windows);
    let redo: &[Key] = if windows {
        &[ControlLeft, Key::KeyY]
    } else {
        &[ControlLeft, ShiftLeft, KeyZ]
    };
    let screenshot: &[Key] = if windows {
        &[MetaLeft, ShiftLeft, Key::KeyS]
    } else {
        &[Key::PrintScreen]
    };

    let mut list = vec![
        // An empty shortcut, recorded in the inspector.
        preset("hotkey", System, Grey, "Keyboard", &[]),
        preset("copy", System, Blue, "Copy", &[ControlLeft, KeyC]),
        preset("cut", System, Blue, "Scissors", &[ControlLeft, KeyX]),
        preset(
            "paste",
            System,
            Blue,
            "ClipboardPaste",
            &[ControlLeft, KeyV],
        ),
        preset("undo", System, Teal, "Undo2", &[ControlLeft, KeyZ]),
        preset("redo", System, Teal, "Redo2", redo),
        preset("screenshot", System, Teal, "Camera", screenshot),
        preset("showDesktop", System, Grey, "Monitor", &[MetaLeft, KeyD]),
        with_action("lock", System, Red, "Lock", Action::Lock),
        // Three uses of the same `open` action, each one obvious in the
        // library ("Documents" alone hid that it can start a program).
        with_action(
            "launchApp",
            System,
            Violet,
            "AppWindow",
            // Chosen in the inspector ("Application…").
            Action::Open(OpenAction {
                target: String::new(),
                activate: false,
            }),
        ),
        with_action(
            "openPath",
            System,
            Blue,
            "FolderOpen",
            // An example that works at once: the Documents folder.
            Action::Open(OpenAction {
                target: documents_folder(),
                activate: false,
            }),
        ),
        with_action(
            "website",
            System,
            Teal,
            "Globe",
            // Typed in the inspector.
            Action::Open(OpenAction {
                target: String::new(),
                activate: false,
            }),
        ),
        // Home Assistant, a webhook… (#37): set up in the inspector.
        with_action(
            "httpRequest",
            System,
            Teal,
            "Webhook",
            Action::Http(padboard_actions::HttpAction {
                method: padboard_actions::HttpMethod::Post,
                url: String::new(),
                headers: Vec::new(),
                body: None,
                timeout_ms: None,
            }),
        ),
        // A program with its arguments (#37), approved in the inspector.
        with_action(
            "command",
            System,
            Grey,
            "SquareTerminal",
            Action::Command(padboard_actions::CommandAction {
                program: String::new(),
                args: Vec::new(),
                cwd: None,
                timeout_ms: None,
            }),
        ),
        // Steps added in the inspector.
        with_action(
            "multi",
            System,
            Violet,
            "ListChecks",
            Action::Multi(MultiAction { steps: Vec::new() }),
        ),
    ];
    if windows {
        list.push(preset(
            "taskManager",
            System,
            Grey,
            "Activity",
            &[ControlLeft, ShiftLeft, Key::Escape],
        ));
    } else {
        list.push(preset(
            "terminal",
            System,
            Grey,
            "Terminal",
            &[ControlLeft, AltLeft, Key::KeyT],
        ));
    }
    if cfg!(any(target_os = "linux", windows)) {
        // A button of the virtual game controller (#41); on Windows listed
        // even without its driver, greyed out with the reason.
        list.push(Preset {
            gamepad_unavailable: gamepad,
            ..with_action(
                "gamepad",
                PresetGroup::Gamepad,
                Blue,
                "Gamepad2",
                Action::Gamepad(GamepadAction {
                    button: GamepadButton::A,
                    hold: false,
                }),
            )
        });
    }
    if let Some(support) = second_screen {
        // Shows the PC on the tablet that pressed it (#20); listed even
        // when it cannot run here, greyed out with the reason.
        list.push(Preset {
            screen: Some(support),
            ..with_action(
                "secondScreen",
                System,
                Blue,
                "MonitorSmartphone",
                Action::SecondScreen,
            )
        });
    }
    list.extend([
        // The mockup's main button: microphone on/off, its state shown.
        with_action(
            "microphone",
            Media,
            Violet,
            "Mic",
            Action::Microphone(MicrophoneAction {
                command: MicrophoneCommand::ToggleMute,
            }),
        ),
        volume("volumeUp", "Volume2", VolumeCommand::Up),
        volume("volumeDown", "Volume1", VolumeCommand::Down),
        volume("mute", "VolumeX", VolumeCommand::ToggleMute),
        media("playPause", "Play", MediaCommand::PlayPause),
        media("previousTrack", "SkipBack", MediaCommand::Previous),
        media("nextTrack", "SkipForward", MediaCommand::Next),
        media("stop", "Square", MediaCommand::Stop),
        // Creates a folder and its button (`AddFolder`), see the frontend.
        navigate("folder", "Folder", NavigateTo::Folder),
        navigate("nextPage", "ChevronRight", NavigateTo::Next),
        navigate("previousPage", "ChevronLeft", NavigateTo::Previous),
        navigate("back", "Undo2", NavigateTo::Back),
        // Scene and source chosen in the inspector.
        obs(
            "obsScene",
            Category::Teal,
            "Clapperboard",
            ObsCommand::SetScene,
        ),
        obs(
            "obsRecord",
            Category::Red,
            "Circle",
            ObsCommand::ToggleRecord,
        ),
        obs(
            "obsStream",
            Category::Pink,
            "Radio",
            ObsCommand::ToggleStream,
        ),
        obs(
            "obsMute",
            Category::Violet,
            "Mic",
            ObsCommand::ToggleInputMute,
        ),
        obs(
            "obsSource",
            Category::Blue,
            "Eye",
            ObsCommand::SourceVisibility,
        ),
    ]);
    // Every integration this version knows (#40): its own setup says
    // whether it runs here.
    for decl in crate::integrations::ALL {
        for a in decl.actions {
            list.push(Preset {
                integration: Some(decl.id.to_owned()),
                holdable: a.holdable.then_some(true),
                stateful: a.state.is_some().then_some(true),
                ..with_action(
                    &format!("{}.{}", decl.id, a.id),
                    PresetGroup::Integration,
                    a.color,
                    a.icon,
                    Action::Integration(padboard_actions::IntegrationAction {
                        integration: decl.id.to_owned(),
                        action: a.id.to_owned(),
                        hold: false,
                    }),
                )
            });
        }
    }
    list
}

/// The user's Documents folder, as the system knows it (it may be
/// redirected or translated, so never a path built by hand).
#[cfg(windows)]
fn documents_folder() -> String {
    // The shell's name of the Documents known folder (FOLDERID_Documents):
    // `open` hands it to ShellExecute, which resolves it, redirection
    // (OneDrive, another drive) included.
    "shell:Personal".to_owned()
}

/// The user's Documents folder, as the system knows it (XDG user
/// directory, translated on some systems), `~/` for the home folder.
#[cfg(not(windows))]
fn documents_folder() -> String {
    let resolved = std::process::Command::new("xdg-user-dir")
        .arg("DOCUMENTS")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .map(|dir| dir.trim().to_owned());
    let home = std::env::var("HOME").ok();
    match (resolved, home) {
        // xdg-user-dir answers the home folder itself when unset.
        (Some(dir), Some(home)) if dir != home.trim_end_matches('/') => {
            match dir.strip_prefix(&format!("{}/", home.trim_end_matches('/'))) {
                Some(rest) => format!("~/{rest}"),
                None => dir,
            }
        }
        _ => "~/Documents".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn presets_are_valid_and_unique() {
        let list = presets(Some(crate::screen::ScreenSupport::ready(false)), None);
        let ids: HashSet<_> = list.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids.len(), list.len());
        for p in &list {
            // Drafts: the empty shortcut (recorded in the inspector), the
            // folder (created with the button), the application and the
            // site (chosen or typed in the inspector).
            if [
                "hotkey",
                "folder",
                "multi",
                "obsScene",
                "obsMute",
                "obsSource",
                "launchApp",
                "website",
                "httpRequest",
                "command",
            ]
            .contains(&p.id.as_str())
            {
                p.action.validate_draft().unwrap();
            } else {
                p.action.validate().unwrap();
            }
        }
    }

    #[test]
    fn the_second_screen_is_listed_with_its_support_when_there_is_a_source() {
        use crate::screen::{ScreenSupport, ScreenUnavailable};
        let entry = |support: Option<ScreenSupport>| {
            presets(support, None)
                .into_iter()
                .find(|p| p.id == "secondScreen")
        };
        assert!(entry(None).is_none());
        let missing =
            ScreenSupport::unavailable(ScreenUnavailable::MissingPackages, vec!["x".into()]);
        assert_eq!(entry(Some(missing.clone())).unwrap().screen, Some(missing));
        assert!(
            entry(Some(ScreenSupport::ready(true)))
                .unwrap()
                .screen
                .unwrap()
                .mirror
        );
    }

    #[test]
    fn the_gamepad_says_why_its_driver_cannot_be_used() {
        use padboard_actions::GamepadDriver;
        let entry = |state| {
            presets(None, GamepadUnavailable::of(state))
                .into_iter()
                .find(|p| p.id == "gamepad")
                .unwrap()
                .gamepad_unavailable
        };
        assert_eq!(entry(GamepadDriver::Ready), None);
        assert_eq!(
            entry(GamepadDriver::Missing),
            Some(GamepadUnavailable::NoDriver)
        );
        assert_eq!(
            entry(GamepadDriver::RestartPending),
            Some(GamepadUnavailable::RestartPending)
        );
        let json = serde_json::to_value(
            presets(None, Some(GamepadUnavailable::RestartPending))
                .into_iter()
                .find(|p| p.id == "gamepad")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(json["gamepadUnavailable"], "restartPending");
    }

    #[test]
    fn shortcuts_follow_the_operating_system() {
        let keys = |id: &str| {
            let p = presets(None, None)
                .into_iter()
                .find(|p| p.id == id)
                .unwrap();
            let Action::Hotkey(h) = p.action else {
                unreachable!()
            };
            h.keys
        };
        if cfg!(windows) {
            assert_eq!(
                keys("screenshot"),
                [Key::MetaLeft, Key::ShiftLeft, Key::KeyS]
            );
        } else {
            assert_eq!(keys("screenshot"), [Key::PrintScreen]);
        }
        let lock = presets(None, None)
            .into_iter()
            .find(|p| p.id == "lock")
            .unwrap();
        assert_eq!(lock.action, Action::Lock);
    }
}
