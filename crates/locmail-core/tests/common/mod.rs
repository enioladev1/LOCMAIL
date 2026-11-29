#![allow(
    dead_code,
    unreachable_pub,
    clippy::unwrap_used,
    clippy::panic,
    clippy::expect_used
)]

use locmail_core::{Core, Envelope, Project, ProjectDetails, SmtpAuthOutcome, SmtpIdentity};
use locmail_local::DataDir;
use uuid::Uuid;

pub struct TestEngine {
    pub core: Core,
    pub dir: tempfile::TempDir,
}

pub async fn engine() -> TestEngine {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(DataDir::at(dir.path())).await.unwrap();
    TestEngine { core, dir }
}

/// A project together with the password it was given.
pub struct ProvisionedProject {
    pub project: Project,
    pub password: String,
}

impl From<Project> for ProvisionedProject {
    fn from(project: Project) -> Self {
        let password = project
            .smtp_password
            .as_ref()
            .expect("a new credential has a viewable password")
            .reveal()
            .to_owned();
        Self { project, password }
    }
}

pub async fn project(core: &Core, name: &str) -> ProvisionedProject {
    core.create_project(ProjectDetails {
        name: name.to_owned(),
        description: String::new(),
    })
    .await
    .unwrap()
    .into()
}

pub async fn identity(core: &Core, project: &ProvisionedProject) -> SmtpIdentity {
    match core
        .authenticate_smtp(&project.project.smtp_username, &project.password)
        .await
        .unwrap()
    {
        SmtpAuthOutcome::Accepted(identity) => identity,
        other => panic!("authentication failed: {other:?}"),
    }
}

pub async fn deliver(core: &Core, project: &ProvisionedProject, raw: &str) -> Uuid {
    deliver_to(core, project, &["to@example.com"], raw).await
}

pub async fn deliver_to(
    core: &Core,
    project: &ProvisionedProject,
    recipients: &[&str],
    raw: &str,
) -> Uuid {
    let envelope = Envelope {
        identity: identity(core, project).await,
        mail_from: "sender@example.com".to_owned(),
        recipients: recipients.iter().map(|r| (*r).to_owned()).collect(),
    };
    core.ingest(envelope, raw.as_bytes().to_vec())
        .await
        .unwrap()
}

pub fn plain(subject: &str, body: &str) -> String {
    format!(
        "From: Sender <sender@example.com>\r\nTo: to@example.com\r\nSubject: {subject}\r\n\r\n{body}\r\n"
    )
}

pub fn with_attachment(subject: &str, payload_bytes: usize) -> String {
    let payload = "A".repeat(payload_bytes);
    format!(
        "From: sender@example.com\r\nTo: to@example.com\r\nSubject: {subject}\r\n\
         Content-Type: multipart/mixed; boundary=b\r\n\r\n\
         --b\r\nContent-Type: text/plain\r\n\r\nSee attached.\r\n\
         --b\r\nContent-Type: text/plain\r\nContent-Disposition: attachment; filename=\"data.txt\"\r\n\r\n\
         {payload}\r\n--b--\r\n"
    )
}
