//! Padboard desktop app.
//!
//! Wiring: the WebSocket servers (`server`, USB on loopback and Wi-Fi over TLS)
//! run on Tauri's tokio runtime and report [`server::ServerEvent`]s; they are
//! folded into a [`state::Snapshot`] which is pushed to the frontend through
//! the `status` event and can be fetched with the `get_status` command. The
//! other commands drive pairing, revocation and the Wi-Fi toggle. The app
//! lives in the notification area (`tray`): closing the window hides it.

mod adb;
mod appearance;
mod auth;
mod auto_profile;
mod autostart;
mod command_action;
mod config;
mod editor_service;
mod gestures;
mod help;
mod http_action;
mod identity;
mod integrations;
mod locale;
mod netif;
mod obs;
mod observe;
mod packs;
mod paired;
#[doc(hidden)]
pub mod pinning;
mod platform_tools;
mod preferences;
mod screen;
mod secrets;
mod server;
mod settings;
mod state;
mod storage;
mod tablet_update;
mod test_mode;
mod tls;
mod tray;
#[doc(hidden)]
pub mod updates;
mod usb_peer;
mod vdd;
mod vigem;
mod wifi;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use tauri::{Emitter, Manager};
use tokio::sync::mpsc::unbounded_channel;

use crate::auth::{Auth, AuthChange, PairingView, Transport};
use crate::config::EditError;
use crate::config::edit::{Edit, EditOutcome, EditorState};
use crate::editor_service::EditorService;
use crate::identity::Identity;
use crate::preferences::Preferences;
use crate::server::{ActionOutcome, Limits, ServerContext, ServerEvent};
use crate::settings::Settings;
use crate::state::Snapshot;
use crate::storage::ConfigDir;
use crate::test_mode::TestMode;
use crate::tls::TlsIdentity;
use crate::wifi::Wifi;

/// Name of the event carrying a fresh [`Snapshot`] to the frontend.
const STATUS_EVENT: &str = "status";
/// Name of the event carrying the OBS connection status to the frontend.
const OBS_EVENT: &str = "obs";
/// Name of the event carrying a fresh [`EditorState`] to the frontend.
const EDITOR_EVENT: &str = "editor";
/// Name of the event carrying the updates' [`updates::UpdatesView`].
const UPDATES_EVENT: &str = "updates";
/// Emitted when the ETS2 / ATS game connects or leaves (#93).
const TRUCKS_EVENT: &str = "trucks";
/// Discord's status changed (the card reads `get_discord` again).
const DISCORD_EVENT: &str = "discord";
/// The F1 telemetry listener's status changed (#40).
const F1_EVENT: &str = "f1";

type SharedSnapshot = Arc<Mutex<Snapshot>>;

/// Everything the commands act on.
struct Backend {
    config: ConfigDir,
    settings: Settings,
    preferences: Mutex<Preferences>,
    auth: Arc<Auth>,
    wifi: Wifi,
    events: tokio::sync::mpsc::UnboundedSender<ServerEvent>,
    /// The `adb` chosen in the UI; the tracker restarts when it changes.
    adb_path: tokio::sync::watch::Sender<Option<PathBuf>>,
    /// True while "Supprimer adb" runs: no `adb` command may start (#35).
    adb_hold: tokio::sync::watch::Sender<bool>,
    editor: Arc<EditorService>,
    server: Arc<ServerContext>,
    /// `adb` may be used (not in simulated test mode).
    adb_allowed: bool,
    /// Asks the USB tracker to check the ready devices again.
    adb_refresh: tokio::sync::mpsc::UnboundedSender<()>,
    /// Devices whose kiosk mode is being turned on (one command at a time).
    kiosk_busy: Mutex<std::collections::HashSet<String>>,
    /// Starting with the session: the system's entry, or a flag in test mode
    /// (tests never touch the real autostart).
    autostart: autostart::Autostart,
    updates: updates::Updates,
    /// The tablet APK of this PC's version (downloaded and checked once).
    apks: Arc<updates::tablet::Apks>,
    /// USB tablets being updated (one install at a time per device).
    usb_updating: Mutex<std::collections::HashSet<String>>,
    /// The ETS2 / ATS games and our module in them (#93).
    trucks: Arc<integrations::trucks::setup::Setup>,
    /// Discord's microphone and sound (#92).
    discord: Arc<integrations::discord::Discord>,
    /// F1 25's telemetry, relayed to other local ports (#40).
    f1: Arc<integrations::f1::F1>,
}

impl Backend {
    fn set_wifi_enabled(&self, enabled: bool) -> Result<(), String> {
        if self.settings.wifi_forced.is_some() {
            return Err("Wi-Fi is forced by PADBOARD_BIND".to_owned());
        }
        {
            let mut preferences = self
                .preferences
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            preferences.lan_enabled = enabled;
            self.config.save(&*preferences).map_err(|e| e.to_string())?;
        }
        let _ = self.events.send(ServerEvent::WifiEnabled(enabled));
        self.wifi.set_running(enabled);
        Ok(())
    }

    fn set_screensaver(&self, screensaver: preferences::Screensaver) -> Result<(), String> {
        if !preferences::SCREENSAVER_DELAYS.contains(&screensaver.delay_seconds) {
            return Err(format!("delay out of range: {}", screensaver.delay_seconds));
        }
        {
            let mut preferences = self
                .preferences
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            preferences.screensaver = screensaver;
            self.config.save(&*preferences).map_err(|e| e.to_string())?;
        }
        self.server
            .tablet_settings
            .send_replace(screensaver.payload());
        Ok(())
    }

    /// Where the extended screen goes (preferences).
    fn screen_side(&self) -> vdd::display::Side {
        self.preferences
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .screen_side
    }

    /// Looks for `adb` again at once (it was just installed or removed).
    fn rescan_adb(&self) {
        let chosen = self.adb_path.borrow().clone();
        self.adb_path.send_replace(chosen);
    }

    /// `None`: look `adb` up automatically again.
    fn set_adb_path(&self, path: Option<PathBuf>) -> Result<(), String> {
        if let Some(path) = &path
            && !path.is_file()
        {
            return Err(format!("{} is not a file", path.display()));
        }
        {
            let mut preferences = self
                .preferences
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            preferences.adb_path.clone_from(&path);
            self.config.save(&*preferences).map_err(|e| e.to_string())?;
        }
        self.adb_path.send_replace(path);
        Ok(())
    }
}

/// Hides the window in the tray, and remembers the user saw why (first close).
#[tauri::command]
fn hide_to_tray(
    window: tauri::WebviewWindow,
    backend: tauri::State<'_, Backend>,
) -> Result<(), String> {
    {
        let mut preferences = backend
            .preferences
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !preferences.close_hint_shown {
            preferences.close_hint_shown = true;
            backend
                .config
                .save(&*preferences)
                .map_err(|e| e.to_string())?;
        }
    }
    tracing::info!("window hidden in the tray");
    window.hide().map_err(|e| e.to_string())
}

/// Quits the app (first close: "Quit" instead of hiding).
#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    tracing::info!("quit from the window");
    app.exit(0);
}

/// Whether Padboard starts with the session.
#[tauri::command]
fn get_autostart(backend: tauri::State<'_, Backend>) -> Result<bool, String> {
    backend.autostart.is_enabled()
}

/// Adds or removes the session's autostart entry (it starts hidden in the tray).
#[tauri::command]
fn set_autostart(backend: tauri::State<'_, Backend>, enabled: bool) -> Result<(), String> {
    tracing::info!(enabled, "start with the session");
    backend.autostart.set(enabled)?;
    // Remembered, so an entry removed outside Padboard is written again.
    let mut preferences = backend
        .preferences
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    preferences.autostart = Some(enabled);
    backend
        .config
        .save(&*preferences)
        .map_err(|e| e.to_string())
}

/// The updates card: this version, the choices, what was found.
#[tauri::command]
fn get_updates(backend: tauri::State<'_, Backend>) -> updates::UpdatesView {
    backend.updates.view()
}

/// Saves the update choices (automatic check, test versions).
#[tauri::command]
fn set_update_preferences(
    backend: tauri::State<'_, Backend>,
    preferences: updates::UpdatePreferences,
) -> Result<(), String> {
    {
        let mut saved = backend
            .preferences
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        saved.updates = preferences;
        backend.config.save(&*saved).map_err(|e| e.to_string())?;
    }
    tracing::info!(?preferences, "update preferences");
    backend.updates.set_preferences(preferences);
    Ok(())
}

/// Looks for a new version now.
#[tauri::command]
fn check_for_updates(backend: tauri::State<'_, Backend>) -> Result<(), String> {
    backend.updates.check_now().map_err(|e| e.to_string())
}

/// Downloads and checks the available version's installer (Windows), then
/// shows it in the Explorer for the user to run; the app starts it itself
/// (and exits, pending edits saved first) only when it is validly signed
/// by the trusted publisher (`updates::installer`).
#[tauri::command]
fn install_update(app: tauri::AppHandle, backend: tauri::State<'_, Backend>) -> Result<(), String> {
    let handle = app.clone();
    backend
        .updates
        .install(&app, move || {
            if let Some(backend) = handle.try_state::<Backend>() {
                backend.editor.flush();
            }
            tracing::info!("exiting for the update");
        })
        .map_err(|e| e.to_string())
}

/// Shows the downloaded installer in the Explorer again.
#[tauri::command]
fn show_update_installer(backend: tauri::State<'_, Backend>) -> Result<(), String> {
    backend.updates.show_installer()
}

/// Opens the user guide's page about `topic` in the browser.
#[tauri::command]
async fn open_help(topic: help::HelpTopic) -> Result<(), String> {
    // Never through the action executor: in test mode it only records
    // actions, and these links must open there too (Windows test plan 26.1).
    let url = topic.url();
    tokio::task::spawn_blocking(move || padboard_actions::open_link(&url))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| {
            tracing::warn!(?topic, "cannot open the help page: {e}");
            e.to_string()
        })
}

