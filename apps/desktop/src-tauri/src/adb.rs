//! USB: follows Android devices through the `adb` server and runs
//! `adb reverse tcp:47321 tcp:PORT` on each device where Padboard is installed,
//! at every (re)plug. The tablet then reaches the USB port at `127.0.0.1`.
//!
//! - `adb` comes from the setting chosen in the UI, else `PATH`, else the
//!   Android SDK (`ANDROID_HOME`, `ANDROID_SDK_ROOT`, default SDK folders),
//!   else the copy downloaded by "Installer adb" on Windows
//!   ([`crate::platform_tools`]).
//! - Devices are tracked with the adb server protocol (`host:track-devices` on
//!   `127.0.0.1:5037`): it pushes the device list on every change, without
//!   polling. One-shot commands (`pm path`, `reverse`, `getprop`) run the
//!   `adb` executable.
//! - Devices without Padboard (e.g. a phone plugged for development) are left
//!   alone; they are checked again every few seconds in case Padboard gets
//!   installed.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::time::{sleep, timeout};

const PACKAGE: &str = "io.github.hugoambiehl.padboard";
const DEFAULT_SERVER_PORT: u16 = 5037;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
/// `adb install` copies and installs the APK: longer.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(180);
const RECHECK_EVERY: Duration = Duration::from_secs(5);
const RETRY_MIN: Duration = Duration::from_secs(1);
const RETRY_MAX: Duration = Duration::from_secs(10);
/// No adb server answering: wait this long and ask again before starting
/// one, in case another tool (Android Studio) is starting it right now (two
/// servers starting together: the second aborts, and the system may report
/// it as a crash).
const START_GRACE: Duration = Duration::from_secs(1);
/// Asking a server its version: a loopback connection is accepted at once
/// when it runs. Without one, Windows takes about 2 s to give up on a
/// closed local port (Linux answers at once): no need to wait that long.
const PROBE_CONNECT: Duration = Duration::from_millis(500);
/// The server restarting this often means another program keeps stopping it.
const RESTARTS_WINDOW: Duration = Duration::from_secs(60);
const RESTARTS_FREQUENT: usize = 3;
/// Bounds the size of a device list message (4 hex digits allow 64 KiB).
const MAX_MESSAGE: usize = 0xffff;

// ─── UI state ────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsbStatus {
    pub adb: AdbState,
    pub devices: Vec<UsbDevice>,
    /// The adb server stopped [`RESTARTS_FREQUENT`] times within
    /// [`RESTARTS_WINDOW`]: another program keeps stopping it.
    pub server_unstable: bool,
    /// adb's location was chosen in the settings (whatever its state):
    /// the card offers the automatic search back.
    pub adb_chosen: bool,
}

impl Default for UsbStatus {
    fn default() -> Self {
        Self {
            adb: AdbState::Searching,
            devices: Vec::new(),
            server_unstable: false,
            adb_chosen: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum AdbState {
    Searching,
    /// Not found; `chosen` is the path set in the UI if it is the one missing.
    #[serde(rename_all = "camelCase")]
    Missing {
        chosen: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Ready {
        path: String,
        version: Option<String>,
    },
    /// Found but its server cannot be reached; retried automatically.
    #[serde(rename_all = "camelCase")]
    Error {
        path: String,
        detail: String,
    },
    /// The running adb server speaks another version than this `adb`
    /// (another adb on the PC started it). Each would stop the other's
    /// server on every command, cutting USB: Padboard leaves it alone and
    /// asks to use one adb everywhere. Checked again periodically.
    #[serde(rename_all = "camelCase")]
    Conflict {
        path: String,
        /// The server version of `path` ("1.0.41" → 41).
        client: u32,
        /// The running server's.
        server: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsbDevice {
    pub serial: String,
    pub model: Option<String>,
    pub state: DeviceState,
    /// Kiosk mode, read with `dpm list-owners` once Padboard is found.
    pub kiosk: KioskState,
    /// The installed Padboard's version, read with `dumpsys package`.
    pub app: Option<AppVersion>,
}

/// An installed app's version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppVersion {
    pub name: Option<String>,
    pub code: u32,
}

/// Why the tablet could not be updated over USB. Codes, translated by the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum UsbUpdateError {
    #[error("adb is not used in test mode")]
    TestMode,
    #[error("adb not found")]
    NoAdb,
    #[error("this tablet is already being updated")]
    Busy,
    /// The APK of this PC's version is not available.
    #[error("{error}")]
    Apk {
        error: crate::updates::tablet::ApkError,
    },
    /// Padboard is not installed (the tablet is set up by hand the first time).
    #[error("Padboard is not installed on the tablet")]
    NoPadboard,
    /// The installed version is this one or newer: nothing to do (and never
    /// a downgrade).
    #[error("the tablet already has this version or a newer one")]
    NotNewer,
    /// The installed app is signed with another key (a debug build): it must
    /// be uninstalled by hand first (its data is lost).
    #[error("the installed app is signed with another key")]
    SignatureMismatch,
    #[error("not enough space on the tablet")]
    Storage,
    #[error("{detail}")]
    Failed { detail: String },
}

/// Who owns the device (kiosk mode is Padboard being the device owner).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum KioskState {
    /// Not read (Padboard missing, device not ready, or `dpm` failed).
    Unknown,
    Off,
    /// Padboard is the device owner.
    On,
    /// Another app is the device owner: kiosk mode is impossible.
    OtherOwner {
        owner: String,
    },
}

/// Why kiosk mode could not be turned on. Codes, translated by the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum KioskError {
    #[error("adb is not used in test mode")]
    TestMode,
    #[error("adb not found")]
    NoAdb,
    #[error("kiosk mode is already being turned on for this device")]
    Busy,
    #[error("another app is the device owner: {owner}")]
    OtherOwner { owner: String },
    #[error("the tablet has accounts")]
    Accounts,
    #[error("the tablet has several users")]
    Users,
    #[error("{detail}")]
    Failed { detail: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum DeviceState {
    /// USB debugging not yet allowed on the device.
    Unauthorized,
    /// Linux: the udev rules do not let this user open the device.
    NoPermission,
    Offline,
    /// Looking for Padboard / setting up the redirection.
    Checking,
    /// Padboard is not installed: nothing done.
    NoPadboard,
    /// `adb reverse` is active: the tablet can connect.
    Ready,
    Failed {
        detail: String,
    },
    /// Any other adb state (`recovery`, `bootloader`…).
    Other {
        adb_state: String,
    },
}

// ─── adb executable ──────────────────────────────────────────────────────

fn executable_name() -> &'static str {
    if cfg!(windows) { "adb.exe" } else { "adb" }
}

/// Where to find `adb`: the chosen path, else `PATH`, else the SDK folders,
/// else the downloaded Platform-Tools (Windows).
#[must_use]
pub fn locate(chosen: Option<&Path>) -> Option<PathBuf> {
    if let Some(chosen) = chosen {
        return chosen.is_file().then(|| chosen.to_path_buf());
    }
    let name = executable_name();
    let from_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .map(|dir| dir.join(name));
    let sdk_roots = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .chain(default_sdk_root());
    let from_sdk = sdk_roots.map(|root| root.join("platform-tools").join(name));
    from_path
        .chain(from_sdk)
        .chain(crate::platform_tools::installed_adb())
        .find(|p| p.is_file())
}

fn default_sdk_root() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Android").join("Sdk"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Android/sdk"))
    } else {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Android/Sdk"))
    }
}

/// Runs one-shot `adb` commands. Abstracted for the tests.
pub trait Runner: Send + Sync + 'static {
    /// `adb <args>`; `Ok(stdout)` on exit code 0, `Err(details)` otherwise.
    fn run(
        &self,
        adb: &Path,
        args: Vec<String>,
    ) -> impl Future<Output = Result<String, String>> + Send;
}

/// The real `adb` executable.
#[derive(Debug, Clone, Copy)]
pub struct Process;

