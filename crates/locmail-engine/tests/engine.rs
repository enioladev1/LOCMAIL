//! The assembled engine and the `locmail` program: lifecycle, single instance,
//! discovery, real SMTP delivery, notifications and shutdown.

// Helpers in integration tests may fail loudly.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]

use std::net::SocketAddr;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use locmail_core::{EmailQuery, Notification, Project, ProjectDetails, Settings};
use locmail_engine::{Config, Engine, EngineError, Notifier};
use locmail_local::client::{ClientError, EngineClient};
use locmail_local::lock::{self, LockError};
use locmail_local::{DataDir, ManagedBy, RuntimeInfo};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;

#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<Notification>>>);

impl Notifier for Recorder {
    async fn deliver(&self, notification: Notification) -> Result<(), String> {
        self.0.lock().unwrap().push(notification);
        Ok(())
    }
}

impl Recorder {
    async fn wait_for(&self, count: usize) -> Vec<Notification> {
        for _ in 0..500 {
            let seen = self.0.lock().unwrap().clone();
            if seen.len() >= count {
                return seen;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("expected {count} notifications");
    }
}

fn ephemeral() -> Config {
    Config {
        smtp_bind: vec!["127.0.0.1".parse().unwrap()],
        http_bind: vec!["127.0.0.1".parse().unwrap()],
        smtp_port: 0,
        http_port: 0,
        ..Config::default()
    }
}

async fn start(dir: &DataDir, notifier: Recorder) -> Engine {
    Engine::start(dir.clone(), ephemeral(), ManagedBy::Desktop, notifier)
        .await
        .unwrap()
}

/// Delivers one message with a minimal hand-written SMTP client.
async fn send_mail(address: SocketAddr, project: &Project, subject: &str) {
    use std::fmt::Write as _;
    let stream = TcpStream::connect(address).await.unwrap();
    let mut stream = BufReader::new(stream);
    let password = project.smtp_password.as_ref().unwrap().reveal();
    let secret = format!("\0{}\0{password}", project.smtp_username);
    let mut script = String::new();
    write!(
        script,
        "EHLO test\r\nAUTH PLAIN {}\r\nMAIL FROM:<a@example.com>\r\nRCPT TO:<b@example.com>\r\n\
         DATA\r\nFrom: a@example.com\r\nSubject: {subject}\r\n\r\nbody\r\n.\r\nQUIT\r\n",
        base64(secret.as_bytes())
    )
    .unwrap();
    stream.get_mut().write_all(script.as_bytes()).await.unwrap();
    let mut transcript = String::new();
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).await.unwrap() == 0 {
            break;
        }
        transcript.push_str(&line);
    }
    assert!(
        transcript.contains("250 2.0.0 OK: captured"),
        "{transcript}"
    );
}