/// Opens the available version's page (or the list of releases) in the
/// browser. The address is built by the backend, never taken from the UI.
#[tauri::command]
async fn open_release_page(backend: tauri::State<'_, Backend>) -> Result<(), String> {
    let target = backend.updates.release_page();
    let action = padboard_actions::Action::Open(padboard_actions::OpenAction {
        target,
        activate: false,
    });
    match server::perform(&backend.server, action, None).await {
        ActionOutcome::Ok => Ok(()),
        outcome => Err(format!("{outcome:?}")),
    }
}

#[tauri::command]
fn get_status(state: tauri::State<'_, SharedSnapshot>) -> Snapshot {
    state.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Shows a new pairing PIN on the desktop (replacing any previous one).
/// The PC's language (`locale.rs`): the editor uses the same as the tablets.
#[tauri::command]
fn get_locale() -> locale::Locale {
    locale::current()
}

#[tauri::command]
fn start_pairing(backend: tauri::State<'_, Backend>) -> Result<PairingView, String> {
    backend.auth.start_pairing().map_err(|e| e.to_string())
}

#[tauri::command]
fn cancel_pairing(backend: tauri::State<'_, Backend>) {
    backend.auth.cancel_pairing();
}

/// Forgets a paired device and closes its Wi-Fi session.
#[tauri::command]
fn revoke_device(backend: tauri::State<'_, Backend>, device_id: String) -> bool {
    // A device no longer trusted no longer starts a second screen unasked.
    backend.server.forget_screen_device(&device_id);
    backend.auth.revoke(&device_id)
}

/// The PC's question about a second screen, made visible: the window
/// shown and asking for attention (Windows: the taskbar flashes), and on
/// Linux a notification answering it (GNOME on Wayland never lets the
/// window come to the front by itself).
struct ScreenQuestions {
    /// The notification is named "Padboard (test)".
    #[cfg(target_os = "linux")]
    test: bool,
    #[cfg(target_os = "linux")]
    notice: Arc<Mutex<Option<(u64, screen::notice::Notice)>>>,
}

impl ScreenQuestions {
    fn new(test: bool) -> Self {
        #[cfg(not(target_os = "linux"))]
        let _ = test;
        Self {
            #[cfg(target_os = "linux")]
            test,
            #[cfg(target_os = "linux")]
            notice: Arc::default(),
        }
    }

    fn follow(&self, handle: &tauri::AppHandle, event: &ServerEvent) {
        match event {
            ServerEvent::ScreenRequest {
                id,
                device_name,
                transport,
                ..
            } => {
                tray::show_window(handle);
                if let Some(window) = handle.get_webview_window("main") {
                    let _ = window.request_user_attention(Some(tauri::UserAttentionType::Critical));
                }
                #[cfg(target_os = "linux")]
                self.notify(handle, *id, device_name, *transport);
                #[cfg(not(target_os = "linux"))]
                let _ = (id, device_name, transport);
            }
            #[cfg(target_os = "linux")]
            ServerEvent::ScreenRequestEnded { id } => {
                let mut notice = self.notice.lock().unwrap_or_else(PoisonError::into_inner);
                if notice.as_ref().is_some_and(|(of, _)| of == id)
                    && let Some((_, shown)) = notice.take()
                {
                    shown.close();
                }
            }
            _ => {}
        }
    }

    #[cfg(target_os = "linux")]
    fn notify(
        &self,
        handle: &tauri::AppHandle,
        id: u64,
        device_name: &str,
        transport: auth::Transport,
    ) {
        let texts = locale::tray_texts(locale::current());
        let via = match transport {
            auth::Transport::Usb => "USB",
            auth::Transport::Wifi => "Wi-Fi",
        };
        let body = texts
            .question_body
            .replace("{name}", device_name)
            .replace("{via}", via);
        let app = if self.test {
            tray::TEST_NAME
        } else {
            texts.app
        };
        let handle = handle.clone();
        let slot = Arc::clone(&self.notice);
        // D-Bus calls: off the event loop.
        std::thread::spawn(move || {
            let answers = handle.clone();
            let shown = screen::notice::Notice::show(
                screen::notice::Texts {
                    app,
                    title: texts.question_title,
                    body: &body,
                    allow: texts.allow,
                    refuse: texts.refuse,
                    open: texts.open,
                },
                move |choice| {
                    let Some(backend) = answers.try_state::<Backend>() else {
                        return;
                    };
                    match choice {
                        screen::notice::Choice::Allow => {
                            backend.server.answer_screen_request(id, true);
                        }
                        screen::notice::Choice::Refuse => {
                            backend.server.answer_screen_request(id, false);
                        }
                        screen::notice::Choice::Open => tray::show_window(&answers),
                    }
                },
            );
            let shown = match shown {
                Ok(shown) => shown,
                Err(e) => {
                    tracing::info!(error = %e, "second screen: no notification for the question");
                    return;
                }
            };
            let waiting = handle
                .try_state::<Backend>()
                .is_some_and(|b| b.server.screen_consents.is_waiting(id));
            if waiting {
                *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some((id, shown));
            } else {
                // Answered in the window meanwhile.
                shown.close();
            }
        });
    }
}

/// The PC's user answered question `id`: may that device start a second screen?
#[tauri::command]
fn answer_screen_request(backend: tauri::State<'_, Backend>, id: u64, allow: bool) -> bool {
    backend.server.answer_screen_request(id, allow)
}

/// The device must ask again before its next second screen.
#[tauri::command]
fn forget_screen_device(backend: tauri::State<'_, Backend>, device_id: String) -> bool {
    backend.server.forget_screen_device(&device_id)
}

/// Kiosk mode for the USB tablet `serial` (Padboard becomes its device owner).
#[tauri::command]
async fn enable_kiosk(
    backend: tauri::State<'_, Backend>,
    serial: String,
) -> Result<(), adb::KioskError> {
    if !backend.adb_allowed {
        return Err(adb::KioskError::TestMode);
    }
    if *backend.adb_hold.borrow() {
        return Err(adb::KioskError::Busy);
    }
    let chosen = backend.adb_path.borrow().clone();
    let adb = adb::locate(chosen.as_deref()).ok_or(adb::KioskError::NoAdb)?;
    let fresh = backend
        .kiosk_busy
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(serial.clone());
    if !fresh {
        return Err(adb::KioskError::Busy);
    }
    let outcome = adb::enable_kiosk(&adb::Process, &adb, &serial).await;
    backend
        .kiosk_busy
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&serial);
    // The device row shows the kiosk state read again, whatever happened.
    let _ = backend.adb_refresh.send(());
    outcome
}

/// Updates the USB tablet `serial` to this PC's version: the APK of the
/// same release, checked against the signed `SHA256SUMS`, then
/// `adb install -r`. Returns the version installed.
#[tauri::command]
async fn update_usb_tablet(
    backend: tauri::State<'_, Backend>,
    serial: String,
) -> Result<String, adb::UsbUpdateError> {
    if !backend.adb_allowed {
        return Err(adb::UsbUpdateError::TestMode);
    }
    if *backend.adb_hold.borrow() {
        return Err(adb::UsbUpdateError::Busy);
    }
    let chosen = backend.adb_path.borrow().clone();
    let adb = adb::locate(chosen.as_deref()).ok_or(adb::UsbUpdateError::NoAdb)?;
    let fresh = backend
        .usb_updating
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(serial.clone());
    if !fresh {
        return Err(adb::UsbUpdateError::Busy);
    }
    tracing::info!(%serial, version = backend.apks.version(), "updating a USB tablet");
    let outcome = async {
        let apk = backend
            .apks
            .get()
            .await
            .map_err(|error| adb::UsbUpdateError::Apk { error })?;
        adb::install_update(&adb::Process, &adb, &serial, &apk.path, apk.version_code).await?;
        Ok(apk.version)
    }
    .await;
    backend
        .usb_updating
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&serial);
    // The device row shows the version read again.
    let _ = backend.adb_refresh.send(());
    outcome
}

/// Sends this PC's version to the connected tablet `client_id` over its
/// connection: kiosk tablets only (they install it silently), checked the
/// same way as for USB. Progress comes with the status (`ClientInfo.update`).
#[tauri::command]
async fn update_wifi_tablet(
    backend: tauri::State<'_, Backend>,
    client_id: u64,
) -> Result<String, tablet_update::WifiUpdateError> {
    use tablet_update::WifiUpdateError;
    let apk = backend
        .apks
        .get()
        .await
        .map_err(|error| WifiUpdateError::Apk { error })?;
    let bytes = tokio::fs::read(&apk.path)
        .await
        .map_err(|e| WifiUpdateError::Apk {
            error: updates::tablet::ApkError::Storage {
                detail: e.to_string(),
            },
        })?;
    let package = tablet_update::UpdatePackage::new(apk.version.clone(), apk.version_code, bytes)
        .ok_or(WifiUpdateError::TooLarge)?;
    tracing::info!(client = client_id, version = %apk.version, "updating a tablet over its connection");
    backend
        .server
        .offer_update(client_id, Arc::new(package))
        .map_err(|reason| WifiUpdateError::Offer { reason })?;
    Ok(apk.version)
}

/// Takes a connected tablet out of kiosk mode for good (`tablet:command`).
#[tauri::command]
fn exit_kiosk(backend: tauri::State<'_, Backend>, client_id: u64) -> bool {
    backend
        .server
        .order(client_id, padboard_protocol::TabletOrder::ExitKiosk)
}

/// The tablets' screensaver settings.
#[tauri::command]
fn get_screensaver(backend: tauri::State<'_, Backend>) -> preferences::Screensaver {
    backend
        .preferences
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .screensaver
}

/// Changes them (persisted, sent to every tablet at once).
#[tauri::command]
fn set_screensaver(
    backend: tauri::State<'_, Backend>,
    screensaver: preferences::Screensaver,
) -> Result<(), String> {
    backend.set_screensaver(screensaver)
}

