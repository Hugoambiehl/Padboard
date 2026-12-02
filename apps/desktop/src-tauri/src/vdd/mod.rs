//! Virtual Display Driver (Windows extended screen, #20 step 4,
//! `docs/design/second-screen.md` section 7).
//!
//! **The second exception to the free software rule's packaging** (decided
//! by Hugo for 0.5, `CLAUDE.md`): VDD (MIT, parts MS-PL) is never bundled.
//! It is downloaded on the user's request from the official signed release
//! of `VirtualDrivers/Virtual-Display-Driver`, pinned here (version, size,
//! SHA-256; `scripts/vdd-pin.sh` prints new values and checks the pin),
//! every signed file checked for a valid Authenticode signature by the
//! SignPath Foundation, issued by GlobalSign's code signing CA. Then an
//! elevated Padboard installs it once ([`elevated`]); at rest its monitor
//! is detached, attached only while the tablet shows it ([`display`]).
//!
//! This module is built everywhere so its pure parts are tested on Linux;
//! what calls Windows is in `cfg(windows)` submodules.
#![cfg_attr(
    not(windows),
    allow(dead_code, reason = "used by the Windows code, tested everywhere")
)]

pub mod display;
#[cfg(windows)]
pub mod elevated;
pub mod settings;
#[cfg(windows)]
pub mod windows;

use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest as _, Sha256};

/// The release downloaded.
pub const VERSION: &str = "25.7.23";
/// The driver it ships (`DriverVer` of `MttVDD.inf`: 11.30.4.434).
pub const DRIVER_VERSION: &str = "24.12.24";
/// Despite its name, the x64 driver.
pub const URL: &str = "https://github.com/VirtualDrivers/Virtual-Display-Driver/releases/download/25.7.23/VirtualDisplayDriver-x86.Driver.Only.zip";
/// GitHub's digest of that asset.
pub const SHA256: &str = "e24210692b442b39af763536330ce78b423f19342b7a7792c26de3944e418b3a";
/// Its size, in bytes; a download above twice that is cut short.
pub const SIZE: u64 = 132_118;
/// The project, for the dialog and the Licences list.
pub const PROJECT_URL: &str = "https://github.com/VirtualDrivers/Virtual-Display-Driver";
/// Who must have signed every signed file.
pub const SIGNER: &str = "SignPath Foundation";
/// … with a certificate issued by.
pub const ISSUER: &str = "GlobalSign GCC R45 CodeSigning CA 2020";
/// The archive's folder.
const ARCHIVE_DIR: &str = "VirtualDisplayDriver/";
/// Every file of the archive, nothing else (lowercase).
const FILES: [&str; 4] = ["mttvdd.cat", "mttvdd.dll", "mttvdd.inf", "vdd_settings.xml"];
/// The driver's setup information, in the extracted folder.
pub const INF: &str = "MttVDD.inf";
/// The hardware ID of the root-enumerated device (`MttVDD.inf`).
pub const HARDWARE_ID: &str = "Root\\MttVDD";

/// The archive to download (the pinned one, or a test one).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Archive {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

impl Archive {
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, thiserror::Error)]
#[serde(
    tag = "code",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum VddError {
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
    #[error("the download is not the pinned archive ({received} of {expected} bytes)")]
    Checksum { received: u64, expected: u64 },
    /// A file is not validly signed by the SignPath Foundation.
    #[error("{file} is not signed as expected: {detail}")]
    Signature { file: String, detail: String },
    /// The administrator prompt was refused.
    #[error("the administrator prompt was refused")]
    Refused,
    /// The driver was not accepted in Windows' « Sécurité de Windows »
    /// prompt (or it was closed): nothing was left.
    #[error("the driver was not accepted in Windows Security")]
    DriverDeclined,
    /// The elevated install or removal failed (details in its log).
    #[error("cannot install or remove: {detail}")]
    Install { detail: String },
}

