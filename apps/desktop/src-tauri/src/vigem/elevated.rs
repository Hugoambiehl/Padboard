//! The elevated Padboard for ViGEmBus (Windows): `padboard-desktop.exe
//! --install-gamepad-driver` or `--remove-gamepad-driver`, started once
//! with an administrator prompt (`vdd::elevated::start_elevated`), never
//! with a path from the command line.
//!
//! **Install**: on a PC without ViGEmBus only. Downloads the pinned
//! installer itself into `%ProgramData%\Padboard\vigem` (nothing is taken
//! from the user's folders, which another program could swap), checks its
//! SHA-256 and signature again, runs it silently (Advanced Installer:
//! `/exenoui /qn /norestart`), deletes it, waits for the bus, and leaves
//! [`MARKER`]: this install is Padboard's.
//! **Remove**: only with [`MARKER`]. Uninstalls every ViGEmBus product
//! (MSI, found by its upgrade code) silently; Windows deletes the
//! service at the next restart when it is still in use (`DeleteFlag`),
//! which is said, not a failure.
//!
//! The answer: the exit code and `result.json` (`Result<Done,
//! VigemError>`) in `%ProgramData%\Padboard\vigem`.

use std::path::Path;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, ERROR_UNKNOWN_PRODUCT};
use windows::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLLEVEL_DEFAULT, INSTALLSTATE_ABSENT, INSTALLUILEVEL_NONE, MsiConfigureProductExW,
    MsiEnumRelatedProductsW, MsiSetInternalUI,
};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::{HSTRING, PWSTR, w};

use super::{Done, FILE_NAME, Installer, LOG, MARKER, RESULT, VigemError};

pub const INSTALL_ARG: &str = "--install-gamepad-driver";
pub const REMOVE_ARG: &str = "--remove-gamepad-driver";

/// Exit codes of the elevated process (the answer is in `result.json`).
const DONE: i32 = 0;
const FAILED: i32 = 3;

/// How long the bus may take to appear after the installer ends.
const BUS_WAIT: Duration = Duration::from_secs(20);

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

/// The elevated process: does `what`, writes the answer, returns the exit
/// code. Called from `run()` before anything else starts.
#[must_use]
pub fn main(what: &str) -> i32 {
    let Some(dir) = super::program_data_dir() else {
        return FAILED;
    };
    let _ = std::fs::create_dir_all(&dir);
    crate::log_to(&dir.join(LOG));
    tracing::info!(
        what,
        version = super::VERSION,
        "elevated Padboard: ViGEmBus"
    );
    let result = if what == INSTALL_ARG {
        install(&dir)
    } else {
        remove(&dir)
    };
    match &result {
        Ok(done) => tracing::info!(what, done.restart_needed, "elevated Padboard: done"),
        Err(e) => tracing::error!(what, "elevated Padboard: {e}"),
    }
    let json = serde_json::to_string(&result).unwrap_or_default();
    let _ = std::fs::write(dir.join(RESULT), json);
    if result.is_ok() { DONE } else { FAILED }
}

