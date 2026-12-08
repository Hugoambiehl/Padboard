//! The ETS2 / ATS card of the connections view: the games found, our
//! module in each, installed or removed on demand (#93).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::Serialize;

use super::Trucks;
use super::games::{self, Game, InstallError, ModuleState, TrucksSettings};
use crate::storage::ConfigDir;
use crate::updates::assets;
use crate::updates::tablet::Apks;

/// A module file to install instead of the release's (development and
/// tests: a development version has no release).
pub const MODULE_ENV: &str = "PADBOARD_SCS_MODULE";

/// One game, as the card shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    pub game: Game,
    pub folder: PathBuf,
    pub steam: bool,
    pub module: ModuleState,
    /// The module is this Padboard's version.
    pub current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrucksView {
    pub games: Vec<GameView>,
    pub connected: Option<super::Connected>,
}

#[derive(Debug)]
pub struct Setup {
    config: ConfigDir,
    /// Look in Steam's libraries (not in simulated test mode).
    steam: bool,
    settings: Mutex<TrucksSettings>,
    /// The games holding our module: where the integration looks for a
    /// running game.
    with_module: Arc<Mutex<Vec<PathBuf>>>,
    version: String,
    apks: Arc<Apks>,
    trucks: Option<Arc<Trucks>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Setup {
    #[must_use]
    pub fn new(config: ConfigDir, steam: bool, version: String, apks: Arc<Apks>) -> Self {
        let settings = match config.load::<TrucksSettings>() {
            Ok(s) => s.unwrap_or_default(),
            Err(e) => {
                tracing::warn!("cannot read trucks.json: {e}");
                TrucksSettings::default()
            }
        };
        let setup = Self {
            config,
            steam,
            settings: Mutex::new(settings),
            with_module: Arc::default(),
            version,
            apks,
            trucks: None,
        };
        setup.view();
        setup
    }

    /// Where the integration looks for a running game.
    pub fn folders(&self) -> impl Fn() -> Vec<PathBuf> + Send + Sync + 'static {
        let with_module = Arc::clone(&self.with_module);
        move || lock(&with_module).clone()
    }

    /// The running integration, for its connection state.
    pub fn set_trucks(&mut self, trucks: Arc<Trucks>) {
        self.trucks = Some(trucks);
    }

    /// The games, looked for again.
    pub fn view(&self) -> TrucksView {
        let chosen = lock(&self.settings).folders.clone();
        let installs = games::installs(&chosen, self.steam);
        let games: Vec<GameView> = installs
            .into_iter()
            .map(|i| {
                let module = games::module_state(&i.folder);
                let current = matches!(&module, ModuleState::Installed { version: Some(v) } if *v == self.version);
                GameView {
                    game: i.game,
                    folder: i.folder,
                    steam: i.steam,
                    module,
                    current,
                }
            })
            .collect();
        *lock(&self.with_module) = games
            .iter()
            .filter(|g| g.module != ModuleState::Absent)
            .map(|g| g.folder.clone())
            .collect();
        TrucksView {
            games,
            connected: self
                .trucks
                .as_ref()
                .and_then(|t| t.connected().borrow().clone()),
        }
    }

    /// Adds a folder the user chose.
    ///
    /// # Errors
    /// Not a game's folder, or the choice could not be saved.
    pub fn add_folder(&self, folder: PathBuf) -> Result<Game, InstallError> {
        let game = games::game_in(&folder).ok_or(InstallError::NotAGame)?;
        let mut settings = lock(&self.settings);
        if !settings.folders.contains(&folder) {
            settings.folders.push(folder);
            self.config.save(&*settings).map_err(|e| InstallError::Io {
                detail: e.to_string(),
            })?;
        }
        Ok(game)
    }

    /// Forgets a folder the user chose (its module stays: remove it
    /// first).
    ///
    /// # Errors
    /// The choice could not be saved.
    pub fn forget_folder(&self, folder: &Path) -> Result<(), InstallError> {
        let mut settings = lock(&self.settings);
        settings.folders.retain(|f| f != folder);
        self.config.save(&*settings).map_err(|e| InstallError::Io {
            detail: e.to_string(),
        })?;
        Ok(())
    }

    /// Only the games the card lists can be changed.
    fn known(&self, folder: &Path) -> Result<(), InstallError> {
        if self.view().games.iter().any(|g| g.folder == folder) {
            Ok(())
        } else {
            Err(InstallError::NotAGame)
        }
    }

    /// Installs (or updates) the module of this version in `folder`.
    ///
    /// # Errors
    /// See [`InstallError`].
    pub async fn install(&self, folder: &Path) -> Result<(), InstallError> {
        self.known(folder)?;
        let module = match std::env::var_os(MODULE_ENV) {
            Some(path) => PathBuf::from(path),
            None => self
                .apks
                .release_file(&assets::scs_module(&self.version))
                .await
                .map_err(|reason| InstallError::Download { reason })?,
        };
        games::install(folder, &module, &self.version)?;
        self.view();
        Ok(())
    }

    /// Removes the module from `folder`.
    ///
    /// # Errors
    /// See [`InstallError`].
    pub fn remove(&self, folder: &Path) -> Result<(), InstallError> {
        self.known(folder)?;
        games::remove(folder)?;
        self.view();
        Ok(())
    }
}
