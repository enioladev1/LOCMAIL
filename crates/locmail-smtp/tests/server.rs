//! End-to-end tests: real TCP connections into a running server, driven both
//! by a mainstream SMTP client library and by hand-written protocol exchanges.

// Helpers in integration tests may fail loudly.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::SocketAddr;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use locmail_core::{Core, EmailQuery, Project, ProjectDetails, ProjectSettings};
use locmail_local::DataDir;
use locmail_smtp::{SmtpConfig, SmtpServer};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// A project together with the password it was given.
struct ProvisionedProject {
    project: Project,
    password: String,
}

struct Harness {
    core: Core,
    project: ProvisionedProject,
    address: SocketAddr,
    shutdown: CancellationToken,
    server: JoinHandle<()>,
    _dir: tempfile::TempDir,
}

async fn start(adjust: impl FnOnce(&mut SmtpConfig)) -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::open(DataDir::at(dir.path())).await.unwrap();
    let project = create_project(&core, "Shop").await;
    let mut config = SmtpConfig {
        auth_failure_delay: Duration::from_millis(1),
        ..SmtpConfig::default()
    };
    adjust(&mut config);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let server =
        tokio::spawn(SmtpServer::new(core.clone(), config).serve(vec![listener], shutdown.clone()));
    Harness {
        core,
        project,
        address,
        shutdown,
        server,
        _dir: dir,
    }
}

async fn create_project(core: &Core, name: &str) -> ProvisionedProject {
    let project = core
        .create_project(ProjectDetails {
            name: name.into(),
            description: String::new(),
        })
        .await
        .unwrap();
    let password = project.smtp_password.as_ref().unwrap().reveal().to_owned();
    ProvisionedProject { project, password }
}

impl Harness {
    fn mailer(
        &self,
        project: &ProvisionedProject,
        mechanism: Mechanism,
    ) -> AsyncSmtpTransport<Tokio1Executor> {
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous("127.0.0.1")
            .port(self.address.port())
            .credentials(Credentials::new(
                project.project.smtp_username.clone(),
                project.password.clone(),
            ))
            .authentication(vec![mechanism])
            .build()
    }

    fn auth_line(&self) -> String {
        let secret = format!(
            "\0{}\0{}",
            self.project.project.smtp_username, self.project.password
        );
        format!("AUTH PLAIN {}", STANDARD.encode(secret))
    }

    async fn count(&self) -> i64 {
        self.core
            .list_emails(&EmailQuery::default())
            .await
            .unwrap()
            .total
    }

    async fn connect(&self) -> Client {
        let stream = TcpStream::connect(self.address).await.unwrap();
        let mut client = Client(BufReader::new(stream));
        assert!(client.reply().await.starts_with("220 "));
        client
    }

    async fn authenticated(&self) -> Client {
        let mut client = self.connect().await;
        client.expect("EHLO test", "250").await;
        client.expect(&self.auth_line(), "235").await;
        client
    }
}

struct Client(BufReader<TcpStream>);

impl Client {
    /// Reads one complete (possibly multi-line) reply; empty on disconnect.
    async fn reply(&mut self) -> String {
        let mut reply = String::new();
        loop {
            let mut line = String::new();
            let read = tokio::time::timeout(Duration::from_secs(10), self.0.read_line(&mut line))
                .await
                .expect("server reply");
            if read.unwrap_or(0) == 0 {
                return reply;
            }
            let last = line.as_bytes().get(3) != Some(&b'-');
            reply.push_str(&line);
            if last {
                return reply;
            }
        }
    }

    async fn write(&mut self, data: &str) {
        self.0.get_mut().write_all(data.as_bytes()).await.unwrap();
    }

    async fn command(&mut self, line: &str) -> String {
        self.write(&format!("{line}\r\n")).await;
        self.reply().await
    }

    async fn expect(&mut self, line: &str, code: &str) -> String {
        let reply = self.command(line).await;
        assert!(
            reply.starts_with(code),
            "{line:?} replied {reply:?}, expected {code}"
        );
        reply
    }
}

