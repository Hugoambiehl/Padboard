//! Profiles that follow the application in front (#39). Decided with Hugo:
//!
//! - a linked application coming to the front shows its profile (over the
//!   configuration's active profile: never saved, never undone);
//! - it stays when the application only goes to the background (alt-tab to
//!   OBS, Discord…), unless another linked application comes to the front;
//! - the active profile comes back when the application **closes**;
//! - a manual « Afficher sur la tablette » wins until the application in
//!   front changes.
//!
//! Windows and Linux X11 know the window in front; Wayland (GNOME) does not
//! tell: there a profile shows while its program runs (the last one
//! started wins).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use padboard_actions::foreground::{AppId, Tracking, Watcher, file_name, running_programs};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

use crate::config::{Config, ProfileApp, ProfileConfig};
use crate::editor_service::EditorService;
use crate::server::ServerEvent;

/// How often the application in front is read.
const TICK: Duration = Duration::from_millis(500);
/// The running programs are read every this many ticks (2 s).
const RUNNING_EVERY: u32 = 4;

/// Shown in the editor while a profile follows its application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoProfileView {
    pub profile_id: String,
    pub profile_name: String,
    /// The application's name, as linked in the profile.
    pub app_name: String,
}

/// What the engine decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Show(AutoProfileView),
    /// Back to the configuration's active profile.
    Back,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Shown {
    view: AutoProfileView,
    /// The program that keeps it shown, lower case.
    program: String,
}

/// Whether `app` is the application `linked` describes.
fn matches(linked: &ProfileApp, app: &AppId) -> bool {
    if let (Some(a), Some(b)) = (&linked.aumid, &app.aumid)
        && a.eq_ignore_ascii_case(b)
    {
        return true;
    }
    let program = file_name(&linked.program);
    !program.is_empty() && program == app.program
}

/// The first profile `app` is linked to.
fn linked<'a>(config: &'a Config, app: &AppId) -> Option<(&'a ProfileConfig, &'a ProfileApp)> {
    config
        .profiles
        .iter()
        .find_map(|p| p.apps.iter().find(|a| matches(a, app)).map(|a| (p, a)))
}

/// The decisions, apart from the system (tested alone).
#[derive(Debug, Default)]
pub struct Engine {
    shown: Option<Shown>,
    front: Option<AppId>,
    running: Option<BTreeSet<String>>,
    manual_seen: u64,
}

impl Engine {
    /// A manual choice (`count` changed): the automatic profile ends (the
    /// editor already took it off the tablets).
    pub fn manual(&mut self, count: u64) -> bool {
        if count == self.manual_seen {
            return false;
        }
        self.manual_seen = count;
        self.shown.take().is_some()
    }

    fn show(&mut self, profile: &ProfileConfig, app: &ProfileApp, program: &str) -> Option<Change> {
        let next = Shown {
            view: AutoProfileView {
                profile_id: profile.id.clone(),
                profile_name: profile.name.clone(),
                app_name: app.name.clone(),
            },
            program: program.to_owned(),
        };
        if self.shown.as_ref() == Some(&next) {
            return None;
        }
        let view = next.view.clone();
        self.shown = Some(next);
        Some(Change::Show(view))
    }

    /// The application in front, read again (`None`: none known).
    pub fn front(&mut self, config: &Config, app: Option<AppId>) -> Option<Change> {
        if self.front == app {
            return None;
        }
        self.front.clone_from(&app);
        let app = app?;
        let (profile, linked) = linked(config, &app)?;
        self.show(profile, linked, &app.program)
    }

    /// The running programs, read again. A shown profile whose program is
    /// gone goes back; with [`Tracking::Running`], a linked program just
    /// started shows its profile.
    pub fn running(
        &mut self,
        config: &Config,
        tracking: Tracking,
        running: BTreeSet<String>,
    ) -> Option<Change> {
        let before = self.running.replace(running.clone()).unwrap_or_default();
        if let Some(shown) = &self.shown
            && !shown.program.is_empty()
            && !running.contains(&shown.program)
        {
            tracing::info!(program = %shown.program, "auto profile: the application closed");
            self.shown = None;
            return Some(Change::Back);
        }
        if tracking == Tracking::Running {
            for program in running.difference(&before) {
                let app = AppId {
                    program: program.clone(),
                    aumid: None,
                };
                if let Some((profile, linked)) = linked(config, &app) {
                    return self.show(profile, linked, program);
                }
            }
        }
        None
    }

    /// The configuration changed: a shown profile deleted, or no longer
    /// linked to its application, goes back.
    pub fn config(&mut self, config: &Config) -> Option<Change> {
        let shown = self.shown.as_ref()?;
        let still = config.profiles.iter().any(|p| {
            p.id == shown.view.profile_id
                && p.apps.iter().any(|a| {
                    a.name == shown.view.app_name
                        || matches(
                            a,
                            &AppId {
                                program: shown.program.clone(),
                                aumid: None,
                            },
                        )
                })
        });
        if still {
            None
        } else {
            self.shown = None;
            Some(Change::Back)
        }
    }

