//! Projects, credentials, rotation and isolation.

// Helpers in integration tests may fail loudly.
#![allow(clippy::unwrap_used)]

mod common;

use common::{ProvisionedProject, deliver, engine, identity, plain, project};
use locmail_core::{
    Core, CoreError, EmailQuery, Envelope, IngestError, ProjectDetails, ProjectSettings, Retention,
    SmtpAuthOutcome,
};
use locmail_local::DataDir;
use uuid::Uuid;

#[tokio::test]
async fn creating_a_project_provisions_credentials() {
    let t = engine().await;
    let created = project(&t.core, "  Shop  ").await;
    assert_eq!(created.project.name, "Shop");
    assert!(created.project.settings.smtp_enabled);
    assert_eq!(created.project.settings.retention_days, None);
    assert_eq!(created.project.usage.email_count, 0);
    assert_eq!(created.password.len(), 32);
    assert_eq!(created.project.id.get_version_num(), 7);

    let listed = t.core.list_projects().await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].smtp_username, created.project.smtp_username);
}

/// The stored password, as the dashboard would show it.
async fn shown_password(core: &Core, id: Uuid) -> Option<String> {
    let project = core.project(id).await.unwrap();
    project
        .smtp_password
        .map(|secret| secret.reveal().to_owned())
}

#[tokio::test]
async fn passwords_can_be_shown_at_any_time() {
    let t = engine().await;
    let created = project(&t.core, "Shop").await;
    let id = created.project.id;
    let listed = t.core.list_projects().await.unwrap();
    assert_eq!(
        listed[0].smtp_password.as_ref().unwrap().reveal(),
        created.password
    );
    assert!(!format!("{listed:?}").contains(&created.password));

    // Still readable after a restart.
    t.core.close().await;
    let reopened = Core::open(DataDir::at(t.dir.path())).await.unwrap();
    assert_eq!(shown_password(&reopened, id).await, Some(created.password));

    let rotated: ProvisionedProject = reopened.rotate_credentials(id).await.unwrap().into();
    assert_eq!(shown_password(&reopened, id).await, Some(rotated.password));
}

#[tokio::test]
async fn a_different_key_hides_passwords_without_breaking_delivery() {
    let t = engine().await;
    let created = project(&t.core, "Shop").await;
    t.core.close().await;
    let data_dir = DataDir::at(t.dir.path());
    std::fs::write(data_dir.secret_key_path(), [7_u8; 32]).unwrap();

    let reopened = Core::open(data_dir).await.unwrap();
    assert_eq!(shown_password(&reopened, created.project.id).await, None);
    identity(&reopened, &created).await;
}

#[tokio::test]
async fn passwords_are_never_stored_in_plain_text() {
    let t = engine().await;
    let created = project(&t.core, "Shop").await;
    t.core.close().await;
    let needle = created.password.as_bytes();
    for entry in std::fs::read_dir(t.dir.path()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            let bytes = std::fs::read(&path).unwrap();
            assert!(
                !bytes.windows(needle.len()).any(|window| window == needle),
                "password found in {}",
                path.display()
            );
        }
    }
}

#[tokio::test]
async fn project_input_is_validated() {
    let t = engine().await;
    project(&t.core, "Shop").await;
    let long = "x".repeat(101);
    for (name, description) in [
        ("", ""),
        ("   ", ""),
        (long.as_str(), ""),
        ("bad\r\nname", ""),
        ("ok", "nul\0byte"),
    ] {
        let result = t
            .core
            .create_project(ProjectDetails {
                name: name.into(),
                description: description.into(),
            })
            .await;
        assert!(matches!(result, Err(CoreError::Validation(_))), "{name:?}");
    }
    let duplicate = t
        .core
        .create_project(ProjectDetails {
            name: "shop".into(),
            description: String::new(),
        })
        .await;
    assert!(matches!(duplicate, Err(CoreError::Conflict(_))));
}

#[tokio::test]
async fn smtp_authentication_accepts_only_the_exact_credentials() {
    let t = engine().await;
    let first = project(&t.core, "First").await;
    let second = project(&t.core, "Second").await;
    let check =
        async |user: &str, password: &str| t.core.authenticate_smtp(user, password).await.unwrap();

    let accepted = check(&first.project.smtp_username, &first.password).await;
    assert!(matches!(
        accepted,
        SmtpAuthOutcome::Accepted(id) if id.project_id == first.project.id
    ));
    // Another project's password must not unlock this project.
    for (user, password) in [
        (
            first.project.smtp_username.as_str(),
            second.password.as_str(),
        ),
        (first.project.smtp_username.as_str(), ""),
        ("lm_unknown", first.password.as_str()),
        ("", ""),
        ("' OR 1=1 --", "' OR 1=1 --"),
        (&"u".repeat(10_000), first.password.as_str()),
    ] {
        assert_eq!(check(user, password).await, SmtpAuthOutcome::Invalid);
    }
}

