//! Turning an accepted SMTP transaction into a durably stored message.
//!
//! Order matters: files are written first, then the database transaction
//! commits, and only then is the event published and the SMTP client told the
//! message was accepted. A failure at any step leaves no partial message; a
//! crash between the two writes leaves an unreferenced directory that the
//! orphan sweep removes.

use std::collections::HashSet;
use std::sync::Arc;

use sqlx::{Sqlite, Transaction};
use uuid::Uuid;

use crate::Core;
use crate::credentials::SmtpIdentity;
use crate::emails::{EmailSummary, RecipientKind};
use crate::error::{CoreError, Result};
use crate::events::Event;
use crate::mime::{self, Mailbox, ParsedMessage};
use crate::storage::blob::BlobStore;
use crate::text;
use crate::types::Timestamp;

const MILLIS_PER_HOUR: i64 = 3_600_000;
const SUMMARY_CHARS: usize = 500;

/// The SMTP envelope of an accepted transaction.
#[derive(Debug, Clone)]
pub struct Envelope {
    pub identity: SmtpIdentity,
    pub mail_from: String,
    pub recipients: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    /// The credential was rotated or the project deleted after `AUTH`.
    #[error("the SMTP credential is no longer valid")]
    CredentialRevoked,
    #[error("SMTP access is disabled for this project")]
    SmtpDisabled,
    #[error(transparent)]
    Core(#[from] CoreError),
}

impl From<sqlx::Error> for IngestError {
    fn from(error: sqlx::Error) -> Self {
        Self::Core(error.into())
    }
}

struct Recipient {
    kind: RecipientKind,
    mailbox: Mailbox,
    in_envelope: bool,
}

struct Prepared {
    email_id: Uuid,
    parsed: ParsedMessage,
    attachment_ids: Vec<Uuid>,
    raw_size: i64,
}

impl Core {
    /// Stores a message and announces it. Concurrency is bounded: when every
    /// slot is busy, callers wait, which pushes back on the SMTP client.
    pub async fn ingest(&self, envelope: Envelope, raw: Vec<u8>) -> Result<Uuid, IngestError> {
        let _permit = self
            .ingest_permits()
            .acquire()
            .await
            .map_err(CoreError::internal)?;
        // Cheap rejection before doing any work; re-checked in the transaction.
        self.check_identity(envelope.identity).await?;

        let project_id = envelope.identity.project_id;
        let blobs = self.blobs().clone();
        let raw = Arc::new(raw);
        let prepared = tokio::task::spawn_blocking(move || prepare(&blobs, project_id, &raw))
            .await
            .map_err(CoreError::from)??;

        let email_id = prepared.email_id;
        match self.commit(&envelope, prepared).await {
            Ok(summary) => {
                self.events().publish(Event::EmailReceived {
                    email: Box::new(summary),
                });
                Ok(email_id)
            }
            Err(error) => {
                let blobs = self.blobs().clone();
                let path = BlobStore::message_path(project_id, email_id);
                // The orphan sweep covers us if this removal fails.
                match tokio::task::spawn_blocking(move || blobs.remove(&path)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(cleanup)) => {
                        tracing::warn!(%cleanup, "could not remove files of a rejected message");
                    }
                    Err(join) => tracing::warn!(%join, "cleanup task failed"),
                }
                Err(error)
            }
        }
    }

    async fn check_identity(&self, identity: SmtpIdentity) -> Result<(), IngestError> {
        let enabled: Option<bool> = sqlx::query_scalar(IDENTITY_QUERY)
            .bind(identity.credential_id)
            .bind(identity.project_id)
            .fetch_optional(self.db().reader())
            .await?;
        accept(enabled)
    }

