//! ViGEmBus, the virtual game controller driver on Windows (#41).
//!
//! **Downloaded on demand, never bundled** (decided by Hugo, 2026-12-08),
//! like « Installer adb »: ViGEmBus 1.22.0 (BSD-3-Clause, a separate
//! project, archived on GitHub since November 2023) is pinned here (URL,
//! size, SHA-256; `scripts/vigem-pin.sh` checks the pin weekly), its
//! installer checked for a valid Authenticode signature by Nefarius
//! Software Solutions e.U. (the certificate has expired; the signature is
//! timestamped, which WinVerifyTrust accepts), then run silently by an
//! elevated Padboard ([`elevated`], one administrator prompt). Checked on
//! the test PC first (Windows test plan section 37: memory integrity on,
//! no restart, the driver attestation-signed by Microsoft).
//!
//! A ViGEmBus installed by another program (Sunshine installs it at
//! times) is used as it is and never removed: only an install made by
//! Padboard leaves [`MARKER`], and « Retirer » refuses without it.
//!
//! The pad itself is made by `padboard_actions` (`win::gamepad`).
//! This module is built everywhere so its pure parts are tested on Linux.
#![cfg_attr(
    not(windows),
    allow(dead_code, reason = "used by the Windows code, tested everywhere")
)]

#[cfg(windows)]
pub mod elevated;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// The release downloaded.
pub const VERSION: &str = "1.22.0";
/// The installed driver's file version (`ViGEmBus.sys`, section 37), the
/// installer's MSI `ProductVersion` too.
pub const DRIVER_VERSION: &str = "1.21.442.0";
pub const FILE_NAME: &str = "ViGEmBus_1.22.0_x64_x86_arm64.exe";
pub const URL: &str = "https://github.com/nefarius/ViGEmBus/releases/download/v1.22.0/ViGEmBus_1.22.0_x64_x86_arm64.exe";
/// Checked on the test PC (`Get-FileHash`, section 37).
pub const SHA256: &str = "89220a7865076b342892f98865f3499fb7c4cfd673159e89d352c360fd014c6a";
/// Its size, in bytes; a download above twice that is cut short.
pub const SIZE: u64 = 6_278_576;
/// The project, for the dialog and the Licences list.
pub const PROJECT_URL: &str = "https://github.com/nefarius/ViGEmBus";
/// Who must have signed the installer.
pub const SIGNER: &str = "Nefarius Software Solutions e.U.";
/// … with a certificate issued by.
pub const ISSUER: &str = "DigiCert Trusted G4 Code Signing RSA4096 SHA384 2021 CA1";
/// The installer's MSI upgrade code (`setup/ViGEmBus.aip`): every
/// ViGEmBus product installed, whatever its product code.
pub const UPGRADE_CODE: &str = "{67175F6C-AA18-43A7-AE60-2FC3FD10BF79}";

/// The installer to download (the pinned one, or a test one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installer {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

impl Installer {
    #[must_use]
    pub fn pinned() -> Self {
        Self {
            url: URL.to_owned(),
            sha256: SHA256.to_owned(),
            size: SIZE,
        }
    }
}

/// Why the driver was not installed or removed (codes translated by the UI).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(
    tag = "code",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum VigemError {
    /// Only on Windows x64.
    #[error("not offered on this system")]
    Unsupported,
    /// GitHub no longer serves the pinned release.
    #[error("the pinned release is no longer available (HTTP {status})")]
    Unavailable { status: u16 },
    /// No connection, or cut.
    #[error("download failed: {detail}")]
    Network { detail: String },
    /// Not the pinned file.
    #[error("the download is not the pinned installer ({received} of {expected} bytes)")]
    Checksum { received: u64, expected: u64 },
    /// Not validly signed by Nefarius Software Solutions e.U.
    #[error("the installer is not signed as expected: {detail}")]
    Signature { detail: String },
    /// The administrator prompt was refused.
    #[error("the administrator prompt was refused")]
    Refused,
    /// ViGEmBus was not installed by Padboard: never removed by it.
    #[error("ViGEmBus was installed by another program")]
    NotOurs,
    /// A removal waits for a restart: installing now would fail.
    #[error("Windows restarts first to finish removing ViGEmBus")]
    RestartPending,
    /// The elevated install or removal failed (details in its log).
    #[error("cannot install or remove: {detail}")]
    Install { detail: String },
}

/// What the card « Manette virtuelle » shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamepadDriverInfo {
    /// Offered on this system (Windows x64).
    pub offered: bool,
    /// The bus is there, running and usable (installed by Padboard or
    /// not; never while a removal waits for a restart).
    pub installed: bool,
    /// Installed by Padboard ([`MARKER`]): « Retirer » is offered.
    pub by_padboard: bool,
    /// The release Padboard downloads.
    pub version: &'static str,
    /// Removed, Windows deletes its service at the next restart.
    pub restart_pending: bool,
}

