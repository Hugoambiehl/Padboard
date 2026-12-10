//! EA SPORTS F1 25 (#40): the game's UDP telemetry, read by Padboard and
//! relayed untouched to other local ports, so an overlay that reads it
//! too (Project Aeternum…) keeps receiving it. The game takes no
//! commands: every action only shows a state.
//!
//! Off by default: the game sends to one port (20777), which another
//! program may already listen on. Padboard never shares the port: a
//! program already on it (even on `0.0.0.0`, which Windows lets one bind
//! `127.0.0.1` beside, Windows test plan 41.2) makes it « busy »
//! ([`port_owner`]). Listens on `127.0.0.1` only (the game on the same
//! PC), or on every address when the game broadcasts (« Mode Diffusion
//! UDP », `broadcast`); relays to `127.0.0.1` ports. Reads the formats
//! 2025 and 2026 ([`packets`]).

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use padboard_protocol::Category::{Blue, Grey, Orange, Red, Teal, Violet};
use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::sync::watch;

use super::{ActionDecl, Declaration, StatePublisher, StateValue, States};
use crate::appearance::Observed;
use crate::locale::Texts;
use crate::storage::Document;

pub mod packets;
pub mod port_owner;
#[cfg(test)]
mod tests;

use packets::Packet;

pub const ID: &str = "f1";

const fn shows(
    id: &'static str,
    state: Option<&'static str>,
    value: Option<&'static str>,
    icon: &'static str,
    color: padboard_protocol::Category,
) -> ActionDecl {
    ActionDecl {
        id,
        display: true,
        holdable: false,
        state,
        value,
        icon,
        color,
    }
}

pub static DECLARATION: Declaration = Declaration {
    id: ID,
    actions: &[
        shows("yellow_flag", Some("yellow_flag"), None, "Flag", Orange),
        shows("blue_flag", Some("blue_flag"), None, "Flag", Blue),
        shows("red_flag", Some("red_flag"), None, "Flag", Red),
        shows("safety_car", Some("safety_car"), None, "CarFront", Orange),
        shows("vsc", Some("vsc"), None, "Gauge", Orange),
        shows("drs", Some("drs"), None, "Wind", Teal),
        shows("drs_allowed", Some("drs_allowed"), None, "Wind", Violet),
        shows("lap", None, Some("lap"), "Repeat", Grey),
        shows("position", None, Some("position"), "Trophy", Grey),
        shows("fuel", None, Some("fuel"), "Fuel", Grey),
    ],
};

/// The game's default telemetry port.
pub const GAME_PORT: u16 = 20777;
/// Ports Padboard relays to, at most.
pub const MAX_FORWARDS: usize = 4;
/// No packet for this long: the game is closed or in its menus.
const SILENCE: Duration = Duration::from_secs(5);
/// A port in use is tried again after this.
const RETRY: Duration = Duration::from_secs(3);
/// Larger than any F1 25 packet (the largest: Participants, 1470 bytes
/// in format 2026).
const BUFFER: usize = 4096;

/// `f1.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct F1Settings {
    pub enabled: bool,
    /// Where the game sends its telemetry.
    pub port: u16,
    /// Local ports every packet is relayed to, untouched.
    pub forward: Vec<u16>,
    /// Receives the game's broadcast too: listens on every address (the
    /// game's « Mode Diffusion UDP »; Windows may ask about its firewall).
    pub broadcast: bool,
}

impl Default for F1Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: GAME_PORT,
            forward: Vec::new(),
            broadcast: false,
        }
    }
}

impl Document for F1Settings {
    const FILE: &'static str = "f1.json";
    const VERSION: u32 = 1;
}

/// Why settings are refused (codes for the UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingsError {
    /// Below 1024 or 0.
    Port,
    /// More than [`MAX_FORWARDS`].
    TooManyForwards,
    /// A relay to the listening port (a loop) or twice to one port.
    ForwardLoop,
}

impl F1Settings {
    /// # Errors
    /// The first problem found.
    pub fn check(&self) -> Result<(), SettingsError> {
        if self.port < 1024 || self.forward.iter().any(|&p| p < 1024) {
            return Err(SettingsError::Port);
        }
        if self.forward.len() > MAX_FORWARDS {
            return Err(SettingsError::TooManyForwards);
        }
        let mut seen = vec![self.port];
        for &p in &self.forward {
            if seen.contains(&p) {
                return Err(SettingsError::ForwardLoop);
            }
            seen.push(p);
        }
        Ok(())
    }
}

/// What the card shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum F1Status {
    Off,
    /// Another program listens on the port (tried again every 3 s).
    PortBusy,
    /// Listening, no packet for 5 s.
    Waiting,
    /// Packets arrive; `supported` = a format this version reads (2025,
    /// 2026).
    #[serde(rename_all = "camelCase")]
    Receiving {
        format: u16,
        supported: bool,
    },
}