impl Runner for Process {
    async fn run(&self, adb: &Path, args: Vec<String>) -> Result<String, String> {
        let mut command = tokio::process::Command::new(adb);
        command
            .args(&args)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true);
        // No console window flashing for each command on Windows.
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let limit = if args.iter().any(|a| a == "install") {
            INSTALL_TIMEOUT
        } else {
            COMMAND_TIMEOUT
        };
        let output = match timeout(limit, command.output()).await {
            Ok(Ok(output)) => output,
            Ok(Err(e)) => return Err(e.to_string()),
            Err(_) => return Err(format!("adb {} timed out", args.join(" "))),
        };
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        if output.status.success() {
            Ok(stdout)
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(format!("{} {}", stderr.trim(), stdout.trim())
                .trim()
                .to_owned())
        }
    }
}

/// `adb -s <serial> shell <command>` (arguments split on spaces).
fn shell_args(serial: &str, command: &str) -> Vec<String> {
    let mut args = vec!["-s".to_owned(), serial.to_owned(), "shell".to_owned()];
    args.extend(command.split(' ').map(str::to_owned));
    args
}

/// Reads the device owner with `dpm list-owners`. Android 7.0 has no such
/// command (it prints its usage and "Error: unknown command 'list-owners'",
/// and adb still reports a success): the owner is then read from
/// `dumpsys device_policy`.
pub async fn kiosk_state<R: Runner>(runner: &R, adb: &Path, serial: &str) -> KioskState {
    let out = match runner.run(adb, shell_args(serial, "dpm list-owners")).await {
        Ok(out) if !out.contains("unknown command") => return parse_owners(&out),
        Ok(_) => {
            runner
                .run(adb, shell_args(serial, "dumpsys device_policy"))
                .await
        }
        Err(e) => Err(e),
    };
    match out {
        Ok(out) => parse_device_policy(&out),
        Err(e) => {
            tracing::info!(serial, error = %e, "cannot read the device owner");
            KioskState::Unknown
        }
    }
}

/// `User  0: admin=<package>/<class>,DeviceOwner,…` lines → the device owner.
fn parse_owners(out: &str) -> KioskState {
    let owner = out.lines().find_map(|line| {
        let (_, admin) = line.split_once("admin=")?;
        let mut parts = admin.split(',');
        let component = parts.next()?.trim();
        parts
            .any(|flag| flag.trim() == "DeviceOwner")
            .then(|| component.split('/').next().unwrap_or(component).to_owned())
    });
    match owner {
        None => KioskState::Off,
        Some(package) if package == PACKAGE => KioskState::On,
        Some(owner) => KioskState::OtherOwner { owner },
    }
}

/// `dumpsys device_policy` (Android 7.0: no `dpm list-owners`) → the device
/// owner, from its `Device Owner:` section (`package=<package>`). No section:
/// no owner. A section without a package: unknown, never guessed.
fn parse_device_policy(out: &str) -> KioskState {
    let mut lines = out
        .lines()
        .skip_while(|line| !line.trim_start().starts_with("Device Owner:"));
    if lines.next().is_none() {
        return KioskState::Off;
    }
    let package = lines
        .take_while(|line| !line.trim().is_empty())
        .find_map(|line| line.trim().strip_prefix("package="))
        .map(str::trim);
    match package {
        None | Some("") => KioskState::Unknown,
        Some(package) if package == PACKAGE => KioskState::On,
        Some(owner) => KioskState::OtherOwner {
            owner: owner.to_owned(),
        },
    }
}

/// The message of the Java exception printed by a failed `dpm` command,
/// instead of its whole stack trace.
fn exception_message(output: &str) -> String {
    output
        .lines()
        .find_map(|line| {
            let line = line.trim();
            let (class, message) = line.split_once(": ")?;
            (class.contains("Exception") && !class.contains(' ')).then(|| message.trim().to_owned())
        })
        .unwrap_or_else(|| output.lines().next().unwrap_or_default().trim().to_owned())
}

/// Puts the tablet `serial` in kiosk mode: Padboard becomes its device owner
/// (refused by Android if the tablet has accounts or another owner), then is
/// brought to the front, where it locks itself. Already the owner: nothing
/// to set, the rest still runs (success).
///
/// The Android 12L taskbar of LineageOS stays drawn over an app in lock task
/// mode, without reporting any inset: it is turned off too (LineageOS
/// setting, ignored elsewhere; the plain navigation bar replaces it).
///
/// # Errors
/// Why Android refused, as a code the UI translates.
pub async fn enable_kiosk<R: Runner>(
    runner: &R,
    adb: &Path,
    serial: &str,
) -> Result<(), KioskError> {
    match kiosk_state(runner, adb, serial).await {
        KioskState::OtherOwner { owner } => return Err(KioskError::OtherOwner { owner }),
        KioskState::On => tracing::info!(serial, "Padboard is already the device owner"),
        KioskState::Off | KioskState::Unknown => {
            let set = runner
                .run(
                    adb,
                    shell_args(
                        serial,
                        &format!("dpm set-device-owner {PACKAGE}/.kiosk.KioskAdmin"),
                    ),
                )
                .await;
            if let Err(output) = set {
                tracing::warn!(serial, output = output.trim(), "set-device-owner refused");
                // Set in the meantime (a second click, another PC): ask who owns it now.
                match kiosk_state(runner, adb, serial).await {
                    KioskState::On => {}
                    KioskState::OtherOwner { owner } => {
                        return Err(KioskError::OtherOwner { owner });
                    }
                    KioskState::Off | KioskState::Unknown => return Err(refusal(&output)),
                }
            }
            tracing::info!(serial, "kiosk mode enabled");
        }
    }
    let taskbar = runner
        .run(
            adb,
            shell_args(
                serial,
                "content insert --uri content://lineagesettings/system --bind name:s:enable_taskbar --bind value:s:0",
            ),
        )
        .await;
    if let Err(e) = taskbar {
        tracing::info!(serial, error = %e, "taskbar setting not applied (not LineageOS?)");
    }
    runner
        .run(
            adb,
            shell_args(serial, &format!("am start -n {PACKAGE}/.MainActivity")),
        )
        .await
        .map(drop)
        .map_err(|output| KioskError::Failed {
            detail: exception_message(&output),
        })
}

fn refusal(output: &str) -> KioskError {
    let message = exception_message(output);
    if message.contains("accounts") {
        KioskError::Accounts
    } else if message.contains("several users") {
        KioskError::Users
    } else {
        KioskError::Failed { detail: message }
    }
}

/// The installed Padboard's version (`None`: not installed or unreadable).
pub async fn app_version<R: Runner>(runner: &R, adb: &Path, serial: &str) -> Option<AppVersion> {
    let out = runner
        .run(
            adb,
            shell_args(serial, &format!("dumpsys package {PACKAGE}")),
        )
        .await
        .ok()?;
    parse_app_version(&out)
}

/// `versionCode=10099 minSdk=26 targetSdk=36` and `versionName=0.1.0`
/// lines of `dumpsys package` (the first package section).
fn parse_app_version(out: &str) -> Option<AppVersion> {
    let field = |key: &str| {
        out.split_whitespace()
            .find_map(|word| word.strip_prefix(key))
            .map(str::to_owned)
    };
    let code = field("versionCode=")?.parse().ok()?;
    Some(AppVersion {
        name: field("versionName="),
        code,
    })
}

/// Installs `apk` (version `code`) over the Padboard of the tablet `serial`,
/// keeping its data (`adb install -r`, never `-d`: Android refuses a lower
/// version, and an APK signed with another key). In kiosk mode the app
/// comes back in front by itself (`KioskUpdated`).
///
/// # Errors
/// Why it was not installed.
pub async fn install_update<R: Runner>(
    runner: &R,
    adb: &Path,
    serial: &str,
    apk: &Path,
    code: u32,
) -> Result<(), UsbUpdateError> {
    let installed = app_version(runner, adb, serial)
        .await
        .ok_or(UsbUpdateError::NoPadboard)?;
    if installed.code >= code {
        return Err(UsbUpdateError::NotNewer);
    }
    let args = vec![
        "-s".to_owned(),
        serial.to_owned(),
        "install".to_owned(),
        "-r".to_owned(),
        apk.display().to_string(),
    ];
    match runner.run(adb, args).await {
        Ok(out) if !out.contains("Failure") => {
            tracing::info!(
                serial,
                from = installed.code,
                to = code,
                "tablet updated over USB"
            );
            Ok(())
        }
        Ok(out) | Err(out) => {
            tracing::warn!(serial, output = out.trim(), "adb install failed");
            Err(install_refusal(&out))
        }
    }
}

