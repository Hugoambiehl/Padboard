//! Where ETS2 and ATS are installed, and our game module in their
//! `plugins` folder (#93): found in Steam's libraries, or a folder the
//! user chose; installed and removed on demand.

use std::path::{Path, PathBuf};

use padboard_scs_wire::{PLUGIN_FILE, SESSION_FILE};
use serde::{Deserialize, Serialize};

use crate::storage::Document;

/// Written beside the module: the Padboard version it comes from.
pub const VERSION_FILE: &str = "padboard-version.txt";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Game {
    Ets2,
    Ats,
}

impl Game {
    pub const ALL: [Self; 2] = [Self::Ets2, Self::Ats];

    #[must_use]
    pub fn steam_app(self) -> u32 {
        match self {
            Self::Ets2 => 227_300,
            Self::Ats => 270_880,
        }
    }

    /// The SDK's game id.
    #[must_use]
    pub fn sdk_id(self) -> &'static str {
        match self {
            Self::Ets2 => "eut2",
            Self::Ats => "ats",
        }
    }

    #[must_use]
    pub fn from_sdk_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.sdk_id() == id)
    }

    fn program(self) -> &'static str {
        match (self, cfg!(windows)) {
            (Self::Ets2, true) => "eurotrucks2.exe",
            (Self::Ets2, false) => "eurotrucks2",
            (Self::Ats, true) => "amtrucks.exe",
            (Self::Ats, false) => "amtrucks",
        }
    }
}

/// The game's programs for this system, under its folder.
#[must_use]
pub fn bin_dir(folder: &Path) -> PathBuf {
    folder.join("bin").join(if cfg!(windows) {
        "win_x64"
    } else {
        "linux_x64"
    })
}

/// Where the game loads modules from.
#[must_use]
pub fn plugins_dir(folder: &Path) -> PathBuf {
    bin_dir(folder).join("plugins")
}

/// Which game `folder` holds, if any (for this system).
#[must_use]
pub fn game_in(folder: &Path) -> Option<Game> {
    let bin = bin_dir(folder);
    Game::ALL
        .into_iter()
        .find(|g| bin.join(g.program()).is_file())
}

/// Folders chosen by the user (games installed outside Steam).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrucksSettings {
    #[serde(default)]
    pub folders: Vec<PathBuf>,
}

impl Document for TrucksSettings {
    const FILE: &'static str = "trucks.json";
    const VERSION: u32 = 1;
}

/// One installed game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub game: Game,
    pub folder: PathBuf,
    /// Found by Padboard in Steam (not chosen by the user).
    pub steam: bool,
}

/// The games found in Steam, then those in `chosen` (once each).
#[must_use]
pub fn installs(chosen: &[PathBuf], steam: bool) -> Vec<Install> {
    let mut found: Vec<Install> = Vec::new();
    let mut add = |folder: PathBuf, steam: bool| {
        let Some(game) = game_in(&folder) else {
            return;
        };
        let same = |a: &Path, b: &Path| {
            a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
        };
        if !found.iter().any(|i| same(&i.folder, &folder)) {
            found.push(Install {
                game,
                folder,
                steam,
            });
        }
    };
    if steam {
        for folder in steam_folders() {
            add(folder, true);
        }
    }
    for folder in chosen {
        add(folder.clone(), false);
    }
    found
}

/// Our module in a game's folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ModuleState {
    Absent,
    Installed {
        /// The Padboard version it came from (unknown if its note is gone).
        version: Option<String>,
    },
}

#[must_use]
pub fn module_state(folder: &Path) -> ModuleState {
    let dir = plugins_dir(folder);
    if !dir.join(PLUGIN_FILE).is_file() {
        return ModuleState::Absent;
    }
    let version = std::fs::read_to_string(dir.join(VERSION_FILE))
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    ModuleState::Installed { version }
}

/// Why the module could not be installed or removed. Codes, translated by
/// the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, thiserror::Error)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum InstallError {
    #[error("not a folder of ETS2 or ATS")]
    NotAGame,
    /// The game is running (Windows keeps a loaded module locked).
    #[error("the game is running")]
    InUse,
    #[error("not allowed to write there: {detail}")]
    Permission { detail: String },
    #[error("{detail}")]
    Io { detail: String },
    /// The module could not be had (not published, download,
    /// signature…).
    #[error("cannot get the module: {reason}")]
    Download {
        reason: crate::updates::tablet::ApkError,
    },
}