fn base64(input: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let mut block = [0_u8; 3];
        block[..chunk.len()].copy_from_slice(chunk);
        let bits = u32::from_be_bytes([0, block[0], block[1], block[2]]);
        for index in 0..4 {
            if index <= chunk.len() {
                let value = (bits >> (18 - 6 * index)) & 63;
                out.push(char::from(ALPHABET[value as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

async fn create_project(engine: &Engine) -> Project {
    engine
        .core()
        .create_project(ProjectDetails {
            name: "Shop".into(),
            description: String::new(),
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn captures_mail_notifies_and_stops_cleanly() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = DataDir::at(tmp.path());
    let recorder = Recorder::default();
    let engine = start(&dir, recorder.clone()).await;
    let info = engine.info().clone();
    assert_eq!(
        RuntimeInfo::read(&dir.runtime_path()).unwrap(),
        Some(info.clone())
    );

    let project = create_project(&engine).await;
    send_mail(info.smtp_addr, &project, "Hello engine").await;
    let notifications = recorder.wait_for(1).await;
    assert_eq!(notifications[0].body, "Hello engine");

    // A local client can discover, verify and stop the engine.
    let client = EngineClient::discover(&dir).await.unwrap();
    assert_eq!(client.info(), &info);
    assert_eq!(client.info().managed_by, ManagedBy::Desktop);
    assert_eq!(
        client.dashboard_url(),
        format!("http://localhost:{}", info.http_addr.port())
    );

    let running = tokio::spawn(engine.wait());
    client.shutdown().await.unwrap();
    tokio::time::timeout(Duration::from_secs(20), running)
        .await
        .expect("stops")
        .unwrap()
        .unwrap();

    assert_eq!(RuntimeInfo::read(&dir.runtime_path()).unwrap(), None);
    assert!(!lock::is_locked(&dir.lock_path()).unwrap());
    assert!(matches!(
        EngineClient::discover(&dir).await,
        Err(ClientError::NotRunning)
    ));
    // The database was closed properly: no write-ahead log is left behind.
    assert!(!tmp.path().join("locmail.db-wal").exists());

    // Everything survives a restart.
    let engine = start(&dir, Recorder::default()).await;
    let page = engine
        .core()
        .list_emails(&EmailQuery::default())
        .await
        .unwrap();
    assert_eq!(page.total, 1);
    engine.shutdown_token().cancel();
    engine.wait().await.unwrap();
}

#[tokio::test]
async fn disabled_desktop_notifications_are_not_delivered() {
    let tmp = tempfile::tempdir().unwrap();
    let recorder = Recorder::default();
    let engine = start(&DataDir::at(tmp.path()), recorder.clone()).await;
    let project = create_project(&engine).await;
    let mut settings: Settings = engine.core().settings().await.unwrap();
    settings.notifications.desktop_enabled = false;
    engine.core().update_settings(settings).await.unwrap();

    let mut events = engine.core().subscribe();
    send_mail(engine.info().smtp_addr, &project, "quiet").await;
    // The event is still published, for browsers that opted in.
    tokio::time::timeout(Duration::from_secs(10), async {
        while !matches!(
            events.recv().await.unwrap(),
            locmail_core::Event::Notification { .. }
        ) {}
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(recorder.0.lock().unwrap().is_empty());
    engine.shutdown_token().cancel();
    engine.wait().await.unwrap();
}

#[tokio::test]
async fn only_one_engine_may_own_a_data_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = DataDir::at(tmp.path());
    let first = start(&dir, Recorder::default()).await;
    let second = Engine::start(
        dir.clone(),
        ephemeral(),
        ManagedBy::Cli,
        Recorder::default(),
    )
    .await;
    assert!(matches!(
        second,
        Err(EngineError::Lock(LockError::AlreadyRunning))
    ));
    // The failed attempt did not disturb the running engine.
    EngineClient::discover(&dir).await.unwrap();
    first.shutdown_token().cancel();
    first.wait().await.unwrap();
}

#[tokio::test]
async fn a_busy_port_is_reported_clearly() {
    let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let config = Config {
        smtp_port: occupied.local_addr().unwrap().port(),
        ..ephemeral()
    };
    let error = Engine::start(
        DataDir::at(tmp.path()),
        config,
        ManagedBy::Cli,
        Recorder::default(),
    )
    .await
    .err()
    .unwrap();
    assert!(error.to_string().contains("--smtp-port"), "{error}");
    assert!(!tmp.path().join("locmail.db").exists());
}

/// Kills the child if a test fails part-way.
struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn locmail(dir: &std::path::Path, arguments: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_locmail"))
        .arg("--data-dir")
        .arg(dir)
        .args(arguments)
        .output()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_command_line_controls_a_running_engine() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(locmail(tmp.path(), &["status"]).status.code(), Some(3));

    let child = Command::new(env!("CARGO_BIN_EXE_locmail"))
        .arg("--data-dir")
        .arg(tmp.path())
        .args([
            "serve",
            "--smtp-port",
            "0",
            "--http-port",
            "0",
            "--smtp-bind",
            "127.0.0.1",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut child = Guard(child);
    let dir = DataDir::at(tmp.path());
    let mut client = None;
    for _ in 0..300 {
        if let Ok(found) = EngineClient::discover(&dir).await {
            client = Some(found);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let client = client.expect("engine started");
    assert_eq!(client.info().managed_by, ManagedBy::Cli);

    let status = locmail(tmp.path(), &["status"]);
    assert!(status.status.success());
    assert!(String::from_utf8_lossy(&status.stdout).contains("is running"));

    let url = locmail(tmp.path(), &["open", "--print"]);
    assert_eq!(
        String::from_utf8_lossy(&url.stdout).trim(),
        client.dashboard_url()
    );

    let second = locmail(
        tmp.path(),
        &["serve", "--smtp-port", "0", "--http-port", "0"],
    );
    assert!(!second.status.success(), "second instance must fail");

    assert!(locmail(tmp.path(), &["stop"]).status.success());
    let exit = child.0.wait().unwrap();
    assert!(exit.success(), "{exit}");
    assert_eq!(locmail(tmp.path(), &["status"]).status.code(), Some(3));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn sigterm_shuts_down_gracefully() {
    let tmp = tempfile::tempdir().unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_locmaild"))
        .arg("--data-dir")
        .arg(tmp.path())
        .args([
            "--smtp-port",
            "0",
            "--http-port",
            "0",
            "--smtp-bind",
            "127.0.0.1",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut child = Guard(child);
    let dir = DataDir::at(tmp.path());
    for _ in 0..300 {
        if EngineClient::discover(&dir).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    EngineClient::discover(&dir).await.expect("engine started");
    // Give the signal handler a moment to be installed.
    tokio::time::sleep(Duration::from_millis(200)).await;

    let signalled = Command::new("kill")
        .args(["-TERM", &child.0.id().to_string()])
        .status()
        .unwrap();
    assert!(signalled.success());
    let exit = child.0.wait().unwrap();
    assert!(exit.success(), "{exit}");
    assert_eq!(RuntimeInfo::read(&dir.runtime_path()).unwrap(), None);
    assert!(!tmp.path().join("locmail.db-wal").exists());
}
