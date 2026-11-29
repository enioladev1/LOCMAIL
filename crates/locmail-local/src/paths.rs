//! The on-disk layout of a LOC MAIL installation.

use std::io;
use std::path::{Path, PathBuf};

use crate::fsutil;

/// Environment variable that relocates all engine state.
pub const DATA_DIR_ENV: &str = "LOCMAIL_DATA_DIR";

#[derive(Debug, thiserror::Error)]
pub enum DataDirError {
    #[error("cannot determine a data directory; set {DATA_DIR_ENV} or pass --data-dir")]
    Unknown,
    #[error("cannot prepare data directory {path}: {source}")]
    Prepare {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Root of all persistent engine state. Every interface (web, desktop, CLI)
/// resolves the same directory, so there is exactly one database and one
/// attachment store per user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir(PathBuf);

impl DataDir {
    /// Uses `explicit` if given, then [`DATA_DIR_ENV`], then the platform's
    /// per-user local data directory.
    pub fn resolve(explicit: Option<PathBuf>) -> Result<Self, DataDirError> {
        explicit
            .or_else(|| {
                std::env::var_os(DATA_DIR_ENV)
                    .filter(|value| !value.is_empty())
                    .map(PathBuf::from)
            })
            .or_else(|| dirs::data_local_dir().map(|base| base.join("locmail")))
            .map(Self)
            .ok_or(DataDirError::Unknown)
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// Creates the directory tree with owner-only permissions.
    pub fn ensure(&self) -> Result<(), DataDirError> {
        for path in [
            self.0.clone(),
            self.storage_dir(),
            self.backups_dir(),
            self.logs_dir(),
        ] {
            fsutil::create_private_dir(&path)
                .map_err(|source| DataDirError::Prepare { path, source })?;
        }
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.0
    }

    pub fn database_path(&self) -> PathBuf {
        self.0.join("locmail.db")
    }

    pub fn storage_dir(&self) -> PathBuf {
        self.0.join("storage")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.0.join("backups")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.0.join("logs")
    }

    pub fn config_path(&self) -> PathBuf {
        self.0.join("config.toml")
    }

    /// The credential local programs use to control the engine.
    pub fn control_key_path(&self) -> PathBuf {
        self.0.join("control-key")
    }

    /// Encrypts the secrets kept in the database.
    pub fn secret_key_path(&self) -> PathBuf {
        self.0.join("secrets.key")
    }

    pub fn lock_path(&self) -> PathBuf {
        self.0.join("engine.lock")
    }

    pub fn runtime_path(&self) -> PathBuf {
        self.0.join("engine.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_path_wins_and_layout_is_contained() {
        let dir = DataDir::resolve(Some(PathBuf::from("/tmp/example"))).unwrap();
        assert_eq!(dir.root(), Path::new("/tmp/example"));
        assert!(dir.database_path().starts_with(dir.root()));
        assert!(dir.storage_dir().starts_with(dir.root()));
    }

    #[test]
    fn ensure_creates_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = DataDir::at(tmp.path().join("data"));
        dir.ensure().unwrap();
        assert!(dir.storage_dir().is_dir());
        assert!(dir.backups_dir().is_dir());
    }
}
