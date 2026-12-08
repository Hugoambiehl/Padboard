//! The elevated Padboard (Windows): `padboard-desktop.exe
//! --install-display-driver` or `--remove-display-driver`, started once
//! with an administrator prompt ([`run_elevated`]), never with a path
//! from the command line, never as a task or a service.
//!
//! **Install**: downloads the pinned archive itself (nothing is taken
//! from the user's folders, which another program could swap), checks
//! its SHA-256 and every signature again, extracts it into
//! `%ProgramData%\Padboard\vdd\package`, reads the physical monitors'
//! modes, writes `vdd_settings.xml` (one monitor, 1728×1080 @ 60)
//! **before** the device exists, creates the root-enumerated device (or
//! reuses one left by a failed attempt: looked for in every class, a
//! device without a driver has none) and installs the driver on it
//! (SetupAPI, as devcon does: this Windows' `pnputil` cannot create a root
//! device, Windows test plan 25.1), then detaches the new monitor, saved,
//! and puts back any physical monitor Windows changed meanwhile (26.1:
//! the main monitor dropped from 179.96 to 143.98 Hz). A failure or a
//! cancelled « Sécurité de Windows » undoes it all (device, driver
//! package, `C:\VirtualDisplayDriver`), unless a VDD was there before.
//! **Remove**: detaches it, removes every `Root\MttVDD` device, deletes
//! the driver package (`SetupUninstallOEMInfW`, each once; one already
//! gone is no failure), VDD's non-present monitors,
//! `C:\VirtualDisplayDriver`, puts the physical monitors back as before,
//! and once done deletes its own folder in `%ProgramData%`.
//!
//! The answer: the exit code ([`Outcome`]) and `result.json` in
//! `%ProgramData%\Padboard\vdd` (readable by every account: the elevated
//! process may run under another account than the user's).

use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DEVNODE_STATUS_FLAGS, CM_Get_DevNode_Status, CM_PROB, CR_SUCCESS, DICD_GENERATE_ID,
    DICS_FLAG_GLOBAL, DIF_REGISTERDEVICE, DIF_REMOVE, DIGCF_ALLCLASSES, DIREG_DRV,
    GUID_DEVCLASS_DISPLAY, GUID_DEVCLASS_MONITOR, HDEVINFO, INSTALLFLAG_FORCE,
    SETUP_DI_GET_CLASS_DEVS_FLAGS, SP_DEVINFO_DATA, SPDRP_HARDWAREID, SUOI_FORCEDELETE,
    SetupDiCallClassInstaller, SetupDiCreateDeviceInfoList, SetupDiCreateDeviceInfoW,
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceRegistryPropertyW, SetupDiOpenDevRegKey, SetupDiSetDeviceRegistryPropertyW,
    SetupUninstallOEMInfW, UpdateDriverForPlugAndPlayDevicesW,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_AUTHENTICODE_PUBLISHER_NOT_TRUSTED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND,
    WAIT_OBJECT_0,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegGetValueW,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{BOOL, GUID, PCWSTR, w};

use super::windows::ccd;
use super::{Archive, HARDWARE_ID, LOG, MARKER, RESULT, VddError, settings};

/// How long Windows may take to settle the monitors' modes after a
/// device came or went, before they are compared with the ones before.
const SETTLE: Duration = Duration::from_secs(1);

pub const INSTALL_ARG: &str = "--install-display-driver";
pub const REMOVE_ARG: &str = "--remove-display-driver";

/// The elevated process's exit codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Outcome {
    Done = 0,
    Failed = 3,
}

/// What the elevated Padboard asks for, from its arguments.
#[must_use]
pub fn requested() -> Option<&'static str> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [a] if a == INSTALL_ARG => Some(INSTALL_ARG),
        [a] if a == REMOVE_ARG => Some(REMOVE_ARG),
        _ => None,
    }
}

/// The elevated process: does `what`, writes the result, returns the exit
/// code. Called from `run()` before anything else starts.
#[must_use]
pub fn main(what: &str) -> i32 {
    let Some(dir) = super::program_data_dir() else {
        return Outcome::Failed as i32;
    };
    let _ = std::fs::create_dir_all(&dir);
    crate::log_to(&dir.join(LOG));
    tracing::info!(
        what,
        version = super::VERSION,
        "elevated Padboard: virtual display driver"
    );
    let result = if what == INSTALL_ARG {
        install(&dir)
    } else {
        remove(&dir)
    };
    match &result {
        Ok(()) => tracing::info!(what, "elevated Padboard: done"),
        Err(e) => tracing::error!(what, "elevated Padboard: {e}"),
    }
    if result.is_ok() && what == REMOVE_ARG {
        // Nothing of the driver is left: neither is this folder (its log
        // included). The exit code is the answer.
        tracing::info!(dir = %dir.display(), "removing the elevated process's folder");
        let _ = std::fs::remove_dir_all(&dir);
        if let Some(parent) = dir.parent() {
            // Only if empty.
            let _ = std::fs::remove_dir(parent);
        }
        return Outcome::Done as i32;
    }
    let json = serde_json::to_string(&result.as_ref().err()).unwrap_or_default();
    let _ = std::fs::write(dir.join(RESULT), json);
    if result.is_ok() {
        Outcome::Done as i32
    } else {
        Outcome::Failed as i32
    }
}