fn install(dir: &Path) -> Result<Done, VigemError> {
    let failed = |detail: String| VigemError::Install { detail };
    if padboard_actions::gamepad_driver_present() {
        tracing::info!("ViGEmBus is already there: nothing to install, never ours");
        return Ok(Done {
            restart_needed: false,
        });
    }
    if service_delete_flag() {
        return Err(VigemError::RestartPending);
    }
    let before = products();
    tracing::info!(?before, "ViGEmBus products before the install");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| failed(e.to_string()))?;
    let http = crate::updates::client().ok_or_else(|| failed("no HTTP client".into()))?;
    let bytes = runtime.block_on(super::download(&http, &Installer::pinned()))?;
    let file = dir.join(FILE_NAME);
    std::fs::write(&file, &bytes).map_err(|e| failed(e.to_string()))?;
    let result = (|| {
        super::verify_signature(&file).map_err(|detail| VigemError::Signature { detail })?;
        tracing::info!("running the ViGEmBus installer silently");
        let status = std::process::Command::new(&file)
            .args(["/exenoui", "/qn", "/norestart"])
            .status()
            .map_err(|e| failed(format!("cannot start the installer: {e}")))?;
        let code = status
            .code()
            .and_then(|c| u32::try_from(c).ok())
            .unwrap_or(u32::MAX);
        tracing::info!(code, "the ViGEmBus installer ended");
        super::exit_code(code).map_err(|e| failed(format!("the installer failed: {e}")))
    })();
    let _ = std::fs::remove_file(&file);
    let done = result?;
    let started = Instant::now();
    while !padboard_actions::gamepad_driver_present() && started.elapsed() < BUS_WAIT {
        std::thread::sleep(Duration::from_millis(250));
    }
    let present = padboard_actions::gamepad_driver_present();
    tracing::info!(
        present,
        waited_ms = started.elapsed().as_millis(),
        "ViGEmBus after the install"
    );
    if !present && !done.restart_needed {
        return Err(failed(
            "installed, but the driver is not running (see Device Manager)".into(),
        ));
    }
    if before.is_empty() {
        let marker = serde_json::json!({
            "release": super::VERSION,
            "driver": super::DRIVER_VERSION,
            "products": products(),
        });
        std::fs::write(dir.join(MARKER), marker.to_string()).map_err(|e| failed(e.to_string()))?;
    } else {
        tracing::warn!("a ViGEmBus product was registered before: this install is not Padboard's");
    }
    Ok(done)
}

fn remove(dir: &Path) -> Result<Done, VigemError> {
    if !dir.join(MARKER).is_file() {
        tracing::warn!("no marker: ViGEmBus was not installed by Padboard, left alone");
        return Err(VigemError::NotOurs);
    }
    let products = products();
    tracing::info!(?products, "removing ViGEmBus");
    // SAFETY: no window: the MSI engine shows nothing.
    unsafe { MsiSetInternalUI(INSTALLUILEVEL_NONE, None) };
    let mut restart_needed = false;
    for product in &products {
        let code = HSTRING::from(product.as_str());
        // SAFETY: two NUL-terminated strings that outlive the call.
        let result = unsafe {
            MsiConfigureProductExW(
                &code,
                INSTALLLEVEL_DEFAULT,
                INSTALLSTATE_ABSENT,
                w!("REBOOT=ReallySuppress"),
            )
        };
        tracing::info!(product, result, "MsiConfigureProductEx (absent)");
        if result == ERROR_UNKNOWN_PRODUCT.0 {
            continue;
        }
        let done = super::exit_code(result).map_err(|e| VigemError::Install {
            detail: format!("the uninstall of {product} failed: {e}"),
        })?;
        restart_needed |= done.restart_needed;
    }
    let marked = service_delete_flag();
    tracing::info!(restart_needed, marked, "ViGEmBus removed");
    let _ = std::fs::remove_file(dir.join(MARKER));
    Ok(Done {
        restart_needed: restart_needed || marked,
    })
}

/// Product codes of every ViGEmBus installed through its MSI (any
/// version), whoever installed it.
fn products() -> Vec<String> {
    let upgrade = HSTRING::from(super::UPGRADE_CODE);
    let mut out = Vec::new();
    for index in 0.. {
        // A product code: 38 characters and the NUL.
        let mut buffer = [0u16; 39];
        // SAFETY: a NUL-terminated upgrade code and a 39-character buffer,
        // as the function requires.
        let result =
            unsafe { MsiEnumRelatedProductsW(&upgrade, None, index, PWSTR(buffer.as_mut_ptr())) };
        if result == ERROR_NO_MORE_ITEMS.0 || result != ERROR_SUCCESS.0 {
            if result != ERROR_NO_MORE_ITEMS.0 {
                tracing::warn!(result, "MsiEnumRelatedProducts");
            }
            break;
        }
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        out.push(String::from_utf16_lossy(&buffer[..len]));
    }
    out
}

/// Is ViGEmBus's service marked for deletion (`DeleteFlag` = 1, written
/// by the service manager when a service still in use is deleted)?
/// Readable by every account.
#[must_use]
pub fn service_delete_flag() -> bool {
    let mut value = 0u32;
    let mut size = u32::try_from(size_of::<u32>()).unwrap_or(4);
    // SAFETY: a DWORD buffer and its size.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SYSTEM\\CurrentControlSet\\Services\\ViGEmBus"),
            w!("DeleteFlag"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    result == ERROR_SUCCESS && value == 1
}
