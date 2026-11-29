//! Deletion, retention, storage accounting and notifications.

// Helpers in integration tests may fail loudly.
#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use common::{deliver, engine, plain, project, with_attachment};
use locmail_core::{
    CoreError, EmailQuery, Event, GeneralSettings, ProjectSettings, Retention, Scope, Settings,
    Timestamp,
};
use uuid::Uuid;

async fn total(core: &locmail_core::Core) -> i64 {
    core.list_emails(&EmailQuery::default())
        .await
        .unwrap()
        .total
}

fn files_under(path: &std::path::Path) -> usize {
    std::fs::read_dir(path).map_or(0, |entries| {
        entries
            .map(|entry| entry.unwrap().path())
            .map(|path| if path.is_dir() { files_under(&path) } else { 1 })
            .sum()
    })
}

fn bytes_under(path: &std::path::Path) -> i64 {
    std::fs::read_dir(path).map_or(0, |entries| {
        entries
            .map(|entry| entry.unwrap().path())
            .map(|path| {
                if path.is_dir() {
                    bytes_under(&path)
                } else {
                    i64::try_from(std::fs::metadata(path).unwrap().len()).unwrap()
                }
            })
            .sum()
    })
}

#[tokio::test]
async fn deleting_a_message_removes_rows_files_and_search_entries() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    let id = deliver(&t.core, &shop, &with_attachment("needle", 64)).await;
    assert_eq!(files_under(&t.dir.path().join("storage")), 2);

    t.core.delete_email(id).await.unwrap();

    assert_eq!(files_under(&t.dir.path().join("storage")), 0);
    assert!(matches!(
        t.core.delete_email(id).await,
        Err(CoreError::NotFound(_))
    ));
    let found = t
        .core
        .list_emails(&EmailQuery {
            search: Some("needle".into()),
            ..EmailQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(found.total, 0);
}

#[tokio::test]
async fn clearing_emails_respects_the_scope() {
    let t = engine().await;
    let first = project(&t.core, "First").await;
    let second = project(&t.core, "Second").await;
    for _ in 0..3 {
        deliver(&t.core, &first, &plain("a", "x")).await;
        deliver(&t.core, &second, &plain("b", "x")).await;
    }
    let cleared = t
        .core
        .clear_emails(Scope::Project(first.project.id))
        .await
        .unwrap();
    assert_eq!(cleared.emails, 3);
    assert_eq!(total(&t.core).await, 3);
    assert_eq!(t.core.clear_emails(Scope::All).await.unwrap().emails, 3);
    assert_eq!(total(&t.core).await, 0);
    assert!(matches!(
        t.core.clear_emails(Scope::Project(Uuid::now_v7())).await,
        Err(CoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn large_cleanups_span_multiple_batches() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    for index in 0..450 {
        deliver(&t.core, &shop, &plain(&index.to_string(), "x")).await;
    }
    assert_eq!(t.core.clear_emails(Scope::All).await.unwrap().emails, 450);
    assert_eq!(total(&t.core).await, 0);
    assert_eq!(files_under(&t.dir.path().join("storage")), 0);
}

#[tokio::test]
async fn clearing_attachments_keeps_messages_and_reclaims_space() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    let id = deliver(&t.core, &shop, &with_attachment("keep me", 50_000)).await;
    let before = t.core.storage_report().await.unwrap();
    assert_eq!(before.attachment_bytes, 50_000);
    assert!(before.content_bytes > 50_000);
    // The reported sizes match the files actually on disk.
    let storage = t.dir.path().join("storage");
    assert_eq!(
        before.content_bytes + before.attachment_bytes,
        bytes_under(&storage)
    );

    let affected = t.core.clear_attachments(Scope::All).await.unwrap();
    assert_eq!(affected.emails, 1);

    let after = t.core.storage_report().await.unwrap();
    assert_eq!(
        after.content_bytes + after.attachment_bytes,
        bytes_under(&storage)
    );
    assert_eq!(after.attachment_bytes, 0);
    assert_eq!(after.attachment_count, 0);
    assert!(after.content_bytes < 1_000, "{}", after.content_bytes);
    assert!(after.total_bytes < before.total_bytes);

    let detail = t.core.email(id).await.unwrap();
    assert!(detail.attachments_cleared);
    assert!(detail.attachments.is_empty());
    assert_eq!(detail.text_body.as_deref(), Some("See attached."));
    let raw = t.core.email_raw_preview(id).await.unwrap().content;
    assert!(!raw.contains("AAAAAAAA"));
    assert_eq!(
        t.core.clear_attachments(Scope::All).await.unwrap().emails,
        0
    );
}

#[tokio::test]
async fn retention_defaults_to_seven_days_and_projects_can_override_it() {
    let t = engine().await;
    let inherits = project(&t.core, "Inherits").await;
    let short = project(&t.core, "Short").await;
    let forever = project(&t.core, "Forever").await;
    for (target, retention) in [
        (&short, Retention::try_from(1).unwrap()),
        (&forever, Retention::NEVER),
    ] {
        t.core
            .update_project_settings(
                target.project.id,
                ProjectSettings {
                    smtp_enabled: true,
                    retention_days: Some(retention),
                },
            )
            .await
            .unwrap();
    }
    for target in [&inherits, &short, &forever] {
        deliver(&t.core, target, &with_attachment("r", 10)).await;
    }
    let now = Timestamp::now();
    let remaining = async || {
        t.core
            .storage_report()
            .await
            .unwrap()
            .projects
            .into_iter()
            .filter(|p| p.email_count > 0)
            .map(|p| p.name)
            .collect::<std::collections::BTreeSet<_>>()
    };

    assert_eq!(t.core.delete_expired(now).await.unwrap().emails, 0);
    assert_eq!(
        t.core
            .delete_expired(now.plus_days(2))
            .await
            .unwrap()
            .emails,
        1
    );
    assert_eq!(
        remaining().await.into_iter().collect::<Vec<_>>(),
        ["Forever", "Inherits"]
    );
    assert_eq!(
        t.core
            .delete_expired(now.plus_days(8))
            .await
            .unwrap()
            .emails,
        1
    );
    assert_eq!(
        t.core
            .delete_expired(now.plus_days(10_000))
            .await
            .unwrap()
            .emails,
        0
    );
    assert_eq!(
        remaining().await.into_iter().collect::<Vec<_>>(),
        ["Forever"]
    );
    // Only the surviving message's two files remain on disk.
    assert_eq!(files_under(&t.dir.path().join("storage")), 2);
    // Activity history outlives the messages.
    assert_eq!(t.core.overview(14).await.unwrap().total_received, 3);
}

#[tokio::test]
async fn global_retention_can_be_changed() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    deliver(&t.core, &shop, &plain("a", "x")).await;
    let mut settings: Settings = t.core.settings().await.unwrap();
    assert_eq!(settings.general.retention_days, Retention::DEFAULT);
    assert!(!settings.notifications.show_preview);
    settings.general = GeneralSettings {
        retention_days: Retention::NEVER,
    };
    t.core.update_settings(settings).await.unwrap();
    assert_eq!(
        t.core
            .delete_expired(Timestamp::now().plus_days(365))
            .await
            .unwrap()
            .emails,
        0
    );
}

#[tokio::test]
async fn orphaned_files_are_removed_and_live_files_are_kept() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    let live = deliver(&t.core, &shop, &plain("live", "x")).await;
    let orphan = t
        .dir
        .path()
        .join("storage/messages")
        .join(shop.project.id.simple().to_string())
        .join("ab")
        .join(Uuid::now_v7().simple().to_string());
    std::fs::create_dir_all(&orphan).unwrap();
    std::fs::write(orphan.join("raw.eml"), "left over").unwrap();
    std::fs::create_dir_all(t.dir.path().join("storage/tmp/abandoned")).unwrap();

    // Too young to touch.
    assert_eq!(
        t.core
            .remove_orphans(Duration::from_secs(3600))
            .await
            .unwrap(),
        0
    );
    assert!(orphan.exists());
    assert_eq!(t.core.remove_orphans(Duration::ZERO).await.unwrap(), 1);
    assert!(!orphan.exists());
    assert!(!t.dir.path().join("storage/tmp/abandoned").exists());
    t.core.email(live).await.unwrap();
}

#[tokio::test]
async fn interrupted_deletions_resume_after_a_restart() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    deliver(&t.core, &shop, &plain("a", "x")).await;
    t.core.close().await;
    let core = locmail_core::Core::open(locmail_local::DataDir::at(t.dir.path()))
        .await
        .unwrap();
    let report = core
        .run_maintenance(Timestamp::now().plus_days(30))
        .await
        .unwrap();
    assert_eq!(report.expired_emails, 1);
    assert_eq!(files_under(&t.dir.path().join("storage")), 0);
}