/// Turns Wi-Fi connections on or off (persisted). Refused when `PADBOARD_BIND`
/// forces the choice.
#[tauri::command]
fn set_wifi_enabled(backend: tauri::State<'_, Backend>, enabled: bool) -> Result<(), String> {
    backend.set_wifi_enabled(enabled)
}

/// What the USB card shows about Google's Platform-Tools (Windows). Off
/// the main thread: a copy installed before 0.7.1 runs `adb version` once.
#[tauri::command]
async fn platform_tools_info() -> platform_tools::PlatformToolsInfo {
    tokio::task::spawn_blocking(platform_tools::info)
        .await
        .unwrap_or(platform_tools::PlatformToolsInfo {
            offered: cfg!(windows),
            version: platform_tools::VERSION,
            installed: None,
            installed_version: None,
            outdated: false,
            from_index: None,
        })
}

/// What installing or updating needs: the license accepted, the folder,
/// an HTTP client, the signature check.
fn platform_tools_setup(
    license_accepted: bool,
) -> Result<(PathBuf, reqwest::Client), platform_tools::PlatformToolsError> {
    use platform_tools::PlatformToolsError;
    if !license_accepted {
        return Err(PlatformToolsError::NotAccepted);
    }
    let Some(dir) = platform_tools::install_dir() else {
        return Err(PlatformToolsError::Unsupported);
    };
    let Some(http) = updates::client() else {
        return Err(PlatformToolsError::Network {
            detail: "TLS unavailable".into(),
        });
    };
    Ok((dir, http))
}

#[cfg(windows)]
const PLATFORM_TOOLS_VERIFY: fn(&Path) -> Result<(), String> = platform_tools::verify_signature;
#[cfg(not(windows))]
const PLATFORM_TOOLS_VERIFY: fn(&Path) -> Result<(), String> = |_| Err("Windows only".into());

/// Downloads Google's Platform-Tools (Windows), once the user accepted
/// their license in the dialog; then `adb` is found automatically.
#[tauri::command]
async fn install_platform_tools(
    backend: tauri::State<'_, Backend>,
    license_accepted: bool,
) -> Result<platform_tools::PlatformToolsInfo, platform_tools::PlatformToolsError> {
    let (dir, http) = platform_tools_setup(license_accepted)?;
    tracing::info!(
        version = platform_tools::VERSION,
        "the user accepted the Android SDK license: downloading platform-tools"
    );
    platform_tools::install(
        &http,
        &platform_tools::Archive::pinned(),
        &dir,
        PLATFORM_TOOLS_VERIFY,
    )
    .await?;
    backend.rescan_adb();
    Ok(platform_tools::info())
}

/// « Mettre à jour adb »: the pinned version downloaded and checked beside
/// the installed copy (which keeps working meanwhile), then the old copy
/// removed like « Supprimer adb » (adb on hold, our own server only
/// stopped, retried while a file is in use) and the new one put in its
/// place. Any failure before that leaves the old copy as it was.
#[tauri::command]
async fn update_platform_tools(
    backend: tauri::State<'_, Backend>,
    license_accepted: bool,
) -> Result<platform_tools::PlatformToolsInfo, platform_tools::PlatformToolsError> {
    let (dir, http) = platform_tools_setup(license_accepted)?;
    let from = tokio::task::spawn_blocking(platform_tools::info)
        .await
        .ok()
        .and_then(|info| info.installed_version);
    tracing::info!(
        from = from.as_deref().unwrap_or("unknown"),
        to = platform_tools::VERSION,
        "the user accepted the Android SDK license: updating platform-tools"
    );
    let staged = platform_tools::download_checked(
        &http,
        &platform_tools::Archive::pinned(),
        &dir,
        PLATFORM_TOOLS_VERIFY,
    )
    .await?;
    if backend.adb_hold.send_replace(true) {
        staged.discard();
        return Err(platform_tools::PlatformToolsError::InUse {
            detail: "already being removed".into(),
        });
    }
    let outcome = match remove_held(&dir).await {
        Ok(()) => platform_tools::put_in_place(staged, &dir).map(|_| ()),
        Err(e) => {
            staged.discard();
            Err(e)
        }
    };
    backend.adb_hold.send_replace(false);
    backend.rescan_adb();
    outcome?;
    Ok(platform_tools::info())
}

/// The virtual display driver's state (Windows extended screen).
#[tauri::command]
fn vdd_info(backend: tauri::State<'_, Backend>) -> vdd::VddInfo {
    vdd::info(backend.screen_side())
}

/// Installs the virtual display driver (Windows): the pinned release is
/// checked here first, then an elevated Padboard (one administrator
/// prompt) downloads, checks and installs it.
#[tauri::command]
async fn install_vdd(backend: tauri::State<'_, Backend>) -> Result<vdd::VddInfo, vdd::VddError> {
    if !vdd::offered() {
        return Err(vdd::VddError::Unsupported);
    }
    let Some(http) = updates::client() else {
        return Err(vdd::VddError::Network {
            detail: "TLS unavailable".into(),
        });
    };
    tracing::info!(
        version = vdd::VERSION,
        "the user asked for the virtual display driver: checking it"
    );
    let scratch = backend.config.root().join("vdd-check");
    #[cfg(windows)]
    let verify = vdd::verify_signature;
    #[cfg(not(windows))]
    let verify = |_: &Path| Err::<(), String>("Windows only".into());
    vdd::precheck(&http, &scratch, verify).await?;
    #[cfg(windows)]
    tokio::task::spawn_blocking(|| vdd::elevated::run_elevated(vdd::elevated::INSTALL_ARG))
        .await
        .map_err(|e| vdd::VddError::Install {
            detail: e.to_string(),
        })??;
    Ok(vdd::info(backend.screen_side()))
}

/// Removes the virtual display driver (one administrator prompt); a
/// second screen running stops first.
#[tauri::command]
async fn remove_vdd(backend: tauri::State<'_, Backend>) -> Result<vdd::VddInfo, vdd::VddError> {
    if !vdd::offered() {
        return Err(vdd::VddError::Unsupported);
    }
    backend.server.stop_screen();
    #[cfg(windows)]
    tokio::task::spawn_blocking(|| vdd::elevated::run_elevated(vdd::elevated::REMOVE_ARG))
        .await
        .map_err(|e| vdd::VddError::Install {
            detail: e.to_string(),
        })??;
    Ok(vdd::info(backend.screen_side()))
}

/// The game controller driver's state (ViGEmBus, Windows, #41).
#[tauri::command]
fn gamepad_driver_info() -> vigem::GamepadDriverInfo {
    vigem::info()
}

/// Installs ViGEmBus (Windows): the pinned installer is checked here
/// first, then an elevated Padboard (one administrator prompt) downloads,
/// checks and runs it.
#[tauri::command]
async fn install_gamepad_driver(
    backend: tauri::State<'_, Backend>,
) -> Result<vigem::GamepadDriverInfo, vigem::VigemError> {
    if !vigem::offered() {
        return Err(vigem::VigemError::Unsupported);
    }
    if vigem::service_marked_for_deletion() {
        return Err(vigem::VigemError::RestartPending);
    }
    let Some(http) = updates::client() else {
        return Err(vigem::VigemError::Network {
            detail: "TLS unavailable".into(),
        });
    };
    tracing::info!(
        version = vigem::VERSION,
        "the user asked for the game controller driver: checking it"
    );
    let scratch = backend.config.root().join("vigem-check");
    #[cfg(windows)]
    let verify = vigem::verify_signature;
    #[cfg(not(windows))]
    let verify = |_: &Path| Err::<(), String>("Windows only".into());
    vigem::precheck(&http, &vigem::Installer::pinned(), &scratch, verify).await?;
    #[cfg(windows)]
    let restart_needed =
        tokio::task::spawn_blocking(|| vigem::run_elevated(vigem::elevated::INSTALL_ARG))
            .await
            .map_err(|e| vigem::VigemError::Install {
                detail: e.to_string(),
            })??
            .restart_needed;
    #[cfg(not(windows))]
    let restart_needed = false;
    let mut info = vigem::info();
    info.restart_pending |= restart_needed && !info.installed;
    Ok(info)
}

/// Removes ViGEmBus when Padboard installed it (one administrator
/// prompt); the virtual pad is unplugged first. Windows may finish at the
/// next restart: `restartPending`, not an error.
#[tauri::command]
async fn remove_gamepad_driver(
    backend: tauri::State<'_, Backend>,
) -> Result<vigem::GamepadDriverInfo, vigem::VigemError> {
    if !vigem::offered() {
        return Err(vigem::VigemError::Unsupported);
    }
    if !vigem::info().by_padboard {
        return Err(vigem::VigemError::NotOurs);
    }
    if let Some(executor) = backend.server.executor.get() {
        executor.release_gamepad();
    }
    #[cfg(windows)]
    let restart_needed =
        tokio::task::spawn_blocking(|| vigem::run_elevated(vigem::elevated::REMOVE_ARG))
            .await
            .map_err(|e| vigem::VigemError::Install {
                detail: e.to_string(),
            })??
            .restart_needed;
    #[cfg(not(windows))]
    let restart_needed = false;
    if restart_needed {
        // Its bus may run until the restart: never used meanwhile.
        padboard_actions::set_gamepad_removal_pending();
    }
    Ok(vigem::info())
}

/// Left or right of the PC's monitors (read at the next start).
#[tauri::command]
fn set_screen_side(
    backend: tauri::State<'_, Backend>,
    side: vdd::display::Side,
) -> Result<vdd::VddInfo, String> {
    {
        let mut preferences = backend
            .preferences
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        preferences.screen_side = side;
        backend
            .config
            .save(&*preferences)
            .map_err(|e| e.to_string())?;
    }
    Ok(vdd::info(side))
}