fn install(dir: &Path) -> Result<(), VddError> {
    let failed = |detail: String| VddError::Install { detail };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| failed(e.to_string()))?;
    let http = crate::updates::client().ok_or_else(|| failed("no HTTP client".into()))?;
    let bytes = runtime.block_on(super::download(&http, &Archive::pinned()))?;
    // What was there before: a VDD with its driver is never undone.
    let existed = vdd_with_driver()?;
    let settings_existed = settings_dir().join(settings::FILE).is_file();
    tracing::info!(existed, settings_existed, "before the install");
    if let Err(e) = ccd::detach() {
        tracing::warn!("detaching before the install: {e}");
    }
    let before = ccd::snapshot("install")
        .inspect_err(|e| tracing::warn!("cannot read the monitors before the install: {e}"))
        .ok();
    let package = dir.join("package");
    let result = (|| {
        let inf = super::extract_checked(&bytes, &package, &super::verify_signature)?;
        write_settings()?;
        create_device(&inf)?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&package);
    if let Err(e) = result {
        if existed {
            tracing::warn!("install failed; a VDD was there before: left as it was");
        } else {
            undo_install(settings_existed);
        }
        if let Some(before) = &before {
            std::thread::sleep(SETTLE);
            ccd::restore_physical(before, "failed install");
        }
        return Err(e);
    }
    // The new monitor shows up within a few seconds; detached at once, so
    // it is attached only while the tablet shows it.
    for _ in 0..50 {
        match ccd::detach() {
            Ok(true) => break,
            Ok(false) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => {
                tracing::warn!("detaching the new monitor: {e}");
                break;
            }
        }
    }
    // Windows' own attach may have changed a physical monitor's mode.
    if let Some(before) = &before {
        std::thread::sleep(SETTLE);
        ccd::restore_physical(before, "install");
    }
    let marker = serde_json::json!({ "release": super::VERSION, "driver": super::DRIVER_VERSION });
    std::fs::write(dir.join(MARKER), marker.to_string()).map_err(|e| failed(e.to_string()))?;
    Ok(())
}

/// A failed or cancelled install leaves nothing: the devices it created
/// or found without a driver, the driver package if it got in the store,
/// and the settings folder unless it was there before.
fn undo_install(settings_existed: bool) {
    tracing::warn!("install failed: undoing it");
    match remove_devices_and_driver() {
        Ok(()) => tracing::info!("install undone"),
        Err(e) => tracing::error!("undoing the install: {e}"),
    }
    if !settings_existed {
        remove_settings_dir();
    }
}

/// `C:\VirtualDisplayDriver` (or where the driver reads its settings),
/// only when it holds VDD's settings.
fn remove_settings_dir() {
    let settings = settings_dir();
    if settings.join(settings::FILE).is_file() {
        match std::fs::remove_dir_all(&settings) {
            Ok(()) => tracing::info!(dir = %settings.display(), "VDD settings folder deleted"),
            Err(e) => {
                tracing::warn!(dir = %settings.display(), "cannot delete the VDD settings folder: {e}")
            }
        }
    }
}

/// The folder the driver reads its settings from.
fn settings_dir() -> PathBuf {
    let mut buffer = [0u16; 260];
    let mut size = u32::try_from(size_of_val(&buffer)).unwrap_or(0);
    let key: Vec<u16> = settings::REGISTRY_KEY.encode_utf16().chain([0]).collect();
    let value: Vec<u16> = settings::REGISTRY_VALUE.encode_utf16().chain([0]).collect();
    // SAFETY: the buffer and its size in bytes are valid for the call.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if r.is_ok() {
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        let path = String::from_utf16_lossy(&buffer[..len]);
        if !path.trim().is_empty() {
            return PathBuf::from(path.trim());
        }
    }
    PathBuf::from(settings::DEFAULT_DIR)
}

