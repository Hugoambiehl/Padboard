//! Euro Truck Simulator 2 / American Truck Simulator (#93): states from
//! our SCS game module's telemetry, commands through its *semantical*
//! input device (SDK 1.14+: inputs named after the game's controls, so
//! the player binds nothing). Action ids are the game's control names
//! (`controls.sii` mixes), state ids ours.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use padboard_actions::ActionError;
use padboard_protocol::Category::{Blue, Grey, Orange, Pink, Red, Teal, Violet};
use padboard_scs_wire::{
    FromGame, MAX_LINE, SESSION_FILE, Session, Telemetry, ToGame, WIRE_VERSION, input_index, line,
};
use serde::Serialize;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};

use super::{ActionDecl, BoxFuture, Declaration, Integration, StatePublisher, StateValue, States};
use crate::appearance::Observed;

pub mod games;
pub mod setup;

use games::Game;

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
        // On with parking lights or low beams: the game's light switch,
        // which this button turns, has both positions (section 38).
        press("light", Some("lights"), "Lightbulb", Blue),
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

/// A tap holds the game's control this long (the module hands the game
/// one change per frame: several frames at 60 fps).
const TAP: Duration = Duration::from_millis(100);
/// Between two looks for a running game.
const LOOK_EVERY: Duration = Duration::from_secs(2);
/// The module answers the hello within this.
const WELCOME_WITHIN: Duration = Duration::from_secs(2);

/// The game Padboard is connected to, for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connected {
    pub game: Game,
    pub folder: PathBuf,
    /// The module's version (Padboard's when it was installed).
    pub module: String,
}

/// The ETS2 / ATS integration while Padboard runs.
#[derive(Debug)]
pub struct Trucks {
    /// The connected module's outbox.
    link: Mutex<Option<mpsc::UnboundedSender<ToGame>>>,
    connected: watch::Sender<Option<Connected>>,
}

impl Trucks {
    /// Looks for a running game in `folders()` (the installs with our
    /// module) and publishes its states.
    pub fn start(
        publisher: StatePublisher,
        folders: impl Fn() -> Vec<PathBuf> + Send + Sync + 'static,
    ) -> Arc<Self> {
        let trucks = Arc::new(Self {
            link: Mutex::new(None),
            connected: watch::channel(None).0,
        });
        let me = Arc::clone(&trucks);
        tauri::async_runtime::spawn(async move {
            publisher.publish(Observed::Unavailable);
            let mut last_error = None;
            loop {
                for folder in folders() {
                    let Ok(text) =
                        std::fs::read_to_string(games::plugins_dir(&folder).join(SESSION_FILE))
                    else {
                        continue;
                    };
                    let Ok(session) = serde_json::from_str::<Session>(&text) else {
                        continue;
                    };
                    match me.session(&session, &folder, &publisher).await {
                        Ok(()) => last_error = None,
                        Err(e) => {
                            // A file left by a crash fails every time: said once.
                            if last_error.as_ref() != Some(&e) {
                                tracing::debug!(folder = %folder.display(), "no ETS2 / ATS module there: {e}");
                                last_error = Some(e);
                            }
                        }
                    }
                }
                tokio::time::sleep(LOOK_EVERY).await;
            }
        });
        trucks
    }

    /// Who is connected, for the UI.
    pub fn connected(&self) -> watch::Receiver<Option<Connected>> {
        self.connected.subscribe()
    }