/// The driver's state now.
#[must_use]
pub fn info() -> GamepadDriverInfo {
    use padboard_actions::GamepadDriver;
    let offered = offered();
    let state = padboard_actions::gamepad_driver();
    GamepadDriverInfo {
        offered,
        installed: offered && state == GamepadDriver::Ready,
        by_padboard: program_data_dir().is_some_and(|d| d.join(MARKER).is_file()),
        version: VERSION,
        restart_pending: offered && state == GamepadDriver::RestartPending,
    }
}

/// Is ViGEmBus offered on this system?
#[must_use]
pub fn offered() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}

/// Was the driver removed, Windows deleting it at the next restart? Its
/// bus may still run meanwhile; it is never used then.
#[must_use]
pub fn service_marked_for_deletion() -> bool {
    padboard_actions::gamepad_driver() == padboard_actions::GamepadDriver::RestartPending
}

/// Starts the elevated Padboard for ViGEmBus (one administrator prompt)
/// and reads its answer. Blocking.
#[cfg(windows)]
pub fn run_elevated(arg: &str) -> Result<Done, VigemError> {
    let failed = |detail: String| VigemError::Install { detail };
    let result_file = program_data_dir().map(|dir| dir.join(RESULT));
    if let Some(file) = &result_file {
        let _ = std::fs::remove_file(file);
    }
    tracing::info!(
        arg,
        "asking for the administrator prompt (game controller driver)"
    );
    let code = match crate::vdd::elevated::start_elevated(arg) {
        Ok(code) => code,
        Err(None) => {
            tracing::info!(arg, "administrator prompt refused");
            return Err(VigemError::Refused);
        }
        Err(Some(detail)) => return Err(failed(detail)),
    };
    tracing::info!(arg, code, "elevated Padboard finished");
    let written = result_file
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| serde_json::from_str::<Result<Done, VigemError>>(&text).ok());
    match written {
        Some(answer) => answer,
        None => Err(failed(format!("exit code {code} (see {LOG})"))),
    }
}

/// `%ProgramData%\Padboard\vigem`: where the elevated process works and
/// leaves its answer, log and marker.
#[must_use]
pub fn program_data_dir() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    std::env::var_os("ProgramData").map(|dir| PathBuf::from(dir).join("Padboard").join("vigem"))
}

/// Written by an install that Padboard made on a PC without ViGEmBus;
/// removed with the driver.
pub const MARKER: &str = "installed-by-padboard.json";
/// The elevated process's answer (read back by the normal one).
pub const RESULT: &str = "result.json";
/// The elevated process's log.
pub const LOG: &str = "elevated.log";

/// What the elevated process answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Done {
    /// Windows finishes at the next restart (exit code 3010 or 1641, or
    /// the service marked for deletion).
    pub restart_needed: bool,
}

/// An MSI or installer exit code: done (and whether a restart is
/// needed), or a failure.
///
/// # Errors
/// The code, said for the log.
pub fn exit_code(code: u32) -> Result<Done, String> {
    match code {
        0 => Ok(Done {
            restart_needed: false,
        }),
        // ERROR_SUCCESS_REBOOT_REQUIRED, ERROR_SUCCESS_REBOOT_INITIATED.
        3010 | 1641 => Ok(Done {
            restart_needed: true,
        }),
        1602 => Err("cancelled (1602)".into()),
        1618 => Err("another installation is in progress (1618)".into()),
        1603 => Err("fatal error during installation (1603)".into()),
        other => Err(format!("exit code {other}")),
    }
}

/// Downloads `installer` and checks its size and SHA-256; returns its
/// bytes.
///
/// # Errors
/// See [`VigemError`].
pub async fn download(
    http: &reqwest::Client,
    installer: &Installer,
) -> Result<Vec<u8>, VigemError> {
    let network = |e: reqwest::Error| VigemError::Network {
        detail: e.to_string(),
    };
    let mut response = http.get(&installer.url).send().await.map_err(network)?;
    let status = response.status();
    if !status.is_success() {
        tracing::warn!(%status, url = %installer.url, "ViGEmBus download refused");
        return Err(if status.is_client_error() {
            VigemError::Unavailable {
                status: status.as_u16(),
            }
        } else {
            VigemError::Network {
                detail: format!("HTTP {status}"),
            }
        });
    }
    let limit = installer.size.saturating_mul(2);
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > limit {
            break;
        }
    }
    let sha256 = crate::platform_tools::hex(&Sha256::digest(&bytes));
    if bytes.len() as u64 != installer.size || !sha256.eq_ignore_ascii_case(&installer.sha256) {
        tracing::error!(
            received = bytes.len(),
            expected = installer.size,
            %sha256,
            expected_sha256 = %installer.sha256,
            url = %response.url(),
            "ViGEmBus: the download is not the pinned installer"
        );
        return Err(VigemError::Checksum {
            received: bytes.len() as u64,
            expected: installer.size,
        });
    }
    Ok(bytes)
}