fn write_settings() -> Result<(), VddError> {
    let dir = settings_dir();
    let failed = |e: std::io::Error| VddError::Install {
        detail: format!("{}: {e}", dir.display()),
    };
    std::fs::create_dir_all(&dir).map_err(failed)?;
    std::fs::write(dir.join(settings::FILE), settings::xml()).map_err(failed)?;
    tracing::info!(dir = %dir.display(), "VDD settings written (1728x1080 @ 60)");
    Ok(())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn os_wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}

/// A device information set, destroyed when dropped.
struct DevInfo(HDEVINFO);

impl Drop for DevInfo {
    fn drop(&mut self) {
        // SAFETY: created by SetupAPI, destroyed once.
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

fn devinfo_data() -> SP_DEVINFO_DATA {
    SP_DEVINFO_DATA {
        cbSize: u32::try_from(size_of::<SP_DEVINFO_DATA>()).unwrap_or(0),
        ..Default::default()
    }
}

/// Creates the root-enumerated device (hardware ID `Root\MttVDD`) and
/// installs the driver from `inf` on it, as `devcon install` does.
fn create_device(inf: &Path) -> Result<(), VddError> {
    let failed = |what: &str, e: windows::core::Error| VddError::Install {
        detail: format!("{what}: {e}"),
    };
    // Every class: a device whose driver failed has none (26.1: a second
    // device was created next to such a leftover).
    if !vdd_devices(&devices(None)?).is_empty() {
        tracing::info!("a Root\\MttVDD device exists already: driver installed on it");
    } else {
        // SAFETY: plain SetupAPI calls on a set owned by `set`.
        unsafe {
            let set = DevInfo(
                SetupDiCreateDeviceInfoList(Some(&GUID_DEVCLASS_DISPLAY), None)
                    .map_err(|e| failed("SetupDiCreateDeviceInfoList", e))?,
            );
            let mut data = devinfo_data();
            SetupDiCreateDeviceInfoW(
                set.0,
                w!("Display"),
                &GUID_DEVCLASS_DISPLAY,
                PCWSTR::null(),
                None,
                DICD_GENERATE_ID,
                Some(&raw mut data),
            )
            .map_err(|e| failed("SetupDiCreateDeviceInfoW", e))?;
            // REG_MULTI_SZ: the ID, then an empty string.
            let ids: Vec<u8> = HARDWARE_ID
                .encode_utf16()
                .chain([0, 0])
                .flat_map(u16::to_le_bytes)
                .collect();
            SetupDiSetDeviceRegistryPropertyW(set.0, &raw mut data, SPDRP_HARDWAREID, Some(&ids))
                .map_err(|e| failed("SetupDiSetDeviceRegistryPropertyW", e))?;
            SetupDiCallClassInstaller(DIF_REGISTERDEVICE, set.0, Some(&raw const data))
                .map_err(|e| failed("DIF_REGISTERDEVICE", e))?;
        }
        tracing::info!("Root\\MttVDD device created");
    }
    let inf = os_wide(inf);
    let id = wide(HARDWARE_ID);
    let mut reboot = BOOL(0);
    // SAFETY: valid strings and out pointer.
    unsafe {
        UpdateDriverForPlugAndPlayDevicesW(
            None,
            PCWSTR(id.as_ptr()),
            PCWSTR(inf.as_ptr()),
            INSTALLFLAG_FORCE,
            Some(&raw mut reboot),
        )
    }
    .map_err(|e| {
        if declined(&e) {
            tracing::info!("the driver was not accepted in « Sécurité de Windows »: {e}");
            VddError::DriverDeclined
        } else {
            failed("UpdateDriverForPlugAndPlayDevicesW", e)
        }
    })?;
    tracing::info!(reboot = reboot.as_bool(), "VDD driver installed");
    Ok(())
}

/// Windows' « Sécurité de Windows » prompt answered *Ne pas installer*
/// (setupapi: "user does not trust signer"), or closed.
fn declined(e: &windows::core::Error) -> bool {
    e.code() == ERROR_AUTHENTICODE_PUBLISHER_NOT_TRUSTED.to_hresult()
        || e.code() == ERROR_CANCELLED.to_hresult()
}

/// The devices of `set` whose hardware IDs pass `wanted`, present or not
/// (collected first: removing one while enumerating shifts the indexes).
fn matching(set: &DevInfo, wanted: impl Fn(&str) -> bool) -> Vec<SP_DEVINFO_DATA> {
    let mut out = Vec::new();
    for index in 0.. {
        let mut data = devinfo_data();
        // SAFETY: `data` is sized; the set is live.
        if unsafe { SetupDiEnumDeviceInfo(set.0, index, &raw mut data) }.is_err() {
            break;
        }
        if hardware_ids(set, &data)
            .iter()
            .any(|id| wanted(id.as_str()))
        {
            out.push(data);
        }
    }
    out
}

/// The devices whose hardware IDs include `Root\MttVDD`, present or not.
fn vdd_devices(set: &DevInfo) -> Vec<SP_DEVINFO_DATA> {
    matching(set, |id| id.eq_ignore_ascii_case(HARDWARE_ID))
}

/// Is there a VDD device with its driver installed?
fn vdd_with_driver() -> Result<bool, VddError> {
    let set = devices(None)?;
    Ok(vdd_devices(&set)
        .iter()
        .any(|d| inf_path(&set, d).is_some()))
}

/// Every device of `class`, or of every class; present or not (a device
/// whose driver is not loaded counts too).
fn devices(class: Option<&GUID>) -> Result<DevInfo, VddError> {
    let flags = if class.is_some() {
        SETUP_DI_GET_CLASS_DEVS_FLAGS(0)
    } else {
        DIGCF_ALLCLASSES
    };
    // SAFETY: plain SetupAPI call.
    unsafe { SetupDiGetClassDevsW(class.map(|c| c as *const GUID), PCWSTR::null(), None, flags) }
        .map(DevInfo)
        .map_err(|e| VddError::Install {
            detail: format!("SetupDiGetClassDevsW: {e}"),
        })
}

fn hardware_ids(set: &DevInfo, data: &SP_DEVINFO_DATA) -> Vec<String> {
    let mut buffer = vec![0u8; 2048];
    // SAFETY: the buffer is valid for its length.
    let ok = unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            set.0,
            data,
            SPDRP_HARDWAREID,
            None,
            Some(&mut buffer),
            None,
        )
    };
    if ok.is_err() {
        return Vec::new();
    }
    let units: Vec<u16> = buffer
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    units
        .split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// The `InfPath` of the device's driver key (`oem38.inf`).
fn inf_path(set: &DevInfo, data: &SP_DEVINFO_DATA) -> Option<String> {
    // SAFETY: plain calls; the key is closed below.
    unsafe {
        let key: HKEY =
            SetupDiOpenDevRegKey(set.0, data, DICS_FLAG_GLOBAL.0, 0, DIREG_DRV, KEY_READ.0).ok()?;
        let mut buffer = [0u16; 260];
        let mut size = u32::try_from(size_of_val(&buffer)).unwrap_or(0);
        let r = RegGetValueW(
            key,
            PCWSTR::null(),
            w!("InfPath"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&raw mut size),
        );
        let _ = RegCloseKey(key);
        r.is_ok().then(|| {
            let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
            String::from_utf16_lossy(&buffer[..len])
        })
    }
}

/// `oem*.inf` files of the driver store's INF folder that are VDD's
/// (found when no device is left to say which one).
fn oem_infs() -> Vec<String> {
    let windir =
        std::env::var_os("windir").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let Ok(entries) = std::fs::read_dir(windir.join("INF")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            (lower.starts_with("oem") && lower.ends_with(".inf")).then_some((name, e.path()))
        })
        .filter(|(_, path)| std::fs::read(path).is_ok_and(|bytes| super::is_vdd_inf(&bytes)))
        .map(|(name, _)| name)
        .collect()
}

