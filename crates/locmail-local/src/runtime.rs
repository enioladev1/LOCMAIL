//! The descriptor a running engine publishes so local clients can find it.
//! It contains no secrets.

use std::fs;
use std::io;
use std::net::SocketAddr;
use std::path::Path;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::fsutil;

/// Who is responsible for the engine's lifecycle. A client may only stop an
/// engine it owns: the desktop shell never terminates a service installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ManagedBy {
    /// Started by hand from a terminal.
    #[default]
    Cli,
    /// Installed as an operating-system background service.
    Service,
    /// Spawned by the desktop application.
    Desktop,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInfo {
    /// Changes on every engine start.
    pub instance_id: Uuid,
    pub pid: u32,
    pub version: String,
    pub http_addr: SocketAddr,
    pub smtp_addr: SocketAddr,
    pub managed_by: ManagedBy,
}

impl RuntimeInfo {
    pub fn write(&self, path: &Path) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        fsutil::write_private(path, &json)
    }

    /// Returns `None` when no descriptor exists.
    pub fn read(path: &Path) -> io::Result<Option<Self>> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub fn remove(path: &Path) -> io::Result<()> {
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_removes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("engine.json");
        assert_eq!(RuntimeInfo::read(&path).unwrap(), None);
        let info = RuntimeInfo {
            instance_id: Uuid::now_v7(),
            pid: 42,
            version: "0.1.0".into(),
            http_addr: "127.0.0.1:8025".parse().unwrap(),
            smtp_addr: "127.0.0.1:1025".parse().unwrap(),
            managed_by: ManagedBy::Desktop,
        };
        info.write(&path).unwrap();
        assert_eq!(RuntimeInfo::read(&path).unwrap(), Some(info));
        RuntimeInfo::remove(&path).unwrap();
        RuntimeInfo::remove(&path).unwrap();
    }
}
