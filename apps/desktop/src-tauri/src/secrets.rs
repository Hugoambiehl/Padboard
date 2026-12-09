//! Secret values of HTTP headers (#37): a token for Home Assistant, a
//! webhook key… Kept apart from the profiles, in `secrets.json`
//! (owner-only), by id; an action holds only the id. The editor sends a
//! value once (`store_secret`) and never gets it back; values are never
//! logged, and will never leave with an exported profile.
//!
//! Values no button refers to any more are dropped at launch (undo
//! history does not outlive a session).

use std::collections::{BTreeMap, HashSet};
use std::sync::{Mutex, PoisonError};

use padboard_protocol::REDACTED;
use serde::{Deserialize, Serialize};

use crate::storage::{ConfigDir, Document};

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretValues {
    pub values: BTreeMap<String, String>,
}

impl std::fmt::Debug for SecretValues {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map()
            .entries(self.values.keys().map(|k| (k, REDACTED)))
            .finish()
    }
}

impl Document for SecretValues {
    const FILE: &'static str = "secrets.json";
    const VERSION: u32 = 1;
    const PRIVATE: bool = true;
}

/// The secret values, by id.
#[derive(Debug, Default)]
pub struct Secrets {
    /// `None` in unit tests: kept in memory only.
    config: Option<ConfigDir>,
    values: Mutex<SecretValues>,
}

impl Secrets {
    #[must_use]
    pub fn load(config: ConfigDir) -> Self {
        let values = config.load_or_init(SecretValues::default);
        Self {
            config: Some(config),
            values: Mutex::new(values),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SecretValues> {
        self.values.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps `value` under a new id, returned.
    pub fn store(&self, value: String) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let mut values = self.lock();
        values.values.insert(id.clone(), value);
        self.save(&values);
        id
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<String> {
        self.lock().values.get(id).cloned()
    }

    /// Drops the values whose id is not in `used`; how many went.
    pub fn keep_only(&self, used: &HashSet<String>) -> usize {
        let mut values = self.lock();
        let before = values.values.len();
        values.values.retain(|id, _| used.contains(id));
        let dropped = before - values.values.len();
        if dropped > 0 {
            self.save(&values);
        }
        dropped
    }

    fn save(&self, values: &SecretValues) {
        if let Some(config) = &self.config
            && let Err(e) = config.save(values)
        {
            tracing::warn!(error = %e, "cannot save the secret values");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_kept_by_id_and_never_printed() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = Secrets::load(ConfigDir::open(dir.path()).unwrap());
        let a = secrets.store("Bearer zq-first-secret".into());
        let b = secrets.store("Bearer zq-second-secret".into());
        assert_ne!(a, b);
        assert_eq!(secrets.get(&a).as_deref(), Some("Bearer zq-first-secret"));
        // Never shown, even by a failed assertion.
        let printed = format!("{secrets:?}");
        assert!(!printed.contains("zq-first-secret"), "a value is printed");
        assert!(printed.contains(REDACTED), "not redacted");

        // Read again from the file.
        let again = Secrets::load(ConfigDir::open(dir.path()).unwrap());
        assert_eq!(again.get(&b).as_deref(), Some("Bearer zq-second-secret"));
        assert_eq!(again.keep_only(&HashSet::from([b.clone()])), 1);
        let again = Secrets::load(ConfigDir::open(dir.path()).unwrap());
        assert_eq!(again.get(&a), None);
        assert!(again.get(&b).is_some());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(SecretValues::FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }
}