/// `Failure [INSTALL_FAILED_…: details]` → a code.
fn install_refusal(output: &str) -> UsbUpdateError {
    if output.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE") {
        UsbUpdateError::SignatureMismatch
    } else if output.contains("INSTALL_FAILED_VERSION_DOWNGRADE") {
        UsbUpdateError::NotNewer
    } else if output.contains("INSTALL_FAILED_INSUFFICIENT_STORAGE") {
        UsbUpdateError::Storage
    } else {
        let detail = output
            .lines()
            .find(|l| l.contains("Failure") || l.contains("failed"))
            .unwrap_or_else(|| output.lines().next().unwrap_or_default())
            .trim()
            .to_owned();
        UsbUpdateError::Failed { detail }
    }
}

// ─── adb server protocol ─────────────────────────────────────────────────

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("adb server refused the request: {0}")]
    Refused(String),
    #[error("malformed answer from the adb server")]
    Malformed,
}

/// Opens `host:track-devices`; the server then pushes the device list.
async fn track_devices(port: u16) -> Result<TcpStream, ProtocolError> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
    let request = "host:track-devices";
    stream
        .write_all(format!("{:04x}{request}", request.len()).as_bytes())
        .await?;
    let mut status = [0u8; 4];
    stream.read_exact(&mut status).await?;
    match &status {
        b"OKAY" => Ok(stream),
        b"FAIL" => Err(ProtocolError::Refused(read_message(&mut stream).await?)),
        _ => Err(ProtocolError::Malformed),
    }
}

/// The running server's version (`host:version`: 4 hex digits, e.g.
/// `0029` for 41). Does not start a server.
async fn server_version(port: u16) -> Result<u32, ProtocolError> {
    let mut stream = timeout(PROBE_CONNECT, TcpStream::connect(("127.0.0.1", port)))
        .await
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))??;
    let request = "host:version";
    stream
        .write_all(format!("{:04x}{request}", request.len()).as_bytes())
        .await?;
    let mut status = [0u8; 4];
    stream.read_exact(&mut status).await?;
    match &status {
        b"OKAY" => {
            let version = read_message(&mut stream).await?;
            u32::from_str_radix(version.trim(), 16).map_err(|_| ProtocolError::Malformed)
        }
        b"FAIL" => Err(ProtocolError::Refused(read_message(&mut stream).await?)),
        _ => Err(ProtocolError::Malformed),
    }
}

/// The server version of an `adb` from its `adb version` output
/// ("Android Debug Bridge version 1.0.41" → 41).
fn client_version(output: &str) -> Option<u32> {
    output
        .lines()
        .next()?
        .split_whitespace()
        .last()?
        .strip_prefix("1.0.")?
        .parse()
        .ok()
}

/// When the adb server stopped after working (another program stopping it).
#[derive(Debug, Default)]
struct Restarts(std::collections::VecDeque<tokio::time::Instant>);

impl Restarts {
    fn record(&mut self, now: tokio::time::Instant) {
        self.0.push_back(now);
        while self
            .0
            .front()
            .is_some_and(|t| now.duration_since(*t) > RESTARTS_WINDOW)
        {
            self.0.pop_front();
        }
    }

    fn frequent(&self, now: tokio::time::Instant) -> bool {
        self.0
            .iter()
            .filter(|t| now.duration_since(**t) <= RESTARTS_WINDOW)
            .count()
            >= RESTARTS_FREQUENT
    }
}

/// One length-prefixed message (4 hex digits, then the payload).
async fn read_message(stream: &mut TcpStream) -> Result<String, ProtocolError> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).await?;
    let len = std::str::from_utf8(&len)
        .ok()
        .and_then(|l| usize::from_str_radix(l, 16).ok())
        .filter(|l| *l <= MAX_MESSAGE)
        .ok_or(ProtocolError::Malformed)?;
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload).await?;
    String::from_utf8(payload).map_err(|_| ProtocolError::Malformed)
}

/// `serial<TAB>state` lines → `(serial, state)`.
fn parse_devices(list: &str) -> Vec<(String, String)> {
    list.lines()
        .filter_map(|line| {
            let (serial, state) = line.split_once('\t')?;
            let serial = serial.trim();
            (!serial.is_empty()).then(|| (serial.to_owned(), state.trim().to_owned()))
        })
        .collect()
}

fn state_of(adb_state: &str) -> DeviceState {
    match adb_state {
        "device" => DeviceState::Checking,
        "unauthorized" | "authorizing" => DeviceState::Unauthorized,
        "offline" | "connecting" => DeviceState::Offline,
        s if s.starts_with("no permissions") => DeviceState::NoPermission,
        other => DeviceState::Other {
            adb_state: other.to_owned(),
        },
    }
}

// ─── Tracker ─────────────────────────────────────────────────────────────

/// What the tracker needs.
#[derive(Debug, Clone)]
pub struct Config {
    /// Port to forward (the USB port of the server).
    pub usb_port: u16,
    /// Port of the adb server (`ANDROID_ADB_SERVER_PORT`, default 5037).
    pub server_port: u16,
}