/// The card's view.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct F1View {
    /// Listens for real (not in simulated test mode).
    pub live: bool,
    #[serde(flatten)]
    pub settings: F1Settings,
    pub status: F1Status,
}

/// Writes `f1.json`.
pub type Save = Box<dyn Fn(&F1Settings) + Send + Sync>;

/// The F1 telemetry while Padboard runs.
pub struct F1 {
    settings: watch::Sender<F1Settings>,
    status: watch::Sender<F1Status>,
    save: Save,
    live: bool,
}

impl std::fmt::Debug for F1 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("F1")
            .field("settings", &*self.settings.borrow())
            .field("live", &self.live)
            .finish_non_exhaustive()
    }
}

impl F1 {
    /// Listens while enabled; `live: false` (simulated test mode) only
    /// keeps the settings.
    pub fn start(
        settings: F1Settings,
        publisher: StatePublisher,
        texts: &'static Texts,
        live: bool,
        save: Save,
    ) -> Arc<Self> {
        let f1 = Arc::new(Self {
            settings: watch::channel(settings).0,
            status: watch::channel(F1Status::Off).0,
            save,
            live,
        });
        if live {
            let settings = f1.settings.subscribe();
            let status = f1.status.clone();
            tauri::async_runtime::spawn(run(
                settings,
                status,
                publisher,
                texts,
                port_owner::other_program,
            ));
        }
        f1
    }

    #[must_use]
    pub fn status(&self) -> watch::Receiver<F1Status> {
        self.status.subscribe()
    }

    #[must_use]
    pub fn view(&self) -> F1View {
        F1View {
            live: self.live,
            settings: self.settings.borrow().clone(),
            status: self.status.borrow().clone(),
        }
    }

    /// Saves and applies `settings`.
    ///
    /// # Errors
    /// Settings refused by [`F1Settings::check`].
    pub fn set(&self, settings: F1Settings) -> Result<(), SettingsError> {
        settings.check()?;
        (self.save)(&settings);
        self.settings.send_replace(settings);
        Ok(())
    }
}

/// Another program on a UDP port: its name (`port_owner`, faked in
/// tests).
pub(crate) type Others = fn(u16) -> Option<String>;

/// How listening ended.
enum Ended {
    /// New settings.
    Settings,
    /// Padboard is quitting.
    Gone,
    /// Another program came on the port.
    Busy,
}

/// Says once that `program` holds the port.
fn busy(status: &watch::Sender<F1Status>, port: u16, why: &str) {
    if *status.borrow() != F1Status::PortBusy {
        tracing::warn!(port, "cannot listen to F1 telemetry: {why}");
    }
    status.send_replace(F1Status::PortBusy);
}

/// The listener: one socket while enabled, made again when the settings
/// change.
pub(crate) async fn run(
    mut settings: watch::Receiver<F1Settings>,
    status: watch::Sender<F1Status>,
    publisher: StatePublisher,
    texts: &'static Texts,
    others: Others,
) {
    loop {
        let now = settings.borrow_and_update().clone();
        publisher.publish(Observed::Unavailable);
        if now.enabled {
            let host = if now.broadcast {
                Ipv4Addr::UNSPECIFIED
            } else {
                Ipv4Addr::LOCALHOST
            };
            let bound = match others(now.port) {
                Some(program) => Err(format!("port used by another program: {program}")),
                None => UdpSocket::bind((host, now.port))
                    .await
                    .map_err(|e| e.to_string()),
            };
            match bound {
                Ok(socket) => {
                    tracing::info!(
                        port = now.port,
                        forward = ?now.forward,
                        broadcast = now.broadcast,
                        "listening to F1 telemetry"
                    );
                    let ended = listen(
                        &socket,
                        &now,
                        &mut settings,
                        &status,
                        &publisher,
                        texts,
                        others,
                    )
                    .await;
                    drop(socket);
                    tracing::info!(port = now.port, "F1 telemetry listener stopped");
                    match ended {
                        Ended::Gone => return,
                        Ended::Settings => continue,
                        Ended::Busy => {}
                    }
                }
                Err(why) => busy(&status, now.port, &why),
            }
            publisher.publish(Observed::Unavailable);
            tokio::select! {
                changed = settings.changed() => if changed.is_err() { return },
                () = tokio::time::sleep(RETRY) => {}
            }
            continue;
        }
        status.send_replace(F1Status::Off);
        if settings.changed().await.is_err() {
            return;
        }
    }
}