/// Downloads `archive` and checks its size and SHA-256; returns its bytes.
///
/// # Errors
/// See [`VddError`].
pub async fn download(http: &reqwest::Client, archive: &Archive) -> Result<Vec<u8>, VddError> {
    let network = |e: reqwest::Error| VddError::Network {
        detail: e.to_string(),
    };
    let mut response = http.get(&archive.url).send().await.map_err(network)?;
    let status = response.status();
    if !status.is_success() {
        tracing::warn!(%status, url = %archive.url, "VDD download refused");
        return Err(if status.is_client_error() {
            VddError::Unavailable {
                status: status.as_u16(),
            }
        } else {
            VddError::Network {
                detail: format!("HTTP {status}"),
            }
        });
    }
    let limit = archive.size.saturating_mul(2);
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > limit {
            break;
        }
    }
    let sha256 = crate::platform_tools::hex(&Sha256::digest(&bytes));
    if bytes.len() as u64 != archive.size || !sha256.eq_ignore_ascii_case(&archive.sha256) {
        tracing::error!(
            received = bytes.len(),
            expected = archive.size,
            %sha256,
            expected_sha256 = %archive.sha256,
            url = %response.url(),
            "VDD: the download is not the pinned archive"
        );
        return Err(VddError::Checksum {
            received: bytes.len() as u64,
            expected: archive.size,
        });
    }
    Ok(bytes)
}

/// Extracts the archive's files into `to` (created afresh), refusing any
/// file but the four expected ones, then checks each signed file
/// (`.dll`, `.cat`, `.sys`) with `verify`. Returns the path of the `.inf`.
///
/// # Errors
/// [`VddError::Install`] for an unreadable or unexpected archive,
/// [`VddError::Signature`] for a refused signature.
pub fn extract_checked(
    bytes: &[u8],
    to: &Path,
    verify: &impl Fn(&Path) -> Result<(), String>,
) -> Result<PathBuf, VddError> {
    let failed = |detail: String| VddError::Install { detail };
    let _ = std::fs::remove_dir_all(to);
    std::fs::create_dir_all(to).map_err(|e| failed(e.to_string()))?;
    let mut zip =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| failed(e.to_string()))?;
    let mut found = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| failed(e.to_string()))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|e| failed(e.to_string()))?
            .into_owned();
        let file = name
            .strip_prefix(ARCHIVE_DIR)
            .filter(|f| FILES.contains(&f.to_ascii_lowercase().as_str()))
            .ok_or_else(|| failed(format!("unexpected file {name:?} in the archive")))?
            .to_owned();
        let mut content = Vec::new();
        entry
            .read_to_end(&mut content)
            .map_err(|e| failed(e.to_string()))?;
        std::fs::write(to.join(&file), content).map_err(|e| failed(e.to_string()))?;
        found.push(file);
    }
    for expected in FILES {
        if !found.iter().any(|f| f.eq_ignore_ascii_case(expected)) {
            return Err(failed(format!("{expected} missing from the archive")));
        }
    }
    for file in &found {
        let signed = Path::new(file)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| {
                ["dll", "cat", "sys"]
                    .iter()
                    .any(|s| e.eq_ignore_ascii_case(s))
            });
        if signed && let Err(detail) = verify(&to.join(file)) {
            tracing::error!(%file, %detail, "VDD: signature refused");
            return Err(VddError::Signature {
                file: file.clone(),
                detail,
            });
        }
    }
    let inf = found
        .iter()
        .find(|f| f.eq_ignore_ascii_case(INF))
        .map(|f| to.join(f))
        .ok_or_else(|| failed(format!("{INF} missing from the archive")))?;
    Ok(inf)
}

/// The real check of a signed file: a valid Authenticode signature by
/// [`SIGNER`], issued by [`ISSUER`].
///
/// # Errors
/// Not signed, untrusted, or signed by someone else.
#[cfg(windows)]
pub fn verify_signature(path: &Path) -> Result<(), String> {
    let signature = crate::platform_tools::authenticode::signature(path)?;
    if signature.signer != SIGNER {
        Err(format!("signed by {:?}", signature.signer))
    } else if signature.issuer != ISSUER {
        Err(format!("certificate issued by {:?}", signature.issuer))
    } else {
        Ok(())
    }
}

