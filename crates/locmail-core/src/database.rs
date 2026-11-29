//! SQLite connection management and migrations.
//!
//! SQLite allows one writer at a time. Rather than letting concurrent writers
//! collide on `SQLITE_BUSY`, all writes go through a pool with exactly one
//! connection (an in-process queue), while reads use a separate pool that WAL
//! mode lets run concurrently with the writer.

use std::path::{Path, PathBuf};
use std::time::Duration;

use locmail_local::{DataDir, fsutil};
use sqlx::migrate::Migrator;
use sqlx::sqlite::{
    SqliteAutoVacuum, SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous,
};
use sqlx::{SqlitePool, Transaction};

use crate::error::{CoreError, Result};
use crate::types::Timestamp;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

const READ_CONNECTIONS: u32 = 4;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(30);
const BACKUPS_TO_KEEP: usize = 3;

#[derive(Debug, Clone)]
pub(crate) struct Database {
    writer: SqlitePool,
    reader: SqlitePool,
}

impl Database {
    pub(crate) async fn open(data_dir: &DataDir) -> Result<Self> {
        let path = data_dir.database_path();
        let existed = path.try_exists()?;
        let options = connect_options(&path)
            .create_if_missing(true)
            // Must be set before the first table exists.
            .auto_vacuum(SqliteAutoVacuum::Incremental)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            // Deleted message content is overwritten, not just unlinked.
            .pragma("secure_delete", "ON");

        let writer = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .connect_with(options)
            .await?;
        fsutil::restrict(&path, 0o600)?;

        if existed {
            backup_before_migrating(&writer, data_dir).await?;
        }
        MIGRATOR.run(&writer).await.map_err(|error| match error {
            sqlx::migrate::MigrateError::VersionMissing(version) => CoreError::internal(format!(
                "the database was created by a newer LOC MAIL (migration {version}); upgrade the \
                 engine, or restore a backup from {}",
                data_dir.backups_dir().display()
            )),
            other => CoreError::internal(format!("database migration failed: {other}")),
        })?;

        let reader = SqlitePoolOptions::new()
            .max_connections(READ_CONNECTIONS)
            .min_connections(0)
            .idle_timeout(Duration::from_secs(60))
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .connect_with(connect_options(&path).read_only(true))
            .await?;

        Ok(Self { writer, reader })
    }

    pub(crate) fn reader(&self) -> &SqlitePool {
        &self.reader
    }

    pub(crate) fn writer(&self) -> &SqlitePool {
        &self.writer
    }

    /// Starts a write transaction that takes the write lock immediately.
    pub(crate) async fn begin(&self) -> Result<Transaction<'static, sqlx::Sqlite>> {
        Ok(self.writer.begin_with("BEGIN IMMEDIATE").await?)
    }

    /// Flushes the write-ahead log and closes every connection.
    pub(crate) async fn close(&self) {
        self.reader.close().await;
        if let Err(error) = sqlx::query("PRAGMA optimize").execute(&self.writer).await {
            tracing::warn!(%error, "PRAGMA optimize failed during shutdown");
        }
        self.writer.close().await;
    }
}

/// Settings shared by the writer and the readers.
fn connect_options(path: &Path) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(path)
        .busy_timeout(BUSY_TIMEOUT)
        .foreign_keys(true)
        // Schema objects may not call functions with side effects.
        .pragma("trusted_schema", "OFF")
}

/// Takes a consistent snapshot before a schema upgrade modifies existing data.
async fn backup_before_migrating(pool: &SqlitePool, data_dir: &DataDir) -> Result<()> {
    let has_table: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = '_sqlx_migrations')",
    )
    .fetch_one(pool)
    .await?;
    if !has_table {
        return Ok(());
    }
    let applied: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
        .fetch_all(pool)
        .await?;
    let pending = MIGRATOR
        .iter()
        .any(|migration| !applied.contains(&migration.version));
    if !pending {
        return Ok(());
    }

    let directory = data_dir.backups_dir();
    let target = directory.join(format!("locmail-{}.db", Timestamp::now().millis()));
    let target_text = target
        .to_str()
        .ok_or_else(|| CoreError::internal("data directory path is not valid UTF-8"))?;
    sqlx::query("VACUUM INTO ?1")
        .bind(target_text)
        .execute(pool)
        .await?;
    fsutil::restrict(&target, 0o600)?;
    tracing::info!(backup = %target.display(), "backed up database before migration");
    prune_backups(&directory)?;
    Ok(())
}

fn prune_backups(directory: &Path) -> Result<()> {
    let mut backups: Vec<PathBuf> = std::fs::read_dir(directory)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("locmail-") && name.ends_with(".db"))
        })
        .collect();
    // Names embed a millisecond timestamp, so lexical order is age order.
    backups.sort();
    let excess = backups.len().saturating_sub(BACKUPS_TO_KEEP);
    for path in backups.into_iter().take(excess) {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn open_temp() -> (tempfile::TempDir, DataDir, Database) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = DataDir::at(tmp.path());
        dir.ensure().unwrap();
        let database = Database::open(&dir).await.unwrap();
        (tmp, dir, database)
    }

    #[tokio::test]
    async fn migrations_apply_and_pragmas_take_effect() {
        let (_tmp, _dir, database) = open_temp().await;
        let pragma = async |sql: &'static str| -> i64 {
            sqlx::query_scalar(sql)
                .fetch_one(database.writer())
                .await
                .unwrap()
        };
        assert_eq!(pragma("PRAGMA auto_vacuum").await, 2, "incremental");
        assert_eq!(pragma("PRAGMA foreign_keys").await, 1);
        assert_eq!(pragma("PRAGMA secure_delete").await, 1);
        let journal: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(database.writer())
            .await
            .unwrap();
        assert_eq!(journal, "wal");
        let retention: i64 = sqlx::query_scalar("SELECT retention_days FROM application_settings")
            .fetch_one(database.reader())
            .await
            .unwrap();
        assert_eq!(retention, 7);
    }

    #[tokio::test]
    async fn reopening_is_idempotent_and_makes_no_backup() {
        let (_tmp, dir, database) = open_temp().await;
        database.close().await;
        Database::open(&dir).await.unwrap().close().await;
        assert_eq!(std::fs::read_dir(dir.backups_dir()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn database_from_a_newer_version_is_refused() {
        let (_tmp, dir, database) = open_temp().await;
        sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
             VALUES (999999, 'future', 1, x'00', 0)",
        )
        .execute(database.writer())
        .await
        .unwrap();
        database.close().await;
        let error = Database::open(&dir).await.unwrap_err();
        assert!(error.to_string().contains("newer LOC MAIL"), "{error}");
    }

    #[tokio::test]
    async fn pending_migrations_trigger_a_backup() {
        let (_tmp, dir, database) = open_temp().await;
        // Pretend the schema has not been recorded yet, as after an upgrade.
        sqlx::query("UPDATE _sqlx_migrations SET version = 0 WHERE version = 1")
            .execute(database.writer())
            .await
            .unwrap();
        // The check itself must snapshot the database.
        backup_before_migrating(database.writer(), &dir)
            .await
            .unwrap();
        assert_eq!(std::fs::read_dir(dir.backups_dir()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn read_pool_cannot_write() {
        let (_tmp, _dir, database) = open_temp().await;
        let result = sqlx::query("DELETE FROM application_settings")
            .execute(database.reader())
            .await;
        assert!(result.is_err());
    }
}