/// Receives until the settings change or another program comes on the
/// port (looked for every [`RETRY`]).
async fn listen(
    socket: &UdpSocket,
    settings: &F1Settings,
    changes: &mut watch::Receiver<F1Settings>,
    status: &watch::Sender<F1Status>,
    publisher: &StatePublisher,
    texts: &'static Texts,
    others: Others,
) -> Ended {
    // Relayed from another socket: on Windows a relay to a closed port
    // makes the next receive on the same socket fail (WSAECONNRESET).
    let relay = match UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await {
        Ok(s) => Some(s),
        Err(e) => {
            tracing::warn!("cannot relay the F1 telemetry: {e}");
            None
        }
    };
    let targets: Vec<SocketAddr> = settings
        .forward
        .iter()
        .map(|&p| SocketAddr::from((Ipv4Addr::LOCALHOST, p)))
        .collect();
    status.send_replace(F1Status::Waiting);
    let mut car = Car::default();
    let mut buf = vec![0; BUFFER];
    let mut look = tokio::time::interval(RETRY);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // From the last packet, whatever else the loop does: a timeout made
    // again at each turn was put off by every look at the port (rc.3,
    // the buttons never greyed out).
    let silence = tokio::time::sleep(SILENCE);
    tokio::pin!(silence);
    let mut quiet = true;
    loop {
        tokio::select! {
            changed = changes.changed() => {
                return if changed.is_ok() { Ended::Settings } else { Ended::Gone };
            }
            _ = look.tick() => {
                if let Some(program) = others(settings.port) {
                    busy(status, settings.port, &format!("another program came on the port: {program}"));
                    return Ended::Busy;
                }
            }
            () = &mut silence, if !quiet => {
                quiet = true;
                tracing::info!("no F1 telemetry for 5 s");
                status.send_replace(F1Status::Waiting);
                publisher.publish(Observed::Unavailable);
                car = Car::default();
            }
            got = socket.recv_from(&mut buf) => match got {
                Err(e) => tracing::debug!("F1 telemetry receive: {e}"),
                Ok((len, _)) => {
                    silence.as_mut().reset(tokio::time::Instant::now() + SILENCE);
                    quiet = false;
                    let bytes = &buf[..len];
                    if let Some(relay) = &relay {
                        for target in &targets {
                            let _ = relay.send_to(bytes, target).await;
                        }
                    }
                    let Some(header) = packets::header(bytes) else { continue };
                    let supported = packets::layout(header.format).is_some();
                    status.send_if_modified(|s| {
                        let now = F1Status::Receiving { format: header.format, supported };
                        if *s == now {
                            return false;
                        }
                        if supported {
                            tracing::info!(format = header.format, "F1 telemetry received");
                        } else {
                            tracing::warn!(format = header.format, "F1 telemetry in a format this version does not read (2025, 2026): relayed, not read");
                        }
                        *s = now;
                        true
                    });
                    if let Some((header, packet)) = packets::read(bytes) {
                        car.take(header.session, packet);
                        publisher.publish(Observed::Known(car.states(texts)));
                    }
                }
            }
        }
    }
}

/// The player's car, from the packets of one session.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Car {
    session: u64,
    total_laps: u8,
    safety_car: u8,
    position: u8,
    lap: u8,
    drs_open: bool,
    drs_allowed: bool,
    flag: i8,
    fuel_laps: Option<f32>,
}

impl Car {
    pub(crate) fn take(&mut self, session: u64, packet: Packet) {
        if session != self.session {
            *self = Self {
                session,
                ..Self::default()
            };
        }
        match packet {
            Packet::Session {
                total_laps,
                safety_car,
            } => {
                self.total_laps = total_laps;
                self.safety_car = safety_car;
            }
            Packet::Lap { position, lap } => {
                self.position = position;
                self.lap = lap;
            }
            Packet::Telemetry { drs_open } => self.drs_open = drs_open,
            Packet::Status {
                flag,
                drs_allowed,
                fuel_laps,
            } => {
                self.flag = flag;
                self.drs_allowed = drs_allowed;
                self.fuel_laps = Some(fuel_laps);
            }
        }
    }

    /// The buttons' states.
    pub(crate) fn states(&self, texts: &Texts) -> States {
        let on = StateValue::On;
        let text = StateValue::Text;
        let none = || "—".to_owned();
        let lap = match (self.lap, self.total_laps) {
            (0, _) => none(),
            (lap, 0) => lap.to_string(),
            (lap, total) => format!("{lap}/{total}"),
        };
        let position = if self.position == 0 {
            none()
        } else {
            format!("P{}", self.position)
        };
        let fuel = self
            .fuel_laps
            .map_or_else(none, |laps| texts.fuel_laps(laps));
        let mut s = States::new();
        for (id, value) in [
            ("yellow_flag", on(self.flag == 3)),
            ("blue_flag", on(self.flag == 2)),
            ("red_flag", on(self.flag == 4)),
            // Full safety car, or the formation lap behind it.
            ("safety_car", on(matches!(self.safety_car, 1 | 3))),
            ("vsc", on(self.safety_car == 2)),
            ("drs", on(self.drs_open)),
            ("drs_allowed", on(self.drs_allowed)),
            ("lap", text(lap)),
            ("position", text(position)),
            ("fuel", text(fuel)),
        ] {
            s.insert(id.to_owned(), value);
        }
        s
    }
}
