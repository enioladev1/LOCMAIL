//! Preferences of the desktop application itself (not of the engine).

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use locmail_local::fsutil;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DesktopSettings {
    /// Keep the engine running after the window is closed.
    pub background_engine: bool,
    pub launch_at_login: bool,
    /// Start without showing the window.
    pub start_hidden: bool,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            background_engine: true,
            launch_at_login: false,
            start_hidden: false,
        }
    }
}

pub struct SettingsStore {
    path: PathBuf,
    current: Mutex<DesktopSettings>,
}

impl SettingsStore {
    /// Loads saved settings. An unreadable file yields the defaults and a
    /// message for the log, so that a damaged file never prevents start-up.
    pub fn load(path: PathBuf) -> (Self, Option<String>) {
        let (settings, problem) = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(settings) => (settings, None),
                Err(error) => (
                    DesktopSettings::default(),
                    Some(format!("ignoring invalid {}: {error}", path.display())),
                ),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (DesktopSettings::default(), None)
            }
            Err(error) => (
                DesktopSettings::default(),
                Some(format!("cannot read {}: {error}", path.display())),
            ),
        };
        let store = Self {
            path,
            current: Mutex::new(settings),
        };
        (store, problem)
    }

    pub fn get(&self) -> DesktopSettings {
        *self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn save(&self, settings: DesktopSettings) -> io::Result<()> {
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(parent) = self.path.parent() {
            fsutil::create_private_dir(parent)?;
        }
        let json = serde_json::to_vec_pretty(&settings).map_err(io::Error::other)?;
        fsutil::write_private(&self.path, &json)?;
        *current = settings;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_keep_the_engine_in_the_background() {
        let settings = DesktopSettings::default();
        assert!(settings.background_engine);
        assert!(!settings.launch_at_login);
    }

    #[test]
    fn saves_and_reloads() {
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = dir.path().join("nested/desktop.json");
        let (store, problem) = SettingsStore::load(path.clone());
        assert!(problem.is_none());
        let changed = DesktopSettings {
            background_engine: false,
            launch_at_login: true,
            start_hidden: true,
        };
        assert!(store.save(changed).is_ok());
        assert_eq!(SettingsStore::load(path).0.get(), changed);
    }

    #[test]
    fn a_damaged_file_falls_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = dir.path().join("desktop.json");
        assert!(fs::write(&path, "{not json").is_ok());
        let (store, problem) = SettingsStore::load(path);
        assert!(problem.is_some());
        assert_eq!(store.get(), DesktopSettings::default());
    }
}