    /// Nothing linked any more: whatever was shown goes back.
    pub fn idle(&mut self) -> Option<Change> {
        self.front = None;
        self.running = None;
        self.shown.take().map(|_| Change::Back)
    }
}

/// Simulated test mode: the application in front and the running programs
/// come from `foreground.json` in the test folder.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TestForeground {
    #[serde(default)]
    front: Option<TestApp>,
    #[serde(default)]
    running: BTreeSet<String>,
    /// `running`: behave as on Wayland.
    #[serde(default)]
    tracking: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TestApp {
    program: String,
    #[serde(default)]
    aumid: Option<String>,
}

/// Where the application in front is read.
#[derive(Debug, Clone)]
pub enum Source {
    System,
    File(PathBuf),
}

/// Follows the application in front on a thread of its own (the X11
/// connection stays on it).
pub fn start(service: Arc<EditorService>, events: UnboundedSender<ServerEvent>, source: Source) {
    let system_tracking = padboard_actions::foreground::tracking();
    tracing::info!(tracking = ?system_tracking, "auto profile: how the application in front is known");
    let spawned = std::thread::Builder::new()
        .name("padboard-auto-profile".into())
        .spawn(move || {
            let mut engine = Engine::default();
            let mut watcher: Option<Watcher> = None;
            let mut tick = 0u32;
            loop {
                std::thread::sleep(TICK);
                let config = service.config();
                let mut changes = Vec::new();
                if engine.manual(service.manual_choices()) {
                    events.send(ServerEvent::AutoProfile(None)).ok();
                }
                if !config.profiles.iter().any(|p| !p.apps.is_empty()) {
                    changes.extend(engine.idle());
                    watcher = None;
                } else {
                    changes.extend(engine.config(&config));
                    let (tracking, front, running) = match &source {
                        Source::System => {
                            if system_tracking == Tracking::Foreground && watcher.is_none() {
                                watcher = Watcher::new();
                            }
                            let front = watcher.as_mut().and_then(Watcher::current);
                            let running = tick.is_multiple_of(RUNNING_EVERY).then(running_programs);
                            (system_tracking, front, running)
                        }
                        Source::File(path) => {
                            let test: TestForeground = std::fs::read_to_string(path)
                                .ok()
                                .and_then(|t| serde_json::from_str(&t).ok())
                                .unwrap_or_default();
                            let tracking = if test.tracking.as_deref() == Some("running") {
                                Tracking::Running
                            } else {
                                Tracking::Foreground
                            };
                            let front = test.front.map(|a| AppId {
                                program: file_name(&a.program),
                                aumid: a.aumid,
                            });
                            (tracking, front, Some(test.running))
                        }
                    };
                    if tracking == Tracking::Foreground {
                        changes.extend(engine.front(&config, front));
                    }
                    if let Some(running) = running {
                        changes.extend(engine.running(&config, tracking, running));
                    }
                }
                for change in changes {
                    apply(&service, &events, change);
                }
                tick = tick.wrapping_add(1);
            }
        });
    if let Err(e) = spawned {
        tracing::error!("cannot follow the application in front: {e}");
    }
}