/// Removes the downloaded Platform-Tools (#35): no `adb` command may start
/// meanwhile, our own server (only ours) is stopped and waited for, then
/// the folder is moved aside and deleted, retried a few times while a file
/// is still in use.
#[tauri::command]
async fn remove_platform_tools(
    backend: tauri::State<'_, Backend>,
) -> Result<platform_tools::PlatformToolsInfo, platform_tools::PlatformToolsError> {
    let Some(dir) = platform_tools::install_dir() else {
        return Err(platform_tools::PlatformToolsError::Unsupported);
    };
    if backend.adb_hold.send_replace(true) {
        // Already removing (a second click).
        return Err(platform_tools::PlatformToolsError::InUse {
            detail: "already being removed".into(),
        });
    }
    let outcome = remove_held(&dir).await;
    backend.adb_hold.send_replace(false);
    backend.rescan_adb();
    outcome?;
    Ok(platform_tools::info())
}

/// The removal itself, while `adb_hold` keeps the tracker and the commands
/// from starting `adb`.
async fn remove_held(dir: &Path) -> Result<(), platform_tools::PlatformToolsError> {
    if let Some(adb) = platform_tools::installed_adb() {
        // Only our own copy's server: another program's adb (Touch Portal…)
        // uses the same port and keeps running.
        let port = adb::Config::new(0).server_port;
        match platform_tools::server_owner(port) {
            Some(owner) if platform_tools::same_program(&owner, &adb) => {
                stop_adb_server(&adb).await;
                let gone = tokio::task::spawn_blocking(move || {
                    platform_tools::wait_until(
                        || {
                            !platform_tools::server_owner(port)
                                .is_some_and(|o| platform_tools::same_program(&o, &adb))
                        },
                        SERVER_GONE_ATTEMPTS,
                        SERVER_GONE_PAUSE,
                        &std::thread::sleep,
                    )
                })
                .await
                .unwrap_or(false);
                if !gone {
                    tracing::warn!("our adb server still runs after kill-server");
                }
            }
            Some(owner) => tracing::info!(
                owner = %owner.display(),
                "adb server started by another program: left running"
            ),
            None => tracing::info!("no adb server of ours to stop"),
        }
    }
    let dir = dir.to_path_buf();
    tokio::task::spawn_blocking(move || platform_tools::remove(&dir))
        .await
        .map_err(|e| platform_tools::PlatformToolsError::Install {
            detail: e.to_string(),
        })?
}

/// Waiting for our adb server to exit after `kill-server`: 3 s at most.
const SERVER_GONE_ATTEMPTS: u32 = 30;
const SERVER_GONE_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);

/// `adb kill-server` with our copy (its server must be stopped before its
/// folder can be removed: Windows locks a running program's file).
async fn stop_adb_server(adb: &Path) {
    let stopped = tokio::process::Command::new(adb)
        .arg("kill-server")
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(std::time::Duration::from_secs(10), stopped).await {
        Ok(Ok(_)) => tracing::info!("our adb server stopped"),
        Ok(Err(e)) => tracing::warn!("adb kill-server: {e}"),
        Err(_) => tracing::warn!("adb kill-server: no answer in 10 s"),
    }
}

/// Uses this `adb` executable (`None`: find it automatically).
#[tauri::command]
fn set_adb_path(backend: tauri::State<'_, Backend>, path: Option<String>) -> Result<(), String> {
    backend.set_adb_path(path.map(PathBuf::from))
}

#[tauri::command]
fn get_editor(backend: tauri::State<'_, Backend>) -> EditorState {
    backend.editor.state()
}

/// Applies one edit; the new state follows in an `editor` event.
#[tauri::command]
fn edit(backend: tauri::State<'_, Backend>, edit: Edit) -> Result<EditOutcome, EditError> {
    backend.editor.edit(edit)
}

#[tauri::command]
fn undo(backend: tauri::State<'_, Backend>) -> bool {
    backend.editor.undo()
}

#[tauri::command]
fn redo(backend: tauri::State<'_, Backend>) -> bool {
    backend.editor.redo()
}

/// The user left a text field: its next edit gets its own undo entry.
#[tauri::command]
fn checkpoint(backend: tauri::State<'_, Backend>) {
    backend.editor.checkpoint();
}

/// Valid key names (W3C `KeyboardEvent.code`) for hotkeys.
#[tauri::command]
fn list_keys() -> Vec<&'static str> {
    padboard_actions::Key::ALL
        .iter()
        .map(|k| k.code())
        .collect()
}

/// "Arrêter le second écran" in the window; false if none runs.
#[tauri::command]
fn stop_second_screen(backend: tauri::State<'_, Backend>) -> bool {
    backend.server.stop_screen()
}

/// The action library, adapted to this operating system (the second
/// screen only where a picture source exists).
#[tauri::command]
fn library(backend: tauri::State<'_, Backend>) -> Vec<config::presets::Preset> {
    config::presets::presets(
        backend.server.screen_source.as_ref().map(|s| (s.support)()),
        // Simulated test mode records presses: nothing to install.
        if backend.server.simulated {
            None
        } else {
            config::presets::GamepadUnavailable::of(padboard_actions::gamepad_driver())
        },
    )
}

/// OBS settings (password left out) and connection status.
#[tauri::command]
fn get_obs(backend: tauri::State<'_, Backend>) -> serde_json::Value {
    let Some(client) = backend.server.obs.get() else {
        return serde_json::json!({ "available": false });
    };
    let settings = client.settings();
    let names = backend.server.state.borrow().obs_names();
    serde_json::json!({
        "available": true,
        "enabled": settings.enabled,
        "host": settings.host,
        "port": settings.port,
        "hasPassword": settings.password.is_some(),
        "status": *client.status().borrow(),
        "scenes": names.scenes,
        "inputs": names.inputs,
        "sources": names.sources,
    })
}

/// Saves the OBS settings and reconnects. `password: None` keeps the
/// current one, `Some("")` removes it.
#[tauri::command]
fn set_obs(
    backend: tauri::State<'_, Backend>,
    enabled: bool,
    host: String,
    port: u16,
    password: Option<String>,
) -> Result<(), String> {
    let Some(client) = backend.server.obs.get() else {
        return Err("OBS is not available in this mode".into());
    };
    let host = host.trim().to_owned();
    if host.is_empty() || host.len() > 253 || port == 0 {
        return Err("invalid address".into());
    }
    let mut settings = client.settings();
    settings.enabled = enabled;
    settings.host = host;
    settings.port = port;
    match password {
        None => {}
        Some(p) if p.is_empty() => settings.password = None,
        Some(p) => settings.password = Some(p),
    }
    backend.config.save(&settings).map_err(|e| e.to_string())?;
    client.set_settings(settings);
    Ok(())
}

/// Discord's application and status (never the secret nor the tokens).
#[tauri::command]
fn get_discord(backend: tauri::State<'_, Backend>) -> integrations::discord::DiscordView {
    backend.discord.view()
}

/// Saves the Discord application. `secret: None` keeps the saved one.
#[tauri::command]
fn set_discord(
    backend: tauri::State<'_, Backend>,
    client_id: String,
    secret: Option<String>,
) -> Result<integrations::discord::DiscordView, String> {
    backend.discord.set(&client_id, secret.as_deref())?;
    Ok(backend.discord.view())
}

/// Opens Discord's dialog to authorize Padboard.
#[tauri::command]
fn authorize_discord(backend: tauri::State<'_, Backend>) {
    backend.discord.authorize();
}

/// Forgets the Discord application, its secret and the authorization.
#[tauri::command]
fn forget_discord(backend: tauri::State<'_, Backend>) -> integrations::discord::DiscordView {
    backend.discord.forget();
    backend.discord.view()
}

/// The F1 telemetry settings and status (#40).
#[tauri::command]
fn get_f1(backend: tauri::State<'_, Backend>) -> integrations::f1::F1View {
    backend.f1.view()
}

/// Saves and applies the F1 telemetry settings.
#[tauri::command]
fn set_f1(
    backend: tauri::State<'_, Backend>,
    settings: integrations::f1::F1Settings,
) -> Result<integrations::f1::F1View, integrations::f1::SettingsError> {
    backend.f1.set(settings)?;
    Ok(backend.f1.view())
}

/// The ETS2 / ATS games found and our module in each (#93).
#[tauri::command]
async fn get_trucks(
    backend: tauri::State<'_, Backend>,
    from_event: Option<bool>,
) -> Result<integrations::trucks::setup::TrucksView, ()> {
    let view = backend.trucks.view();
    // The other end of "trucks event sent to the window" (Windows test
    // plan 38.6): the window got it and asked.
    if from_event == Some(true) {
        let game = view.connected.as_ref().map(|c| c.game);
        tracing::debug!(
            ?game,
            "the window read the ETS2 / ATS games after the event"
        );
    }
    Ok(view)
}

/// Installs (or updates) the game module in a listed game's folder.
#[tauri::command]
async fn install_trucks_module(
    backend: tauri::State<'_, Backend>,
    folder: PathBuf,
) -> Result<integrations::trucks::setup::TrucksView, integrations::trucks::games::InstallError> {
    backend.trucks.install(&folder).await?;
    Ok(backend.trucks.view())
}

/// Removes the game module from a listed game's folder.
#[tauri::command]
async fn remove_trucks_module(
    backend: tauri::State<'_, Backend>,
    folder: PathBuf,
) -> Result<integrations::trucks::setup::TrucksView, integrations::trucks::games::InstallError> {
    backend.trucks.remove(&folder)?;
    Ok(backend.trucks.view())
}

/// Adds a game folder chosen by the user (outside Steam).
#[tauri::command]
async fn add_trucks_folder(
    backend: tauri::State<'_, Backend>,
    folder: PathBuf,
) -> Result<integrations::trucks::setup::TrucksView, integrations::trucks::games::InstallError> {
    backend.trucks.add_folder(folder)?;
    Ok(backend.trucks.view())
}

/// Forgets a game folder chosen by the user.
#[tauri::command]
async fn forget_trucks_folder(
    backend: tauri::State<'_, Backend>,
    folder: PathBuf,
) -> Result<integrations::trucks::setup::TrucksView, integrations::trucks::games::InstallError> {
    backend.trucks.forget_folder(&folder)?;
    Ok(backend.trucks.view())
}

