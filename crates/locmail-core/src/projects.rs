//! Project management. A project owns one SMTP credential, its settings and
//! every message delivered with that credential.

use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use sqlx::Row as _;
use sqlx::sqlite::SqliteRow;
use uuid::Uuid;

use crate::Core;
use crate::credentials::NewCredential;
use crate::error::{CoreError, Result};
use crate::events::Event;
use crate::storage::blob::BlobStore;
use crate::text;
use crate::types::{Retention, Secret, Timestamp};

const MAX_NAME_CHARS: usize = 100;
const MAX_DESCRIPTION_CHARS: usize = 500;
const MAX_PROJECTS: i64 = 1_000;

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub smtp_username: String,
    /// `null` only if it cannot be decrypted because `secrets.key` was lost or
    /// replaced. Rotating the credentials fixes that.
    pub smtp_password: Option<Secret>,
    pub credential_created_at: Timestamp,
    /// When a message was last accepted with the current credential.
    pub credential_last_used_at: Option<Timestamp>,
    pub settings: ProjectSettings,
    pub usage: ProjectUsage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectSettings {
    pub smtp_enabled: bool,
    /// `null` inherits the global retention period.
    pub retention_days: Option<Retention>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectUsage {
    pub email_count: i64,
    pub unread_count: i64,
    pub attachment_count: i64,
    /// Size of the raw messages on disk.
    pub content_bytes: i64,
    /// Size of the extracted attachment files.
    pub attachment_bytes: i64,
    pub last_email_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectDetails {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

impl ProjectDetails {
    fn validated(&self) -> Result<(String, String)> {
        let name = self.name.trim();
        let description = self.description.trim();
        if name.is_empty() {
            return Err(CoreError::validation("project name is required"));
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(CoreError::validation(format!(
                "project name must be at most {MAX_NAME_CHARS} characters"
            )));
        }
        if name.chars().any(text::is_unsafe_char) {
            return Err(CoreError::validation(
                "project name contains control characters",
            ));
        }
        if description.chars().count() > MAX_DESCRIPTION_CHARS {
            return Err(CoreError::validation(format!(
                "description must be at most {MAX_DESCRIPTION_CHARS} characters"
            )));
        }
        if description
            .chars()
            .any(|c| c != '\n' && c != '\r' && c != '\t' && text::is_unsafe_char(c))
        {
            return Err(CoreError::validation(
                "description contains control characters",
            ));
        }
        Ok((name.to_owned(), description.to_owned()))
    }
}

/// A project as stored: the password is still sealed.
struct StoredProject {
    project: Project,
    credential_id: Uuid,
    password_sealed: Vec<u8>,
}

impl<'r> FromRow<'r, SqliteRow> for StoredProject {
    fn from_row(row: &'r SqliteRow) -> Result<Self, sqlx::Error> {
        let project = Project {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            smtp_username: row.try_get("username")?,
            smtp_password: None,
            credential_created_at: row.try_get("credential_created_at")?,
            credential_last_used_at: row.try_get("last_used_at")?,
            settings: ProjectSettings {
                smtp_enabled: row.try_get("smtp_enabled")?,
                retention_days: row.try_get("retention_days")?,
            },
            usage: ProjectUsage {
                email_count: row.try_get("email_count")?,
                unread_count: row.try_get("unread_count")?,
                attachment_count: row.try_get("attachment_count")?,
                content_bytes: row.try_get("content_bytes")?,
                attachment_bytes: row.try_get("attachment_bytes")?,
                last_email_at: row.try_get("last_email_at")?,
            },
        };
        Ok(Self {
            project,
            credential_id: row.try_get("credential_id")?,
            password_sealed: row.try_get("password_sealed")?,
        })
    }
}

/// Lists projects with usage. `?1` restricts to one project when not NULL; the
/// same restriction is applied inside the aggregate so a single-project lookup
/// only scans that project's index range.
const SELECT_PROJECTS: &str = "\
SELECT p.id, p.name, p.description, p.created_at, p.updated_at, \
       c.id AS credential_id, c.username, c.password_sealed, \
       c.created_at AS credential_created_at, c.last_used_at, \
       s.smtp_enabled, s.retention_days, \
       COALESCE(u.email_count, 0) AS email_count, \
       COALESCE(u.unread_count, 0) AS unread_count, \
       COALESCE(u.attachment_count, 0) AS attachment_count, \
       COALESCE(u.content_bytes, 0) AS content_bytes, \
       COALESCE(u.attachment_bytes, 0) AS attachment_bytes, \
       (SELECT MAX(e.received_at) FROM emails e WHERE e.project_id = p.id) AS last_email_at \
FROM projects p \
JOIN project_settings s ON s.project_id = p.id \
JOIN smtp_credentials c ON c.project_id = p.id \
LEFT JOIN ( \
    SELECT project_id, \
           COUNT(*) AS email_count, \
           SUM(is_read = 0) AS unread_count, \
           SUM(attachment_count) AS attachment_count, \
           SUM(raw_size) AS content_bytes, \
           SUM(attachment_size) AS attachment_bytes \
    FROM emails \
    WHERE ?1 IS NULL OR project_id = ?1 \
    GROUP BY project_id \
) u ON u.project_id = p.id \
WHERE ?1 IS NULL OR p.id = ?1 \
ORDER BY p.name COLLATE NOCASE";

impl Core {
    pub async fn list_projects(&self) -> Result<Vec<Project>> {
        let stored: Vec<StoredProject> = sqlx::query_as(SELECT_PROJECTS)
            .bind(None::<Uuid>)
            .fetch_all(self.db().reader())
            .await?;
        Ok(stored.into_iter().map(|row| self.reveal(row)).collect())
    }

    pub async fn project(&self, id: Uuid) -> Result<Project> {
        let stored: StoredProject = sqlx::query_as(SELECT_PROJECTS)
            .bind(Some(id))
            .fetch_optional(self.db().reader())
            .await?
            .ok_or(CoreError::NotFound("project"))?;
        Ok(self.reveal(stored))
    }

    fn reveal(&self, stored: StoredProject) -> Project {
        let mut project = stored.project;
        let password = self
            .vault()
            .unseal(stored.credential_id, &stored.password_sealed);
        if password.is_none() {
            tracing::warn!(
                project_id = %project.id,
                "an SMTP password cannot be decrypted; rotate the credentials"
            );
        }
        project.smtp_password = password.map(Secret::new);
        project
    }

    pub async fn create_project(&self, details: ProjectDetails) -> Result<Project> {
        let (name, description) = details.validated()?;
        let id = Uuid::now_v7();
        let now = Timestamp::now();
        let credential = NewCredential::generate()?;

        let mut tx = self.db().begin().await?;
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM projects")
            .fetch_one(&mut *tx)
            .await?;
        if count >= MAX_PROJECTS {
            return Err(CoreError::Conflict(format!(
                "the limit of {MAX_PROJECTS} projects has been reached"
            )));
        }
        sqlx::query(
            "INSERT INTO projects (id, name, description, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?4)",
        )
        .bind(id)
        .bind(&name)
        .bind(&description)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(name_conflict)?;
        sqlx::query(
            "INSERT INTO project_settings (id, project_id, updated_at) VALUES (?1, ?2, ?3)",
        )
        .bind(Uuid::now_v7())
        .bind(id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        self.insert_credential(&mut tx, id, &credential, now)
            .await?;
        tx.commit().await?;

        self.events().publish(Event::ProjectsChanged);
        self.project(id).await
    }

    pub async fn update_project(&self, id: Uuid, details: ProjectDetails) -> Result<Project> {
        let (name, description) = details.validated()?;
        let result = sqlx::query(
            "UPDATE projects SET name = ?2, description = ?3, updated_at = ?4 WHERE id = ?1",
        )
        .bind(id)
        .bind(name)
        .bind(description)
        .bind(Timestamp::now())
        .execute(self.db().writer())
        .await
        .map_err(name_conflict)?;
        if result.rows_affected() == 0 {
            return Err(CoreError::NotFound("project"));
        }
        self.events().publish(Event::ProjectsChanged);
        self.project(id).await
    }

    pub async fn update_project_settings(
        &self,
        id: Uuid,
        settings: ProjectSettings,
    ) -> Result<Project> {
        let result = sqlx::query(
            "UPDATE project_settings SET smtp_enabled = ?2, retention_days = ?3, updated_at = ?4 \
             WHERE project_id = ?1",
        )
        .bind(id)
        .bind(settings.smtp_enabled)
        .bind(settings.retention_days)
        .bind(Timestamp::now())
        .execute(self.db().writer())
        .await?;
        if result.rows_affected() == 0 {
            return Err(CoreError::NotFound("project"));
        }
        self.events().publish(Event::ProjectsChanged);
        self.project(id).await
    }

    /// Issues a new username and password; the old pair stops working at once,
    /// including for SMTP sessions that are already open.
    pub async fn rotate_credentials(&self, project_id: Uuid) -> Result<Project> {
        let credential = NewCredential::generate()?;
        let mut tx = self.db().begin().await?;
        let removed = sqlx::query("DELETE FROM smtp_credentials WHERE project_id = ?1")
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        if removed.rows_affected() == 0 {
            return Err(CoreError::NotFound("project"));
        }
        self.insert_credential(&mut tx, project_id, &credential, Timestamp::now())
            .await?;
        tx.commit().await?;

        self.events().publish(Event::ProjectsChanged);
        self.project(project_id).await
    }

    async fn insert_credential(
        &self,
        tx: &mut sqlx::Transaction<'static, sqlx::Sqlite>,
        project_id: Uuid,
        credential: &NewCredential,
        now: Timestamp,
    ) -> Result<()> {
        let sealed = self.vault().seal(credential.id, &credential.password)?;
        sqlx::query(
            "INSERT INTO smtp_credentials \
             (id, project_id, username, password_hash, password_sealed, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(credential.id)
        .bind(project_id)
        .bind(&credential.username)
        .bind(credential.password_hash().as_slice())
        .bind(sealed)
        .bind(now)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Removes a project with its credentials, messages and files.
    pub async fn delete_project(&self, id: Uuid) -> Result<()> {
        let mut tx = self.db().begin().await?;
        let removed = sqlx::query("DELETE FROM projects WHERE id = ?1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if removed.rows_affected() == 0 {
            return Err(CoreError::NotFound("project"));
        }
        self.queue_file_deletion(&mut tx, &BlobStore::project_path(id))
            .await?;
        tx.commit().await?;

        self.events().publish(Event::ProjectsChanged);
        self.events().publish(Event::EmailsChanged {
            project_id: Some(id),
        });
        self.process_pending_deletions().await?;
        self.mark_search_index_dirty();
        self.purge_deleted_content().await?;
        Ok(())
    }
}

fn name_conflict(error: sqlx::Error) -> CoreError {
    match &error {
        sqlx::Error::Database(database) if database.is_unique_violation() => {
            CoreError::Conflict("a project with this name already exists".into())
        }
        _ => error.into(),
    }
}