fn sample_message() -> Message {
    let from: Mailbox = "Shop <shop@example.com>".parse().unwrap();
    Message::builder()
        .from(from)
        .to("ann@example.com".parse().unwrap())
        .cc("carol@example.com".parse().unwrap())
        .bcc("audit@example.com".parse().unwrap())
        .subject("Your receipt – naïve ✓")
        .message_id(Some("<receipt-1@example.com>".into()))
        .multipart(
            MultiPart::mixed()
                .multipart(MultiPart::alternative_plain_html(
                    String::from("Total: 10 €\n.starts with a dot"),
                    String::from("<p>Total: <b>10 €</b></p>"),
                ))
                .singlepart(Attachment::new("receipt.pdf".into()).body(
                    b"%PDF-1.4 fake".to_vec(),
                    ContentType::parse("application/pdf").unwrap(),
                ))
                .singlepart(SinglePart::plain(String::from("trailing part"))),
        )
        .unwrap()
}

#[tokio::test]
async fn captures_real_mail_with_both_auth_mechanisms() {
    let h = start(|_| {}).await;
    for mechanism in [Mechanism::Plain, Mechanism::Login] {
        let response = h
            .mailer(&h.project, mechanism)
            .send(sample_message())
            .await
            .unwrap();
        assert!(response.is_positive());
    }
    let page = h.core.list_emails(&EmailQuery::default()).await.unwrap();
    assert_eq!(page.total, 2);
    let detail = h.core.email(page.items[0].id).await.unwrap();
    assert_eq!(detail.summary.subject, "Your receipt – naïve ✓");
    assert_eq!(detail.summary.from_address, "shop@example.com");
    assert_eq!(detail.message_id.as_deref(), Some("receipt-1@example.com"));
    assert!(detail.sent_at.is_some());
    assert!(detail.has_html && detail.has_text);
    assert!(
        detail
            .text_body
            .as_deref()
            .unwrap()
            .contains(".starts with a dot")
    );
    let recipients: Vec<_> = detail
        .recipients
        .iter()
        .map(|r| (format!("{:?}", r.kind), r.address.as_str()))
        .collect();
    assert!(recipients.contains(&("To".into(), "ann@example.com")));
    assert!(recipients.contains(&("Cc".into(), "carol@example.com")));
    assert!(recipients.contains(&("Bcc".into(), "audit@example.com")));
    assert_eq!(detail.attachments.len(), 1);
    assert_eq!(detail.attachments[0].filename, "receipt.pdf");
    assert!(!detail.has_remote_content);
    let html = h.core.email_html(detail.summary.id, false).await.unwrap();
    assert!(html.contains("<b>10 €</b>"));
    h.shutdown.cancel();
}

#[tokio::test]
async fn credentials_route_mail_to_their_project() {
    let h = start(|_| {}).await;
    let blog = create_project(&h.core, "Blog").await;
    h.mailer(&blog, Mechanism::Plain)
        .send(sample_message())
        .await
        .unwrap();
    let mailbox = async |id| {
        h.core
            .list_emails(&EmailQuery {
                project_id: Some(id),
                ..EmailQuery::default()
            })
            .await
            .unwrap()
            .total
    };
    assert_eq!(mailbox(blog.project.id).await, 1);
    assert_eq!(mailbox(h.project.project.id).await, 0);
}

#[tokio::test]
async fn nothing_is_accepted_without_authentication() {
    let h = start(|_| {}).await;
    let anonymous = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous("127.0.0.1")
        .port(h.address.port())
        .build();
    assert!(anonymous.send(sample_message()).await.is_err());

    let mut client = h.connect().await;
    client.expect("MAIL FROM:<a@example.com>", "503").await;
    client.expect("EHLO test", "250").await;
    client.expect("MAIL FROM:<a@example.com>", "530").await;
    client.expect("RCPT TO:<b@example.com>", "530").await;
    client.expect("DATA", "530").await;
    assert_eq!(h.count().await, 0);
}

#[tokio::test]
async fn wrong_credentials_are_refused_and_the_client_is_disconnected() {
    let h = start(|_| {}).await;
    let mut client = h.connect().await;
    client.expect("EHLO test", "250").await;
    let bad = format!("AUTH PLAIN {}", STANDARD.encode("\0nobody\0wrong"));
    client.expect(&bad, "535").await;
    client.expect(&bad, "535").await;
    client.expect(&bad, "421").await;
    assert_eq!(client.reply().await, "", "connection closed");
}

#[tokio::test]
async fn repeated_failures_throttle_further_attempts() {
    let h = start(|_| {}).await;
    let bad = format!("AUTH PLAIN {}", STANDARD.encode("\0nobody\0wrong"));
    let mut throttled = false;
    for _ in 0..20 {
        let mut client = h.connect().await;
        client.expect("EHLO test", "250").await;
        for _ in 0..2 {
            throttled |= client.command(&bad).await.starts_with("454");
        }
    }
    assert!(throttled);
}