/// Is this `.inf` (UTF-16 or 8-bit) VDD's? Its catalog and DLL names.
#[must_use]
pub fn is_vdd_inf(bytes: &[u8]) -> bool {
    let text = if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
    .to_ascii_lowercase();
    text.contains("catalogfile=mttvdd.cat")
        || text.contains("catalogfile = mttvdd.cat")
        || (text.contains("mttvdd.dll") && text.contains("root\\mttvdd"))
}

/// Driver package names (`oem38.inf`), each once whatever its case, in
/// the order found: one INF serves every device it is installed on (26.1:
/// two devices, the same INF deleted twice, the second time a failure).
#[must_use]
pub fn unique_infs(infs: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for inf in infs {
        if !out.iter().any(|i| i.eq_ignore_ascii_case(&inf)) {
            out.push(inf);
        }
    }
    out
}

/// What the second screen card shows about the driver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VddInfo {
    /// The extended screen can be offered (Windows x64).
    pub offered: bool,
    /// The driver's monitor exists (installed by Padboard or not).
    pub installed: bool,
    /// Installed by Padboard (its marker exists): the uninstaller offers
    /// to remove it.
    pub by_padboard: bool,
    pub version: &'static str,
    /// Where the extended screen goes.
    pub side: display::Side,
    /// Physical monitors on the desktop now (the rescue text depends on
    /// it); `None` when unknown.
    pub physical_monitors: Option<u32>,
}

/// The driver's state now (Windows asks the display configuration).
#[must_use]
pub fn info(side: display::Side) -> VddInfo {
    #[cfg(windows)]
    let installed = offered() && windows::ccd::present();
    #[cfg(not(windows))]
    let installed = false;
    #[cfg(windows)]
    let physical_monitors = offered().then(windows::ccd::physical_monitors).flatten();
    #[cfg(not(windows))]
    let physical_monitors = None;
    VddInfo {
        offered: offered(),
        installed,
        by_padboard: program_data_dir().is_some_and(|d| d.join(MARKER).is_file()),
        version: VERSION,
        side,
        physical_monitors,
    }
}

/// Checks the pinned archive in the user's process before any
/// administrator prompt (offline, a portal, a changed file: said at once).
/// The elevated process downloads and checks it again itself.
///
/// # Errors
/// See [`VddError`].
pub async fn precheck(
    http: &reqwest::Client,
    scratch: &Path,
    verify: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), VddError> {
    let bytes = download(http, &Archive::pinned()).await?;
    let result = extract_checked(&bytes, scratch, &verify).map(|_| ());
    let _ = std::fs::remove_dir_all(scratch);
    result
}

/// Is the extended screen offered on this system?
#[must_use]
pub fn offered() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}

/// `%ProgramData%\Padboard\vdd`: where the elevated install works and
/// leaves its result and marker (written by administrators only, read by
/// every account).
#[must_use]
pub fn program_data_dir() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    std::env::var_os("ProgramData").map(|dir| PathBuf::from(dir).join("Padboard").join("vdd"))
}

