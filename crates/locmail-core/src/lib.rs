//! The LOC MAIL core engine: projects, captured mail, storage, retention and
//! notification events, backed by SQLite and the local file system.
//!
//! This crate performs no network I/O. The SMTP receiver and the HTTP API are
//! separate crates that drive a [`Core`], which keeps every interface on the
//! same database and the same rules.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use locmail_local::DataDir;
use tokio::sync::{Mutex, Semaphore, broadcast};

mod credentials;
mod dashboard;
mod database;
mod emails;
mod error;
mod events;
mod ingest;
mod maintenance;
mod mime;
mod notifications;
mod projects;
mod settings;
mod storage;
mod text;
mod types;
mod vault;

pub use credentials::{SmtpAuthOutcome, SmtpIdentity};
pub use dashboard::{ActivityPoint, Overview};
pub use emails::{
    Attachment, DEFAULT_PAGE_SIZE, EmailDetail, EmailPage, EmailQuery, EmailRecipient, EmailSort,
    EmailSummary, MAX_PAGE_SIZE, RawSource, RecipientKind, SortOrder, StoredFile,
};
pub use error::{CoreError, Result};
pub use events::Event;
pub use ingest::{Envelope, IngestError};
pub use maintenance::{Affected, MaintenanceReport, Scope};
pub use mime::{Header, Mailbox};
pub use notifications::Notification;
pub use projects::{Project, ProjectDetails, ProjectSettings, ProjectUsage};
pub use settings::{GeneralSettings, NotificationSettings, Settings};
pub use storage::stats::{ProjectStorage, StorageReport};
pub use types::{Retention, Secret, Timestamp};

/// Messages parsed and written at the same time. Further deliveries wait.
const CONCURRENT_INGESTS: usize = 8;

/// Handle to the engine's state. Cheap to clone and safe to share.
#[derive(Debug, Clone)]
pub struct Core(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    data_dir: DataDir,
    db: database::Database,
    blobs: storage::blob::BlobStore,
    events: events::EventBus,
    vault: vault::Vault,
    ingest_permits: Semaphore,
    /// Serialises operations that delete or rewrite files.
    maintenance: Mutex<()>,
    /// Set when the search index may still hold terms of deleted messages.
    search_index_dirty: AtomicBool,
}

impl Core {
    /// Opens (creating and migrating as needed) the installation in `data_dir`.
    ///
    /// The caller must hold the instance lock for `data_dir`.
    pub async fn open(data_dir: DataDir) -> Result<Self> {
        data_dir.ensure().map_err(CoreError::internal)?;
        let db = database::Database::open(&data_dir).await?;
        let blobs = storage::blob::BlobStore::open(data_dir.storage_dir())?;
        let vault = vault::Vault::open(&data_dir.secret_key_path())?;
        Ok(Self(Arc::new(Inner {
            data_dir,
            db,
            blobs,
            events: events::EventBus::default(),
            vault,
            ingest_permits: Semaphore::new(CONCURRENT_INGESTS),
            maintenance: Mutex::new(()),
            // A previous run may have stopped before purging.
            search_index_dirty: AtomicBool::new(true),
        })))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.0.events.subscribe()
    }

    /// Waits for in-flight work, then flushes and closes the database.
    pub async fn close(&self) {
        // Holding every permit means no delivery is half way through.
        let all = u32::try_from(CONCURRENT_INGESTS).unwrap_or(u32::MAX);
        match self.0.ingest_permits.acquire_many(all).await {
            Ok(permits) => permits.forget(),
            Err(error) => tracing::debug!(%error, "engine already closed"),
        }
        self.0.ingest_permits.close();
        let _maintenance = self.0.maintenance.lock().await;
        self.0.db.close().await;
    }

    pub fn data_dir(&self) -> &DataDir {
        &self.0.data_dir
    }

    fn db(&self) -> &database::Database {
        &self.0.db
    }

    fn blobs(&self) -> &storage::blob::BlobStore {
        &self.0.blobs
    }

    fn events(&self) -> &events::EventBus {
        &self.0.events
    }

    fn vault(&self) -> &vault::Vault {
        &self.0.vault
    }

    fn ingest_permits(&self) -> &Semaphore {
        &self.0.ingest_permits
    }

    fn maintenance_lock(&self) -> &Mutex<()> {
        &self.0.maintenance
    }

    fn mark_search_index_dirty(&self) {
        self.0.search_index_dirty.store(true, Ordering::Release);
    }

    fn take_search_index_dirty(&self) -> bool {
        self.0.search_index_dirty.swap(false, Ordering::AcqRel)
    }
}