#[tokio::test]
async fn interactive_login_flow_and_cancellation() {
    let h = start(|_| {}).await;
    let mut client = h.connect().await;
    client.expect("EHLO test", "250").await;
    client.expect("AUTH CRAM-MD5", "504").await;
    client.expect("AUTH LOGIN", "334").await;
    client.expect("*", "501").await;
    client.expect("AUTH PLAIN", "334").await;
    client.expect("!!!not-base64", "501").await;
    client.expect("AUTH LOGIN", "334 VXNlcm5hbWU6").await;
    client
        .expect(
            &STANDARD.encode(&h.project.project.smtp_username),
            "334 UGFzc3dvcmQ6",
        )
        .await;
    client
        .expect(&STANDARD.encode(&h.project.password), "235")
        .await;
    client.expect(&h.auth_line(), "503").await;
}

#[tokio::test]
async fn disabled_projects_are_told_so() {
    let h = start(|_| {}).await;
    h.core
        .update_project_settings(
            h.project.project.id,
            ProjectSettings {
                smtp_enabled: false,
                retention_days: None,
            },
        )
        .await
        .unwrap();
    let mut client = h.connect().await;
    client.expect("EHLO test", "250").await;
    let reply = client.expect(&h.auth_line(), "535").await;
    assert!(reply.contains("disabled"));
}

#[tokio::test]
async fn rotating_credentials_cuts_off_open_sessions() {
    let h = start(|_| {}).await;
    let mut client = h.authenticated().await;
    h.core
        .rotate_credentials(h.project.project.id)
        .await
        .unwrap();
    client.expect("MAIL FROM:<a@example.com>", "250").await;
    client.expect("RCPT TO:<b@example.com>", "250").await;
    client.expect("DATA", "354").await;
    client.expect("Subject: late\r\n\r\nx\r\n.", "535").await;
    client.expect("MAIL FROM:<a@example.com>", "530").await;
    assert_eq!(h.count().await, 0);
}

#[tokio::test]
async fn enforces_command_order_and_syntax() {
    let h = start(|_| {}).await;
    let mut client = h.authenticated().await;
    client.expect("DATA", "503").await;
    client.expect("RCPT TO:<b@example.com>", "503").await;
    client.expect("MAIL FROM:<a@example.com>", "250").await;
    client.expect("MAIL FROM:<a@example.com>", "503").await;
    client.expect("DATA", "503").await;
    client.expect("STARTTLS", "502").await;
    client.expect("VRFY someone", "252").await;
    client.expect("NOOP", "250").await;
    client.expect("RSET", "250").await;
    client.expect("RCPT TO:<b@example.com>", "503").await;
    client.expect("HELP", "214").await;
    client.expect("QUIT", "221").await;
    assert_eq!(client.reply().await, "");
}

#[tokio::test]
async fn pipelined_transactions_are_processed_in_order() {
    let h = start(|_| {}).await;
    let mut client = h.authenticated().await;
    client
        .write("MAIL FROM:<>\r\nRCPT TO:<b@example.com>\r\nRCPT TO:<c@example.com>\r\nDATA\r\n")
        .await;
    for code in ["250", "250", "250", "354"] {
        assert!(client.reply().await.starts_with(code));
    }
    client
        .write(
            "Subject: one\r\n\r\n1\r\n.\r\nMAIL FROM:<a@x.test>\r\nRCPT TO:<b@x.test>\r\nDATA\r\n",
        )
        .await;
    for code in ["250 2.0.0", "250", "250", "354"] {
        assert!(client.reply().await.starts_with(code));
    }
    client.expect("Subject: two\r\n\r\n2\r\n.", "250").await;
    assert_eq!(h.count().await, 2);
}

#[tokio::test]
async fn smuggled_commands_remain_message_content() {
    let h = start(|_| {}).await;
    let mut client = h.authenticated().await;
    client.expect("MAIL FROM:<a@example.com>", "250").await;
    client.expect("RCPT TO:<b@example.com>", "250").await;
    client.expect("DATA", "354").await;
    client
        .expect(
            "Subject: outer\r\n\r\nbody\n.\nMAIL FROM:<evil@example.com>\nRCPT TO:<x@y>\nDATA\n\
             Subject: smuggled\r\n.",
            "250",
        )
        .await;
    assert_eq!(h.count().await, 1);
    client.expect("NOOP", "250").await;
}