#[tokio::test]
async fn rotation_revokes_the_old_credential_immediately() {
    let t = engine().await;
    let before = project(&t.core, "Shop").await;
    let stale = identity(&t.core, &before).await;
    let after: ProvisionedProject = t
        .core
        .rotate_credentials(before.project.id)
        .await
        .unwrap()
        .into();

    assert_ne!(after.password, before.password);
    assert_ne!(after.project.smtp_username, before.project.smtp_username);
    assert_eq!(
        t.core
            .authenticate_smtp(&before.project.smtp_username, &before.password)
            .await
            .unwrap(),
        SmtpAuthOutcome::Invalid
    );
    identity(&t.core, &after).await;

    // A session authenticated before the rotation cannot deliver any more.
    let result = t
        .core
        .ingest(
            Envelope {
                identity: stale,
                mail_from: "a@example.com".into(),
                recipients: vec!["b@example.com".into()],
            },
            plain("late", "x").into_bytes(),
        )
        .await;
    assert!(matches!(result, Err(IngestError::CredentialRevoked)));
}

#[tokio::test]
async fn disabled_projects_reject_delivery() {
    let t = engine().await;
    let created = project(&t.core, "Shop").await;
    let identity = identity(&t.core, &created).await;
    t.core
        .update_project_settings(
            created.project.id,
            ProjectSettings {
                smtp_enabled: false,
                retention_days: Some(Retention::NEVER),
            },
        )
        .await
        .unwrap();

    assert_eq!(
        t.core
            .authenticate_smtp(&created.project.smtp_username, &created.password)
            .await
            .unwrap(),
        SmtpAuthOutcome::Disabled
    );
    let result = t
        .core
        .ingest(
            Envelope {
                identity,
                mail_from: String::new(),
                recipients: vec!["b@example.com".into()],
            },
            plain("no", "x").into_bytes(),
        )
        .await;
    assert!(matches!(result, Err(IngestError::SmtpDisabled)));
    assert_eq!(
        t.core
            .list_emails(&EmailQuery::default())
            .await
            .unwrap()
            .total,
        0
    );
}

#[tokio::test]
async fn projects_only_see_their_own_mail() {
    let t = engine().await;
    let first = project(&t.core, "First").await;
    let second = project(&t.core, "Second").await;
    let in_first = deliver(&t.core, &first, &plain("alpha", "one")).await;
    deliver(&t.core, &second, &plain("beta", "two")).await;

    let page = t
        .core
        .list_emails(&EmailQuery {
            project_id: Some(first.project.id),
            ..EmailQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].id, in_first);

    // Search is scoped by the project filter as well.
    let leaked = t
        .core
        .list_emails(&EmailQuery {
            project_id: Some(first.project.id),
            search: Some("beta".into()),
            ..EmailQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(leaked.total, 0);

    let usage = t.core.project(first.project.id).await.unwrap().usage;
    assert_eq!(usage.email_count, 1);
    assert_eq!(usage.unread_count, 1);
}

#[tokio::test]
async fn deleting_a_project_removes_everything_it_owns() {
    let t = engine().await;
    let doomed = project(&t.core, "Doomed").await;
    let kept = project(&t.core, "Kept").await;
    let gone = deliver(&t.core, &doomed, &common::with_attachment("a", 100)).await;
    let stays = deliver(&t.core, &kept, &plain("b", "x")).await;
    let directory = t
        .dir
        .path()
        .join("storage/messages")
        .join(doomed.project.id.simple().to_string());
    assert!(directory.is_dir());

    t.core.delete_project(doomed.project.id).await.unwrap();

    assert!(!directory.exists());
    assert!(matches!(
        t.core.email(gone).await,
        Err(CoreError::NotFound(_))
    ));
    t.core.email(stays).await.unwrap();
    assert_eq!(
        t.core
            .authenticate_smtp(&doomed.project.smtp_username, &doomed.password)
            .await
            .unwrap(),
        SmtpAuthOutcome::Invalid
    );
    let overview = t.core.overview(14).await.unwrap();
    assert_eq!(overview.project_count, 1);
    assert_eq!(overview.total_received, 1);
    assert!(matches!(
        t.core.delete_project(Uuid::now_v7()).await,
        Err(CoreError::NotFound(_))
    ));
}
