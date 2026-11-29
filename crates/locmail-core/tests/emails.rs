//! Delivery, inspection, search and events.

mod common;

use common::{deliver, deliver_to, engine, plain, project, with_attachment};
use locmail_core::{CoreError, EmailQuery, EmailSort, Event, RecipientKind, SortOrder, Timestamp};
use uuid::Uuid;

#[tokio::test]
async fn delivery_stores_the_message_and_publishes_an_event() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    let mut events = t.core.subscribe();
    let raw = plain("Order #42", "Thanks for your order.");
    let id = deliver_to(
        &t.core,
        &shop,
        &["to@example.com", "hidden@example.com"],
        &raw,
    )
    .await;

    let Event::EmailReceived { email } = events.recv().await.unwrap() else {
        panic!("expected an EmailReceived event");
    };
    assert_eq!(email.id, id);
    assert_eq!(email.project_name, "Shop");

    let detail = t.core.email(id).await.unwrap();
    assert_eq!(detail.summary.subject, "Order #42");
    assert_eq!(detail.summary.from_address, "sender@example.com");
    assert_eq!(detail.summary.size, i64::try_from(raw.len()).unwrap());
    assert_eq!(detail.envelope_from, "sender@example.com");
    assert_eq!(
        detail.text_body.as_deref(),
        Some("Thanks for your order.\r\n")
    );
    assert!(detail.headers.iter().any(|h| h.name == "Subject"));
    assert!(!detail.has_html);

    // The envelope-only recipient is reported as blind-copied.
    let bcc: Vec<_> = detail
        .recipients
        .iter()
        .filter(|r| r.kind == RecipientKind::Bcc)
        .collect();
    assert_eq!(bcc.len(), 1);
    assert_eq!(bcc[0].address, "hidden@example.com");
    assert!(bcc[0].in_envelope);

    let preview = t.core.email_raw_preview(id).await.unwrap();
    assert_eq!(preview.content, raw);
    assert!(!preview.truncated);
}

#[tokio::test]
async fn attachments_are_stored_outside_the_database() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    let id = deliver(&t.core, &shop, &with_attachment("files", 4_000)).await;
    let detail = t.core.email(id).await.unwrap();
    assert_eq!(detail.attachments.len(), 1);
    let attachment = &detail.attachments[0];
    assert_eq!(attachment.filename, "data.txt");
    assert_eq!(attachment.size, 4_000);

    let file = t.core.attachment_file(id, attachment.id).await.unwrap();
    assert!(file.path.starts_with(t.dir.path().join("storage")));
    assert_eq!(std::fs::read(&file.path).unwrap(), vec![b'A'; 4_000]);

    // An attachment can only be reached through the message that owns it.
    let other = deliver(&t.core, &shop, &plain("other", "x")).await;
    assert!(matches!(
        t.core.attachment_file(other, attachment.id).await,
        Err(CoreError::NotFound(_))
    ));
}

#[tokio::test]
async fn hostile_attachment_names_cannot_escape_the_store() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    let raw = "Content-Type: multipart/mixed; boundary=b\r\n\r\n\
        --b\r\nContent-Type: text/plain\r\n\
        Content-Disposition: attachment; filename=\"../../../../outside.txt\"\r\n\r\nx\r\n--b--\r\n";
    let id = deliver(&t.core, &shop, raw).await;
    let detail = t.core.email(id).await.unwrap();
    assert_eq!(detail.attachments[0].filename, "outside.txt");
    let file = t
        .core
        .attachment_file(id, detail.attachments[0].id)
        .await
        .unwrap();
    assert!(file.path.starts_with(t.dir.path().join("storage/messages")));
    assert!(!t.dir.path().join("outside.txt").exists());
}