#[tokio::test]
async fn deleted_space_is_returned_to_the_file_system() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    // Distinct words make a sizeable search index.
    for message in 0..150 {
        let body: String = (0..6_000).map(|w| format!("w{message}x{w} ")).collect();
        deliver(&t.core, &shop, &plain("bulk", &body)).await;
    }
    let full = t.core.storage_report().await.unwrap().database_bytes;
    t.core.clear_emails(Scope::All).await.unwrap();
    t.core.reclaim_space().await.unwrap();
    let empty = t.core.storage_report().await.unwrap().database_bytes;
    assert!(
        empty < full / 2,
        "database stayed at {empty} of {full} bytes"
    );
}

#[tokio::test]
async fn cleared_content_does_not_linger_on_disk() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    deliver(&t.core, &shop, &plain("keep", "ordinary words")).await;
    deliver(&t.core, &shop, &plain("zzsubjectneedle", "zzbodyneedle")).await;
    let doomed = t
        .core
        .list_emails(&EmailQuery {
            search: Some("zzbodyneedle".into()),
            ..EmailQuery::default()
        })
        .await
        .unwrap()
        .items[0]
        .id;
    t.core.delete_email(doomed).await.unwrap();
    t.core.run_maintenance(Timestamp::now()).await.unwrap();
    t.core.close().await;

    for entry in std::fs::read_dir(t.dir.path()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            let bytes = std::fs::read(&path).unwrap();
            for needle in [&b"zzsubjectneedle"[..], b"zzbodyneedle"] {
                assert!(
                    !bytes.windows(needle.len()).any(|window| window == needle),
                    "deleted content found in {}",
                    path.display()
                );
            }
        }
    }
}

#[tokio::test]
async fn incoming_mail_produces_notifications() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    let mut events = t.core.subscribe();
    let service = tokio::spawn(t.core.notification_service());

    let id = deliver(&t.core, &shop, &plain("Hello", "x")).await;

    let notification = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Event::Notification { notification } = events.recv().await.unwrap() {
                break notification;
            }
        }
    })
    .await
    .expect("a notification");
    assert_eq!(notification.email_id, Some(id));
    assert_eq!(notification.title, "Sender");
    assert_eq!(notification.body, "Hello");
    assert!(notification.desktop);
    service.abort();
}
