//! UI state, built from [`ServerEvent`]s and sent whole to the frontend on
//! every change (it is small). Mirrored by hand in `src/types/status.ts`.
//!
//! Only stable codes and raw values go to the frontend; every human-readable
//! text is produced there through vue-i18n.

use std::collections::{HashMap, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use padboard_protocol::Layout;
use serde::Serialize;

use crate::adb::UsbStatus;
use crate::auth::{AuthChange, PairedDeviceView, PairingView, Transport};
use crate::netif::LanAddress;
use crate::server::{ActionOutcome, ServerEvent, TabletInfo};
use crate::settings::Settings;
use crate::tablet_update::TabletUpdate;
use crate::wifi::MdnsStatus;

/// Number of entries kept in the activity log.
const MAX_ACTIVITY: usize = 50;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub server: ServerStatus,
    pub clients: Vec<ClientInfo>,
    pub pairing: PairingView,
    pub paired_devices: Vec<PairedDeviceView>,
    /// `adb` and the devices plugged over USB.
    pub usb: UsbStatus,
    /// Paired tablets turned away because their app is too old to be
    /// updated over Wi-Fi (USB will): most recent first, one per device.
    pub outdated_tablets: Vec<OutdatedTablet>,
    /// Paired tablets whose Wi-Fi session went silent and was dropped (most
    /// recent first, one per device): the network may keep them apart.
    pub dropped_wifi: Vec<DroppedTablet>,
    /// The last connection refused on the USB port: not opened by the adb
    /// server, or impossible to check (`usb_peer`).
    pub usb_refused: Option<crate::usb_peer::UsbRefusal>,
    /// The tablet showing the second screen (always shown while it runs,
    /// with "Arrêter").
    pub second_screen: Option<SecondScreenView>,
    /// The PC's user is asked whether a device may start a second screen.
    pub screen_request: Option<ScreenRequestView>,
    /// Devices allowed to start a second screen without asking.
    pub screen_devices: Vec<crate::screen::consent::ScreenDevice>,
    /// The profile shown because its application is in front (#39).
    pub auto_profile: Option<crate::auto_profile::AutoProfileView>,
    /// Most recent first.
    pub activity: VecDeque<ActivityEntry>,
    #[serde(skip)]
    labels: HashMap<String, String>,
    #[serde(skip)]
    next_activity_id: u64,
}

/// A question about a second screen, waiting for the PC's user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenRequestView {
    pub id: u64,
    pub device_name: String,
    pub transport: Transport,
    /// The answer will be remembered (verified connection).
    pub remembered: bool,
}