#[tokio::test]
async fn search_filter_sort_and_paginate() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    let invoice = deliver_to(
        &t.core,
        &shop,
        &["billing@corp.test"],
        "From: Accounts <accounts@vendor.test>\r\nTo: billing@corp.test\r\n\
         Subject: Invoice overdue\r\n\r\nPlease pay the balance.\r\n",
    )
    .await;
    let welcome = deliver(&t.core, &shop, &plain("Welcome aboard", "Hello friend")).await;
    let files = deliver(&t.core, &shop, &with_attachment("Quarterly report", 9_000)).await;

    let ids = async |query: EmailQuery| -> Vec<Uuid> {
        t.core
            .list_emails(&query)
            .await
            .unwrap()
            .items
            .into_iter()
            .map(|e| e.id)
            .collect()
    };
    let by = |apply: fn(&mut EmailQuery)| {
        let mut query = EmailQuery::default();
        apply(&mut query);
        query
    };

    assert_eq!(
        ids(by(|_| {})).await,
        [files, welcome, invoice],
        "newest first by default"
    );
    assert_eq!(ids(by(|q| q.search = Some("invo".into()))).await, [invoice]);
    assert_eq!(
        ids(by(|q| q.search = Some("pay balance".into()))).await,
        [invoice]
    );
    assert_eq!(
        ids(by(|q| q.search = Some("friend".into()))).await,
        [welcome]
    );
    assert_eq!(
        ids(by(|q| q.search = Some("billing@corp.test".into()))).await,
        [invoice]
    );
    assert!(
        ids(by(|q| q.search = Some("nothing-here".into())))
            .await
            .is_empty()
    );
    // Query syntax is treated as plain text rather than failing.
    ids(by(|q| q.search = Some("\" OR (NEAR *".into()))).await;
    assert!(ids(by(|q| q.search = Some("%%%".into()))).await.is_empty());

    assert_eq!(
        ids(by(|q| q.sender = Some("vendor".into()))).await,
        [invoice]
    );
    assert_eq!(
        ids(by(|q| q.recipient = Some("billing".into()))).await,
        [invoice]
    );
    assert!(ids(by(|q| q.sender = Some("_".into()))).await.is_empty());
    assert_eq!(ids(by(|q| q.has_attachments = Some(true))).await, [files]);

    t.core.set_email_read(welcome, true).await.unwrap();
    assert_eq!(ids(by(|q| q.unread = Some(false))).await, [welcome]);
    assert_eq!(ids(by(|q| q.unread = Some(true))).await.len(), 2);

    assert_eq!(
        ids(by(|q| {
            q.sort = Some(EmailSort::Subject);
            q.order = Some(SortOrder::Asc);
        }))
        .await,
        [invoice, files, welcome]
    );
    assert_eq!(ids(by(|q| q.sort = Some(EmailSort::Size))).await[0], files);

    assert!(
        ids(by(
            |q| q.received_after = Some(Timestamp::now().plus_days(1))
        ))
        .await
        .is_empty()
    );
    assert_eq!(
        ids(by(
            |q| q.received_before = Some(Timestamp::now().plus_days(1))
        ))
        .await
        .len(),
        3
    );

    let page = t
        .core
        .list_emails(&EmailQuery {
            page: Some(2),
            page_size: Some(2),
            ..EmailQuery::default()
        })
        .await
        .unwrap();
    assert_eq!((page.total, page.items.len()), (3, 1));
    let oversized = t
        .core
        .list_emails(&EmailQuery {
            page_size: Some(100_000),
            ..EmailQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(oversized.page_size, 100);
}

#[tokio::test]
async fn unparseable_input_is_still_captured() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    let id = deliver(&t.core, &shop, "complete nonsense without headers").await;
    let detail = t.core.email(id).await.unwrap();
    assert_eq!(detail.summary.from_address, "sender@example.com");
    assert_eq!(
        t.core.email_raw_preview(id).await.unwrap().content,
        "complete nonsense without headers"
    );
}

#[tokio::test]
async fn concurrent_deliveries_are_all_stored() {
    let t = engine().await;
    let shop = project(&t.core, "Shop").await;
    let identity = common::identity(&t.core, &shop).await;
    let mut tasks = tokio::task::JoinSet::new();
    for index in 0..60 {
        let core = t.core.clone();
        tasks.spawn(async move {
            core.ingest(
                locmail_core::Envelope {
                    identity,
                    mail_from: "load@example.com".into(),
                    recipients: vec!["to@example.com".into()],
                },
                with_attachment(&format!("message {index}"), 500).into_bytes(),
            )
            .await
        });
    }
    while let Some(result) = tasks.join_next().await {
        result.unwrap().unwrap();
    }
    let overview = t.core.overview(1).await.unwrap();
    assert_eq!(overview.total_received, 60);
    assert_eq!(overview.storage.email_count, 60);
    assert_eq!(overview.activity.iter().map(|a| a.count).sum::<i64>(), 60);
    assert_eq!(overview.recent.len(), 8);
}