impl Config {
    #[must_use]
    pub fn new(usb_port: u16) -> Self {
        let server_port = std::env::var("ANDROID_ADB_SERVER_PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(DEFAULT_SERVER_PORT);
        Self {
            usb_port,
            server_port,
        }
    }
}

/// Result of setting a device up.
struct Setup {
    serial: String,
    model: Option<String>,
    state: DeviceState,
    kiosk: KioskState,
    app: Option<AppVersion>,
}

/// Runs forever: finds `adb`, tracks devices, sets them up. Restarts when the
/// chosen path changes. `report` receives the full status on every change.
/// A message on `refresh` checks the ready devices again (kiosk mode
/// turned on or off). While `hold` is true ("Supprimer adb" is removing
/// the downloaded copy), the session is dropped and no `adb` command is
/// started: it would start a server from the copy being removed (#35).
pub async fn run<R: Runner + Clone>(
    config: Config,
    runner: R,
    mut chosen: watch::Receiver<Option<PathBuf>>,
    mut hold: watch::Receiver<bool>,
    mut refresh: mpsc::UnboundedReceiver<()>,
    report: impl Fn(UsbStatus) + Send + 'static,
) {
    let mut retry = RETRY_MIN;
    let mut restarts = Restarts::default();
    loop {
        if *hold.borrow_and_update() {
            tracing::info!("adb on hold: no command until the removal is over");
            if hold.wait_for(|held| !held).await.is_err() {
                return; // the app is shutting down
            }
            tracing::info!("adb hold released");
            retry = RETRY_MIN;
            continue;
        }
        let path = chosen.borrow_and_update().clone();
        let unstable = restarts.frequent(tokio::time::Instant::now());
        let outcome = tokio::select! {
            outcome = session(&config, &runner, path.as_deref(), unstable, &mut refresh, &report) => outcome,
            changed = chosen.changed() => {
                if changed.is_err() {
                    return; // the app is shutting down
                }
                retry = RETRY_MIN;
                continue;
            }
            // A closed sender (tests) disables this branch.
            Ok(()) = hold.changed() => continue,
        };
        match outcome {
            // Tracked until the server went away: reconnect quickly.
            Ok(()) => {
                retry = RETRY_MIN;
                restarts.record(tokio::time::Instant::now());
                if restarts.frequent(tokio::time::Instant::now()) {
                    tracing::warn!("the adb server keeps stopping: another program stops it");
                }
            }
            Err(()) => retry = (retry * 2).min(RETRY_MAX),
        }
        tokio::select! {
            () = sleep(retry) => {}
            changed = chosen.changed() => {
                if changed.is_err() {
                    return;
                }
                retry = RETRY_MIN;
            }
            Ok(()) = hold.changed() => {}
        }
    }
}

/// One tracking session. `Ok` when the adb server closed the stream after
/// working, `Err` when it could not be used at all.
async fn session<R: Runner + Clone>(
    config: &Config,
    runner: &R,
    chosen: Option<&Path>,
    server_unstable: bool,
    refresh: &mut mpsc::UnboundedReceiver<()>,
    report: &impl Fn(UsbStatus),
) -> Result<(), ()> {
    let mut status = UsbStatus {
        server_unstable,
        adb_chosen: chosen.is_some(),
        ..UsbStatus::default()
    };
    let Some(adb) = locate(chosen) else {
        status.adb = AdbState::Missing {
            chosen: chosen.map(|p| p.display().to_string()),
        };
        report(status);
        return Err(());
    };
    let path = adb.display().to_string();
    let version_output = runner.run(&adb, vec!["version".into()]).await.ok();
    let client = version_output.as_deref().and_then(client_version);
    // A running server is used as is; one of another version is left alone
    // (any command of this adb would stop it). None: wait a moment (another
    // tool may be starting one), then start it.
    let mut running = server_version(config.server_port).await.ok();
    if running.is_none() {
        sleep(START_GRACE).await;
        running = server_version(config.server_port).await.ok();
    }
    match (running, client) {
        (Some(server), Some(client)) if server != client => {
            tracing::warn!(adb = %path, client, server, "the running adb server is another version: left alone");
            status.adb = AdbState::Conflict {
                path,
                client,
                server,
            };
            report(status);
            return Err(());
        }
        (Some(_), _) => {}
        (None, _) => {
            if let Err(detail) = runner.run(&adb, vec!["start-server".into()]).await {
                tracing::warn!("adb start-server failed: {detail}");
            }
        }
    }
    let stream = match track_devices(config.server_port).await {
        Ok(stream) => stream,
        Err(e) => {
            tracing::warn!("cannot reach the adb server: {e}");
            status.adb = AdbState::Error {
                path,
                detail: e.to_string(),
            };
            report(status);
            return Err(());
        }
    };
    let version = version_output.and_then(|out| out.lines().next().map(|l| l.trim().to_owned()));
    status.adb = AdbState::Ready {
        path: path.clone(),
        version,
    };
    tracing::info!(adb = %path, "tracking USB devices");
    report(status.clone());

    // Reading is not cancel-safe (a message may arrive in several parts), so
    // it runs in its own task instead of inside the select! below.
    let (lists_tx, mut lists) = mpsc::unbounded_channel::<String>();
    let reader = tokio::spawn(async move {
        let mut stream = stream;
        while let Ok(list) = read_message(&mut stream).await {
            if lists_tx.send(list).is_err() {
                break;
            }
        }
    });
    let _abort_reader = AbortOnDrop(reader);

    let mut devices: BTreeMap<String, UsbDevice> = BTreeMap::new();
    let (setups_tx, mut setups) = mpsc::unbounded_channel::<Setup>();
    let mut recheck = tokio::time::interval(RECHECK_EVERY);
    recheck.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            message = lists.recv() => {
                let Some(list) = message else {
                    tracing::info!("the adb server closed the device stream");
                    status.devices.clear();
                    status.adb = AdbState::Error { path, detail: "adb server stopped".into() };
                    report(status);
                    return Ok(());
                };
                let seen = parse_devices(&list);
                devices.retain(|serial, _| seen.iter().any(|(s, _)| s == serial));
                for (serial, adb_state) in seen {
                    let state = state_of(&adb_state);
                    let previous = devices.get(&serial).map(|d| d.state.clone());
                    // A ready (or checked) device stays as is while adb says "device".
                    let unchanged = state == DeviceState::Checking
                        && previous.as_ref().is_some_and(|p| {
                            !matches!(p, DeviceState::Unauthorized | DeviceState::Offline | DeviceState::NoPermission | DeviceState::Other { .. })
                        });
                    if unchanged {
                        continue;
                    }
                    if state == DeviceState::Checking {
                        spawn_setup(&adb, runner, config.usb_port, &serial, &setups_tx);
                    }
                    let model = devices.get(&serial).and_then(|d| d.model.clone());
                    devices.insert(serial.clone(), UsbDevice { serial, model, state, kiosk: KioskState::Unknown, app: None });
                }
            }
            Some(setup) = setups.recv() => {
                let Some(device) = devices.get_mut(&setup.serial) else { continue };
                if device.state == setup.state && device.model == setup.model && device.kiosk == setup.kiosk && device.app == setup.app {
                    continue;
                }
                match &setup.state {
                    DeviceState::Ready => tracing::info!(serial = %setup.serial, port = config.usb_port, "adb reverse active"),
                    DeviceState::Failed { detail } => tracing::warn!(serial = %setup.serial, "adb setup failed: {detail}"),
                    _ => {}
                }
                device.state = setup.state;
                device.model = setup.model.or(device.model.take());
                device.kiosk = setup.kiosk;
                device.app = setup.app;
            }
            Some(()) = refresh.recv() => {
                for device in devices.values().filter(|d| d.state == DeviceState::Ready) {
                    spawn_setup(&adb, runner, config.usb_port, &device.serial, &setups_tx);
                }
                continue;
            }
            _ = recheck.tick() => {
                for device in devices.values().filter(|d| {
                    matches!(d.state, DeviceState::NoPadboard | DeviceState::Failed { .. })
                }) {
                    spawn_setup(&adb, runner, config.usb_port, &device.serial, &setups_tx);
                }
                continue;
            }
        }
        let fresh: Vec<UsbDevice> = devices.values().cloned().collect();
        if fresh != status.devices {
            status.devices = fresh;
            report(status.clone());
        }
    }
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn spawn_setup<R: Runner + Clone>(
    adb: &Path,
    runner: &R,
    usb_port: u16,
    serial: &str,
    results: &mpsc::UnboundedSender<Setup>,
) {
    let adb = adb.to_path_buf();
    let runner = runner.clone();
    let serial = serial.to_owned();
    let results = results.clone();
    tokio::spawn(async move {
        let (model, state, kiosk) = setup(&adb, &runner, usb_port, &serial).await;
        let app = if matches!(state, DeviceState::Ready | DeviceState::Failed { .. }) {
            app_version(&runner, &adb, &serial).await
        } else {
            None
        };
        let _ = results.send(Setup {
            serial,
            model,
            state,
            kiosk,
            app,
        });
    });
}