/// The second screen while it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecondScreenView {
    pub client_id: u64,
    pub device_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    /// Name announced to tablets (hostname).
    pub name: String,
    pub usb: ListenerStatus,
    pub wifi: WifiStatus,
    /// Environment values that were ignored.
    pub invalid_settings: Vec<InvalidSetting>,
    /// This PC's version: tablets with an older app are offered it.
    pub app_version: String,
    /// Its tablet `versionCode` (`None` for a development version: no
    /// update offered).
    pub app_version_code: Option<u32>,
    /// A development version (`X.Y.Z-dev`, a build of main): it has no
    /// published APK, and published tablets may speak another protocol.
    pub development: bool,
    /// For a development version, the `versionCode` of its own tablet
    /// builds (`X.Y.Z-dev`): older tablet apps are told how to proceed.
    pub development_code: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListenerStatus {
    pub state: ListenerState,
    pub port: u16,
    /// Address the listener tries to bind / is bound to, e.g. `127.0.0.1:47321`.
    pub address: String,
    /// OS error when binding failed (English, shown as a detail).
    pub error_detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ListenerState {
    Off,
    Starting,
    Listening,
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WifiStatus {
    /// Effective state: the UI setting, unless `PADBOARD_BIND` forces it.
    pub enabled: bool,
    /// `Some` when `PADBOARD_BIND` or the test mode forces Wi-Fi on or off
    /// (the toggle is locked).
    pub forced: Option<bool>,
    /// The test mode forces it (off), not `PADBOARD_BIND`.
    pub forced_by_test_mode: bool,
    pub listener: ListenerStatus,
    /// IPv4 addresses of this PC, physical interfaces (Wi-Fi, Ethernet) first.
    pub lan_addresses: Vec<LanAddress>,
    /// Short fingerprint of the TLS key, shown when pairing.
    pub fingerprint: Option<String>,
    /// Why the TLS identity could not be created (Wi-Fi unavailable).
    pub tls_error: Option<String>,
    pub mdns: MdnsStatus,
}

/// Initial values of [`Snapshot::new`].
#[derive(Debug, Clone)]
pub struct Init<'a> {
    pub settings: &'a Settings,
    pub server_name: String,
    pub lan_addresses: Vec<LanAddress>,
    pub layout: &'a Layout,
    pub wifi_enabled: bool,
    pub fingerprint: Option<String>,
    pub tls_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvalidSetting {
    pub variable: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientInfo {
    pub id: u64,
    pub device_id: String,
    pub device_name: String,
    pub transport: Transport,
    pub peer: String,
    pub connected_at_ms: u64,
    /// The tablet is in kiosk mode (it reports it right after connecting).
    pub kiosk: bool,
    /// Its app's version and protocol, from `hello`.
    pub tablet: TabletInfo,
    /// An update sent over this connection.
    pub update: Option<TabletUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DroppedTablet {
    pub device_id: String,
    pub device_name: String,
    pub at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutdatedTablet {
    pub device_id: String,
    pub device_name: String,
    pub transport: Transport,
    pub at_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub id: u64,
    pub at_ms: u64,
    pub device_name: Option<String>,
    pub button_id: String,
    /// Button label at the time of the press, if the button exists.
    pub label: Option<String>,
    /// Which of the button's actions ran (#36).
    pub gesture: crate::gestures::Gesture,
    pub outcome: ActionOutcome,
}

impl Snapshot {
    #[must_use]
    pub fn new(init: Init<'_>) -> Self {
        let Init {
            settings,
            server_name,
            lan_addresses,
            layout,
            wifi_enabled,
            fingerprint,
            tls_error,
        } = init;
        let version = crate::updates::source::Source::current().version;
        let labels = layout
            .pages
            .iter()
            .flat_map(|p| &p.buttons)
            .map(|b| (b.id.clone(), b.label.clone()))
            .collect();
        let wifi_starting = wifi_enabled && tls_error.is_none();
        Self {
            server: ServerStatus {
                app_version_code: crate::updates::assets::version_code(&version),
                development: crate::updates::assets::development_code(&version).is_some(),
                development_code: crate::updates::assets::development_code(&version),
                app_version: version.clone(),
                name: server_name,
                usb: ListenerStatus {
                    state: ListenerState::Starting,
                    port: settings.usb_port,
                    address: settings.usb_addr().to_string(),
                    error_detail: None,
                },
                wifi: WifiStatus {
                    enabled: wifi_enabled,
                    forced: settings.wifi_forced,
                    forced_by_test_mode: settings.wifi_forced_by_test,
                    listener: ListenerStatus {
                        state: if wifi_starting {
                            ListenerState::Starting
                        } else {
                            ListenerState::Off
                        },
                        port: settings.wifi_port,
                        address: settings.wifi_addr().to_string(),
                        error_detail: None,
                    },
                    lan_addresses,
                    fingerprint,
                    tls_error,
                    mdns: MdnsStatus::Off,
                },
                invalid_settings: settings
                    .invalid
                    .iter()
                    .map(|(variable, value)| InvalidSetting {
                        variable: (*variable).to_owned(),
                        value: value.clone(),
                    })
                    .collect(),
            },
            clients: Vec::new(),
            pairing: PairingView::Idle,
            paired_devices: Vec::new(),
            usb: UsbStatus::default(),
            outdated_tablets: Vec::new(),
            dropped_wifi: Vec::new(),
            usb_refused: None,
            second_screen: None,
            auto_profile: None,
            screen_request: None,
            screen_devices: Vec::new(),
            activity: VecDeque::new(),
            labels,
            next_activity_id: 1,
        }
    }

    fn listener(&mut self, transport: Transport) -> &mut ListenerStatus {
        match transport {
            Transport::Usb => &mut self.server.usb,
            Transport::Wifi => &mut self.server.wifi.listener,
        }
    }

    pub fn apply(&mut self, event: ServerEvent) {
        match event {
            ServerEvent::Listening { transport, addr } => {
                let listener = self.listener(transport);
                listener.state = ListenerState::Listening;
                listener.address = addr.to_string();
                listener.error_detail = None;
            }
            ServerEvent::BindFailed {
                transport,
                addr,
                error,
            } => {
                let listener = self.listener(transport);
                listener.state = ListenerState::Error;
                listener.address = addr.to_string();
                listener.error_detail = Some(error);
            }
            ServerEvent::Stopped { transport } => {
                let listener = self.listener(transport);
                listener.state = ListenerState::Off;
                listener.error_detail = None;
                // Connections of that transport were closed with the listener.
                self.clients.retain(|c| c.transport != transport);
            }
            ServerEvent::WifiEnabled(enabled) => {
                self.server.wifi.enabled = enabled;
                let wifi = &mut self.server.wifi;
                if enabled && wifi.listener.state == ListenerState::Off && wifi.tls_error.is_none()
                {
                    wifi.listener.state = ListenerState::Starting;
                }
            }
            ServerEvent::Mdns(status) => self.server.wifi.mdns = status,
            ServerEvent::Usb(status) => self.usb = status,
            ServerEvent::LayoutChanged(active) => {
                self.labels = active
                    .layout
                    .pages
                    .iter()
                    .flat_map(|p| &p.buttons)
                    .map(|b| (b.id.clone(), b.label.clone()))
                    .collect();
            }
            ServerEvent::LanAddresses(addresses) => self.server.wifi.lan_addresses = addresses,
            ServerEvent::ClientConnected {
                id,
                device_id,
                device_name,
                peer,
                transport,
                tablet,
            } => {
                self.outdated_tablets.retain(|t| t.device_id != device_id);
                self.clients.push(ClientInfo {
                    id,
                    device_id,
                    device_name,
                    transport,
                    peer: peer.to_string(),
                    connected_at_ms: now_ms(),
                    // In kiosk mode it installs silently (it says so in
                    // `hello`); `tablet:status` follows in full sessions.
                    kiosk: tablet.silent_install,
                    tablet,
                    update: None,
                });
            }
            ServerEvent::OutdatedTablet {
                device_id,
                device_name,
                transport,
            } => {
                self.outdated_tablets.retain(|t| t.device_id != device_id);
                self.outdated_tablets.insert(
                    0,
                    OutdatedTablet {
                        device_id,
                        device_name,
                        transport,
                        at_ms: now_ms(),
                    },
                );
            }
            ServerEvent::TabletUpdate { id, update } => {
                if let Some(client) = self.clients.iter_mut().find(|c| c.id == id) {
                    client.update = Some(update);
                }
            }
            ServerEvent::TabletStatus { id, kiosk } => {
                if let Some(client) = self.clients.iter_mut().find(|c| c.id == id) {
                    client.kiosk = kiosk;
                    // Device owner: updates install silently.
                    client.tablet.silent_install = kiosk;
                }
            }
            ServerEvent::UsbRefused(refusal) => self.usb_refused = Some(refusal),
            ServerEvent::AutoProfile(view) => self.auto_profile = view,
            ServerEvent::ScreenStarted { client_id } => {
                let device_name = self
                    .clients
                    .iter()
                    .find(|c| c.id == client_id)
                    .map(|c| c.device_name.clone())
                    .unwrap_or_default();
                self.second_screen = Some(SecondScreenView {
                    client_id,
                    device_name,
                });
            }
            ServerEvent::ScreenEnded { client_id } => {
                if self
                    .second_screen
                    .as_ref()
                    .is_some_and(|s| s.client_id == client_id)
                {
                    self.second_screen = None;
                }
            }
            ServerEvent::ScreenRequest {
                id,
                device_name,
                transport,
                remembered,
            } => {
                self.screen_request = Some(ScreenRequestView {
                    id,
                    device_name,
                    transport,
                    remembered,
                });
            }
            ServerEvent::ScreenRequestEnded { id } => {
                if self.screen_request.as_ref().is_some_and(|r| r.id == id) {
                    self.screen_request = None;
                }
            }
            ServerEvent::ScreenDevices(devices) => self.screen_devices = devices,
            ServerEvent::ClientDisconnected { id, lost } => {
                if let Some(client) = self.clients.iter().find(|c| c.id == id)
                    && lost
                    && client.transport == Transport::Wifi
                {
                    self.dropped_wifi
                        .retain(|t| t.device_id != client.device_id);
                    self.dropped_wifi.insert(
                        0,
                        DroppedTablet {
                            device_id: client.device_id.clone(),
                            device_name: client.device_name.clone(),
                            at_ms: now_ms(),
                        },
                    );
                }
                self.clients.retain(|c| c.id != id);
            }
            ServerEvent::ButtonPressed {
                client_id,
                button_id,
                gesture,
                outcome,
            } => {
                let entry = ActivityEntry {
                    id: self.next_activity_id,
                    at_ms: now_ms(),
                    device_name: self
                        .clients
                        .iter()
                        .find(|c| c.id == client_id)
                        .map(|c| c.device_name.clone()),
                    label: self.labels.get(&button_id).cloned(),
                    button_id,
                    gesture,
                    outcome,
                };
                self.next_activity_id += 1;
                self.activity.push_front(entry);
                self.activity.truncate(MAX_ACTIVITY);
            }
            ServerEvent::Auth(AuthChange::Pairing(view)) => self.pairing = view,
            ServerEvent::Auth(AuthChange::PairedDevices(devices)) => {
                self.paired_devices = devices;
            }
        }
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use super::*;

    fn snapshot() -> Snapshot {
        let settings = Settings::from_vars(Some("bogus"), None, None);
        let layout = crate::config::seed::config().active_layout().layout;
        Snapshot::new(Init {
            settings: &settings,
            server_name: "PC".into(),
            lan_addresses: vec![LanAddress {
                address: "192.168.1.20".into(),
                interface: "wlo1".into(),
                physical: true,
            }],
            layout: &layout,
            wifi_enabled: false,
            fingerprint: Some("AAAA-BBBB-CCCC".into()),
            tls_error: None,
        })
    }

    fn peer() -> SocketAddr {
        "127.0.0.1:50000".parse().unwrap()
    }

    #[test]
    fn starts_in_starting_state_and_reports_invalid_settings() {
        let s = snapshot();
        assert_eq!(s.server.usb.state, ListenerState::Starting);
        assert_eq!(s.server.wifi.listener.state, ListenerState::Off);
        assert_eq!(
            s.server.invalid_settings,
            [InvalidSetting {
                variable: "PADBOARD_BIND".into(),
                value: "bogus".into()
            }]
        );
    }

    #[test]
    fn tracks_server_state() {
        let mut s = snapshot();
        let addr: SocketAddr = "127.0.0.1:47321".parse().unwrap();
        s.apply(ServerEvent::BindFailed {
            transport: Transport::Usb,
            addr,
            error: "address in use".into(),
        });
        assert_eq!(s.server.usb.state, ListenerState::Error);
        assert_eq!(s.server.usb.error_detail.as_deref(), Some("address in use"));
        s.apply(ServerEvent::Listening {
            transport: Transport::Usb,
            addr,
        });
        assert_eq!(s.server.usb.state, ListenerState::Listening);
        assert_eq!(s.server.usb.error_detail, None);
    }

    #[test]
    fn a_silent_wifi_session_is_reported() {
        let mut s = snapshot();
        for (id, transport) in [
            (1, Transport::Wifi),
            (2, Transport::Usb),
            (3, Transport::Wifi),
        ] {
            s.apply(ServerEvent::ClientConnected {
                id,
                device_id: format!("tab-{id}"),
                device_name: format!("Tab {id}"),
                peer: peer(),
                transport,
                tablet: crate::server::TabletInfo::default(),
            });
        }
        s.apply(ServerEvent::ClientDisconnected { id: 1, lost: true });
        // Only silent Wi-Fi sessions: not USB, not a clean close.
        s.apply(ServerEvent::ClientDisconnected { id: 2, lost: true });
        s.apply(ServerEvent::ClientDisconnected { id: 3, lost: false });
        assert_eq!(s.dropped_wifi.len(), 1);
        assert_eq!(s.dropped_wifi[0].device_name, "Tab 1");
        assert!(s.clients.is_empty());
    }

    #[test]
    fn tracks_clients_and_activity() {
        let mut s = snapshot();
        s.apply(ServerEvent::ClientConnected {
            id: 1,
            device_id: "tab".into(),
            device_name: "Tab".into(),
            peer: peer(),
            transport: Transport::Usb,
            tablet: crate::server::TabletInfo::default(),
        });
        assert_eq!(s.clients.len(), 1);
        s.apply(ServerEvent::ButtonPressed {
            client_id: 1,
            // Same on every OS (the first demo button differs on Windows).
            button_id: "copy".into(),
            gesture: crate::gestures::Gesture::Tap,
            outcome: ActionOutcome::Ok,
        });
        let entry = &s.activity[0];
        assert_eq!(entry.label.as_deref(), Some("Copier"));
        assert_eq!(entry.device_name.as_deref(), Some("Tab"));
        s.apply(ServerEvent::ClientDisconnected { id: 1, lost: false });
        assert!(s.clients.is_empty());
    }

    #[test]
    fn activity_is_bounded_and_most_recent_first() {
        let mut s = snapshot();
        for i in 0..(MAX_ACTIVITY + 10) {
            s.apply(ServerEvent::ButtonPressed {
                client_id: 9,
                button_id: format!("b{i}"),
                gesture: crate::gestures::Gesture::Tap,
                outcome: ActionOutcome::Ok,
            });
        }
        assert_eq!(s.activity.len(), MAX_ACTIVITY);
        assert_eq!(s.activity[0].button_id, format!("b{}", MAX_ACTIVITY + 9));
        assert_eq!(s.activity[0].label, None);
    }

    #[test]
    fn tracks_wifi_toggle_and_its_clients() {
        let mut s = snapshot();
        s.apply(ServerEvent::WifiEnabled(true));
        assert!(s.server.wifi.enabled);
        assert_eq!(s.server.wifi.listener.state, ListenerState::Starting);
        s.apply(ServerEvent::Listening {
            transport: Transport::Wifi,
            addr: "0.0.0.0:47322".parse().unwrap(),
        });
        s.apply(ServerEvent::ClientConnected {
            id: 1,
            device_id: "a".into(),
            device_name: "A".into(),
            peer: peer(),
            transport: Transport::Wifi,
            tablet: crate::server::TabletInfo::default(),
        });
        s.apply(ServerEvent::ClientConnected {
            id: 2,
            device_id: "b".into(),
            device_name: "B".into(),
            peer: peer(),
            transport: Transport::Usb,
            tablet: crate::server::TabletInfo::default(),
        });
        s.apply(ServerEvent::Mdns(MdnsStatus::Announced));
        assert_eq!(s.server.wifi.mdns, MdnsStatus::Announced);

        s.apply(ServerEvent::WifiEnabled(false));
        s.apply(ServerEvent::Stopped {
            transport: Transport::Wifi,
        });
        assert_eq!(s.server.wifi.listener.state, ListenerState::Off);
        assert_eq!(s.clients.len(), 1);
        assert_eq!(s.clients[0].transport, Transport::Usb);
    }

    #[test]
    fn tracks_pairing_and_paired_devices() {
        let mut s = snapshot();
        let view = PairingView::Active {
            pin: "123456".into(),
            expires_at_ms: 1,
            attempts_left: 5,
        };
        s.apply(ServerEvent::Auth(AuthChange::Pairing(view.clone())));
        assert_eq!(s.pairing, view);
        s.apply(ServerEvent::Auth(AuthChange::PairedDevices(vec![
            PairedDeviceView {
                device_id: "tab".into(),
                name: "Tab".into(),
                paired_at_ms: 1000,
                last_seen_ms: None,
            },
        ])));
        assert_eq!(s.paired_devices.len(), 1);
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["pairing"]["state"], "active");
        assert_eq!(v["pairing"]["expiresAtMs"], 1);
        assert_eq!(v["pairedDevices"][0]["deviceId"], "tab");
    }

    #[test]
    fn serializes_in_camel_case() {
        let v = serde_json::to_value(snapshot()).unwrap();
        assert_eq!(v["server"]["usb"]["state"], "starting");
        assert_eq!(v["server"]["wifi"]["listener"]["state"], "off");
        assert_eq!(v["server"]["wifi"]["fingerprint"], "AAAA-BBBB-CCCC");
        assert_eq!(v["server"]["wifi"]["mdns"]["state"], "off");
        assert!(v["server"]["wifi"]["lanAddresses"].is_array());
        assert_eq!(v["usb"]["adb"]["state"], "searching");
        assert!(v.get("labels").is_none());
    }
}