    /// One connection to a running game's module, until it ends.
    async fn session(
        &self,
        session: &Session,
        folder: &std::path::Path,
        publisher: &StatePublisher,
    ) -> Result<(), String> {
        let stream = tokio::time::timeout(
            WELCOME_WITHIN,
            TcpStream::connect(("127.0.0.1", session.port)),
        )
        .await
        .map_err(|_| "connection timed out".to_owned())?
        .map_err(|e| e.to_string())?;
        let _ = stream.set_nodelay(true);
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        write
            .write_all(
                line(&ToGame::Hello {
                    token: session.token.clone(),
                    version: WIRE_VERSION,
                })
                .as_bytes(),
            )
            .await
            .map_err(|e| e.to_string())?;
        let first = tokio::time::timeout(WELCOME_WITHIN, lines.next_line())
            .await
            .map_err(|_| "no welcome".to_owned())?
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "refused".to_owned())?;
        let (game, module) = match serde_json::from_str::<FromGame>(&first) {
            Ok(FromGame::Welcome {
                game,
                plugin,
                version,
            }) if version == WIRE_VERSION => {
                (Game::from_sdk_id(&game).ok_or("unknown game")?, plugin)
            }
            Ok(FromGame::Welcome { version, .. }) => {
                return Err(format!("module speaks version {version}"));
            }
            _ => return Err("not a welcome".into()),
        };
        tracing::info!(?game, module, folder = %folder.display(), "connected to ETS2 / ATS");
        let (tx, mut rx) = mpsc::unbounded_channel();
        *self.link.lock().unwrap_or_else(PoisonError::into_inner) = Some(tx);
        self.connected.send_replace(Some(Connected {
            game,
            folder: folder.to_path_buf(),
            module,
        }));
        let end = loop {
            tokio::select! {
                next = lines.next_line() => match next {
                    Ok(Some(text)) if text.len() <= MAX_LINE => {
                        if let Ok(FromGame::State(t)) = serde_json::from_str::<FromGame>(&text) {
                            publisher.publish(Observed::Known(states(game, &t)));
                        }
                    }
                    Ok(Some(_)) => break "line too long".to_owned(),
                    Ok(None) => break "the game closed".to_owned(),
                    Err(e) => break e.to_string(),
                },
                Some(message) = rx.recv() => {
                    if let Err(e) = write.write_all(line(&message).as_bytes()).await {
                        break e.to_string();
                    }
                }
            }
        };
        *self.link.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.connected.send_replace(None);
        publisher.publish(Observed::Unavailable);
        tracing::info!(?game, "ETS2 / ATS connection ended: {end}");
        Ok(())
    }

    fn send(&self, action: &str, down: bool) -> Result<(), ActionError> {
        if input_index(action).is_none() {
            return Err(ActionError::NotSupportedByThisVersion(format!(
                "{ID}.{action}"
            )));
        }
        let link = self.link.lock().unwrap_or_else(PoisonError::into_inner);
        link.as_ref()
            .and_then(|tx| {
                tx.send(ToGame::Input {
                    id: action.to_owned(),
                    down,
                })
                .ok()
            })
            .ok_or_else(|| ActionError::Unavailable("ETS2 / ATS is not running".into()))
    }
}

impl Integration for Trucks {
    fn declaration(&self) -> &'static Declaration {
        &DECLARATION
    }

    fn perform<'a>(&'a self, action: &'a str) -> BoxFuture<'a, Result<(), ActionError>> {
        Box::pin(async move {
            self.send(action, true)?;
            tokio::time::sleep(TAP).await;
            self.send(action, false)
        })
    }

    fn hold(&self, action: &str, down: bool) -> Result<(), ActionError> {
        self.send(action, down)
    }
}

