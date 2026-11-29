//! How much space the installation uses, and on what.

use std::path::{Path, PathBuf};

use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

use crate::Core;
use crate::error::Result;
use crate::types::Retention;

#[derive(Debug, Clone, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectStorage {
    pub project_id: Uuid,
    pub name: String,
    pub email_count: i64,
    pub attachment_count: i64,
    pub content_bytes: i64,
    pub attachment_bytes: i64,
    /// `null` when the project inherits the global period.
    pub retention_override: Option<Retention>,
    pub effective_retention: Retention,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StorageReport {
    pub email_count: i64,
    pub attachment_count: i64,
    /// Raw message sources.
    pub content_bytes: i64,
    /// Extracted attachment files.
    pub attachment_bytes: i64,
    /// The SQLite database including its write-ahead log.
    pub database_bytes: u64,
    /// Pre-upgrade database snapshots.
    pub backup_bytes: u64,
    /// Everything LOC MAIL occupies on disk.
    pub total_bytes: u64,
    pub data_directory: String,
    pub projects: Vec<ProjectStorage>,
}

impl Core {
    pub async fn storage_report(&self) -> Result<StorageReport> {
        let projects: Vec<ProjectStorage> = sqlx::query_as(
            "SELECT p.id AS project_id, p.name, \
             COUNT(e.id) AS email_count, \
             COALESCE(SUM(e.attachment_count), 0) AS attachment_count, \
             COALESCE(SUM(e.raw_size), 0) AS content_bytes, \
             COALESCE(SUM(e.attachment_size), 0) AS attachment_bytes, \
             s.retention_days AS retention_override, \
             COALESCE(s.retention_days, a.retention_days) AS effective_retention \
             FROM projects p \
             JOIN project_settings s ON s.project_id = p.id \
             CROSS JOIN application_settings a \
             LEFT JOIN emails e ON e.project_id = p.id \
             GROUP BY p.id \
             ORDER BY content_bytes + attachment_bytes DESC, p.name COLLATE NOCASE",
        )
        .fetch_all(self.db().reader())
        .await?;

        // Message sizes come from the database: walking the message store costs
        // time proportional to the mailbox on every dashboard refresh.
        let database = self.data_dir().database_path();
        let backups = self.data_dir().backups_dir();
        let (database_bytes, backup_bytes) =
            tokio::task::spawn_blocking(move || -> std::io::Result<_> {
                let database_bytes = ["", "-wal", "-shm"]
                    .iter()
                    .map(|suffix| file_size(&with_suffix(&database, suffix)))
                    .sum::<std::io::Result<u64>>()?;
                Ok((database_bytes, directory_files_size(&backups)?))
            })
            .await??;

        let sum = |field: fn(&ProjectStorage) -> i64| projects.iter().map(field).sum::<i64>();
        let file_bytes = sum(|p| p.content_bytes) + sum(|p| p.attachment_bytes);
        Ok(StorageReport {
            email_count: sum(|p| p.email_count),
            attachment_count: sum(|p| p.attachment_count),
            content_bytes: sum(|p| p.content_bytes),
            attachment_bytes: sum(|p| p.attachment_bytes),
            database_bytes,
            backup_bytes,
            total_bytes: u64::try_from(file_bytes).unwrap_or(0) + database_bytes + backup_bytes,
            data_directory: self.data_dir().root().display().to_string(),
            projects,
        })
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn file_size(path: &Path) -> std::io::Result<u64> {
    match std::fs::metadata(path) {
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    }
}

fn directory_files_size(path: &Path) -> std::io::Result<u64> {
    let mut total = 0;
    for entry in std::fs::read_dir(path)? {
        total += file_size(&entry?.path())?;
    }
    Ok(total)
}