#[tokio::test]
async fn enforces_message_and_recipient_limits() {
    let h = start(|config| {
        config.max_message_bytes = 2_000;
        config.max_recipients = 2;
    })
    .await;
    let mut client = h.authenticated().await;
    client
        .expect("MAIL FROM:<a@example.com> SIZE=5000", "552")
        .await;
    client.expect("MAIL FROM:<a@example.com>", "250").await;
    client.expect("RCPT TO:<1@example.com>", "250").await;
    client.expect("RCPT TO:<2@example.com>", "250").await;
    client.expect("RCPT TO:<3@example.com>", "452").await;
    client.expect("DATA", "354").await;
    let oversized = format!("Subject: big\r\n\r\n{}\r\n.", "x".repeat(10_000));
    client.expect(&oversized, "552").await;
    // The session is still usable and the transaction was reset.
    client.expect("DATA", "503").await;
    assert_eq!(h.count().await, 0);
}

#[tokio::test]
async fn closes_abusive_connections() {
    let h = start(|_| {}).await;

    let mut noisy = h.connect().await;
    for _ in 0..9 {
        noisy.expect("BOGUS", "500").await;
    }
    noisy.expect("BOGUS", "500").await;
    assert!(noisy.reply().await.starts_with("421"));

    let mut endless = h.connect().await;
    endless.write(&"A".repeat(20_000)).await;
    assert!(endless.reply().await.starts_with("500 5.5.6"));

    let mut browser = h.connect().await;
    browser.expect("POST / HTTP/1.1", "421").await;
    assert_eq!(browser.reply().await, "");
}

#[tokio::test]
async fn limits_concurrent_connections() {
    let h = start(|config| config.max_connections = 2).await;
    let _first = h.connect().await;
    let second = h.connect().await;
    let stream = TcpStream::connect(h.address).await.unwrap();
    let mut third = Client(BufReader::new(stream));
    assert!(third.reply().await.starts_with("421"));
    drop(second);
    // The slot is released once the server notices the disconnect.
    for attempt in 0.. {
        let stream = TcpStream::connect(h.address).await.unwrap();
        if Client(BufReader::new(stream))
            .reply()
            .await
            .starts_with("220")
        {
            break;
        }
        assert!(attempt < 100, "slot never released");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn idle_connections_time_out() {
    let h = start(|config| config.idle_timeout = Duration::from_millis(200)).await;
    let mut client = h.connect().await;
    assert!(client.reply().await.starts_with("421 4.4.2"));
}

#[tokio::test]
async fn handles_many_simultaneous_senders() {
    let h = start(|_| {}).await;
    let mailer = h.mailer(&h.project, Mechanism::Plain);
    let mut sends = tokio::task::JoinSet::new();
    for _ in 0..40 {
        let mailer = mailer.clone();
        sends.spawn(async move { mailer.send(sample_message()).await });
    }
    while let Some(result) = sends.join_next().await {
        result.unwrap().unwrap();
    }
    assert_eq!(h.count().await, 40);
}

#[tokio::test]
async fn shutdown_closes_idle_sessions_and_finishes_messages_in_flight() {
    let h = start(|_| {}).await;
    let mut idle = h.connect().await;
    let mut busy = h.authenticated().await;
    busy.expect("MAIL FROM:<a@example.com>", "250").await;
    busy.expect("RCPT TO:<b@example.com>", "250").await;
    busy.expect("DATA", "354").await;
    busy.write("Subject: during shutdown\r\n\r\npart one\r\n")
        .await;

    h.shutdown.cancel();
    assert!(idle.reply().await.starts_with("421 4.3.2"));

    busy.expect("part two\r\n.", "250").await;
    assert!(busy.reply().await.starts_with("421 4.3.2"));

    tokio::time::timeout(Duration::from_secs(5), h.server)
        .await
        .expect("server stops")
        .unwrap();
    assert!(TcpStream::connect(h.address).await.is_err());
    assert_eq!(
        h.core
            .list_emails(&EmailQuery::default())
            .await
            .unwrap()
            .total,
        1
    );
    h.core.close().await;
}

#[tokio::test]
async fn shutdown_does_not_wait_forever() {
    let h = start(|config| config.shutdown_grace = Duration::from_millis(200)).await;
    let mut stuck = h.authenticated().await;
    stuck.expect("MAIL FROM:<a@example.com>", "250").await;
    stuck.expect("RCPT TO:<b@example.com>", "250").await;
    stuck.expect("DATA", "354").await;
    h.shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(5), h.server)
        .await
        .expect("server stops despite a stalled client")
        .unwrap();
}