/// Runs a button's action on this PC ("Tester l'action").
#[tauri::command]
async fn test_button(
    backend: tauri::State<'_, Backend>,
    button_id: String,
    gesture: Option<config::SecondaryGesture>,
) -> Result<ActionOutcome, String> {
    let action = backend
        .editor
        .config()
        .profiles
        .iter()
        .flat_map(|p| p.pages.iter().chain(&p.folders))
        .flat_map(|p| &p.buttons)
        .find(|b| b.id == button_id)
        .and_then(|b| match gesture {
            None => Some(b.action.clone()),
            Some(config::SecondaryGesture::LongPress) => b.long_press.clone(),
            Some(config::SecondaryGesture::DoubleTap) => b.double_tap.clone(),
        })
        .ok_or_else(|| format!("no button {button_id:?} with that action"))?;
    // No tablet here: navigation steps do nothing.
    Ok(server::perform(&backend.server, action, None).await)
}

/// Keeps a secret header value (#37) apart from the profiles; its id goes
/// in the action. Never given back to the page.
#[tauri::command]
fn store_secret(backend: tauri::State<'_, Backend>, value: String) -> Result<String, String> {
    if value.len() > padboard_actions::MAX_HTTP_HEADER || value.contains(['\r', '\n', '\0']) {
        return Err("invalid header value".into());
    }
    Ok(backend.server.secrets.store(value))
}

/// What of a button runs only once approved on the PC: its commands (#37)
/// and its « Ouvrir » targets (#38; only those imported from a pack wait),
/// in its own action, second actions and multi action steps.
fn button_programs(
    config: &config::Config,
    button_id: &str,
) -> Result<(Vec<padboard_actions::CommandAction>, Vec<String>), String> {
    use padboard_actions::Action;
    let button = config
        .profiles
        .iter()
        .flat_map(|p| p.pages.iter().chain(&p.folders))
        .flat_map(|p| &p.buttons)
        .find(|b| b.id == button_id)
        .ok_or_else(|| format!("no button {button_id:?}"))?;
    let (mut commands, mut opens) = (Vec::new(), Vec::new());
    for action in std::iter::once(&button.action)
        .chain(&button.long_press)
        .chain(&button.double_tap)
    {
        let steps: Vec<&Action> = match action {
            Action::Multi(m) => m.steps.iter().map(|s| &s.action).collect(),
            other => vec![other],
        };
        for step in steps {
            match step {
                Action::Command(c) if !c.program.trim().is_empty() => commands.push(c.clone()),
                Action::Open(o) if !o.target.trim().is_empty() => opens.push(o.target.clone()),
                _ => {}
            }
        }
    }
    Ok((commands, opens))
}

/// How many commands or programs from a pack of a button wait for the
/// PC's approval.
#[tauri::command]
fn pending_commands(
    backend: tauri::State<'_, Backend>,
    button_id: String,
) -> Result<usize, String> {
    let (commands, opens) = button_programs(&backend.editor.config(), &button_id)?;
    let approvals = &backend.server.command_approvals;
    Ok(commands
        .iter()
        .filter(|c| !approvals.is_approved(c))
        .count()
        + opens.iter().filter(|o| approvals.open_waits(o)).count())
}

/// Approves every command and program from a pack of a button, as it is
/// now in the configuration (never what the page sends).
#[tauri::command]
fn approve_commands(
    backend: tauri::State<'_, Backend>,
    button_id: String,
) -> Result<usize, String> {
    let (commands, opens) = button_programs(&backend.editor.config(), &button_id)?;
    let approvals = &backend.server.command_approvals;
    Ok(approvals.approve(&commands) + approvals.approve_opens(opens.iter().map(String::as_str)))
}

/// An installed application for the editor's picker (#47).
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AppEntry {
    name: String,
    /// The `open` target that starts it.
    target: String,
    /// Its icon as a `data:` URL, shown in the picker only.
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
}

impl From<padboard_actions::apps::InstalledApp> for AppEntry {
    fn from(app: padboard_actions::apps::InstalledApp) -> Self {
        use base64::Engine as _;
        let icon = app.icon.map(|icon| {
            format!(
                "data:{};base64,{}",
                icon.mime,
                base64::engine::general_purpose::STANDARD.encode(&icon.bytes)
            )
        });
        Self {
            name: app.name,
            target: app.target,
            icon,
        }
    }
}