    async fn commit(
        &self,
        envelope: &Envelope,
        prepared: Prepared,
    ) -> Result<EmailSummary, IngestError> {
        let SmtpIdentity {
            project_id,
            credential_id,
        } = envelope.identity;
        let Prepared {
            email_id,
            parsed,
            attachment_ids,
            raw_size,
        } = prepared;
        let now = Timestamp::now();
        let recipients = classify_recipients(&parsed, &envelope.recipients);
        let envelope_from = text::single_line(&envelope.mail_from, 320);
        let (from_name, from_address) = match &parsed.from {
            Some(from) => (from.name.clone(), from.address.clone()),
            None => (None, envelope_from.clone()),
        };
        let attachment_size: i64 = parsed
            .attachments
            .iter()
            .map(|attachment| size_of(attachment.data.len()))
            .sum();
        let to_summary = text::single_line(
            &recipients
                .iter()
                .filter(|r| r.kind == RecipientKind::To)
                .chain(recipients.iter().filter(|r| r.kind != RecipientKind::To))
                .map(|r| r.mailbox.address.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            SUMMARY_CHARS,
        );

        let mut tx = self.db().begin().await?;
        let enabled: Option<bool> = sqlx::query_scalar(IDENTITY_QUERY)
            .bind(credential_id)
            .bind(project_id)
            .fetch_optional(&mut *tx)
            .await?;
        accept(enabled)?;

        sqlx::query(
            "INSERT INTO emails (id, project_id, message_id, subject, from_name, from_address, \
             envelope_from, to_summary, preview, sent_at, received_at, raw_size, \
             attachment_count, attachment_size, has_html, has_text) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        )
        .bind(email_id)
        .bind(project_id)
        .bind(&parsed.message_id)
        .bind(&parsed.subject)
        .bind(&from_name)
        .bind(&from_address)
        .bind(&envelope_from)
        .bind(&to_summary)
        .bind(&parsed.preview)
        .bind(parsed.sent_at)
        .bind(now)
        .bind(raw_size)
        .bind(size_of(parsed.attachments.len()))
        .bind(attachment_size)
        .bind(parsed.has_html)
        .bind(parsed.has_text)
        .execute(&mut *tx)
        .await?;

        insert_recipients(&mut tx, email_id, &recipients).await?;
        for (position, (attachment, id)) in
            parsed.attachments.iter().zip(&attachment_ids).enumerate()
        {
            sqlx::query(
                "INSERT INTO email_attachments (id, email_id, filename, content_type, \
                 content_id, is_inline, size, position) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )
            .bind(id)
            .bind(email_id)
            .bind(&attachment.filename)
            .bind(&attachment.content_type)
            .bind(&attachment.content_id)
            .bind(attachment.is_inline)
            .bind(size_of(attachment.data.len()))
            .bind(size_of(position))
            .execute(&mut *tx)
            .await?;
        }

        index_for_search(
            &mut tx,
            email_id,
            &parsed,
            &join_mailbox(from_name.as_deref(), &from_address),
            &recipients,
        )
        .await?;

        sqlx::query(
            "INSERT INTO activity_hourly (id, project_id, hour_start, received_count, received_bytes) \
             VALUES (?1, ?2, ?3, 1, ?4) \
             ON CONFLICT (project_id, hour_start) DO UPDATE SET \
             received_count = received_count + 1, \
             received_bytes = received_bytes + excluded.received_bytes",
        )
        .bind(Uuid::now_v7())
        .bind(project_id)
        .bind(now.millis() - now.millis().rem_euclid(MILLIS_PER_HOUR))
        .bind(raw_size)
        .execute(&mut *tx)
        .await?;

        sqlx::query("UPDATE smtp_credentials SET last_used_at = ?2 WHERE id = ?1")
            .bind(credential_id)
            .bind(now)
            .execute(&mut *tx)
            .await?;

        let project_name: String = sqlx::query_scalar("SELECT name FROM projects WHERE id = ?1")
            .bind(project_id)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;

        Ok(EmailSummary {
            id: email_id,
            project_id,
            project_name,
            subject: parsed.subject,
            from_name,
            from_address,
            to_summary,
            preview: parsed.preview,
            received_at: now,
            size: raw_size,
            attachment_count: size_of(parsed.attachments.len()),
            is_read: false,
        })
    }
}

const IDENTITY_QUERY: &str = "SELECT s.smtp_enabled FROM smtp_credentials c \
    JOIN project_settings s ON s.project_id = c.project_id \
    WHERE c.id = ?1 AND c.project_id = ?2";

fn accept(smtp_enabled: Option<bool>) -> Result<(), IngestError> {
    match smtp_enabled {
        Some(true) => Ok(()),
        Some(false) => Err(IngestError::SmtpDisabled),
        None => Err(IngestError::CredentialRevoked),
    }
}

/// CPU- and disk-bound work, run off the async executor.
fn prepare(blobs: &BlobStore, project_id: Uuid, raw: &[u8]) -> Result<Prepared> {
    let email_id = Uuid::now_v7();
    let parsed = mime::parse(raw);
    let attachment_ids: Vec<Uuid> = parsed.attachments.iter().map(|_| Uuid::now_v7()).collect();
    blobs.write_message(
        project_id,
        email_id,
        raw,
        attachment_ids
            .iter()
            .copied()
            .zip(parsed.attachments.iter().map(|a| a.data.as_slice())),
    )?;
    Ok(Prepared {
        email_id,
        parsed,
        attachment_ids,
        raw_size: size_of(raw.len()),
    })
}

/// Merges header recipients with the envelope. Envelope recipients that no
/// header mentions were blind-copied.
fn classify_recipients(parsed: &ParsedMessage, envelope: &[String]) -> Vec<Recipient> {
    let envelope: Vec<String> = envelope
        .iter()
        .map(|address| text::single_line(address, 320))
        .collect();
    let in_envelope: HashSet<String> = envelope.iter().map(|a| a.to_lowercase()).collect();
    let mut mentioned = HashSet::new();
    let mut recipients = Vec::new();
    for (kind, list) in [
        (RecipientKind::To, &parsed.to),
        (RecipientKind::Cc, &parsed.cc),
        (RecipientKind::Bcc, &parsed.bcc),
    ] {
        for mailbox in list {
            let key = mailbox.address.to_lowercase();
            recipients.push(Recipient {
                kind,
                in_envelope: in_envelope.contains(&key),
                mailbox: mailbox.clone(),
            });
            mentioned.insert(key);
        }
    }
    for address in envelope {
        if mentioned.insert(address.to_lowercase()) {
            recipients.push(Recipient {
                kind: RecipientKind::Bcc,
                mailbox: Mailbox {
                    name: None,
                    address,
                },
                in_envelope: true,
            });
        }
    }
    recipients
}

async fn insert_recipients(
    tx: &mut Transaction<'static, Sqlite>,
    email_id: Uuid,
    recipients: &[Recipient],
) -> Result<(), sqlx::Error> {
    for (position, recipient) in recipients.iter().enumerate() {
        sqlx::query(
            "INSERT INTO email_recipients (id, email_id, kind, address, name, in_envelope, position) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(Uuid::now_v7())
        .bind(email_id)
        .bind(recipient.kind)
        .bind(&recipient.mailbox.address)
        .bind(&recipient.mailbox.name)
        .bind(recipient.in_envelope)
        .bind(size_of(position))
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn index_for_search(
    tx: &mut Transaction<'static, Sqlite>,
    email_id: Uuid,
    parsed: &ParsedMessage,
    sender: &str,
    recipients: &[Recipient],
) -> Result<(), sqlx::Error> {
    let doc_id: i64 =
        sqlx::query_scalar("INSERT INTO email_search_map (email_id) VALUES (?1) RETURNING doc_id")
            .bind(email_id)
            .fetch_one(&mut **tx)
            .await?;
    let recipients = recipients
        .iter()
        .map(|r| join_mailbox(r.mailbox.name.as_deref(), &r.mailbox.address))
        .collect::<Vec<_>>()
        .join(" ");
    sqlx::query(
        "INSERT INTO email_search (rowid, subject, sender, recipients, body) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )
    .bind(doc_id)
    .bind(&parsed.subject)
    .bind(sender)
    .bind(recipients)
    .bind(&parsed.search_text)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

fn join_mailbox(name: Option<&str>, address: &str) -> String {
    match name {
        Some(name) => format!("{name} {address}"),
        None => address.to_owned(),
    }
}

fn size_of(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}