fn io_error(e: &std::io::Error) -> InstallError {
    // Windows: a loaded module is locked (sharing violation, 32).
    if cfg!(windows) && e.raw_os_error() == Some(32) {
        return InstallError::InUse;
    }
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => InstallError::Permission {
            detail: e.to_string(),
        },
        _ => InstallError::Io {
            detail: e.to_string(),
        },
    }
}

/// Copies `module` into the game's `plugins` folder (replacing an older
/// one) and notes `version` beside it.
///
/// # Errors
/// See [`InstallError`].
pub fn install(folder: &Path, module: &Path, version: &str) -> Result<(), InstallError> {
    if game_in(folder).is_none() {
        return Err(InstallError::NotAGame);
    }
    let dir = plugins_dir(folder);
    std::fs::create_dir_all(&dir).map_err(|e| io_error(&e))?;
    let target = dir.join(PLUGIN_FILE);
    let partial = dir.join(format!("{PLUGIN_FILE}.partial"));
    std::fs::copy(module, &partial).map_err(|e| io_error(&e))?;
    if let Err(e) = std::fs::rename(&partial, &target) {
        let _ = std::fs::remove_file(&partial);
        // Windows refuses to replace a loaded module.
        if cfg!(windows) && e.kind() == std::io::ErrorKind::PermissionDenied && target.exists() {
            return Err(InstallError::InUse);
        }
        return Err(io_error(&e));
    }
    std::fs::write(dir.join(VERSION_FILE), format!("{version}\n")).map_err(|e| io_error(&e))?;
    tracing::info!(folder = %folder.display(), version, "ETS2 / ATS module installed");
    Ok(())
}

/// Removes the module and what it left; the `plugins` folder too when
/// nothing else is in it.
///
/// # Errors
/// See [`InstallError`].
pub fn remove(folder: &Path) -> Result<(), InstallError> {
    let dir = plugins_dir(folder);
    match std::fs::remove_file(dir.join(PLUGIN_FILE)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err(InstallError::InUse);
        }
        Err(e) => return Err(io_error(&e)),
    }
    for leftover in [VERSION_FILE, SESSION_FILE] {
        let _ = std::fs::remove_file(dir.join(leftover));
    }
    let _ = std::fs::remove_dir(&dir); // only if empty
    tracing::info!(folder = %folder.display(), "ETS2 / ATS module removed");
    Ok(())
}

// -------------------------------------------------------------------- Steam

/// The games' folders in every Steam library of this user.
fn steam_folders() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    for root in steam_roots() {
        let vdf = root.join("steamapps").join("libraryfolders.vdf");
        let mut libraries = std::fs::read_to_string(&vdf)
            .map(|text| library_paths(&text))
            .unwrap_or_default();
        if !libraries.contains(&root) {
            libraries.push(root.clone());
        }
        for library in libraries {
            let apps = library.join("steamapps");
            for game in Game::ALL {
                let manifest = apps.join(format!("appmanifest_{}.acf", game.steam_app()));
                if let Some(dir) = std::fs::read_to_string(manifest)
                    .ok()
                    .and_then(|t| install_dir(&t))
                {
                    let folder = apps.join("common").join(dir);
                    if !folders.contains(&folder) {
                        folders.push(folder);
                    }
                }
            }
        }
    }
    folders
}

/// Where Steam may be installed for this user.
fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        if let Ok(path) = windows_registry::CURRENT_USER
            .open(r"Software\Valve\Steam")
            .and_then(|k| k.get_string("SteamPath"))
        {
            roots.push(PathBuf::from(path));
        }
        if let Some(pf) = std::env::var_os("ProgramFiles(x86)") {
            roots.push(PathBuf::from(pf).join("Steam"));
        }
    }
    #[cfg(not(windows))]
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        for sub in [
            ".steam/steam",
            ".local/share/Steam",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            "snap/steam/common/.local/share/Steam",
        ] {
            roots.push(home.join(sub));
        }
    }
    let mut unique: Vec<PathBuf> = Vec::new();
    for root in roots {
        let real = root.canonicalize().unwrap_or(root);
        if real.is_dir() && !unique.contains(&real) {
            unique.push(real);
        }
    }
    unique
}