/// The applications installed on this PC, sorted by name. Simulated test
/// mode answers a fixed list (e2e never depends on the PC's apps).
#[tauri::command]
async fn installed_apps(backend: tauri::State<'_, Backend>) -> Result<Vec<AppEntry>, String> {
    if backend.server.simulated {
        let icon = Some(
            "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAxIDEiPjxyZWN0IHdpZHRoPSIxIiBoZWlnaHQ9IjEiIGZpbGw9IiM4QjdDRkYiLz48L3N2Zz4="
                .to_owned(),
        );
        return Ok(vec![
            AppEntry {
                name: "Firefox".into(),
                target: "/test/applications/firefox.desktop".into(),
                icon: icon.clone(),
            },
            AppEntry {
                name: "OBS Studio".into(),
                target: "/test/applications/com.obsproject.Studio.desktop".into(),
                icon,
            },
            AppEntry {
                name: "Spotify".into(),
                target: "/test/applications/spotify.desktop".into(),
                icon: None,
            },
        ]);
    }
    tokio::task::spawn_blocking(|| {
        padboard_actions::apps::installed_apps()
            .into_iter()
            .map(AppEntry::from)
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// The running programs and how the application in front is known on
/// this PC (#39), for the editor's profile applications.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct RunningPrograms {
    /// `foreground`, `running` (Wayland) or `none`.
    tracking: &'static str,
    /// The programs with a window where windows can be listed (Windows,
    /// X11), else this user's processes (Wayland).
    programs: Vec<String>,
}

#[tauri::command]
async fn running_programs(backend: tauri::State<'_, Backend>) -> Result<RunningPrograms, String> {
    use padboard_actions::foreground::Tracking;
    if backend.server.simulated {
        return Ok(RunningPrograms {
            tracking: "foreground",
            programs: vec!["eurotrucks2.exe".into(), "obs64.exe".into()],
        });
    }
    let tracking = match padboard_actions::foreground::tracking() {
        Tracking::Foreground => "foreground",
        Tracking::Running => "running",
        Tracking::None => "none",
    };
    let mut programs = tokio::task::spawn_blocking(|| {
        padboard_actions::foreground::windowed_programs()
            .unwrap_or_else(padboard_actions::foreground::running_programs)
    })
    .await
    .map_err(|e| e.to_string())?;
    // Padboard itself is never an application to link.
    if let Ok(exe) = std::env::current_exe() {
        programs.remove(&padboard_actions::foreground::file_name(
            &exe.to_string_lossy(),
        ));
    }
    Ok(RunningPrograms {
        tracking,
        programs: programs.into_iter().collect(),
    })
}

/// The program (and Windows application id) of an application picked in
/// the editor, to link it to a profile (#39). `None`: not known (the user
/// types the program).
#[tauri::command]
async fn app_program(
    backend: tauri::State<'_, Backend>,
    target: String,
) -> Result<Option<config::ProfileApp>, String> {
    let simulated = backend.server.simulated;
    tokio::task::spawn_blocking(move || {
        let app = if simulated {
            let name = padboard_actions::foreground::file_name(&target);
            Some(padboard_actions::foreground::AppId {
                program: name.trim_end_matches(".desktop").to_owned(),
                aumid: None,
            })
        } else {
            padboard_actions::foreground::app_of(&target)
        };
        app.map(|a| config::ProfileApp {
            name: String::new(),
            program: a.program,
            aumid: a.aumid,
        })
    })
    .await
    .map_err(|e| e.to_string())
}

/// Where a pack comes from (#38).
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase", tag = "from")]
enum PackSource {
    /// A file the user chose.
    File { path: String },
    /// One of the packs shipped with Padboard (`packs/`).
    Builtin { id: String },
}

fn load_pack(source: &PackSource) -> Result<packs::Pack, config::EditError> {
    let failure = |e: packs::PackError| config::EditError {
        code: e.code().to_owned(),
        detail: e.to_string(),
    };
    match source {
        PackSource::File { path } => packs::read(std::path::Path::new(path)).map_err(failure),
        PackSource::Builtin { id } => {
            packs::builtin(id).ok_or_else(|| failure(packs::PackError::NotFound(id.clone())))
        }
    }
}

/// A pack shipped with Padboard.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct BuiltinPack {
    id: String,
    summary: packs::PackSummary,
}

#[tauri::command]
fn builtin_packs() -> Vec<BuiltinPack> {
    packs::builtins()
        .into_iter()
        .map(|(id, summary)| BuiltinPack { id, summary })
        .collect()
}

/// What a pack holds, read before importing it.
#[tauri::command]
async fn read_pack(source: PackSource) -> Result<packs::PackSummary, config::EditError> {
    tokio::task::spawn_blocking(move || load_pack(&source).map(|p| packs::summary(&p)))
        .await
        .map_err(|e| config::EditError {
            code: "io".into(),
            detail: e.to_string(),
        })?
}

/// Imports a pack: a profile as a new profile (its linked applications
/// kept or not), a page into `profile_id`. The programs it starts wait
/// for the PC's approval. The new profile's or page's id.
#[tauri::command]
async fn import_pack(
    backend: tauri::State<'_, Backend>,
    source: PackSource,
    keep_apps: bool,
    profile_id: String,
) -> Result<String, config::EditError> {
    let pack = tokio::task::spawn_blocking(move || load_pack(&source))
        .await
        .map_err(|e| config::EditError {
            code: "io".into(),
            detail: e.to_string(),
        })??;
    let outcome = backend
        .editor
        .edit(packs::edit_for(&pack, keep_apps, &profile_id, None))?;
    backend.editor.checkpoint();
    let opens = packs::program_opens(&pack);
    backend
        .server
        .command_approvals
        .hold_opens(opens.iter().map(String::as_str));
    tracing::info!(
        pack = %pack.name,
        programs_to_approve = opens.len(),
        "pack imported"
    );
    Ok(outcome.created_id.unwrap_or_default())
}

/// Writes a profile, or one of its pages, as a pack file (never its
/// secrets).
#[tauri::command]
async fn export_pack(
    backend: tauri::State<'_, Backend>,
    profile_id: String,
    page_id: Option<String>,
    path: String,
) -> Result<(), config::EditError> {
    let config = backend.editor.config();
    let failure = |e: packs::PackError| config::EditError {
        code: e.code().to_owned(),
        detail: e.to_string(),
    };
    let pack = packs::export(&config, &profile_id, page_id.as_deref()).map_err(failure)?;
    tokio::task::spawn_blocking(move || packs::write(std::path::Path::new(&path), &pack))
        .await
        .map_err(|e| config::EditError {
            code: "io".into(),
            detail: e.to_string(),
        })?
        .map_err(failure)?;
    tracing::info!(profile_id, ?page_id, "pack exported");
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // The elevated Padboard (administrator prompt): installs or removes the
    // virtual display driver, then exits; nothing else starts.
    #[cfg(windows)]
    if let Some(what) = vdd::elevated::requested() {
        std::process::exit(vdd::elevated::main(what));
    }
    // … or the game controller driver (ViGEmBus, #41).
    #[cfg(windows)]
    if let Some(what) = vigem::elevated::requested() {
        std::process::exit(vigem::elevated::main(what));
    }
    let test_mode = TestMode::from_env();
    init_tracing(test_mode.as_ref().ok().and_then(Option::as_ref));

    tracing::info!(locale = ?locale::current(), "language");
    let mut settings = Settings::from_env();
    for (variable, value) in &settings.invalid {
        tracing::warn!("ignoring invalid {variable}={value:?}, using the default");
    }
    let test_mode = match test_mode {
        Ok(mode) => mode,
        Err(value) => {
            // Never fall back to the real configuration when a test asked for
            // a separate one.
            tracing::error!(
                "{} must be an absolute path, got {value:?}",
                test_mode::VARIABLE
            );
            std::process::exit(2);
        }
    };
    if let Some(mode) = &test_mode {
        if mode.system() {
            tracing::warn!(dir = %mode.config_dir().display(), "TEST MODE (system): separate configuration, actions RUN on this PC, real states, USB on (adb), Wi-Fi off unless PADBOARD_BIND=lan");
        } else {
            tracing::warn!(dir = %mode.config_dir().display(), "TEST MODE: separate configuration, actions recorded and never executed, USB and Wi-Fi off");
        }
        // Wi-Fi stays off in tests, except in system mode where
        // PADBOARD_BIND=lan may turn it on (tests on the real tablet).
        if !mode.system() || settings.wifi_forced.is_none() {
            settings.wifi_forced = Some(false);
            settings.wifi_forced_by_test = true;
        }
    }

    let mut builder = tauri::Builder::default();
    // A second launch (menu, autostart) shows the running app instead of
    // starting another one on the same ports. Not in test mode: a test app
    // must not hand over to the user's own Padboard.
    if test_mode.is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tracing::info!("launched again: showing the window");
            tray::show_window(app);
        }));
    }
    let start_hidden = std::env::args().any(|a| a == tray::HIDDEN_ARG);
    let autostart = if test_mode.is_some() {
        autostart::Autostart::simulated()
    } else {
        autostart::Autostart::system()
    };
    // In-app updates (Windows): the key is the one embedded in the app; the
    // plugin is only driven from Rust (no permission for the page).
    #[cfg(windows)]
    {
        builder = builder.plugin(
            tauri_plugin_updater::Builder::new()
                .pubkey(updates::source::Source::current().key_text)
                .build(),
        );
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            hide_to_tray,
            quit_app,
            get_autostart,
            set_autostart,
            get_status,
            get_locale,
            start_pairing,
            stop_second_screen,
            answer_screen_request,
            forget_screen_device,
            cancel_pairing,
            revoke_device,
            set_wifi_enabled,
            set_adb_path,
            enable_kiosk,
            update_usb_tablet,
            update_wifi_tablet,
            exit_kiosk,
            get_screensaver,
            set_screensaver,
            get_editor,
            edit,
            undo,
            redo,
            checkpoint,
            list_keys,
            library,
            test_button,
            store_secret,
            pending_commands,
            approve_commands,
            installed_apps,
            running_programs,
            app_program,
            builtin_packs,
            read_pack,
            import_pack,
            export_pack,
            get_obs,
            set_obs,
            get_trucks,
            get_discord,
            set_discord,
            authorize_discord,
            forget_discord,
            get_f1,
            set_f1,
            install_trucks_module,
            remove_trucks_module,
            add_trucks_folder,
            forget_trucks_folder,
            get_updates,
            set_update_preferences,
            check_for_updates,
            install_update,
            show_update_installer,
            open_release_page,
            open_help,
            platform_tools_info,
            install_platform_tools,
            update_platform_tools,
            remove_platform_tools,
            vdd_info,
            install_vdd,
            remove_vdd,
            gamepad_driver_info,
            install_gamepad_driver,
            remove_gamepad_driver,
            set_screen_side
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let config_root = match &test_mode {
                Some(mode) => mode.config_dir(),
                None => app.path().app_config_dir()?,
            };
            let config = ConfigDir::open(config_root)?;
            // Setup runs only in the running instance (a second launch has
            // handed over and exited by now): its log may start afresh.
            if test_mode.is_none() {
                LOG.open(&config.root().join("padboard.log"));
            }
            tracing::info!(dir = %config.root().display(), "config directory");
            // A virtual monitor Padboard left attached is detached.
            #[cfg(windows)]
            vdd::windows::extended::init(config.root());
            let identity = Identity::load_or_create(&config);
            let mut preferences: Preferences = config.load_or_init(Preferences::default);
            let wifi_enabled = settings.wifi_forced.unwrap_or(preferences.lan_enabled);
            let (tls, tls_error) = match TlsIdentity::load_or_create(&config) {
                Ok(tls) => (Some(tls), None),
                Err(e) => {
                    tracing::error!("Wi-Fi unavailable: {e}");
                    (None, Some(e.to_string()))
                }
            };
            let profiles = config::load(&config);
            let profile = profiles.active_layout();
            let secret_ids = profiles.secret_ids();
            let server_name = server_name();
            let interfaces = netif::scan();

            let snapshot: SharedSnapshot = Arc::new(Mutex::new(Snapshot::new(state::Init {
                settings: &settings,
                server_name: server_name.clone(),
                lan_addresses: interfaces.addresses.clone(),
                layout: &profile.layout,
                wifi_enabled,
                fingerprint: tls.as_ref().map(|t| t.fingerprint.clone()),
                tls_error,
            })));
            app.manage(Arc::clone(&snapshot));

            let (events_tx, mut events_rx) = unbounded_channel();
            let (adb_refresh, adb_refresh_rx) = unbounded_channel::<()>();
            let status_refresh = adb_refresh.clone();
            let auth_events = events_tx.clone();
            let auth = Arc::new(Auth::new(
                Some(config.clone()),
                Box::new(move |change| {
                    let _ = auth_events.send(ServerEvent::Auth(change));
                }),
            ));
            let _ = events_tx.send(ServerEvent::Auth(AuthChange::PairedDevices(
                auth.paired_devices(),
            )));

            // The tray shows the connected tablets. An app in test mode has
            // none unless a test needs it (PADBOARD_TEST_TRAY=1, e2e/tray):
            // it would sit next to the user's own Padboard, and be taken for
            // it. Then it is named "Padboard (test)".
            if test_mode.is_none() || std::env::var("PADBOARD_TEST_TRAY").is_ok_and(|v| v == "1") {
                match tray::Tray::create(app.handle(), locale::current(), test_mode.is_some()) {
                    Ok(tray) => {
                        app.manage(tray);
                    }
                    Err(e) => tracing::error!("cannot create the tray icon: {e}"),
                }
            }

            // Fold server events into the snapshot and push it to the UI.
            let questions = ScreenQuestions::new(test_mode.is_some());
            tauri::async_runtime::spawn(async move {
                while let Some(event) = events_rx.recv().await {
                    questions.follow(&handle, &event);
                    // A tablet entering or leaving kiosk mode: the USB rows read it again.
                    if matches!(event, ServerEvent::TabletStatus { .. }) {
                        let _ = status_refresh.send(());
                    }
                    let fresh = {
                        let mut s = snapshot.lock().unwrap_or_else(PoisonError::into_inner);
                        s.apply(event);
                        s.clone()
                    };
                    if let Some(tray) = handle.try_state::<tray::Tray<tauri::Wry>>() {
                        tray.set_state(
                            &fresh.clients,
                            fresh.second_screen.as_ref().map(|s| s.device_name.as_str()),
                        );
                    }
                    if let Err(e) = handle.emit(STATUS_EVENT, fresh) {
                        tracing::warn!("cannot emit status: {e}");
                    }
                }
            });

            let (layout_tx, _) = tokio::sync::watch::channel(Arc::new(profile));
            let editor_handle = app.handle().clone();
            let editor = EditorService::start(
                profiles,
                config.clone(),
                layout_tx.clone(),
                events_tx.clone(),
                Box::new(move |state| {
                    if let Err(e) = editor_handle.emit(EDITOR_EVENT, state) {
                        tracing::warn!("cannot emit the editor state: {e}");
                    }
                }),
            );
            // Button states. In test mode they come from a file, never from
            // the real microphone or player.
            let (state_tx, _) = tokio::sync::watch::channel(appearance::SystemState::default());
            match &test_mode {
                None => observe::start(&state_tx),
                Some(mode) if mode.system() => observe::start(&state_tx),
                Some(mode) => {
                    observe::start_from_file(mode.state_file(), &state_tx, mode.obs());
                }
            }
            // Profiles following the application in front (#39). Simulated
            // test mode reads it from a file.
            auto_profile::start(
                Arc::clone(&editor),
                events_tx.clone(),
                match &test_mode {
                    Some(mode) if !mode.system() => {
                        auto_profile::Source::File(mode.foreground_file())
                    }
                    _ => auto_profile::Source::System,
                },
            );
            let secrets = secrets::Secrets::load(config.clone());
            let dropped = secrets.keep_only(&secret_ids);
            if dropped > 0 {
                tracing::info!(
                    dropped,
                    "secret values no button refers to any more dropped"
                );
            }
            let apks = Arc::new(updates::tablet::Apks::new(config.root().join("updates")));
            // ETS2 / ATS (#93): never a real game in simulated test mode
            // (states from state.json, presses recorded).
            let simulated_mode = test_mode.as_ref().is_some_and(|m| !m.system());
            let mut trucks_setup = integrations::trucks::setup::Setup::new(
                config.clone(),
                !simulated_mode,
                apks.version().to_owned(),
                Arc::clone(&apks),
            );
            let mut running_integrations = integrations::Integrations::default();
            if !simulated_mode {
                let trucks = integrations::trucks::Trucks::start(
                    integrations::StatePublisher::new(integrations::trucks::ID, state_tx.clone()),
                    trucks_setup.folders(),
                );
                trucks_setup.set_trucks(Arc::clone(&trucks));
                let mut connected = trucks.connected();
                let trucks_handle = app.handle().clone();
                // Logged at DEBUG: on Windows the card once missed the
                // end of a connection (Windows test plan 38.6).
                tauri::async_runtime::spawn(async move {
                    while connected.changed().await.is_ok() {
                        let game = connected.borrow().as_ref().map(|c| c.game);
                        match trucks_handle.emit(TRUCKS_EVENT, ()) {
                            Ok(()) => tracing::debug!(?game, "trucks event sent to the window"),
                            Err(e) => tracing::warn!(?game, "cannot emit the trucks event: {e}"),
                        }
                    }
                });
                running_integrations.add(trucks);
            }
            // Discord (#92): never the real one in simulated test mode
            // (states from state.json, presses recorded); the card still
            // saves its settings there.
            let discord = {
                use integrations::discord;
                let save_config = config.clone();
                let discord = discord::Discord::start(
                    config.load_or_init(discord::DiscordSettings::default),
                    integrations::StatePublisher::new(discord::ID, state_tx.clone()),
                    Arc::new(discord::oauth::Discord {
                        http: updates::client(),
                    }),
                    (!simulated_mode).then(|| -> discord::Connect {
                        Arc::new(|| Box::pin(discord::ipc::connect()))
                    }),
                    Box::new(move |settings: &discord::DiscordSettings| {
                        if let Err(e) = save_config.save(settings) {
                            tracing::error!("cannot save the Discord settings: {e}");
                        }
                    }),
                );
                let mut status = discord.status();
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    while status.changed().await.is_ok() {
                        let now = status.borrow_and_update().clone();
                        tracing::debug!(?now, "discord event sent to the window");
                        let _ = handle.emit(DISCORD_EVENT, ());
                    }
                });
                if !simulated_mode {
                    running_integrations
                        .add(Arc::clone(&discord) as Arc<dyn integrations::Integration>);
                }
                discord
            };
            // F1 25 (#40): never listens in simulated test mode (states
            // from state.json); the card still saves its settings there.
            let f1 = {
                use integrations::f1;
                let save_config = config.clone();
                let f1 = f1::F1::start(
                    config.load_or_init(f1::F1Settings::default),
                    integrations::StatePublisher::new(f1::ID, state_tx.clone()),
                    locale::texts(),
                    !simulated_mode,
                    Box::new(move |settings: &f1::F1Settings| {
                        if let Err(e) = save_config.save(settings) {
                            tracing::error!("cannot save the F1 settings: {e}");
                        }
                    }),
                );
                let mut status = f1.status();
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    while status.changed().await.is_ok() {
                        let _ = handle.emit(F1_EVENT, ());
                    }
                });
                f1
            };
            let ctx = Arc::new(ServerContext {
                server_name,
                server_id: identity.server_id,
                layout: layout_tx,
                state: state_tx,
                tablet_settings: tokio::sync::watch::channel(preferences.screensaver.payload()).0,
                executor: OnceLock::new(),
                integrations: Arc::new(running_integrations),
                auth: Arc::clone(&auth),
                events: events_tx.clone(),
                limits: Limits::default(),
                next_connection_id: AtomicU64::new(1),
                handshaking: AtomicUsize::new(0),
                pairing: AtomicUsize::new(0),
                running: Mutex::default(),
                holds: Arc::default(),
                secrets: Arc::new(secrets),
                command_approvals: Arc::new(command_action::Approvals::load(config.clone())),
                simulated: test_mode.as_ref().is_some_and(|m| !m.system()),
                obs: OnceLock::new(),
                sessions: Mutex::default(),
                // Only the adb server may open USB connections (SECURITY.md),
                // except in simulated test mode: fake-tablet and the e2e
                // tests connect directly, and adb is not used there.
                usb_peers: if test_mode.as_ref().is_some_and(|m| !m.system()) {
                    server::UsbPeers::Any
                } else {
                    server::UsbPeers::AdbServer {
                        port: adb::Config::new(0).server_port,
                    }
                },
                screens: screen::Screens::default(),
                screen_source: screen::factory(
                    &config,
                    test_mode.as_ref().is_some_and(|m| !m.system()),
                ),
                screen_consents: screen::consent::Consents::load(config.clone()),
            });
            let _ = events_tx.send(ServerEvent::ScreenDevices(ctx.screen_consents.devices()));
            // Second screen: whether this PC can show one, looked up once in
            // the background (the first GStreamer scan takes a moment), so
            // the library has it ready; logged.
            if let Some(source) = ctx.screen_source.clone() {
                std::thread::spawn(move || {
                    // Windows logs its own, with the card and the encoders
                    // found (`screen::windows`).
                    #[cfg(not(windows))]
                    tracing::info!(encoders = ?(source.encoders)(), "second screen encoders");
                    let support = (source.support)();
                    match support.unavailable {
                        None => tracing::info!(
                            source = source.name,
                            mirror = support.mirror,
                            encoders = ?(source.encoders)(),
                            "second screen available"
                        ),
                        Some(reason) => tracing::warn!(
                            ?reason,
                            packages = ?support.packages,
                            "second screen unavailable"
                        ),
                    }
                });
            }
            // OBS: real in normal and system test modes (and with
            // PADBOARD_TEST_OBS); otherwise its state comes from state.json.
            if test_mode.as_ref().is_none_or(TestMode::obs) {
                let settings: obs::ObsSettings = config.load_or_init(obs::ObsSettings::default);
                let client = obs::Obs::start(settings, ctx.state.clone());
                let status_handle = app.handle().clone();
                let mut status = client.status();
                let mut system = ctx.state.subscribe();
                // The editor reads the status and the scene and input
                // lists (`get_obs`) on this event: sent when the status
                // changes, and when the lists do (they arrive after
                // `Connected`, and follow OBS while connected).
                tauri::async_runtime::spawn(async move {
                    let mut names = system.borrow_and_update().obs_names();
                    let _ = status_handle.emit(OBS_EVENT, status.borrow_and_update().clone());
                    loop {
                        tokio::select! {
                            changed = status.changed() => if changed.is_err() { break },
                            changed = system.changed() => {
                                if changed.is_err() { break }
                                let current = system.borrow_and_update().obs_names();
                                if current == names { continue }
                                names = current;
                            }
                        }
                        let _ = status_handle.emit(OBS_EVENT, status.borrow_and_update().clone());
                    }
                });
                let _ = ctx.obs.set(client);
            }

            // Creating the executor may block (the uinput device needs time to
            // settle), so it is done off the main thread; presses arriving
            // before get an "unavailable" error.
            let executor_ctx = Arc::clone(&ctx);
            let recorder = test_mode
                .as_ref()
                .filter(|mode| !mode.system())
                .map(TestMode::executor);
            let simulated = recorder.is_some();
            tauri::async_runtime::spawn(async move {
                let create = move || match recorder {
                    Some(recorder) => {
                        Box::new(recorder) as Box<dyn padboard_actions::ActionExecutor>
                    }
                    None => padboard_actions::platform_executor(),
                };
                match tokio::task::spawn_blocking(create).await {
                    Ok(executor) => {
                        let executor: Arc<dyn padboard_actions::ActionExecutor> = if simulated {
                            Arc::from(executor) // records held integration actions too
                        } else {
                            // Held integration actions go to the integrations.
                            Arc::new(integrations::Routed {
                                inner: Arc::from(executor),
                                integrations: Arc::clone(&executor_ctx.integrations),
                            })
                        };
                        let _ = executor_ctx.executor.set(executor);
                    }
                    Err(e) => tracing::error!("cannot create the action executor: {e}"),
                }
            });

            let usb_ctx = Arc::clone(&ctx);
            let usb_addr = settings.usb_addr();
            tauri::async_runtime::spawn(async move {
                server::run(usb_addr, Transport::Usb, None, usb_ctx).await;
            });

            let wifi = Wifi::new(
                Arc::clone(&ctx),
                settings.wifi_addr(),
                tls.map(|t| t.acceptor),
            );
            wifi.exclude_interfaces(&interfaces.virtual_names);
            wifi.set_running(wifi_enabled);

            // USB: follow devices and forward the USB port to the tablets.
            let (adb_path, adb_chosen) = tokio::sync::watch::channel(preferences.adb_path.clone());
            let (adb_hold, adb_held) = tokio::sync::watch::channel(false);
            let usb_events = events_tx.clone();
            // Test mode leaves USB devices alone, except on the real system.
            let adb_allowed = test_mode.as_ref().is_none_or(TestMode::system);
            if adb_allowed {
                tauri::async_runtime::spawn(adb::run(
                    adb::Config::new(settings.usb_port),
                    adb::Process,
                    adb_chosen,
                    adb_held,
                    adb_refresh_rx,
                    move |status| {
                        let _ = usb_events.send(ServerEvent::Usb(status));
                    },
                ));
            }

            // Interfaces change (Wi-Fi reconnects, Docker starts): refresh the
            // addresses shown and keep new virtual interfaces out of mDNS.
            let scan_events = events_tx.clone();
            let scan_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut last = interfaces;
                let mut tick = tokio::time::interval(std::time::Duration::from_secs(10));
                tick.tick().await;
                loop {
                    tick.tick().await;
                    let fresh = tauri::async_runtime::spawn_blocking(netif::scan)
                        .await
                        .unwrap_or_default();
                    if fresh == last {
                        continue;
                    }
                    if let Some(backend) = scan_handle.try_state::<Backend>() {
                        backend.wifi.exclude_interfaces(&fresh.virtual_names);
                    }
                    let _ = scan_events.send(ServerEvent::LanAddresses(fresh.addresses.clone()));
                    last = fresh;
                }
            });

            let updates_handle = app.handle().clone();
            let updates = updates::Updates::new(
                preferences.updates,
                test_mode.is_some(),
                config.root(),
                // The installer goes where the user finds it; in test mode,
                // into the test directory (never the real Downloads).
                match &test_mode {
                    Some(_) => config.root().join("downloads"),
                    None => app
                        .path()
                        .download_dir()
                        .unwrap_or_else(|_| config.root().join("updates")),
                },
                Box::new(move |view| {
                    if let Err(e) = updates_handle.emit(UPDATES_EVENT, view) {
                        tracing::warn!("cannot emit the updates: {e}");
                    }
                }),
            );
            tauri::async_runtime::spawn(updates.clone().run());

            if let Some(chosen) = autostart.at_launch(preferences.autostart) {
                preferences.autostart = Some(chosen);
                if let Err(e) = config.save(&preferences) {
                    tracing::warn!("cannot save the start with the session choice: {e}");
                }
            }
            app.manage(Backend {
                config,
                settings: settings.clone(),
                preferences: Mutex::new(preferences),
                auth,
                wifi,
                events: events_tx,
                adb_path,
                adb_hold,
                editor,
                server: Arc::clone(&ctx),
                adb_allowed,
                adb_refresh,
                kiosk_busy: Mutex::default(),
                autostart,
                updates,
                apks,
                usb_updating: Mutex::default(),
                trucks: Arc::new(trucks_setup),
                discord,
                f1,
            });

            // Quitting from a signal (session logout, Ctrl+C in a terminal)
            // goes through RunEvent::Exit, so pending edits are saved.
            let exit_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                termination().await;
                tracing::info!("termination requested, exiting");
                exit_handle.exit(0);
            });

            // The e2e tests close the window from the page, which takes the
            // same path as the user closing it (WebDriver kills the process).
            if test_mode.is_some() {
                app.add_capability(
                    tauri::ipc::CapabilityBuilder::new("e2e-close")
                        .window("main")
                        .permission("core:window:allow-close")
                        .permission("core:window:allow-destroy"),
                )?;
            }

            if let Some(window) = app.get_webview_window("main") {
                window.set_title(if test_mode.is_some() {
                    "Padboard (mode test)"
                } else {
                    "Padboard"
                })?;
                // The window is created hidden: started with the session, it
                // stays in the tray (if there is one to reopen it from).
                if start_hidden && tray::available() {
                    tracing::info!("started hidden in the tray");
                } else {
                    window.show()?;
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing hides the window in the tray, where the app keeps
            // serving the tablets; explained the first time. Without a tray
            // host (Linux), or without our icon (test mode), closing quits:
            // nothing could show the window again.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
                && tray::available()
            {
                api.prevent_close();
                let hint_shown = window.try_state::<Backend>().is_none_or(|backend| {
                    backend
                        .preferences
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .close_hint_shown
                });
                if hint_shown {
                    tracing::info!("window hidden in the tray");
                    let _ = window.hide();
                } else {
                    let _ = window.emit(tray::CLOSE_TO_TRAY_EVENT, ());
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building the Tauri application")
        .run(|app, event| {
            // Edits not saved yet (debounce) must not be lost.
            if let tauri::RunEvent::Exit = event {
                if let Some(backend) = app.try_state::<Backend>() {
                    backend.editor.flush();
                    // A key held from a tablet never stays down.
                    if let Some(executor) = backend.server.executor.get()
                        && backend.server.holds.up_all(executor.as_ref())
                    {
                        tracing::info!("held keys released on exit");
                    }
                }
                // The extended screen is never left attached.
                #[cfg(windows)]
                vdd::windows::extended::detach_on_exit();
                tracing::info!("exited");
            }
        });
}

/// Logs to `path` (started afresh), for a process that is not the app:
/// the elevated Padboard (`vdd::elevated`).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn log_to(path: &Path) {
    init_tracing(None);
    LOG.open(path);
}

/// Logs to stderr and to a file: `<test dir>/app.log` in test mode (appended
/// to at each launch), else `padboard.log` in the config directory, started
/// afresh at each launch, the previous launch's log kept as `padboard.log.1`
/// (on Windows the app has no console, so the file is the only log; a launch
/// after a problem must not erase it). The latter is opened by
/// [`DeferredLog::open`] once single instance is settled.
fn init_tracing(test_mode: Option<&TestMode>) {
    use tracing_subscriber::layer::SubscriberExt as _;
    use tracing_subscriber::util::SubscriberInitExt as _;
    use tracing_subscriber::{EnvFilter, fmt};
    let filter = EnvFilter::try_from_env("PADBOARD_LOG").unwrap_or_else(|_| {
        EnvFilter::new("info,padboard_desktop_lib=debug,padboard_actions=debug")
    });
    let file = match test_mode {
        Some(mode) => std::fs::create_dir_all(mode.dir()).ok().and_then(|()| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(mode.log_file())
                .ok()
        }),
        None => None,
    };
    let to_file = file.map(|f| fmt::layer().with_ansi(false).with_writer(Mutex::new(f)));
    let deferred = test_mode
        .is_none()
        .then(|| fmt::layer().with_ansi(false).with_writer(|| &LOG));
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_writer(std::io::stderr))
        .with(to_file)
        .with(deferred)
        .try_init();
}

