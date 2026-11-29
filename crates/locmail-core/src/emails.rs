//! Reading, searching and updating captured messages.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, QueryBuilder, Sqlite};
use uuid::Uuid;

use crate::Core;
use crate::error::{CoreError, Result};
use crate::events::Event;
use crate::mime::{self, Header, Mailbox};
use crate::types::Timestamp;

pub const DEFAULT_PAGE_SIZE: u32 = 25;
pub const MAX_PAGE_SIZE: u32 = 100;
const MAX_PAGE: u32 = 100_000;
const MAX_FILTER_CHARS: usize = 200;
const MAX_SEARCH_TERMS: usize = 12;
/// Largest raw source returned for on-screen viewing.
const RAW_PREVIEW_BYTES: u64 = 1024 * 1024;

/// A row of the inbox list: no bodies, no headers, no joins on large tables.
#[derive(Debug, Clone, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EmailSummary {
    pub id: Uuid,
    pub project_id: Uuid,
    pub project_name: String,
    pub subject: String,
    pub from_name: Option<String>,
    pub from_address: String,
    /// Recipient addresses joined with commas, `To` first.
    pub to_summary: String,
    pub preview: String,
    pub received_at: Timestamp,
    /// Size of the raw message in bytes.
    pub size: i64,
    pub attachment_count: i64,
    pub is_read: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
#[sqlx(rename_all = "lowercase")]
pub enum RecipientKind {
    To,
    Cc,
    Bcc,
}

#[derive(Debug, Clone, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EmailRecipient {
    pub kind: RecipientKind,
    pub address: String,
    pub name: Option<String>,
    /// False for a header recipient that was not given in `RCPT TO`.
    pub in_envelope: bool,
}