/// Checks that Padboard is installed, then forwards the USB port and reads
/// the kiosk mode. The tablet always connects to its own port
/// [`padboard_protocol::USB_PORT`]; `usb_port` is the PC side.
async fn setup<R: Runner>(
    adb: &Path,
    runner: &R,
    usb_port: u16,
    serial: &str,
) -> (Option<String>, DeviceState, KioskState) {
    let on_device = |args: &[&str]| -> Vec<String> {
        ["-s", serial]
            .iter()
            .chain(args)
            .map(|s| (*s).to_owned())
            .collect()
    };
    let model = runner
        .run(adb, on_device(&["shell", "getprop", "ro.product.model"]))
        .await
        .ok()
        .map(|m| m.trim().to_owned())
        .filter(|m| !m.is_empty());
    let installed = match runner
        .run(adb, on_device(&["shell", "pm", "path", PACKAGE]))
        .await
    {
        // `pm path` prints "package:/data/app/…" when installed, nothing otherwise
        // (and exits with 1 on recent Android versions).
        Ok(out) => out.contains("package:"),
        Err(_) => false,
    };
    if !installed {
        return (model, DeviceState::NoPadboard, KioskState::Unknown);
    }
    let device_port = format!("tcp:{}", padboard_protocol::USB_PORT);
    let port = format!("tcp:{usb_port}");
    match runner
        .run(adb, on_device(&["reverse", &device_port, &port]))
        .await
    {
        Ok(_) => (
            model,
            DeviceState::Ready,
            kiosk_state(runner, adb, serial).await,
        ),
        Err(detail) => (model, DeviceState::Failed { detail }, KioskState::Unknown),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tokio::net::TcpListener;

    use super::*;

    #[test]
    fn parses_device_lists() {
        assert_eq!(parse_devices(""), []);
        assert_eq!(
            parse_devices("R52M1234\tdevice\nemulator-5554\toffline\n"),
            [
                ("R52M1234".to_owned(), "device".to_owned()),
                ("emulator-5554".to_owned(), "offline".to_owned())
            ]
        );
        assert_eq!(parse_devices("garbage\n\tdevice\n"), []);
    }

    #[test]
    fn maps_adb_states() {
        assert_eq!(state_of("device"), DeviceState::Checking);
        assert_eq!(state_of("unauthorized"), DeviceState::Unauthorized);
        assert_eq!(state_of("offline"), DeviceState::Offline);
        assert_eq!(
            state_of("no permissions (missing udev rules? user is in the plugdev group)"),
            DeviceState::NoPermission
        );
        assert_eq!(
            state_of("recovery"),
            DeviceState::Other {
                adb_state: "recovery".into()
            }
        );
    }

    #[test]
    fn a_chosen_path_must_exist() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("adb");
        assert_eq!(locate(Some(&missing)), None);
        std::fs::write(&missing, "").unwrap();
        assert_eq!(locate(Some(&missing)), Some(missing));
    }

    /// What the real `dpm set-device-owner` prints when an owner is set.
    const ALREADY_SET: &str = "Exception occurred while executing 'set-device-owner':
java.lang.IllegalStateException: Trying to set the device owner, but device owner is already set.
\tat com.android.server.devicepolicy.DevicePolicyManagerService.enforceCanSetDeviceOwnerLocked(DevicePolicyManagerService.java:9520)
\tat android.os.Binder.execTransact(Binder.java:1143)";

    /// What `dpm list-owners` prints on Android 7.0 (API 24 emulator).
    const DPM_USAGE_7: &str = "usage: dpm [subcommand] [options]
usage: dpm set-device-owner [ --user <USER_ID> | current *EXPERIMENTAL* ] [ --name <NAME> ] <COMPONENT>

dpm set-device-owner: Sets the given component as active admin, and its package as device owner.

Error: unknown command 'list-owners'
";

    /// `dumpsys device_policy` on Android 7.0 without a device owner (excerpt).
    const DEVICE_POLICY_7: &str = "Current Device Policy Manager state:

  Enabled Device Admins (User 0, provisioningState: 0):
";

    /// `dumpsys device_policy` on Android 7.0 with `component` as the
    /// device owner (as seen on the API 24 emulator).
    fn device_policy_7(component: &str) -> String {
        let (package, class) = component.split_once('/').unwrap();
        let class = class
            .strip_prefix('.')
            .map_or_else(|| class.to_owned(), |c| format!("{package}.{c}"));
        format!(
            "Current Device Policy Manager state:\n  Device Owner: \n    admin=ComponentInfo{{{package}/{class}}}\n    name=\n    package={package}\n    User ID: 0\n\n  Enabled Device Admins (User 0, provisioningState: 3):\n    {package}/{class}:\n      uid=10079\n"
        )
    }

    fn owners_output(component: &str) -> String {
        format!("1 owner:\nUser  0: admin={component},DeviceOwner,Affiliated\n")
    }

    /// Fake `adb` executable: Padboard is installed on the serials listed;
    /// `dpm` keeps one device owner per serial, like Android.
    #[derive(Clone, Default)]
    struct FakeRunner {
        installed: Arc<Mutex<Vec<String>>>,
        calls: Arc<Mutex<Vec<String>>>,
        /// Device owner component per serial.
        owners: Arc<Mutex<std::collections::HashMap<String, String>>>,
        /// Serials with an account (set-device-owner refused).
        accounts: Arc<Mutex<Vec<String>>>,
        /// `list-owners` calls answered "no owners" whatever the truth
        /// (the owner was set in the meantime).
        stale_lists: Arc<Mutex<u32>>,
        /// Serials on Android 7.0: no `dpm list-owners`, the owner is in
        /// `dumpsys device_policy`.
        android_7: Arc<Mutex<Vec<String>>>,
        /// The installed Padboard's `versionCode`.
        version_code: Arc<Mutex<u32>>,
        /// What `adb install` prints.
        install_answer: Arc<Mutex<String>>,
    }

    impl FakeRunner {
        fn owner(&self, serial: &str) -> Option<String> {
            self.owners.lock().unwrap().get(serial).cloned()
        }

        fn calls_matching(&self, part: &str) -> usize {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|c| c.contains(part))
                .count()
        }
    }

    impl Runner for FakeRunner {
        async fn run(&self, _adb: &Path, args: Vec<String>) -> Result<String, String> {
            let line = args.join(" ");
            self.calls.lock().unwrap().push(line.clone());
            match args.as_slice() {
                [s, serial, rest @ ..] if s == "-s" => match rest
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .as_slice()
                {
                    ["shell", "getprop", "ro.product.model"] => Ok("SM-T580\n".into()),
                    ["shell", "pm", "path", _] => {
                        if self.installed.lock().unwrap().contains(serial) {
                            Ok("package:/data/app/base.apk\n".into())
                        } else {
                            Err(String::new())
                        }
                    }
                    ["reverse", _, _] => Ok(String::new()),
                    ["shell", "dpm", "list-owners"]
                        if self.android_7.lock().unwrap().contains(serial) =>
                    {
                        Ok(DPM_USAGE_7.into())
                    }
                    ["shell", "dumpsys", "device_policy"] => Ok(self
                        .owner(serial)
                        .map_or_else(|| DEVICE_POLICY_7.into(), |c| device_policy_7(&c))),
                    ["shell", "dpm", "list-owners"] => {
                        let mut stale = self.stale_lists.lock().unwrap();
                        if *stale > 0 {
                            *stale -= 1;
                            return Ok("no owners\n".into());
                        }
                        Ok(self
                            .owner(serial)
                            .map_or_else(|| "no owners\n".into(), |c| owners_output(&c)))
                    }
                    ["shell", "dpm", "set-device-owner", component] => {
                        if self.owner(serial).is_some() {
                            Err(ALREADY_SET.into())
                        } else if self.accounts.lock().unwrap().contains(serial) {
                            Err("Exception occurred while executing 'set-device-owner':\njava.lang.IllegalStateException: Not allowed to set the device owner because there are already some accounts on the device\n\tat x.y(Z.java:1)".into())
                        } else {
                            self.owners
                                .lock()
                                .unwrap()
                                .insert(serial.clone(), (*component).to_owned());
                            Ok("Success: Device owner set to package ComponentInfo{…}\n".into())
                        }
                    }
                    ["shell", "am", "start", "-n", _] => Ok(String::new()),
                    ["shell", "content", "insert", ..] => Ok(String::new()),
                    ["shell", "dumpsys", "package", _] => {
                        if self.installed.lock().unwrap().contains(serial) {
                            let code = *self.version_code.lock().unwrap();
                            Ok(format!(
                                "Packages:\n  Package [io.github.hugoambiehl.padboard] (1a2b):\n    versionCode={code} minSdk=26 targetSdk=36\n    versionName=0.1.0\n"
                            ))
                        } else {
                            Ok("Unable to find package".into())
                        }
                    }
                    ["install", "-r", _] => {
                        let answer = self.install_answer.lock().unwrap().clone();
                        if answer.contains("Success") {
                            *self.version_code.lock().unwrap() = 30_099;
                            Ok(answer)
                        } else {
                            Err(answer)
                        }
                    }
                    _ => Err(format!("unexpected {line}")),
                },
                _ => Ok("Android Debug Bridge version 1.0.41\n".into()),
            }
        }
    }

    const OWNER: &str = "io.github.hugoambiehl.padboard/.kiosk.KioskAdmin";

    #[test]
    fn reads_the_installed_version() {
        let out = "Packages:\n  Package [io.github.hugoambiehl.padboard] (1a2b):\n    userId=10123\n    versionCode=10099 minSdk=26 targetSdk=36\n    versionName=0.1.0\n";
        assert_eq!(
            parse_app_version(out),
            Some(AppVersion {
                name: Some("0.1.0".into()),
                code: 10_099
            })
        );
        assert_eq!(parse_app_version("Unable to find package"), None);
    }

    fn update_runner(code: u32, answer: &str) -> FakeRunner {
        let runner = FakeRunner::default();
        runner.installed.lock().unwrap().push("tab".into());
        *runner.version_code.lock().unwrap() = code;
        *runner.install_answer.lock().unwrap() = answer.into();
        runner
    }

    #[tokio::test]
    async fn an_older_tablet_is_updated_with_adb_install() {
        let runner = update_runner(10_099, "Performing Streamed Install\nSuccess\n");
        let apk = Path::new("/cache dir/padboard-0.3.0.apk");
        install_update(&runner, Path::new("adb"), "tab", apk, 30_099)
            .await
            .unwrap();
        assert_eq!(
            runner.calls_matching("-s tab install -r /cache dir/padboard-0.3.0.apk"),
            1
        );
        assert_eq!(runner.calls_matching(" -d"), 0, "never a downgrade");
    }

    #[tokio::test]
    async fn usb_updates_are_refused_when_they_must_be() {
        let adb = Path::new("adb");
        let apk = Path::new("padboard.apk");
        // Same or newer version: nothing run.
        let runner = update_runner(30_099, "Success");
        assert_eq!(
            install_update(&runner, adb, "tab", apk, 30_099).await,
            Err(UsbUpdateError::NotNewer)
        );
        assert_eq!(runner.calls_matching("install"), 0);
        // Not installed.
        let runner = FakeRunner::default();
        assert_eq!(
            install_update(&runner, adb, "tab", apk, 30_099).await,
            Err(UsbUpdateError::NoPadboard)
        );
        // Android's refusals.
        for (answer, error) in [
            (
                "adb: failed to install padboard.apk: Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: Package io.github.hugoambiehl.padboard signatures do not match previously installed version; ignoring!]",
                UsbUpdateError::SignatureMismatch,
            ),
            (
                "adb: failed to install padboard.apk: Failure [INSTALL_FAILED_VERSION_DOWNGRADE]",
                UsbUpdateError::NotNewer,
            ),
            (
                "adb: failed to install padboard.apk: Failure [INSTALL_FAILED_INSUFFICIENT_STORAGE]",
                UsbUpdateError::Storage,
            ),
            (
                "adb: failed to install padboard.apk: Failure [INSTALL_PARSE_FAILED_NO_CERTIFICATES]",
                UsbUpdateError::Failed {
                    detail: "adb: failed to install padboard.apk: Failure [INSTALL_PARSE_FAILED_NO_CERTIFICATES]".into(),
                },
            ),
        ] {
            let runner = update_runner(10_099, answer);
            assert_eq!(install_update(&runner, adb, "tab", apk, 30_099).await, Err(error));
        }
    }

    #[test]
    fn reads_the_device_owner() {
        assert_eq!(parse_owners("no owners\n"), KioskState::Off);
        assert_eq!(parse_owners(&owners_output(OWNER)), KioskState::On);
        assert_eq!(
            parse_owners(&owners_output("com.example.mdm/.Admin")),
            KioskState::OtherOwner {
                owner: "com.example.mdm".into()
            }
        );
        // A profile owner is not a device owner.
        assert_eq!(
            parse_owners("1 owner:\nUser 10: admin=com.example.work/.Admin,ProfileOwner\n"),
            KioskState::Off
        );
    }

    #[test]
    fn reads_the_device_owner_on_android_7() {
        assert_eq!(parse_device_policy(DEVICE_POLICY_7), KioskState::Off);
        assert_eq!(parse_device_policy(&device_policy_7(OWNER)), KioskState::On);
        assert_eq!(
            parse_device_policy(&device_policy_7("com.example.mdm/.Admin")),
            KioskState::OtherOwner {
                owner: "com.example.mdm".into()
            }
        );
        // A section without its package is not guessed.
        assert_eq!(
            parse_device_policy("  Device Owner: \n    name=\n\n"),
            KioskState::Unknown
        );
    }

    #[tokio::test]
    async fn kiosk_mode_on_android_7() {
        let runner = FakeRunner::default();
        runner.android_7.lock().unwrap().push("TABLET".into());
        assert_eq!(
            kiosk_state(&runner, Path::new("adb"), "TABLET").await,
            KioskState::Off,
            "no owner yet, although list-owners is missing"
        );
        enable_kiosk(&runner, Path::new("adb"), "TABLET")
            .await
            .unwrap();
        assert_eq!(runner.calls_matching("set-device-owner"), 1);
        assert_eq!(
            kiosk_state(&runner, Path::new("adb"), "TABLET").await,
            KioskState::On
        );
        assert_eq!(runner.calls_matching("dumpsys device_policy"), 3);
    }

    #[test]
    fn keeps_only_the_message_of_a_java_exception() {
        assert_eq!(
            exception_message(ALREADY_SET),
            "Trying to set the device owner, but device owner is already set."
        );
        assert_eq!(
            exception_message("error: device offline\n"),
            "error: device offline"
        );
    }

    #[tokio::test]
    async fn kiosk_mode_sets_the_device_owner_then_brings_the_app_up() {
        let runner = FakeRunner::default();
        enable_kiosk(&runner, Path::new("adb"), "TABLET")
            .await
            .unwrap();
        assert_eq!(
            *runner.calls.lock().unwrap(),
            [
                "-s TABLET shell dpm list-owners",
                "-s TABLET shell dpm set-device-owner io.github.hugoambiehl.padboard/.kiosk.KioskAdmin",
                "-s TABLET shell content insert --uri content://lineagesettings/system --bind name:s:enable_taskbar --bind value:s:0",
                "-s TABLET shell am start -n io.github.hugoambiehl.padboard/.MainActivity",
            ]
        );
        assert_eq!(
            kiosk_state(&runner, Path::new("adb"), "TABLET").await,
            KioskState::On
        );
    }

    #[tokio::test]
    async fn kiosk_mode_already_on_is_a_success() {
        let runner = FakeRunner::default();
        runner
            .owners
            .lock()
            .unwrap()
            .insert("TABLET".into(), OWNER.into());
        enable_kiosk(&runner, Path::new("adb"), "TABLET")
            .await
            .unwrap();
        assert_eq!(
            runner.calls_matching("set-device-owner"),
            0,
            "nothing to set"
        );
        assert_eq!(
            runner.calls_matching("am start"),
            1,
            "the app is still brought up"
        );

        // Set between the check and the command (a second click, another PC).
        let runner = FakeRunner::default();
        runner
            .owners
            .lock()
            .unwrap()
            .insert("TABLET".into(), OWNER.into());
        *runner.stale_lists.lock().unwrap() = 1;
        enable_kiosk(&runner, Path::new("adb"), "TABLET")
            .await
            .unwrap();
        assert_eq!(runner.calls_matching("set-device-owner"), 1);
        assert_eq!(runner.calls_matching("am start"), 1);
    }

    #[tokio::test]
    async fn kiosk_mode_refusals_are_explained() {
        let runner = FakeRunner::default();
        runner
            .owners
            .lock()
            .unwrap()
            .insert("MDM".into(), "com.example.mdm/.Admin".into());
        assert_eq!(
            enable_kiosk(&runner, Path::new("adb"), "MDM").await,
            Err(KioskError::OtherOwner {
                owner: "com.example.mdm".into()
            })
        );
        assert_eq!(runner.calls_matching("set-device-owner"), 0);

        // Another owner appearing between the check and the command.
        let runner = FakeRunner::default();
        runner
            .owners
            .lock()
            .unwrap()
            .insert("MDM".into(), "com.example.mdm/.Admin".into());
        *runner.stale_lists.lock().unwrap() = 1;
        assert_eq!(
            enable_kiosk(&runner, Path::new("adb"), "MDM").await,
            Err(KioskError::OtherOwner {
                owner: "com.example.mdm".into()
            })
        );

        let runner = FakeRunner::default();
        runner.accounts.lock().unwrap().push("ACCOUNTS".into());
        assert_eq!(
            enable_kiosk(&runner, Path::new("adb"), "ACCOUNTS").await,
            Err(KioskError::Accounts)
        );
        assert_eq!(
            runner.calls_matching("am start"),
            0,
            "nothing more after a refusal"
        );
    }

    #[test]
    fn kiosk_errors_are_codes_for_the_ui() {
        assert_eq!(
            serde_json::to_value(KioskError::OtherOwner {
                owner: "com.example.mdm".into()
            })
            .unwrap(),
            serde_json::json!({ "code": "otherOwner", "owner": "com.example.mdm" })
        );
        assert_eq!(
            serde_json::to_value(KioskError::Accounts).unwrap(),
            serde_json::json!({ "code": "accounts" })
        );
        assert_eq!(
            serde_json::to_value(KioskState::On).unwrap(),
            serde_json::json!({ "state": "on" })
        );
    }

    /// Fake adb server (version 41): answers `host:version`, and
    /// `host:track-devices` once, then pushes the lists sent on the
    /// returned channel.
    async fn fake_server() -> (u16, mpsc::UnboundedSender<String>) {
        fake_server_of_version(41).await
    }

    async fn fake_server_of_version(version: u32) -> (u16, mpsc::UnboundedSender<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            let mut rx = Some(rx);
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let mut len = [0u8; 4];
                if stream.read_exact(&mut len).await.is_err() {
                    continue;
                }
                let len = usize::from_str_radix(std::str::from_utf8(&len).unwrap(), 16).unwrap();
                let mut request = vec![0u8; len];
                stream.read_exact(&mut request).await.unwrap();
                match request.as_slice() {
                    b"host:version" => {
                        let answer = format!("OKAY0004{version:04x}");
                        let _ = stream.write_all(answer.as_bytes()).await;
                    }
                    b"host:track-devices" => {
                        let Some(mut rx) = rx.take() else { continue };
                        stream.write_all(b"OKAY").await.unwrap();
                        tokio::spawn(async move {
                            while let Some(list) = rx.recv().await {
                                let message = format!("{:04x}{list}", list.len());
                                if stream.write_all(message.as_bytes()).await.is_err() {
                                    return;
                                }
                            }
                        });
                    }
                    other => panic!("unexpected request {:?}", String::from_utf8_lossy(other)),
                }
            }
        });
        (port, tx)
    }

    async fn next_status(rx: &mut mpsc::UnboundedReceiver<UsbStatus>) -> UsbStatus {
        // Generous: on Windows, each connection to a closed port takes ~2 s.
        timeout(Duration::from_secs(15), rx.recv())
            .await
            .expect("no status")
            .unwrap()
    }

    /// Waits until a reported status satisfies `pred`.
    async fn wait_for(
        rx: &mut mpsc::UnboundedReceiver<UsbStatus>,
        pred: impl Fn(&UsbStatus) -> bool,
    ) -> UsbStatus {
        loop {
            let status = next_status(rx).await;
            if pred(&status) {
                return status;
            }
        }
    }

    fn device<'a>(status: &'a UsbStatus, serial: &str) -> Option<&'a UsbDevice> {
        status.devices.iter().find(|d| d.serial == serial)
    }

    #[tokio::test]
    async fn sets_up_tablets_with_padboard_and_leaves_other_devices_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let adb = tmp.path().join("adb");
        std::fs::write(&adb, "").unwrap();

        let (server_port, lists) = fake_server().await;
        let runner = FakeRunner::default();
        runner.installed.lock().unwrap().push("TABLET".into());
        let (_chosen_tx, chosen) = watch::channel(Some(adb));
        let (status_tx, mut statuses) = mpsc::unbounded_channel();
        tokio::spawn(run(
            Config {
                usb_port: 47321,
                server_port,
            },
            runner.clone(),
            chosen,
            watch::channel(false).1,
            mpsc::unbounded_channel().1,
            move |s| {
                let _ = status_tx.send(s);
            },
        ));

        let ready = wait_for(&mut statuses, |s| matches!(s.adb, AdbState::Ready { .. })).await;
        assert!(ready.devices.is_empty());

        lists
            .send("TABLET\tunauthorized\nPHONE\tdevice\n".into())
            .unwrap();
        let status = wait_for(&mut statuses, |s| {
            device(s, "PHONE").is_some_and(|d| d.state == DeviceState::NoPadboard)
        })
        .await;
        assert_eq!(
            device(&status, "TABLET").unwrap().state,
            DeviceState::Unauthorized
        );

        // The user allows USB debugging on the tablet.
        lists
            .send("TABLET\tdevice\nPHONE\tdevice\n".into())
            .unwrap();
        let status = wait_for(&mut statuses, |s| {
            device(s, "TABLET").is_some_and(|d| d.state == DeviceState::Ready)
        })
        .await;
        assert_eq!(
            device(&status, "TABLET").unwrap().model.as_deref(),
            Some("SM-T580")
        );

        let calls = runner.calls.lock().unwrap().clone();
        assert!(calls.contains(&"-s TABLET reverse tcp:47321 tcp:47321".to_owned()));
        assert!(!calls.iter().any(|c| c.starts_with("-s PHONE reverse")));

        // Unplugged.
        lists.send("PHONE\tdevice\n".into()).unwrap();
        wait_for(&mut statuses, |s| device(s, "TABLET").is_none()).await;
    }

    #[tokio::test]
    async fn no_adb_command_runs_while_on_hold() {
        let tmp = tempfile::tempdir().unwrap();
        let adb = tmp.path().join("adb");
        std::fs::write(&adb, "").unwrap();
        let (server_port, lists) = fake_server().await;
        let runner = FakeRunner::default();
        runner.installed.lock().unwrap().push("TABLET".into());
        let (_chosen_tx, chosen) = watch::channel(Some(adb));
        let (hold_tx, hold) = watch::channel(false);
        let (status_tx, mut statuses) = mpsc::unbounded_channel();
        tokio::spawn(run(
            Config {
                usb_port: 47321,
                server_port,
            },
            runner.clone(),
            chosen,
            hold,
            mpsc::unbounded_channel().1,
            move |s| {
                let _ = status_tx.send(s);
            },
        ));
        wait_for(&mut statuses, |s| matches!(s.adb, AdbState::Ready { .. })).await;
        assert_eq!(runner.calls_matching("version"), 1);

        // "Supprimer adb": the session is dropped, nothing starts again,
        // even past RETRY_MIN, and a tablet plugged meanwhile is not set up.
        hold_tx.send_replace(true);
        tokio::time::sleep(Duration::from_millis(100)).await;
        lists.send("TABLET\tdevice\n".into()).unwrap();
        tokio::time::sleep(RETRY_MIN + Duration::from_millis(500)).await;
        assert_eq!(runner.calls_matching("version"), 1);
        assert_eq!(runner.calls_matching("reverse"), 0);

        // Released: adb is looked for again at once.
        hold_tx.send_replace(false);
        timeout(Duration::from_secs(5), async {
            while runner.calls_matching("version") < 2 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("no new session after the hold");
    }

    #[tokio::test]
    async fn the_kiosk_state_is_read_on_detection_and_on_request() {
        let tmp = tempfile::tempdir().unwrap();
        let adb = tmp.path().join("adb");
        std::fs::write(&adb, "").unwrap();
        let (server_port, lists) = fake_server().await;
        let runner = FakeRunner::default();
        runner.installed.lock().unwrap().push("TABLET".into());
        let (_chosen_tx, chosen) = watch::channel(Some(adb.clone()));
        let (refresh, refresh_rx) = mpsc::unbounded_channel();
        let (status_tx, mut statuses) = mpsc::unbounded_channel();
        tokio::spawn(run(
            Config {
                usb_port: 50_000,
                server_port,
            },
            runner.clone(),
            chosen,
            watch::channel(false).1,
            refresh_rx,
            move |s| {
                let _ = status_tx.send(s);
            },
        ));
        lists.send("TABLET\tdevice\n".into()).unwrap();
        wait_for(&mut statuses, |s| {
            device(s, "TABLET")
                .is_some_and(|d| d.state == DeviceState::Ready && d.kiosk == KioskState::Off)
        })
        .await;
        // The tablet always dials its own port; the PC side may differ (test mode).
        assert_eq!(
            runner.calls_matching("-s TABLET reverse tcp:47321 tcp:50000"),
            1
        );

        enable_kiosk(&runner, &adb, "TABLET").await.unwrap();
        refresh.send(()).unwrap();
        wait_for(&mut statuses, |s| {
            device(s, "TABLET").is_some_and(|d| d.kiosk == KioskState::On)
        })
        .await;

        // Left from the tablet: the PC hears it (tablet:status) and asks again.
        runner.owners.lock().unwrap().clear();
        refresh.send(()).unwrap();
        wait_for(&mut statuses, |s| {
            device(s, "TABLET").is_some_and(|d| d.kiosk == KioskState::Off)
        })
        .await;
    }

    #[tokio::test]
    async fn replugging_sets_the_redirection_up_again() {
        let tmp = tempfile::tempdir().unwrap();
        let adb = tmp.path().join("adb");
        std::fs::write(&adb, "").unwrap();
        let (server_port, lists) = fake_server().await;
        let runner = FakeRunner::default();
        runner.installed.lock().unwrap().push("TABLET".into());
        let (_chosen_tx, chosen) = watch::channel(Some(adb));
        let (status_tx, mut statuses) = mpsc::unbounded_channel();
        tokio::spawn(run(
            Config {
                usb_port: 47321,
                server_port,
            },
            runner.clone(),
            chosen,
            watch::channel(false).1,
            mpsc::unbounded_channel().1,
            move |s| {
                let _ = status_tx.send(s);
            },
        ));
        let reverses = || {
            runner
                .calls
                .lock()
                .unwrap()
                .iter()
                .filter(|c| c.contains("reverse"))
                .count()
        };
        for round in 1..=2 {
            lists.send("TABLET\tdevice\n".into()).unwrap();
            wait_for(&mut statuses, |s| {
                device(s, "TABLET").is_some_and(|d| d.state == DeviceState::Ready)
            })
            .await;
            assert_eq!(reverses(), round);
            lists.send(String::new()).unwrap();
            wait_for(&mut statuses, |s| s.devices.is_empty()).await;
        }
    }

    #[tokio::test]
    async fn a_missing_adb_is_reported_and_a_new_path_is_picked_up() {
        let tmp = tempfile::tempdir().unwrap();
        let adb = tmp.path().join("adb");
        let (chosen_tx, chosen) = watch::channel(Some(adb.clone()));
        let (status_tx, mut statuses) = mpsc::unbounded_channel();
        let (server_port, _lists) = fake_server().await;
        tokio::spawn(run(
            Config {
                usb_port: 47321,
                server_port,
            },
            FakeRunner::default(),
            chosen,
            watch::channel(false).1,
            mpsc::unbounded_channel().1,
            move |s| {
                let _ = status_tx.send(s);
            },
        ));
        let status = next_status(&mut statuses).await;
        assert_eq!(
            status.adb,
            AdbState::Missing {
                chosen: Some(adb.display().to_string())
            }
        );
        assert!(status.adb_chosen);
        std::fs::write(&adb, "").unwrap();
        chosen_tx.send(Some(adb)).unwrap();
        // Found and in use: still chosen (the automatic search is offered).
        let ready = wait_for(&mut statuses, |s| matches!(s.adb, AdbState::Ready { .. })).await;
        assert!(ready.adb_chosen);
        chosen_tx.send(None).unwrap();
        wait_for(&mut statuses, |s| !s.adb_chosen).await;
    }

    #[tokio::test]
    async fn an_unreachable_server_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let adb = tmp.path().join("adb");
        std::fs::write(&adb, "").unwrap();
        // A port nobody listens on.
        let port = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let (_chosen_tx, chosen) = watch::channel(Some(adb));
        let (status_tx, mut statuses) = mpsc::unbounded_channel();
        tokio::spawn(run(
            Config {
                usb_port: 47321,
                server_port: port,
            },
            FakeRunner::default(),
            chosen,
            watch::channel(false).1,
            mpsc::unbounded_channel().1,
            move |s| {
                let _ = status_tx.send(s);
            },
        ));
        let status = next_status(&mut statuses).await;
        assert!(matches!(status.adb, AdbState::Error { .. }), "{status:?}");
    }

    #[test]
    fn reads_the_client_server_version() {
        assert_eq!(
            client_version("Android Debug Bridge version 1.0.41\nVersion 34.0.4-debian\n"),
            Some(41)
        );
        assert_eq!(
            client_version("Android Debug Bridge version 1.0.39\n"),
            Some(39)
        );
        assert_eq!(client_version("something else"), None);
        assert_eq!(client_version(""), None);
    }

    #[test]
    fn frequent_restarts_are_counted_within_a_minute() {
        let start = tokio::time::Instant::now();
        let mut restarts = Restarts::default();
        restarts.record(start);
        restarts.record(start + Duration::from_secs(10));
        assert!(!restarts.frequent(start + Duration::from_secs(10)));
        restarts.record(start + Duration::from_secs(20));
        assert!(restarts.frequent(start + Duration::from_secs(20)));
        // A minute later, the first ones no longer count.
        assert!(!restarts.frequent(start + Duration::from_secs(75)));
        restarts.record(start + Duration::from_secs(200));
        assert_eq!(restarts.0.len(), 1);
    }

    /// Another adb (another server version) runs the server: Padboard
    /// reports it and sends no command that would stop that server.
    #[tokio::test]
    async fn a_server_of_another_version_is_reported_and_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        let adb = tmp.path().join("adb");
        std::fs::write(&adb, "").unwrap();
        let (server_port, _lists) = fake_server_of_version(40).await;
        let runner = FakeRunner::default();
        let (_chosen_tx, chosen) = watch::channel(Some(adb.clone()));
        let (status_tx, mut statuses) = mpsc::unbounded_channel();
        tokio::spawn(run(
            Config {
                usb_port: 47321,
                server_port,
            },
            runner.clone(),
            chosen,
            watch::channel(false).1,
            mpsc::unbounded_channel().1,
            move |s| {
                let _ = status_tx.send(s);
            },
        ));
        let status = next_status(&mut statuses).await;
        assert_eq!(
            status.adb,
            AdbState::Conflict {
                path: adb.display().to_string(),
                client: 41,
                server: 40
            }
        );
        // Only `adb version` (which does not touch the server) was run.
        let calls = runner.calls.lock().unwrap().clone();
        assert!(calls.iter().all(|c| c == "version"), "{calls:?}");
    }

    /// A running server of the same version is used without start-server.
    #[tokio::test]
    async fn a_running_server_is_not_started_again() {
        let tmp = tempfile::tempdir().unwrap();
        let adb = tmp.path().join("adb");
        std::fs::write(&adb, "").unwrap();
        let (server_port, _lists) = fake_server().await;
        let runner = FakeRunner::default();
        let (_chosen_tx, chosen) = watch::channel(Some(adb));
        let (status_tx, mut statuses) = mpsc::unbounded_channel();
        tokio::spawn(run(
            Config {
                usb_port: 47321,
                server_port,
            },
            runner.clone(),
            chosen,
            watch::channel(false).1,
            mpsc::unbounded_channel().1,
            move |s| {
                let _ = status_tx.send(s);
            },
        ));
        wait_for(&mut statuses, |s| matches!(s.adb, AdbState::Ready { .. })).await;
        assert_eq!(runner.calls_matching("start-server"), 0);
    }
}