fn apply(service: &EditorService, events: &UnboundedSender<ServerEvent>, change: Change) {
    match change {
        Change::Show(view) => {
            tracing::info!(
                profile = %view.profile_name,
                app = %view.app_name,
                "auto profile: shown for the application in front"
            );
            service.set_auto_profile(Some(view.profile_id.clone()));
            events.send(ServerEvent::AutoProfile(Some(view))).ok();
        }
        Change::Back => {
            tracing::info!("auto profile: back to the active profile");
            service.set_auto_profile(None);
            events.send(ServerEvent::AutoProfile(None)).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::seed;

    fn app(program: &str) -> Option<AppId> {
        Some(AppId {
            program: program.into(),
            aumid: None,
        })
    }

    fn running(programs: &[&str]) -> BTreeSet<String> {
        programs.iter().map(|p| (*p).to_owned()).collect()
    }

    /// The demo profile, plus "ETS2" (eurotrucks2.exe) and "Calc" (a Store
    /// app, by its id only).
    fn config() -> Config {
        let mut config = seed::config();
        let mut ets2 = config.profiles[0].clone();
        ets2.id = "ets2".into();
        ets2.name = "ETS2".into();
        ets2.apps = vec![ProfileApp {
            name: "Euro Truck Simulator 2".into(),
            program: r"C:\Games\ETS2\bin\win_x64\eurotrucks2.exe".into(),
            aumid: None,
        }];
        let mut calc = ets2.clone();
        calc.id = "calc".into();
        calc.name = "Calc".into();
        calc.apps = vec![ProfileApp {
            name: "Calculatrice".into(),
            program: String::new(),
            aumid: Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into()),
        }];
        config.profiles.extend([ets2, calc]);
        config
    }

    fn shown(change: Option<Change>) -> Option<String> {
        match change {
            Some(Change::Show(view)) => Some(view.profile_id),
            Some(Change::Back) => Some("back".into()),
            None => None,
        }
    }

    #[test]
    fn follows_the_front_and_goes_back_only_when_the_app_closes() {
        let config = config();
        let mut e = Engine::default();
        let fg = Tracking::Foreground;
        assert_eq!(shown(e.front(&config, app("explorer.exe"))), None);
        assert_eq!(
            shown(e.front(&config, app("eurotrucks2.exe"))),
            Some("ets2".into())
        );
        assert_eq!(
            shown(e.front(&config, app("eurotrucks2.exe"))),
            None,
            "read again"
        );
        // Alt-tab to OBS: stays.
        assert_eq!(shown(e.front(&config, app("obs64.exe"))), None);
        assert_eq!(
            shown(e.running(&config, fg, running(&["eurotrucks2.exe", "obs64.exe"]))),
            None
        );
        // Back to the game, then it closes.
        assert_eq!(shown(e.front(&config, app("eurotrucks2.exe"))), None);
        assert_eq!(shown(e.front(&config, app("explorer.exe"))), None);
        assert_eq!(
            shown(e.running(&config, fg, running(&["obs64.exe"]))),
            Some("back".into())
        );
        assert_eq!(shown(e.running(&config, fg, running(&["obs64.exe"]))), None);
    }

    #[test]
    fn another_linked_app_takes_over_and_a_store_app_matches_by_id() {
        let config = config();
        let mut e = Engine::default();
        let fg = Tracking::Foreground;
        assert_eq!(
            shown(e.front(&config, app("eurotrucks2.exe"))),
            Some("ets2".into())
        );
        let calc = Some(AppId {
            program: "calculatorapp.exe".into(),
            aumid: Some("microsoft.windowscalculator_8wekyb3d8bbwe!app".into()),
        });
        assert_eq!(shown(e.front(&config, calc)), Some("calc".into()));
        // The game closing no longer matters: Calc is shown.
        assert_eq!(
            shown(e.running(&config, fg, running(&["calculatorapp.exe"]))),
            None
        );
        // Calc closes: back (by the program seen in front).
        assert_eq!(
            shown(e.running(&config, fg, running(&[]))),
            Some("back".into())
        );
    }

    #[test]
    fn a_manual_choice_wins_until_the_front_changes() {
        let config = config();
        let mut e = Engine::default();
        assert_eq!(
            shown(e.front(&config, app("eurotrucks2.exe"))),
            Some("ets2".into())
        );
        assert!(e.manual(1));
        assert!(!e.manual(1));
        // Same app still in front: nothing.
        assert_eq!(shown(e.front(&config, app("eurotrucks2.exe"))), None);
        // Closing it: nothing to go back from.
        assert_eq!(
            shown(e.running(&config, Tracking::Foreground, running(&[]))),
            None
        );
        // Away and back again: shown again.
        assert_eq!(shown(e.front(&config, app("explorer.exe"))), None);
        assert_eq!(
            shown(e.front(&config, app("eurotrucks2.exe"))),
            Some("ets2".into())
        );
    }

    #[test]
    fn on_wayland_a_profile_follows_its_running_program() {
        let config = config();
        let mut e = Engine::default();
        let wl = Tracking::Running;
        assert_eq!(
            shown(e.running(&config, wl, running(&["gnome-shell"]))),
            None
        );
        assert_eq!(
            shown(e.running(&config, wl, running(&["gnome-shell", "eurotrucks2.exe"]))),
            Some("ets2".into())
        );
        assert_eq!(
            shown(e.running(&config, wl, running(&["gnome-shell", "eurotrucks2.exe"]))),
            None
        );
        assert_eq!(
            shown(e.running(&config, wl, running(&["gnome-shell"]))),
            Some("back".into())
        );
    }

    #[test]
    fn an_edit_that_unlinks_or_deletes_the_profile_goes_back() {
        let mut config = config();
        let mut e = Engine::default();
        assert_eq!(
            shown(e.front(&config, app("eurotrucks2.exe"))),
            Some("ets2".into())
        );
        assert_eq!(shown(e.config(&config)), None);
        config.profiles[0].name = "Renamed demo".into();
        assert_eq!(shown(e.config(&config)), None);
        config.profiles.retain(|p| p.id != "ets2");
        assert_eq!(shown(e.config(&config)), Some("back".into()));
        assert_eq!(shown(e.idle()), None);
    }
}