/// Removes every `Root\MttVDD` device (any class), VDD's driver packages
/// (each once; one already gone is no failure) and VDD's non-present
/// monitors.
fn remove_devices_and_driver() -> Result<(), VddError> {
    let failed = |detail: String| VddError::Install { detail };
    let set = devices(None)?;
    let found = vdd_devices(&set);
    let infs = super::unique_infs(
        found
            .iter()
            .filter_map(|d| inf_path(&set, d))
            .chain(oem_infs()),
    );
    for data in &found {
        // SAFETY: an element of `set`.
        unsafe { SetupDiCallClassInstaller(DIF_REMOVE, set.0, Some(data)) }
            .map_err(|e| failed(format!("DIF_REMOVE: {e}")))?;
        tracing::info!("Root\\MttVDD device removed");
    }
    for inf in &infs {
        let name = wide(inf);
        // SAFETY: a valid string.
        let ok = unsafe { SetupUninstallOEMInfW(PCWSTR(name.as_ptr()), SUOI_FORCEDELETE, None) };
        if ok.as_bool() {
            tracing::info!(%inf, "VDD driver package deleted");
            continue;
        }
        let e = windows::core::Error::from_thread();
        if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() {
            tracing::info!(%inf, "VDD driver package already deleted");
        } else {
            return Err(failed(format!("SetupUninstallOEMInfW {inf}: {e}")));
        }
    }
    remove_ghost_monitors();
    Ok(())
}