#[derive(Debug, Clone, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: Uuid,
    pub filename: String,
    pub content_type: String,
    pub content_id: Option<String>,
    pub is_inline: bool,
    pub size: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EmailDetail {
    #[serde(flatten)]
    pub summary: EmailSummary,
    pub message_id: Option<String>,
    /// The `Date` header, if present and valid.
    pub sent_at: Option<Timestamp>,
    pub envelope_from: String,
    pub recipients: Vec<EmailRecipient>,
    pub reply_to: Vec<Mailbox>,
    pub headers: Vec<Header>,
    /// Plain-text view; converted from HTML when there is no text part.
    pub text_body: Option<String>,
    pub text_truncated: bool,
    /// Whether the message has a real plain-text part.
    pub has_text: bool,
    pub has_html: bool,
    /// The HTML refers to images or styles on remote servers.
    pub has_remote_content: bool,
    pub attachments: Vec<Attachment>,
    /// Attachment data has been cleared from this message.
    pub attachments_cleared: bool,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RawSource {
    pub content: String,
    pub truncated: bool,
    pub size: u64,
}

/// A stored file ready to be streamed to the user.
#[derive(Debug, Clone)]
pub struct StoredFile {
    pub path: PathBuf,
    pub filename: String,
    pub content_type: String,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum EmailSort {
    #[default]
    ReceivedAt,
    Subject,
    Sender,
    Size,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum SortOrder {
    Asc,
    #[default]
    Desc,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[into_params(parameter_in = Query, rename_all = "camelCase")]
pub struct EmailQuery {
    pub project_id: Option<Uuid>,
    /// Words to find in the subject, addresses or body.
    pub search: Option<String>,
    /// Substring of the sender's name or address.
    pub sender: Option<String>,
    /// Substring of any recipient's name or address.
    pub recipient: Option<String>,
    #[param(value_type = Option<String>, format = DateTime)]
    pub received_after: Option<Timestamp>,
    /// Exclusive upper bound.
    #[param(value_type = Option<String>, format = DateTime)]
    pub received_before: Option<Timestamp>,
    pub has_attachments: Option<bool>,
    pub unread: Option<bool>,
    #[param(inline)]
    pub sort: Option<EmailSort>,
    #[param(inline)]
    pub order: Option<SortOrder>,
    /// Starts at 1.
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EmailPage {
    pub items: Vec<EmailSummary>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
}

pub(crate) const SUMMARY_COLUMNS: &str = "SELECT e.id, e.project_id, p.name AS project_name, \
    e.subject, e.from_name, e.from_address, e.to_summary, e.preview, e.received_at, \
    e.raw_size AS size, e.attachment_count, e.is_read \
    FROM emails e JOIN projects p ON p.id = e.project_id";

impl Core {
    pub async fn list_emails(&self, query: &EmailQuery) -> Result<EmailPage> {
        let page = query.page.unwrap_or(1).clamp(1, MAX_PAGE);
        let page_size = query
            .page_size
            .unwrap_or(DEFAULT_PAGE_SIZE)
            .clamp(1, MAX_PAGE_SIZE);
        let filters = Filters::new(query)?;

        let mut count = QueryBuilder::<Sqlite>::new("SELECT COUNT(*) FROM emails e");
        filters.apply(&mut count);
        let total: i64 = count
            .build_query_scalar()
            .fetch_one(self.db().reader())
            .await?;

        let mut select = QueryBuilder::<Sqlite>::new(SUMMARY_COLUMNS);
        filters.apply(&mut select);
        // Only these static fragments are ever interpolated into the SQL.
        let column = match query.sort.unwrap_or_default() {
            EmailSort::ReceivedAt => "e.received_at",
            EmailSort::Subject => "e.subject COLLATE NOCASE",
            EmailSort::Sender => "e.from_address COLLATE NOCASE",
            EmailSort::Size => "e.raw_size",
        };
        let direction = match query.order.unwrap_or_default() {
            SortOrder::Asc => "ASC",
            SortOrder::Desc => "DESC",
        };
        select
            .push(" ORDER BY ")
            .push(column)
            .push(" ")
            .push(direction)
            .push(", e.id ")
            .push(direction)
            .push(" LIMIT ")
            .push_bind(i64::from(page_size))
            .push(" OFFSET ")
            .push_bind(i64::from(page - 1) * i64::from(page_size));
        let items = select
            .build_query_as()
            .fetch_all(self.db().reader())
            .await?;

        Ok(EmailPage {
            items,
            total,
            page,
            page_size,
        })
    }

    pub async fn email(&self, id: Uuid) -> Result<EmailDetail> {
        let record = self.email_record(id).await?;
        let recipients = sqlx::query_as(
            "SELECT kind, address, name, in_envelope FROM email_recipients \
             WHERE email_id = ?1 ORDER BY position",
        )
        .bind(id)
        .fetch_all(self.db().reader())
        .await?;
        let attachments = sqlx::query_as(
            "SELECT id, filename, content_type, content_id, is_inline, size \
             FROM email_attachments WHERE email_id = ?1 ORDER BY position",
        )
        .bind(id)
        .fetch_all(self.db().reader())
        .await?;
        let raw = self.read_raw(record.summary.project_id, id).await?;
        let content = tokio::task::spawn_blocking(move || mime::content(&raw)).await?;

        Ok(EmailDetail {
            summary: record.summary,
            message_id: record.message_id,
            sent_at: record.sent_at,
            envelope_from: record.envelope_from,
            recipients,
            reply_to: content.reply_to,
            headers: content.headers,
            text_body: content.text,
            text_truncated: content.text_truncated,
            has_text: record.has_text,
            has_html: record.has_html,
            has_remote_content: content.has_remote_content,
            attachments,
            attachments_cleared: record.raw_state != "full",
        })
    }

    /// Sanitised HTML for the sandboxed preview.
    pub async fn email_html(&self, id: Uuid, allow_remote: bool) -> Result<String> {
        let project_id = self.email_project(id).await?;
        let raw = self.read_raw(project_id, id).await?;
        tokio::task::spawn_blocking(move || mime::render_html(&raw, allow_remote))
            .await?
            .map(|html| html.document)
            .ok_or(CoreError::NotFound("HTML body"))
    }

    /// The beginning of the raw source, for on-screen viewing.
    pub async fn email_raw_preview(&self, id: Uuid) -> Result<RawSource> {
        let project_id = self.email_project(id).await?;
        let path = self.blobs().raw_file(project_id, id);
        tokio::task::spawn_blocking(move || {
            use std::io::Read as _;
            let file = std::fs::File::open(path).map_err(missing_file)?;
            let size = file.metadata()?.len();
            let mut bytes = Vec::new();
            file.take(RAW_PREVIEW_BYTES).read_to_end(&mut bytes)?;
            Ok(RawSource {
                content: String::from_utf8_lossy(&bytes).into_owned(),
                truncated: size > RAW_PREVIEW_BYTES,
                size,
            })
        })
        .await?
    }

    /// The complete raw source as a downloadable `.eml` file.
    pub async fn email_raw_file(&self, id: Uuid) -> Result<StoredFile> {
        let project_id = self.email_project(id).await?;
        Ok(StoredFile {
            path: self.blobs().raw_file(project_id, id),
            filename: format!("{}.eml", id.simple()),
            content_type: "message/rfc822".to_owned(),
        })
    }

    /// Resolves an attachment, requiring that it belongs to the given message.
    pub async fn attachment_file(&self, email_id: Uuid, attachment_id: Uuid) -> Result<StoredFile> {
        let row: Option<(Uuid, String, String)> = sqlx::query_as(
            "SELECT e.project_id, a.filename, a.content_type FROM email_attachments a \
             JOIN emails e ON e.id = a.email_id WHERE a.id = ?1 AND a.email_id = ?2",
        )
        .bind(attachment_id)
        .bind(email_id)
        .fetch_optional(self.db().reader())
        .await?;
        let (project_id, filename, content_type) = row.ok_or(CoreError::NotFound("attachment"))?;
        Ok(StoredFile {
            path: self
                .blobs()
                .attachment_file(project_id, email_id, attachment_id),
            filename,
            content_type,
        })
    }

    pub async fn set_email_read(&self, id: Uuid, is_read: bool) -> Result<()> {
        // Updating only on change avoids a write and an event for no-ops.
        let changed: Option<Uuid> = sqlx::query_scalar(
            "UPDATE emails SET is_read = ?2 WHERE id = ?1 AND is_read <> ?2 RETURNING project_id",
        )
        .bind(id)
        .bind(is_read)
        .fetch_optional(self.db().writer())
        .await?;
        match changed {
            Some(project_id) => {
                self.events().publish(Event::EmailsChanged {
                    project_id: Some(project_id),
                });
                Ok(())
            }
            None => self.email_project(id).await.map(drop),
        }
    }

    async fn email_project(&self, id: Uuid) -> Result<Uuid> {
        sqlx::query_scalar("SELECT project_id FROM emails WHERE id = ?1")
            .bind(id)
            .fetch_optional(self.db().reader())
            .await?
            .ok_or(CoreError::NotFound("email"))
    }

    async fn email_record(&self, id: Uuid) -> Result<EmailRecord> {
        sqlx::query_as(
            "SELECT e.id, e.project_id, p.name AS project_name, e.subject, e.from_name, \
             e.from_address, e.to_summary, e.preview, e.received_at, e.raw_size AS size, \
             e.attachment_count, e.is_read, e.message_id, e.sent_at, e.envelope_from, \
             e.has_text, e.has_html, e.raw_state \
             FROM emails e JOIN projects p ON p.id = e.project_id WHERE e.id = ?1",
        )
        .bind(id)
        .fetch_optional(self.db().reader())
        .await?
        .ok_or(CoreError::NotFound("email"))
    }

    async fn read_raw(&self, project_id: Uuid, id: Uuid) -> Result<Vec<u8>> {
        tokio::fs::read(self.blobs().raw_file(project_id, id))
            .await
            .map_err(missing_file)
    }
}

/// A file that vanished means the message was deleted while being opened.
fn missing_file(error: std::io::Error) -> CoreError {
    if error.kind() == std::io::ErrorKind::NotFound {
        CoreError::NotFound("email source")
    } else {
        error.into()
    }
}

#[derive(FromRow)]
struct EmailRecord {
    #[sqlx(flatten)]
    summary: EmailSummary,
    message_id: Option<String>,
    sent_at: Option<Timestamp>,
    envelope_from: String,
    has_text: bool,
    has_html: bool,
    raw_state: String,
}

/// Validated filter values shared by the count and page queries.
struct Filters {
    project_id: Option<Uuid>,
    full_text: Option<String>,
    subject_pattern: Option<String>,
    sender_pattern: Option<String>,
    recipient_pattern: Option<String>,
    received_after: Option<Timestamp>,
    received_before: Option<Timestamp>,
    has_attachments: Option<bool>,
    unread: Option<bool>,
}

impl Filters {
    fn new(query: &EmailQuery) -> Result<Self> {
        let search = bounded(query.search.as_deref(), "search")?;
        let full_text = search.and_then(fts_expression);
        // Punctuation-only input has no searchable words; match it literally.
        let subject_pattern = search.filter(|_| full_text.is_none()).map(like_pattern);
        Ok(Self {
            project_id: query.project_id,
            full_text,
            subject_pattern,
            sender_pattern: bounded(query.sender.as_deref(), "sender")?.map(like_pattern),
            recipient_pattern: bounded(query.recipient.as_deref(), "recipient")?.map(like_pattern),
            received_after: query.received_after,
            received_before: query.received_before,
            has_attachments: query.has_attachments,
            unread: query.unread,
        })
    }

    fn apply(&self, builder: &mut QueryBuilder<Sqlite>) {
        builder.push(" WHERE 1 = 1");
        if let Some(project_id) = self.project_id {
            builder.push(" AND e.project_id = ").push_bind(project_id);
        }
        if let Some(expression) = &self.full_text {
            builder
                .push(
                    " AND e.id IN (SELECT m.email_id FROM email_search \
                     JOIN email_search_map m ON m.doc_id = email_search.rowid \
                     WHERE email_search MATCH ",
                )
                .push_bind(expression.clone())
                .push(")");
        }
        if let Some(pattern) = &self.subject_pattern {
            builder
                .push(" AND e.subject LIKE ")
                .push_bind(pattern.clone())
                .push(" ESCAPE '\\'");
        }
        if let Some(pattern) = &self.sender_pattern {
            builder
                .push(" AND (e.from_address LIKE ")
                .push_bind(pattern.clone())
                .push(" ESCAPE '\\' OR e.from_name LIKE ")
                .push_bind(pattern.clone())
                .push(" ESCAPE '\\' OR e.envelope_from LIKE ")
                .push_bind(pattern.clone())
                .push(" ESCAPE '\\')");
        }
        if let Some(pattern) = &self.recipient_pattern {
            builder
                .push(
                    " AND EXISTS (SELECT 1 FROM email_recipients r WHERE r.email_id = e.id \
                     AND (r.address LIKE ",
                )
                .push_bind(pattern.clone())
                .push(" ESCAPE '\\' OR r.name LIKE ")
                .push_bind(pattern.clone())
                .push(" ESCAPE '\\'))");
        }
        if let Some(after) = self.received_after {
            builder.push(" AND e.received_at >= ").push_bind(after);
        }
        if let Some(before) = self.received_before {
            builder.push(" AND e.received_at < ").push_bind(before);
        }
        if let Some(wanted) = self.has_attachments {
            builder.push(if wanted {
                " AND e.attachment_count > 0"
            } else {
                " AND e.attachment_count = 0"
            });
        }
        if let Some(unread) = self.unread {
            builder.push(" AND e.is_read = ").push_bind(!unread);
        }
    }
}

fn bounded<'a>(value: Option<&'a str>, field: &str) -> Result<Option<&'a str>> {
    let value = value.map(str::trim).filter(|value| !value.is_empty());
    match value {
        Some(value) if value.chars().count() > MAX_FILTER_CHARS => Err(CoreError::validation(
            format!("{field} filter must be at most {MAX_FILTER_CHARS} characters"),
        )),
        other => Ok(other),
    }
}

/// Builds an FTS5 query where every word is a quoted prefix term, so user
/// input can never be interpreted as query syntax.
fn fts_expression(search: &str) -> Option<String> {
    let terms: Vec<String> = search
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .take(MAX_SEARCH_TERMS)
        .map(|word| format!("\"{}\"*", word.replace(['"', '\0'], " ")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// A `LIKE` pattern matching `value` literally anywhere in the column.
fn like_pattern(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_input_is_always_quoted() {
        assert_eq!(
            fts_expression("hello world").unwrap(),
            "\"hello\"* \"world\"*"
        );
        assert_eq!(
            fts_expression("a\" OR subject:x NOT (").unwrap(),
            "\"a \"* \"OR\"* \"subject:x\"* \"NOT\"*"
        );
        assert_eq!(fts_expression("@ - *"), None);
    }

    #[test]
    fn like_patterns_escape_wildcards() {
        assert_eq!(like_pattern("50%_off\\"), "%50\\%\\_off\\\\%");
    }
}
