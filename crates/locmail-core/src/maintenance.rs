//! Deletion, retention and housekeeping.
//!
//! Deleting is transactional: rows disappear and the affected paths are queued
//! in the same transaction, and files are removed afterwards. A crash at any
//! point is recovered by processing the queue again.
//!
//! Work is done in bounded batches so that incoming mail is never blocked for
//! long behind a large cleanup.

use std::time::Duration;

use serde::Serialize;
use sqlx::{QueryBuilder, Sqlite, Transaction};
use uuid::Uuid;

use crate::Core;
use crate::error::Result;
use crate::events::Event;
use crate::mime;
use crate::storage::blob::BlobStore;
use crate::types::{Retention, Timestamp};

const BATCH: i64 = 200;
const ORPHAN_MIN_AGE: Duration = Duration::from_secs(15 * 60);
/// Free pages are returned to the file system once they exceed this much.
const RECLAIM_THRESHOLD_BYTES: i64 = 4 * 1024 * 1024;

/// Which messages an operation applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    Project(Uuid),
}

impl Scope {
    fn project_id(self) -> Option<Uuid> {
        match self {
            Self::All => None,
            Self::Project(id) => Some(id),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Affected {
    /// Number of messages changed by the operation.
    pub emails: u64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MaintenanceReport {
    pub expired_emails: u64,
    pub stripped_emails: u64,
    pub removed_orphans: u64,
}

enum Selection<'a> {
    Ids(&'a [Uuid]),
    ReceivedBefore { scope: Scope, before: Timestamp },
}

impl Core {
    pub async fn delete_email(&self, id: Uuid) -> Result<()> {
        match self.delete_emails(&[id]).await?.emails {
            0 => Err(crate::error::CoreError::NotFound("email")),
            _ => Ok(()),
        }
    }

    pub async fn delete_emails(&self, ids: &[Uuid]) -> Result<Affected> {
        let mut total = 0;
        for chunk in ids.chunks(usize::try_from(BATCH).unwrap_or(200)) {
            total += self.delete_batch(&Selection::Ids(chunk)).await?;
        }
        self.after_deletion(total, None).await?;
        Ok(Affected { emails: total })
    }

    /// Deletes every message in scope that had arrived when the call was made.
    pub async fn clear_emails(&self, scope: Scope) -> Result<Affected> {
        if let Scope::Project(id) = scope {
            self.project(id).await?;
        }
        let _guard = self.maintenance_lock().lock().await;
        let before = Timestamp::now().plus_millis(1);
        let total = self.delete_before(scope, before).await?;
        self.after_deletion(total, scope.project_id()).await?;
        self.purge_deleted_content().await?;
        Ok(Affected { emails: total })
    }

    /// Applies each project's effective retention period.
    pub async fn delete_expired(&self, now: Timestamp) -> Result<Affected> {
        let _guard = self.maintenance_lock().lock().await;
        let projects: Vec<(Uuid, Retention)> = sqlx::query_as(
            "SELECT s.project_id, COALESCE(s.retention_days, a.retention_days) \
             FROM project_settings s CROSS JOIN application_settings a",
        )
        .fetch_all(self.db().reader())
        .await?;
        let mut total = 0;
        for (project_id, retention) in projects {
            if let Some(days) = retention.days() {
                total += self
                    .delete_before(Scope::Project(project_id), now.plus_days(-days))
                    .await?;
            }
        }
        self.after_deletion(total, None).await?;
        if total > 0 {
            self.purge_deleted_content().await?;
        }
        Ok(Affected { emails: total })
    }

    /// Removes attachment data while keeping the messages.
    pub async fn clear_attachments(&self, scope: Scope) -> Result<Affected> {
        if let Scope::Project(id) = scope {
            self.project(id).await?;
        }
        let _guard = self.maintenance_lock().lock().await;
        let before = Timestamp::now().plus_millis(1);
        let mut total = 0_u64;
        loop {
            let mut tx = self.db().begin().await?;
            let batch: Vec<(Uuid, Uuid)> = sqlx::query_as(
                "SELECT id, project_id FROM emails WHERE attachment_count > 0 \
                 AND received_at < ?1 AND (?2 IS NULL OR project_id = ?2) LIMIT ?3",
            )
            .bind(before)
            .bind(scope.project_id())
            .bind(BATCH)
            .fetch_all(&mut *tx)
            .await?;
            if batch.is_empty() {
                break;
            }
            for (email_id, project_id) in &batch {
                self.queue_file_deletion(
                    &mut tx,
                    &BlobStore::attachments_path(*project_id, *email_id),
                )
                .await?;
            }
            let ids: Vec<Uuid> = batch.iter().map(|(id, _)| *id).collect();
            let mut delete =
                QueryBuilder::<Sqlite>::new("DELETE FROM email_attachments WHERE email_id IN ");
            push_ids(&mut delete, &ids);
            delete.build().execute(&mut *tx).await?;
            let mut update = QueryBuilder::<Sqlite>::new(
                "UPDATE emails SET attachment_count = 0, attachment_size = 0, \
                 raw_state = 'strip_pending' WHERE id IN ",
            );
            push_ids(&mut update, &ids);
            update.build().execute(&mut *tx).await?;
            tx.commit().await?;
            total += batch.len() as u64;
        }
        self.process_pending_deletions().await?;
        self.strip_pending_messages().await?;
        if total > 0 {
            self.events().publish(Event::EmailsChanged {
                project_id: scope.project_id(),
            });
            self.reclaim_space().await?;
        }
        Ok(Affected { emails: total })
    }

    /// One complete housekeeping pass: finish interrupted work, expire old
    /// mail, remove orphaned files and return free space to the file system.
    pub async fn run_maintenance(&self, now: Timestamp) -> Result<MaintenanceReport> {
        self.process_pending_deletions().await?;
        let stripped_emails = {
            let _guard = self.maintenance_lock().lock().await;
            self.strip_pending_messages().await?
        };
        let expired_emails = self.delete_expired(now).await?.emails;
        let removed_orphans = self.remove_orphans(ORPHAN_MIN_AGE).await?;
        self.purge_deleted_content().await?;
        self.reclaim_space().await?;
        sqlx::query("PRAGMA optimize")
            .execute(self.db().writer())
            .await?;
        Ok(MaintenanceReport {
            expired_emails,
            stripped_emails,
            removed_orphans,
        })
    }

    /// Deletes message directories that no database row refers to, once they
    /// are at least `min_age` old.
    pub async fn remove_orphans(&self, min_age: Duration) -> Result<u64> {
        let _guard = self.maintenance_lock().lock().await;
        let blobs = self.blobs().clone();
        let candidates = tokio::task::spawn_blocking(move || {
            blobs.remove_stale_staging(min_age)?;
            blobs.messages_older_than(min_age)
        })
        .await??;

        let mut removed = 0;
        for chunk in candidates.chunks(usize::try_from(BATCH).unwrap_or(200)) {
            let ids: Vec<Uuid> = chunk.iter().map(|message| message.email_id).collect();
            let mut query =
                QueryBuilder::<Sqlite>::new("SELECT id, project_id FROM emails WHERE id IN ");
            push_ids(&mut query, &ids);
            let existing: Vec<(Uuid, Uuid)> =
                query.build_query_as().fetch_all(self.db().reader()).await?;
            // A directory is legitimate only at the exact path its row implies.
            let expected: std::collections::HashSet<String> = existing
                .into_iter()
                .map(|(id, project_id)| BlobStore::message_path(project_id, id))
                .collect();
            let orphans: Vec<String> = chunk
                .iter()
                .filter(|message| !expected.contains(&message.relative_path))
                .map(|message| message.relative_path.clone())
                .collect();
            if orphans.is_empty() {
                continue;
            }
            let blobs = self.blobs().clone();
            removed += tokio::task::spawn_blocking(move || {
                let mut removed = 0;
                for path in orphans {
                    match blobs.remove(&path) {
                        Ok(()) => removed += 1,
                        Err(error) => {
                            tracing::warn!(%error, %path, "could not remove orphaned files");
                        }
                    }
                }
                removed
            })
            .await?;
        }
        Ok(removed)
    }

    /// Erases what deletions leave behind: merges the search index so deleted
    /// terms are dropped (freed pages are zeroed by `secure_delete`), then
    /// truncates the write-ahead log. Does nothing if nothing was deleted.
    ///
    /// This costs time proportional to the size of the index, so it runs once
    /// per cleanup rather than once per message.
    pub(crate) async fn purge_deleted_content(&self) -> Result<()> {
        if !self.take_search_index_dirty() {
            return Ok(());
        }
        let purge = async {
            let writer = self.db().writer();
            sqlx::query("INSERT INTO email_search (email_search) VALUES ('optimize')")
                .execute(writer)
                .await?;
            sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
                .execute(writer)
                .await?;
            Ok(())
        };
        let result = purge.await;
        if result.is_err() {
            self.mark_search_index_dirty();
        }
        result
    }

    /// Returns free database pages to the file system when worthwhile. This is
    /// an incremental vacuum, never a full rewrite of the database.
    pub async fn reclaim_space(&self) -> Result<()> {
        let writer = self.db().writer();
        let free_pages: i64 = sqlx::query_scalar("PRAGMA freelist_count")
            .fetch_one(writer)
            .await?;
        let page_size: i64 = sqlx::query_scalar("PRAGMA page_size")
            .fetch_one(writer)
            .await?;
        if free_pages.saturating_mul(page_size) < RECLAIM_THRESHOLD_BYTES {
            return Ok(());
        }
        sqlx::query("PRAGMA incremental_vacuum")
            .execute(writer)
            .await?;
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(writer)
            .await?;
        Ok(())
    }

    pub(crate) async fn queue_file_deletion(
        &self,
        tx: &mut Transaction<'static, Sqlite>,
        relative_path: &str,
    ) -> Result<()> {
        sqlx::query(
            "INSERT INTO pending_file_deletions (id, relative_path, created_at) VALUES (?1, ?2, ?3)",
        )
        .bind(Uuid::now_v7())
        .bind(relative_path)
        .bind(Timestamp::now())
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Removes queued files. Entries that fail stay queued for the next pass.
    pub(crate) async fn process_pending_deletions(&self) -> Result<()> {
        // UUIDv7 ids ascend with time, so this walks the queue exactly once.
        let mut after = Uuid::nil();
        loop {
            let batch: Vec<(Uuid, String)> = sqlx::query_as(
                "SELECT id, relative_path FROM pending_file_deletions \
                 WHERE id > ?1 ORDER BY id LIMIT ?2",
            )
            .bind(after)
            .bind(BATCH)
            .fetch_all(self.db().reader())
            .await?;
            let Some((last, _)) = batch.last() else {
                return Ok(());
            };
            after = *last;

            let blobs = self.blobs().clone();
            let done = tokio::task::spawn_blocking(move || {
                batch
                    .into_iter()
                    .filter_map(|(id, path)| match blobs.remove(&path) {
                        Ok(()) => Some(id),
                        Err(error) => {
                            tracing::warn!(%error, %path, "file deletion failed; will retry");
                            None
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .await?;
            if done.is_empty() {
                continue;
            }
            let mut query =
                QueryBuilder::<Sqlite>::new("DELETE FROM pending_file_deletions WHERE id IN ");
            push_ids(&mut query, &done);
            query.build().execute(self.db().writer()).await?;
        }
    }

    /// Rewrites raw messages whose attachments were cleared. Callers hold the
    /// maintenance lock.
    async fn strip_pending_messages(&self) -> Result<u64> {
        let mut total = 0;
        let mut after = Uuid::nil();
        loop {
            let batch: Vec<(Uuid, Uuid)> = sqlx::query_as(
                "SELECT id, project_id FROM emails \
                 WHERE raw_state = 'strip_pending' AND id > ?1 ORDER BY id LIMIT ?2",
            )
            .bind(after)
            .bind(BATCH)
            .fetch_all(self.db().reader())
            .await?;
            let Some((last, _)) = batch.last() else {
                return Ok(total);
            };
            after = *last;

            for (email_id, project_id) in batch {
                let blobs = self.blobs().clone();
                let outcome = tokio::task::spawn_blocking(move || {
                    match std::fs::read(blobs.raw_file(project_id, email_id)) {
                        Ok(raw) => blobs
                            .replace_raw(project_id, email_id, &mime::strip_attachments(&raw))
                            .map(Some),
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                        Err(error) => Err(error),
                    }
                })
                .await?;
                match outcome {
                    Ok(size) => {
                        sqlx::query(
                            "UPDATE emails SET raw_state = 'stripped', \
                             raw_size = COALESCE(?2, 0) WHERE id = ?1",
                        )
                        .bind(email_id)
                        .bind(size.map(|size| i64::try_from(size).unwrap_or(i64::MAX)))
                        .execute(self.db().writer())
                        .await?;
                        total += 1;
                    }
                    Err(error) => {
                        tracing::warn!(%error, %email_id, "could not strip attachments; will retry");
                    }
                }
            }
        }
    }

    async fn delete_before(&self, scope: Scope, before: Timestamp) -> Result<u64> {
        let mut total = 0;
        loop {
            let deleted = self
                .delete_batch(&Selection::ReceivedBefore { scope, before })
                .await?;
            total += deleted;
            if deleted == 0 {
                return Ok(total);
            }
        }
    }

    async fn delete_batch(&self, selection: &Selection<'_>) -> Result<u64> {
        let mut query = QueryBuilder::<Sqlite>::new("SELECT id, project_id FROM emails WHERE ");
        match selection {
            Selection::Ids(ids) => {
                if ids.is_empty() {
                    return Ok(0);
                }
                query.push("id IN ");
                push_ids(&mut query, ids);
            }
            Selection::ReceivedBefore { scope, before } => {
                query.push("received_at < ").push_bind(*before);
                if let Scope::Project(project_id) = scope {
                    query.push(" AND project_id = ").push_bind(*project_id);
                }
                query.push(" LIMIT ").push_bind(BATCH);
            }
        }

        let mut tx = self.db().begin().await?;
        let rows: Vec<(Uuid, Uuid)> = query.build_query_as().fetch_all(&mut *tx).await?;
        if rows.is_empty() {
            return Ok(0);
        }
        for (email_id, project_id) in &rows {
            self.queue_file_deletion(&mut tx, &BlobStore::message_path(*project_id, *email_id))
                .await?;
        }
        let ids: Vec<Uuid> = rows.iter().map(|(id, _)| *id).collect();
        // Recipients, attachments and the search index cascade from here.
        let mut delete = QueryBuilder::<Sqlite>::new("DELETE FROM emails WHERE id IN ");
        push_ids(&mut delete, &ids);
        delete.build().execute(&mut *tx).await?;
        tx.commit().await?;
        self.mark_search_index_dirty();
        Ok(rows.len() as u64)
    }

    async fn after_deletion(&self, deleted: u64, project_id: Option<Uuid>) -> Result<()> {
        self.process_pending_deletions().await?;
        if deleted > 0 {
            self.events().publish(Event::EmailsChanged { project_id });
        }
        Ok(())
    }
}

/// Appends `(?, ?, …)` with every id bound as a parameter.
fn push_ids(builder: &mut QueryBuilder<Sqlite>, ids: &[Uuid]) {
    let mut list = builder.separated(", ");
    list.push_unseparated("(");
    for id in ids {
        list.push_bind(*id);
    }
    list.push_unseparated(")");
}