/// The normal mode's log file.
static LOG: DeferredLog = DeferredLog(Mutex::new(LogTarget::Pending(Vec::new())));

/// A log file opened late: a second launch reaches the single instance
/// check after logging its first lines, and must not truncate the running
/// instance's log. Lines logged before [`DeferredLog::open`] are kept in
/// memory (bounded) and written first.
struct DeferredLog(Mutex<LogTarget>);

enum LogTarget {
    Pending(Vec<u8>),
    File(std::fs::File),
    Off,
}

/// Lines kept before the file is opened (startup logs only a few).
const PENDING_LOG_MAX: usize = 64 * 1024;

impl DeferredLog {
    /// Keeps the previous log as `<name>.1`, creates the file and writes the
    /// lines logged so far.
    fn open(&self, path: &Path) {
        let mut target = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let LogTarget::Pending(pending) = &*target else {
            return;
        };
        if let Err(e) = keep_previous_log(path) {
            eprintln!("cannot keep the previous {}: {e}", path.display());
        }
        *target = match std::fs::File::create(path) {
            Ok(mut file) => {
                use std::io::Write as _;
                let _ = file.write_all(pending);
                LogTarget::File(file)
            }
            Err(e) => {
                eprintln!("cannot create {}: {e}", path.display());
                LogTarget::Off
            }
        };
    }
}