/// The buttons' states from the truck. ATS counts in miles and gallons.
#[must_use]
pub fn states(game: Game, t: &Telemetry) -> States {
    let imperial = game == Game::Ats;
    let on = |b: bool| StateValue::On(b);
    let unit = |mps: f32| {
        if imperial {
            (mps * 2.236_936, "mph")
        } else {
            (mps * 3.6, "km/h")
        }
    };
    // The truck's speed is cut to whole units, as the game's speedometer
    // (section 38: 10 km/h in the game, 11 rounded); the margin keeps an
    // exact 90 km/h (25 m/s, 89.99999 in f32) at 90.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a road speed, cut to whole units"
    )]
    let speed = |mps: f32| {
        let (value, name) = unit(mps.abs());
        format!("{} {name}", (value + 0.001).trunc() as u32)
    };
    // A speed limit is a whole number on its sign: rounded.
    let limit = |mps: f32| {
        let (value, name) = unit(mps);
        format!("{value:.0} {name}")
    };
    let none = || "—".to_owned();
    let fuel = if imperial {
        format!("{:.0} gal", t.fuel / 3.785_411_8)
    } else {
        format!("{:.0} L", t.fuel)
    };
    let navigation = if t.nav_distance <= 0.0 {
        none()
    } else {
        let distance = if imperial {
            format!("{:.0} mi", t.nav_distance / 1609.344)
        } else {
            format!("{:.0} km", t.nav_distance / 1000.0)
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "seconds of a trip"
        )]
        let minutes = (t.nav_time / 60.0).round().max(0.0) as u64;
        format!("{distance} · {}:{:02}", minutes / 60, minutes % 60)
    };
    let mut s = States::new();
    for (id, value) in [
        ("lblinker", on(t.lblinker)),
        ("rblinker", on(t.rblinker)),
        ("hazard", on(t.hazard)),
        ("low_beam", on(t.low_beam)),
        ("lights", on(t.low_beam || t.parking_lights)),
        ("high_beam", on(t.high_beam)),
        ("wipers", on(t.wipers)),
        ("beacon", on(t.beacon)),
        ("cruise", on(t.cruise > 0.0)),
        ("engine", on(t.engine)),
        ("parking_brake", on(t.parking_brake)),
        ("trailer", on(t.trailer)),
        ("speed", StateValue::Text(speed(t.speed))),
        (
            "speed_limit",
            StateValue::Text(if t.speed_limit > 0.0 {
                limit(t.speed_limit)
            } else {
                none()
            }),
        ),
        ("fuel", StateValue::Text(fuel)),
        ("navigation", StateValue::Text(navigation)),
    ] {
        s.insert(id.to_owned(), value);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_and_input_is_declared() {
        let s = states(Game::Ets2, &Telemetry::default());
        for a in DECLARATION.actions {
            if let Some(id) = a.state.or(a.value) {
                assert!(s.contains_key(id), "{id} is never published");
            }
            assert_eq!(
                a.display,
                input_index(a.id).is_none(),
                "{}: only display actions have no game input",
                a.id
            );
        }
    }

    #[test]
    fn values_are_formatted_for_each_game() {
        let t = Telemetry {
            speed: 25.0,
            speed_limit: 0.0,
            fuel: 378.0,
            nav_distance: 160_934.4,
            nav_time: 5_520.0,
            cruise: 22.0,
            ..Telemetry::default()
        };
        let text = |game, id: &str| match states(game, &t).remove(id) {
            Some(StateValue::Text(s)) => s,
            other => panic!("{other:?}"),
        };
        assert_eq!(text(Game::Ets2, "speed"), "90 km/h");
        // 55.92 mph: cut, as the game's speedometer.
        assert_eq!(text(Game::Ats, "speed"), "55 mph");
        assert_eq!(text(Game::Ets2, "speed_limit"), "—");
        assert_eq!(text(Game::Ets2, "fuel"), "378 L");
        assert_eq!(text(Game::Ats, "fuel"), "100 gal");
        assert_eq!(text(Game::Ets2, "navigation"), "161 km · 1:32");
        assert_eq!(text(Game::Ats, "navigation"), "100 mi · 1:32");
        assert_eq!(
            states(Game::Ets2, &t).get("cruise"),
            Some(&StateValue::On(true))
        );
    }

    #[test]
    fn speeds_read_like_the_game() {
        let text = |t: &Telemetry, id: &str| match states(Game::Ets2, t).remove(id) {
            Some(StateValue::Text(s)) => s,
            other => panic!("{other:?}"),
        };
        // Section 38: the game showed 10 km/h, Padboard 11 (rounded).
        let slow = Telemetry {
            speed: 10.9 / 3.6,
            ..Telemetry::default()
        };
        assert_eq!(text(&slow, "speed"), "10 km/h");
        // A sign's limit stays whole whatever f32 makes of it.
        let signed = Telemetry {
            speed_limit: 25.0,
            ..Telemetry::default()
        };
        assert_eq!(text(&signed, "speed_limit"), "90 km/h");
        let limit_80 = Telemetry {
            speed_limit: 80.0 / 3.6,
            ..Telemetry::default()
        };
        assert_eq!(text(&limit_80, "speed_limit"), "80 km/h");
    }

    #[test]
    fn lights_are_on_with_parking_lights_or_low_beams() {
        let lights = |parking_lights, low_beam| {
            states(
                Game::Ets2,
                &Telemetry {
                    parking_lights,
                    low_beam,
                    ..Telemetry::default()
                },
            )
            .remove("lights")
        };
        assert_eq!(lights(false, false), Some(StateValue::On(false)));
        assert_eq!(lights(true, false), Some(StateValue::On(true)));
        assert_eq!(lights(true, true), Some(StateValue::On(true)));
        // A module before 0.7.0-rc.1 sends no parking lights: still read.
        let old: Telemetry = serde_json::from_str(r#"{"lowBeam": true}"#).expect("old module");
        assert!(old.low_beam && !old.parking_lights);
    }

    /// The integration against the module's own link code (no game).
    #[tokio::test]
    async fn trucks_follow_the_game_module() {
        use padboard_scs::link;

        let game = tempfile::tempdir().expect("dir");
        let plugins = games::plugins_dir(game.path());
        std::fs::create_dir_all(&plugins).expect("plugins");
        let shared = Arc::new(link::Shared::new("ats"));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listen");
        let session = Session {
            port: listener.local_addr().expect("addr").port(),
            token: "ab".repeat(32),
            pid: std::process::id(),
        };
        std::fs::write(plugins.join(SESSION_FILE), line(&session)).expect("session");
        let module = {
            let shared = Arc::clone(&shared);
            let token = session.token.clone();
            std::thread::spawn(move || link::run(&shared, &listener, &token, "9.9.9"))
        };

        let (tx, mut rx) = watch::channel(crate::appearance::SystemState::default());
        let folder = game.path().to_path_buf();
        let trucks = Trucks::start(StatePublisher::new(ID, tx), move || vec![folder.clone()]);
        let mut wait = async |what: &str, check: &dyn Fn(&Observed<States>) -> bool| {
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    if rx
                        .borrow_and_update()
                        .integrations
                        .get(ID)
                        .is_some_and(check)
                    {
                        return;
                    }
                    rx.changed().await.expect("sender alive");
                }
            })
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
        };
        let text = |id: &'static str, want: &'static str| {
            move |o: &Observed<States>| match o {
                Observed::Known(s) => s.get(id) == Some(&StateValue::Text(want.into())),
                _ => false,
            }
        };

        wait("the first state", &text("speed", "0 mph")).await;
        let connected = trucks.connected().borrow().clone().expect("connected");
        assert_eq!(connected.game, Game::Ats);
        assert_eq!(connected.module, "9.9.9");

        shared.update(|t| t.speed = 10.0);
        wait("the speed", &text("speed", "22 mph")).await;

        // A tap reaches the game down then up; a hold stays down. The
        // module reads Padboard every few milliseconds: polled.
        let next = async || {
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            loop {
                if let Some(e) = shared.next_input(true) {
                    return Some(e);
                }
                if std::time::Instant::now() > deadline {
                    return None;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        trucks.perform("light").await.expect("tap");
        let light = input_index("light").expect("light");
        assert_eq!(next().await, Some((light, true)));
        assert_eq!(next().await, Some((light, false)));
        trucks.hold("horn", true).expect("down");
        let horn = input_index("horn").expect("horn");
        assert_eq!(next().await, Some((horn, true)));
        assert!(matches!(
            trucks.perform("speed").await,
            Err(ActionError::NotSupportedByThisVersion(_))
        ));

        // The game quits: unavailable, and presses say why.
        shared.stop();
        module.join().expect("module thread");
        wait("unavailable", &|o| *o == Observed::Unavailable).await;
        assert!(matches!(
            trucks.perform("light").await,
            Err(ActionError::Unavailable(_))
        ));
        // It released the horn Padboard held.
        assert_eq!(next().await, Some((horn, false)));
    }
}