/// Written by the elevated install, removed by the removal: the
/// uninstaller shows its checkbox only when it exists.
pub const MARKER: &str = "installed-by-padboard.json";
/// The elevated process's answer (read back by the normal one).
pub const RESULT: &str = "result.json";
/// The elevated process's log.
pub const LOG: &str = "elevated.log";

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    use super::*;

    /// An archive shaped like the release's, plus `extra` files.
    fn archive_bytes(extra: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        zip.add_directory("VirtualDisplayDriver/", options).unwrap();
        for (name, content) in [
            ("VirtualDisplayDriver/mttvdd.cat", b"cat".as_slice()),
            ("VirtualDisplayDriver/MttVDD.dll", b"dll"),
            ("VirtualDisplayDriver/MttVDD.inf", b"inf"),
            ("VirtualDisplayDriver/vdd_settings.xml", b"<vdd_settings/>"),
        ]
        .into_iter()
        .chain(extra.iter().copied())
        {
            zip.start_file(name, options).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    async fn serve(status: u16, body: Vec<u8>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/vdd.zip", listener.local_addr().unwrap());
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

    fn pinned_to(url: String, bytes: &[u8]) -> Archive {
        Archive {
            url,
            sha256: crate::platform_tools::hex(&Sha256::digest(bytes)),
            size: bytes.len() as u64,
        }
    }

    fn http() -> reqwest::Client {
        crate::updates::client().unwrap()
    }

    #[tokio::test]
    async fn downloads_only_the_pinned_archive() {
        let bytes = archive_bytes(&[]);
        let url = serve(200, bytes.clone()).await;
        assert_eq!(
            download(&http(), &pinned_to(url, &bytes)).await,
            Ok(bytes.clone())
        );

        let other = archive_bytes(&[("VirtualDisplayDriver/x.txt", b"x")]);
        let url = serve(200, other.clone()).await;
        assert_eq!(
            download(&http(), &pinned_to(url, &bytes)).await,
            Err(VddError::Checksum {
                received: other.len() as u64,
                expected: bytes.len() as u64
            })
        );

        let url = serve(404, b"gone".to_vec()).await;
        assert_eq!(
            download(&http(), &pinned_to(url, &bytes)).await,
            Err(VddError::Unavailable { status: 404 })
        );
    }

    #[test]
    fn extracts_and_checks_every_signed_file() {
        let tmp = tempfile::tempdir().unwrap();
        let to = tmp.path().join("vdd");
        let checked = std::sync::Mutex::new(Vec::new());
        let inf = extract_checked(&archive_bytes(&[]), &to, &|path: &Path| {
            checked
                .lock()
                .unwrap()
                .push(path.file_name().unwrap().to_string_lossy().into_owned());
            Ok(())
        })
        .unwrap();
        assert_eq!(inf, to.join("MttVDD.inf"));
        assert_eq!(std::fs::read(to.join("MttVDD.dll")).unwrap(), b"dll");
        let mut checked = checked.into_inner().unwrap();
        checked.sort();
        assert_eq!(checked, ["MttVDD.dll", "mttvdd.cat"]);
    }

    #[test]
    fn a_refused_signature_or_an_unexpected_file_stops_it() {
        let tmp = tempfile::tempdir().unwrap();
        let to = tmp.path().join("vdd");
        let result = extract_checked(&archive_bytes(&[]), &to, &|path: &Path| {
            if path.ends_with("mttvdd.cat") {
                Err("signed by \"Someone\"".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(
            result,
            Err(VddError::Signature {
                file: "mttvdd.cat".into(),
                detail: "signed by \"Someone\"".into()
            })
        );
        for extra in [
            "VirtualDisplayDriver/evil.sys",
            "VirtualDisplayDriver/../evil.dll",
            "other/MttVDD.dll",
        ] {
            let result = extract_checked(&archive_bytes(&[(extra, b"x")]), &to, &|_: &Path| Ok(()));
            assert!(matches!(result, Err(VddError::Install { .. })), "{extra}");
        }
        assert!(!tmp.path().join("evil.dll").exists());
    }

    #[test]
    fn vdd_infs_are_recognised() {
        let inf = "[Version]\r\nClass = Display\r\nCatalogFile=MttVDD.cat\r\n";
        assert!(is_vdd_inf(inf.as_bytes()));
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain(inf.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert!(is_vdd_inf(&utf16));
        assert!(!is_vdd_inf(b"[Version]\r\nCatalogFile=parsecvda.cat\r\n"));
    }

    #[test]
    fn each_driver_package_is_deleted_once() {
        let infs = ["oem38.inf", "OEM38.INF", "oem41.inf", "oem38.inf"].map(String::from);
        assert_eq!(unique_infs(infs), ["oem38.inf", "oem41.inf"]);
        assert!(unique_infs(Vec::new()).is_empty());
    }

    #[test]
    fn the_pin_is_consistent() {
        assert!(URL.contains(&format!("/download/{VERSION}/")));
        assert!(URL.starts_with(PROJECT_URL));
        assert_eq!(SHA256.len(), 64);
        assert!(SHA256.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(offered(), cfg!(all(windows, target_arch = "x86_64")));
        if !cfg!(windows) {
            assert_eq!(program_data_dir(), None);
        }
    }
}