/// The values of `key` in a Valve KeyValues text (`"key"  "value"`).
fn values<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = String> + 'a {
    text.lines().filter_map(move |line| {
        let mut parts = line.trim().splitn(2, char::is_whitespace);
        let k = parts.next()?;
        if !k.eq_ignore_ascii_case(&format!("\"{key}\"")) {
            return None;
        }
        let v = parts.next()?.trim();
        let v = v.strip_prefix('"')?.strip_suffix('"')?;
        Some(v.replace("\\\\", "\\"))
    })
}

/// The libraries listed in `libraryfolders.vdf`.
fn library_paths(vdf: &str) -> Vec<PathBuf> {
    values(vdf, "path").map(PathBuf::from).collect()
}

/// The game's folder name in `steamapps/common`, from its manifest.
fn install_dir(acf: &str) -> Option<String> {
    values(acf, "installdir")
        .next()
        .filter(|d| !d.is_empty() && !d.contains(['/', '\\']) && d != ".." && d != ".")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_files_are_read() {
        let vdf = r#""libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"apps"
		{
			"227300"		"12345"
		}
	}
	"1"
	{
		"path"		"/mnt/games/SteamLibrary"
	}
}"#;
        assert_eq!(
            library_paths(vdf),
            [
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from("/mnt/games/SteamLibrary")
            ]
        );
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"227300\"\n\t\"installdir\"\t\t\"Euro Truck Simulator 2\"\n}";
        assert_eq!(install_dir(acf).as_deref(), Some("Euro Truck Simulator 2"));
        assert_eq!(install_dir("\"installdir\" \"../x\""), None);
    }

    fn fake_game(game: Game) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("dir");
        let bin = bin_dir(dir.path());
        std::fs::create_dir_all(&bin).expect("bin");
        std::fs::write(bin.join(game.program()), b"").expect("program");
        dir
    }

    #[test]
    fn games_are_recognised() {
        let ats = fake_game(Game::Ats);
        assert_eq!(game_in(ats.path()), Some(Game::Ats));
        let none = tempfile::tempdir().expect("dir");
        assert_eq!(game_in(none.path()), None);
        let chosen = [
            ats.path().to_path_buf(),
            none.path().to_path_buf(),
            ats.path().to_path_buf(),
        ];
        let found = installs(&chosen, false);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].game, Game::Ats);
        assert!(!found[0].steam);
        assert_eq!(Game::from_sdk_id("eut2"), Some(Game::Ets2));
    }

    #[test]
    fn the_module_is_installed_and_removed() {
        let game = fake_game(Game::Ets2);
        let module = tempfile::NamedTempFile::new().expect("module");
        std::fs::write(module.path(), b"module").expect("write");
        assert_eq!(module_state(game.path()), ModuleState::Absent);
        install(game.path(), module.path(), "1.2.3").expect("installs");
        assert_eq!(
            module_state(game.path()),
            ModuleState::Installed {
                version: Some("1.2.3".into())
            }
        );
        // Replaced by a newer one.
        install(game.path(), module.path(), "1.2.4").expect("replaces");
        assert_eq!(
            module_state(game.path()),
            ModuleState::Installed {
                version: Some("1.2.4".into())
            }
        );
        std::fs::write(plugins_dir(game.path()).join(SESSION_FILE), b"{}").expect("session");
        remove(game.path()).expect("removes");
        assert_eq!(module_state(game.path()), ModuleState::Absent);
        assert!(!plugins_dir(game.path()).exists(), "empty folder removed");

        // Another module of the user's stays, with its folder.
        install(game.path(), module.path(), "1.2.3").expect("installs");
        std::fs::write(plugins_dir(game.path()).join("other.so"), b"").expect("other");
        remove(game.path()).expect("removes");
        assert!(plugins_dir(game.path()).join("other.so").exists());

        let none = tempfile::tempdir().expect("dir");
        assert_eq!(
            install(none.path(), module.path(), "1"),
            Err(InstallError::NotAGame)
        );
    }
}