/// Renames `path` to `<path>.1`, replacing an older one (nothing to do on a
/// first launch).
fn keep_previous_log(path: &Path) -> std::io::Result<()> {
    let mut previous = path.as_os_str().to_owned();
    previous.push(".1");
    match std::fs::rename(path, previous) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

impl std::io::Write for &DeferredLog {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match &mut *self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            LogTarget::Pending(pending) => {
                if pending.len() + buf.len() <= PENDING_LOG_MAX {
                    pending.extend_from_slice(buf);
                }
                Ok(buf.len())
            }
            LogTarget::File(file) => std::io::Write::write(file, buf),
            LogTarget::Off => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match &mut *self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            LogTarget::File(file) => std::io::Write::flush(file),
            _ => Ok(()),
        }
    }
}

/// Resolves on SIGTERM, SIGINT or SIGHUP (Ctrl+C / Ctrl+Break on Windows).
async fn termination() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let kinds = [
            SignalKind::terminate(),
            SignalKind::interrupt(),
            SignalKind::hangup(),
        ];
        let mut signals: Vec<_> = kinds.into_iter().filter_map(|k| signal(k).ok()).collect();
        if signals.is_empty() {
            return std::future::pending().await;
        }
        let waits = signals.iter_mut().map(|s| Box::pin(s.recv()));
        futures_util::future::select_all(waits).await;
    }
    #[cfg(not(unix))]
    {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Hostname, shown in the tablet's top bar.
fn server_name() -> String {
    let name = gethostname::gethostname().to_string_lossy().into_owned();
    if name.is_empty() {
        "Padboard".to_owned()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_previous_log_is_kept_once() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("padboard.log");
        let previous = dir.path().join("padboard.log.1");
        // First launch: nothing to keep.
        keep_previous_log(&log).unwrap();
        assert!(!previous.exists());
        std::fs::write(&log, "launch 1").unwrap();
        keep_previous_log(&log).unwrap();
        assert!(!log.exists());
        assert_eq!(std::fs::read_to_string(&previous).unwrap(), "launch 1");
        // Only the last launch before this one is kept.
        std::fs::write(&log, "launch 2").unwrap();
        keep_previous_log(&log).unwrap();
        assert_eq!(std::fs::read_to_string(&previous).unwrap(), "launch 2");
    }
}