/// VDD's monitors Windows keeps once their device is gone (« VDD by MTT »
/// greyed out in Device Manager): only VDD's (`MONITOR\MTT1337`), only
/// those not present.
fn remove_ghost_monitors() {
    let set = match devices(Some(&GUID_DEVCLASS_MONITOR)) {
        Ok(set) => set,
        Err(e) => {
            tracing::warn!("cannot list the monitors: {e}");
            return;
        }
    };
    let mut removed = 0;
    for data in matching(&set, super::display::is_vdd_monitor_id) {
        if present(&data) {
            continue;
        }
        // SAFETY: an element of `set`.
        match unsafe { SetupDiCallClassInstaller(DIF_REMOVE, set.0, Some(&raw const data)) } {
            Ok(()) => removed += 1,
            Err(e) => tracing::warn!("removing a non-present VDD monitor: {e}"),
        }
    }
    tracing::info!(removed, "VDD's non-present monitors removed");
}

/// Is the device present (its node exists)?
fn present(data: &SP_DEVINFO_DATA) -> bool {
    let mut status = CM_DEVNODE_STATUS_FLAGS(0);
    let mut problem = CM_PROB(0);
    // SAFETY: two valid out pointers.
    let r = unsafe { CM_Get_DevNode_Status(&raw mut status, &raw mut problem, data.DevInst, 0) };
    r == CR_SUCCESS
}

fn remove(dir: &Path) -> Result<(), VddError> {
    if let Err(e) = ccd::detach() {
        tracing::warn!("detaching before the removal: {e}");
    }
    let before = ccd::snapshot("removal")
        .inspect_err(|e| tracing::warn!("cannot read the monitors before the removal: {e}"))
        .ok();
    let result = remove_devices_and_driver();
    if let Some(before) = &before {
        std::thread::sleep(SETTLE);
        ccd::restore_physical(before, "removal");
    }
    result?;
    remove_settings_dir();
    let _ = std::fs::remove_file(dir.join(MARKER));
    let _ = std::fs::remove_dir_all(dir.join("package"));
    Ok(())
}

/// Starts this program elevated with `arg` (an administrator prompt) and
/// waits for it. Run on a blocking thread.
///
/// # Errors
/// [`VddError::Refused`] when the prompt was refused, else what the
/// elevated process wrote.
pub fn run_elevated(arg: &str) -> Result<(), VddError> {
    let failed = |detail: String| VddError::Install { detail };
    if let Some(dir) = super::program_data_dir() {
        let _ = std::fs::remove_file(dir.join(RESULT));
    }
    let code = match start_elevated(arg) {
        Ok(code) => code,
        Err(None) => {
            tracing::info!(arg, "administrator prompt refused");
            return Err(VddError::Refused);
        }
        Err(Some(detail)) => return Err(failed(detail)),
    };
    tracing::info!(arg, code, "elevated Padboard finished");
    let written = super::program_data_dir()
        .and_then(|dir| std::fs::read_to_string(dir.join(RESULT)).ok())
        .and_then(|text| serde_json::from_str::<Option<VddError>>(&text).ok());
    match (code, written) {
        (0, _) => Ok(()),
        (_, Some(Some(e))) => Err(e),
        (code, _) => Err(failed(format!("exit code {code} (see {LOG})"))),
    }
}

/// Starts this program elevated with `arg` alone (an administrator
/// prompt, no window) and waits for its exit code. Shared by the virtual
/// display driver and ViGEmBus (`crate::vigem`), each logging under its
/// own module. Run on a blocking thread.
///
/// # Errors
/// `None` when the prompt was refused, else why it could not start.
pub fn start_elevated(arg: &str) -> Result<u32, Option<String>> {
    let exe = std::env::current_exe().map_err(|e| Some(e.to_string()))?;
    let exe = os_wide(&exe);
    let params = wide(arg);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).unwrap_or(0),
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` and the strings it points to outlive the call.
    if let Err(e) = unsafe { ShellExecuteExW(&raw mut info) } {
        if e.code() == ERROR_CANCELLED.to_hresult() {
            return Err(None);
        }
        return Err(Some(format!("ShellExecuteExW: {e}")));
    }
    let process = info.hProcess;
    let mut code = u32::MAX;
    // SAFETY: the process handle is ours until closed.
    unsafe {
        if WaitForSingleObject(process, INFINITE) == WAIT_OBJECT_0 {
            let _ = GetExitCodeProcess(process, &raw mut code);
        }
        let _ = CloseHandle(process);
    }
    Ok(code)
}