/// The real check of the installer: a valid Authenticode signature (a
/// timestamped one stays valid after its certificate expired) by
/// [`SIGNER`], issued by [`ISSUER`].
///
/// # Errors
/// Not signed, untrusted, or signed by someone else.
#[cfg(windows)]
pub fn verify_signature(path: &std::path::Path) -> Result<(), String> {
    let signature = crate::platform_tools::authenticode::signature(path)?;
    if signature.signer != SIGNER {
        Err(format!("signed by {:?}", signature.signer))
    } else if signature.issuer != ISSUER {
        Err(format!("certificate issued by {:?}", signature.issuer))
    } else {
        Ok(())
    }
}

/// Downloads and checks the installer in the user's process before any
/// administrator prompt (offline, a portal, a changed file: said at
/// once). The elevated process downloads and checks it again itself.
///
/// # Errors
/// See [`VigemError`].
pub async fn precheck(
    http: &reqwest::Client,
    installer: &Installer,
    scratch: &std::path::Path,
    verify: impl Fn(&std::path::Path) -> Result<(), String>,
) -> Result<(), VigemError> {
    let bytes = download(http, installer).await?;
    let failed = |e: std::io::Error| VigemError::Install {
        detail: e.to_string(),
    };
    std::fs::create_dir_all(scratch).map_err(failed)?;
    let file = scratch.join(FILE_NAME);
    std::fs::write(&file, &bytes).map_err(failed)?;
    let result = verify(&file).map_err(|detail| {
        tracing::error!(%detail, "ViGEmBus: signature refused");
        VigemError::Signature { detail }
    });
    let _ = std::fs::remove_dir_all(scratch);
    result
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    use super::*;

    async fn serve(status: u16, body: Vec<u8>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/vigem.exe", listener.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let mut buffer = [0u8; 4096];
                let _ = socket.read(&mut buffer).await;
                let head = format!(
                    "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            }
        });
        url
    }

    fn installer(url: String, body: &[u8]) -> Installer {
        Installer {
            url,
            sha256: crate::platform_tools::hex(&Sha256::digest(body)),
            size: body.len() as u64,
        }
    }

    #[tokio::test]
    async fn the_download_must_be_the_pinned_installer() {
        let http = crate::updates::client().unwrap();
        let body = b"MZ installer".to_vec();
        let url = serve(200, body.clone()).await;
        let pinned = installer(url.clone(), &body);
        assert_eq!(download(&http, &pinned).await.unwrap(), body);

        let other = Installer {
            sha256: "00".repeat(32),
            ..pinned.clone()
        };
        assert_eq!(
            download(&http, &other).await,
            Err(VigemError::Checksum {
                received: body.len() as u64,
                expected: body.len() as u64
            })
        );

        let gone = serve(404, Vec::new()).await;
        assert_eq!(
            download(
                &http,
                &Installer {
                    url: gone,
                    ..pinned
                }
            )
            .await,
            Err(VigemError::Unavailable { status: 404 })
        );
    }

    #[tokio::test]
    async fn precheck_checks_the_signature_and_cleans_up() {
        let http = crate::updates::client().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let scratch = dir.path().join("vigem-check");
        let body = b"MZ installer".to_vec();
        let pinned = installer(serve(200, body.clone()).await, &body);

        let seen = std::sync::Mutex::new(None);
        let accept = |path: &std::path::Path| {
            *seen.lock().unwrap() = Some(std::fs::read(path).unwrap());
            Ok(())
        };
        precheck(&http, &pinned, &scratch, accept).await.unwrap();
        assert_eq!(seen.lock().unwrap().as_deref(), Some(body.as_slice()));
        assert!(!scratch.exists());

        let refuse = |_: &std::path::Path| Err("signed by \"Someone\"".to_owned());
        assert_eq!(
            precheck(&http, &pinned, &scratch, refuse).await,
            Err(VigemError::Signature {
                detail: "signed by \"Someone\"".into()
            })
        );
        assert!(!scratch.exists());
    }

    #[test]
    fn exit_codes() {
        assert_eq!(
            exit_code(0),
            Ok(Done {
                restart_needed: false
            })
        );
        assert_eq!(
            exit_code(3010),
            Ok(Done {
                restart_needed: true
            })
        );
        assert_eq!(
            exit_code(1641),
            Ok(Done {
                restart_needed: true
            })
        );
        assert!(exit_code(1603).is_err());
        assert!(exit_code(1602).is_err());
    }

    #[test]
    fn errors_are_codes_for_the_ui() {
        assert_eq!(
            serde_json::to_value(VigemError::Unavailable { status: 404 }).unwrap(),
            serde_json::json!({"code": "unavailable", "status": 404})
        );
        assert_eq!(
            serde_json::to_value(VigemError::NotOurs).unwrap(),
            serde_json::json!({"code": "notOurs"})
        );
        let done: Result<Done, VigemError> = Ok(Done {
            restart_needed: true,
        });
        let json = serde_json::to_string(&done).unwrap();
        assert_eq!(
            serde_json::from_str::<Result<Done, VigemError>>(&json).unwrap(),
            done
        );
    }

    #[test]
    fn the_pin_is_consistent() {
        assert!(URL.ends_with(FILE_NAME));
        assert!(URL.contains(&format!("/v{VERSION}/")));
        assert_eq!(SHA256.len(), 64);
        assert!(!offered() || cfg!(windows));
    }
}
