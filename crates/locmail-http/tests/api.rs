//! End-to-end tests of the API over real TCP: access control first, then
//! behaviour.

// Helpers in integration tests may fail loudly.
#![allow(clippy::unwrap_used, clippy::panic, clippy::expect_used)]

use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use locmail_core::{Core, Envelope, SmtpAuthOutcome, Timestamp};
use locmail_http::{AppState, EngineInfo, Presenters, StateOptions};
use locmail_local::{ControlKey, DataDir, ManagedBy};
use reqwest::{Method, RequestBuilder, Response, StatusCode, header};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct Api {
    core: Core,
    key: ControlKey,
    base: String,
    port: u16,
    http: reqwest::Client,
    presenters: Presenters,
    shutdown: CancellationToken,
    server: tokio::task::JoinHandle<()>,
    _dir: tempfile::TempDir,
}

async fn start() -> Api {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = DataDir::at(dir.path());
    let core = Core::open(data_dir.clone()).await.unwrap();
    let key = ControlKey::load_or_create(&data_dir.control_key_path()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let presenters = Presenters::default();
    let state = AppState::new(StateOptions {
        core: core.clone(),
        info: EngineInfo {
            instance_id: Uuid::now_v7(),
            version: "test".into(),
            http_addr: address,
            smtp_addr: "127.0.0.1:1025".parse().unwrap(),
            managed_by: ManagedBy::Cli,
            max_message_bytes: 1024,
            started_at: Timestamp::now(),
        },
        control_key: key.clone(),
        allowed_hosts: Vec::new(),
        allowed_origins: Vec::new(),
        presenters: presenters.clone(),
        shutdown: shutdown.clone(),
    });
    let server = tokio::spawn(locmail_http::serve(
        vec![listener],
        locmail_http::router(state),
        shutdown.clone(),
    ));
    Api {
        core,
        key,
        base: format!("http://127.0.0.1:{}", address.port()),
        port: address.port(),
        http: reqwest::Client::builder().no_proxy().build().unwrap(),
        presenters,
        shutdown,
        server,
        _dir: dir,
    }
}

impl Api {
    /// A request with nothing but what the test adds.
    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http.request(method, format!("{}{path}", self.base))
    }

    fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// A request as the served dashboard makes it.
    fn dashboard(&self, method: Method, path: &str) -> RequestBuilder {
        self.request(method, path)
            .header(header::ORIGIN, self.origin())
            .header("Sec-Fetch-Site", "same-origin")
            .header("X-LocMail-Client", "dashboard")
    }

    async fn json(&self, method: Method, path: &str) -> (StatusCode, Value) {
        read(self.dashboard(method, path).send().await.unwrap()).await
    }

    async fn send_json(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        read(
            self.dashboard(method, path)
                .json(&body)
                .send()
                .await
                .unwrap(),
        )
        .await
    }

    /// Creates a project and delivers one message with HTML and an attachment.
    async fn seed(&self) -> (String, String) {
        let (status, created) = self
            .send_json(Method::POST, "/api/v1/projects", json!({ "name": "Shop" }))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let project = created["id"].as_str().unwrap().to_owned();
        let identity = match self
            .core
            .authenticate_smtp(
                created["smtpUsername"].as_str().unwrap(),
                created["smtpPassword"].as_str().unwrap(),
            )
            .await
            .unwrap()
        {
            SmtpAuthOutcome::Accepted(identity) => identity,
            other => panic!("{other:?}"),
        };
        let raw = concat!(
            "From: a@example.com\r\nTo: b@example.com\r\nSubject: Seeded\r\n",
            "Content-Type: multipart/mixed; boundary=m\r\n\r\n",
            "--m\r\nContent-Type: text/html\r\n\r\n",
            "<p>Hi</p><script>alert(1)</script><img src=\"https://tracker.example/p.gif\">\r\n",
            "--m\r\nContent-Type: text/html\r\n",
            "Content-Disposition: attachment; filename=\"evil page.html\"\r\n\r\n",
            "<script>alert(2)</script>\r\n--m--\r\n",
        );
        let email = self
            .core
            .ingest(
                Envelope {
                    identity,
                    mail_from: "a@example.com".into(),
                    recipients: vec!["b@example.com".into()],
                },
                raw.as_bytes().to_vec(),
            )
            .await
            .unwrap();
        (project, email.to_string())
    }
}

async fn read(response: Response) -> (StatusCode, Value) {
    let status = response.status();
    let text = response.text().await.unwrap();
    (
        status,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

/// Every documented operation, with identifiers filled in.
fn operations() -> Vec<(Method, String, Value)> {
    let document = serde_json::to_value(locmail_http::openapi()).unwrap();
    let mut all = Vec::new();
    for (path, operations) in document["paths"].as_object().unwrap() {
        for (method, operation) in operations.as_object().unwrap() {
            let concrete = path
                .replace("{projectId}", &Uuid::now_v7().to_string())
                .replace("{emailId}", &Uuid::now_v7().to_string())
                .replace("{attachmentId}", &Uuid::now_v7().to_string());
            let method = Method::from_bytes(method.to_uppercase().as_bytes()).unwrap();
            all.push((method, concrete, operation.clone()));
        }
    }
    assert!(all.len() >= 25, "only {} operations", all.len());
    all
}

#[tokio::test]
async fn the_dashboard_needs_no_sign_in() {
    let api = start().await;
    for path in [
        "/api/v1/projects",
        "/api/v1/emails",
        "/api/v1/overview",
        "/api/v1/settings",
        "/api/v1/storage",
        "/api/v1/system",
    ] {
        let response = api.request(Method::GET, path).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert!(!response.headers().contains_key(header::SET_COOKIE));
    }
}

#[tokio::test]
async fn changes_require_the_client_header() {
    let api = start().await;
    let mut checked = 0;
    for (method, path, _) in operations() {
        if method == Method::GET {
            continue;
        }
        // What an HTML form or a "simple" cross-origin request could send.
        let status = api
            .request(method.clone(), &path)
            .header(header::ORIGIN, api.origin())
            .header(header::CONTENT_TYPE, "text/plain")
            .body("{}")
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
        checked += 1;
    }
    assert!(checked >= 12, "only {checked} operations checked");
    assert!(api.core.list_projects().await.unwrap().is_empty());
    assert!(!api.shutdown.is_cancelled());
}

#[tokio::test]
async fn only_the_control_key_can_control_the_engine() {
    let api = start().await;
    let mut reserved = Vec::new();
    for (method, path, operation) in operations() {
        if operation["security"] != json!([{ "controlKey": [] }]) {
            continue;
        }
        for key in [None, Some("lmc_wrong")] {
            let mut request = api
                .dashboard(method.clone(), &path)
                .json(&json!({ "nonce": "00000000000000000000000000000000" }));
            if let Some(key) = key {
                request = request.bearer_auth(key);
            }
            let status = request.send().await.unwrap().status();
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
        }
        reserved.push(path);
    }
    assert!(
        reserved.contains(&"/api/v1/system/shutdown".to_owned()),
        "{reserved:?}"
    );
    assert!(!api.shutdown.is_cancelled());
}

#[tokio::test]
async fn rejects_foreign_hosts_and_origins() {
    let api = start().await;

    // DNS rebinding.
    for host in ["evil.example", "evil.example:80", "localhost:1"] {
        for path in ["/api/v1/health", "/api/v1/projects", "/"] {
            let status = api
                .request(Method::GET, path)
                .header(header::HOST, host)
                .send()
                .await
                .unwrap()
                .status();
            assert_eq!(status, StatusCode::MISDIRECTED_REQUEST, "{host} {path}");
        }
    }
    for host in ["localhost", "LOCALHOST", "[::1]"] {
        let status = api
            .request(Method::GET, "/api/v1/health")
            .header(header::HOST, format!("{host}:{}", api.port))
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::OK, "{host}");
    }

    // Other web origins, including another port on localhost.
    for origin in [
        "https://evil.example",
        "http://localhost:3000",
        "null",
        "http://localhost.evil.example",
    ] {
        for path in ["/api/v1/projects", "/content/emails/x/raw"] {
            // Even with the client header, the origin is rejected.
            let response = api
                .request(Method::GET, path)
                .header("X-LocMail-Client", "dashboard")
                .header(header::ORIGIN, origin)
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{origin} {path}");
            assert!(
                !response
                    .headers()
                    .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            );
        }
        // A second, legitimate Origin header does not rescue it.
        let doubled = api
            .dashboard(Method::GET, "/api/v1/projects")
            .header(header::ORIGIN, origin)
            .send()
            .await
            .unwrap();
        assert_eq!(doubled.status(), StatusCode::FORBIDDEN, "{origin}");
        let preflight = api
            .request(Method::OPTIONS, "/api/v1/projects")
            .header(header::ORIGIN, origin)
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "DELETE")
            .send()
            .await
            .unwrap();
        assert_eq!(preflight.status(), StatusCode::FORBIDDEN, "{origin}");
        assert!(
            !preflight
                .headers()
                .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        );
    }
    // A no-CORS subresource request carries no Origin, only fetch metadata.
    for site in ["cross-site", "same-site"] {
        let status = api
            .request(Method::GET, "/api/v1/projects")
            .header("Sec-Fetch-Site", site)
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::FORBIDDEN, "{site}");
    }
}

#[tokio::test]
async fn desktop_origins_get_cors_without_credentials() {
    let api = start().await;
    let preflight = api
        .request(Method::OPTIONS, "/api/v1/projects")
        .header(header::ORIGIN, "tauri://localhost")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
        .header("Sec-Fetch-Site", "cross-site")
        .send()
        .await
        .unwrap();
    assert_eq!(preflight.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        preflight.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN],
        "tauri://localhost"
    );
    assert!(
        preflight.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS]
            .to_str()
            .unwrap()
            .contains("x-locmail-client")
    );
    assert!(
        !preflight
            .headers()
            .contains_key(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
    );
    let response = api
        .request(Method::POST, "/api/v1/projects")
        .header(header::ORIGIN, "tauri://localhost")
        .header("Sec-Fetch-Site", "cross-site")
        .header("X-LocMail-Client", "dashboard")
        .json(&json!({ "name": "Desktop" }))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn requests_are_rate_limited() {
    let api = start().await;
    let mut limited = None;
    for _ in 0..2_000 {
        let response = api
            .request(Method::GET, "/api/v1/health")
            .send()
            .await
            .unwrap();
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            limited = Some(response);
            break;
        }
    }
    let limited = limited.expect("a flood is limited");
    assert!(limited.headers().contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn manages_projects_and_validates_input() {
    let api = start().await;
    let (project, _) = api.seed().await;

    let (status, listed) = api.json(Method::GET, "/api/v1/projects").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed[0]["usage"]["emailCount"], 1);
    assert_eq!(listed[0]["smtpPort"], 1025);
    assert_eq!(listed[0]["smtpHost"], "127.0.0.1");
    let password = listed[0]["smtpPassword"].as_str().unwrap().to_owned();
    assert_eq!(password.len(), 32, "the password can be shown at any time");

    for (body, expected) in [
        (json!({ "name": "" }), StatusCode::BAD_REQUEST),
        (json!({ "name": "Shop" }), StatusCode::CONFLICT),
        (json!({ "name": "x", "extra": 1 }), StatusCode::BAD_REQUEST),
        (json!({}), StatusCode::BAD_REQUEST),
        (
            json!({ "name": "x", "description": "d".repeat(100_000) }),
            StatusCode::PAYLOAD_TOO_LARGE,
        ),
    ] {
        let (status, error) = api.send_json(Method::POST, "/api/v1/projects", body).await;
        assert_eq!(status, expected, "{error}");
        assert!(error["error"]["code"].is_string(), "{error}");
    }

    let path = format!("/api/v1/projects/{project}");
    let (status, updated) = api
        .send_json(
            Method::PUT,
            &format!("{path}/settings"),
            json!({ "smtpEnabled": false, "retentionDays": 30 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["settings"]["retentionDays"], 30);
    let (status, _) = api
        .send_json(
            Method::PUT,
            &format!("{path}/settings"),
            json!({ "smtpEnabled": true, "retentionDays": 2 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, rotated) = api
        .json(Method::POST, &format!("{path}/credentials/rotate"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rotated["smtpPassword"].as_str().unwrap().len(), 32);
    assert_ne!(rotated["smtpPassword"], password.as_str());
    let (status, shown) = api.json(Method::GET, &path).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(shown["smtpPassword"], rotated["smtpPassword"]);

    let (status, _) = api.json(Method::GET, "/api/v1/projects/nope").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = api.json(Method::DELETE, &path).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api.json(Method::GET, &path).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn inspects_messages_with_isolated_preview_and_safe_downloads() {
    let api = start().await;
    let (project, email) = api.seed().await;

    let (status, page) = api
        .json(Method::GET,
            &format!("/api/v1/emails?projectId={project}&search=seed&page=1&pageSize=10&sort=receivedAt&order=desc"),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["total"], 1);
    assert!(page["items"][0].get("textBody").is_none());

    let (status, detail) = api
        .json(Method::GET, &format!("/api/v1/emails/{email}"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["subject"], "Seeded");
    assert_eq!(detail["attachments"][0]["filename"], "evil page.html");
    let attachment = detail["attachments"][0]["id"].as_str().unwrap();

    // Preview.
    assert_eq!(detail["hasRemoteContent"], true);
    let url = format!("/content/emails/{email}/preview");
    // A frame navigation: no Origin and none of the dashboard's headers.
    let preview = api.request(Method::GET, &url).send().await.unwrap();
    assert_eq!(preview.status(), StatusCode::OK);
    let policy = preview.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .to_owned();
    for directive in [
        "default-src 'none'",
        "img-src data:;",
        "sandbox allow-popups",
        "form-action 'none'",
        "frame-ancestors 'self'",
    ] {
        assert!(policy.contains(directive), "{policy}");
    }
    assert!(!policy.contains("allow-scripts") && !policy.contains("allow-same-origin"));
    assert!(!preview.headers().contains_key(header::X_FRAME_OPTIONS));
    let html = preview.text().await.unwrap();
    assert!(html.contains("<p>Hi</p>"));
    assert!(!html.contains("alert(1)") && !html.contains("tracker.example"));

    let with_images = api
        .request(Method::GET, &format!("{url}?remote=true"))
        .send()
        .await
        .unwrap();
    assert!(
        with_images.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("img-src data: https: http:;")
    );
    let html = with_images.text().await.unwrap();
    assert!(html.contains("tracker.example") && !html.contains("alert(1)"));

    // An attachment is only ever an opaque download.
    let download = api
        .request(
            Method::GET,
            &format!("/content/emails/{email}/attachments/{attachment}"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(
        download.headers()[header::CONTENT_TYPE],
        "application/octet-stream"
    );
    assert!(
        download.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
    assert_eq!(download.headers()["x-content-type-options"], "nosniff");
    assert_eq!(download.text().await.unwrap(), "<script>alert(2)</script>");

    let source = api
        .request(Method::GET, &format!("/content/emails/{email}/raw"))
        .send()
        .await
        .unwrap();
    assert!(
        source.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains(".eml")
    );
    assert!(source.text().await.unwrap().starts_with("From: a@"));

    // Another message cannot be used to reach this attachment.
    let (status, _) = api
        .json(
            Method::GET,
            &format!(
                "/content/emails/{}/attachments/{attachment}",
                Uuid::now_v7()
            ),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, raw) = api
        .json(Method::GET, &format!("/api/v1/emails/{email}/raw"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(raw["content"].as_str().unwrap().starts_with("From: a@"));

    let (status, _) = api
        .send_json(
            Method::PATCH,
            &format!("/api/v1/emails/{email}"),
            json!({ "isRead": true }),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, overview) = api.json(Method::GET, "/api/v1/overview").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(overview["totalReceived"], 1);
    assert_eq!(overview["unreadCount"], 0);

    let (status, storage) = api
        .json(Method::DELETE, "/api/v1/storage/attachments")
        .await;
    assert_eq!(status, StatusCode::OK, "{storage}");
    let (status, deleted) = api
        .send_json(
            Method::POST,
            "/api/v1/emails/delete",
            json!({ "ids": [email] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(deleted["emails"], 1);
    let (status, report) = api.json(Method::POST, "/api/v1/storage/cleanup").await;
    assert_eq!(status, StatusCode::OK, "{report}");
    let (status, report) = api.json(Method::GET, "/api/v1/storage").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["emailCount"], 0);
}

#[tokio::test]
async fn reads_and_updates_settings() {
    let api = start().await;
    let (status, mut settings) = api.json(Method::GET, "/api/v1/settings").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(settings["general"]["retentionDays"], 7);
    settings["notifications"]["showSender"] = json!(false);
    let (status, saved) = api
        .send_json(Method::PUT, "/api/v1/settings", settings.clone())
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved, settings);
    let (status, system) = api.json(Method::GET, "/api/v1/system").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(system["exposedToNetwork"], false);
}

#[tokio::test]
async fn sends_security_headers_everywhere() {
    let api = start().await;
    for path in ["/", "/projects", "/api/v1/health", "/api/v1/projects"] {
        let response = api.request(Method::GET, path).send().await.unwrap();
        let headers = response.headers();
        assert_eq!(headers["x-content-type-options"], "nosniff", "{path}");
        assert_eq!(headers["referrer-policy"], "no-referrer", "{path}");
        assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY", "{path}");
        let policy = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        assert!(policy.contains("script-src 'self';"), "{policy}");
        assert!(policy.contains("frame-ancestors 'none'"), "{policy}");
    }
    let traversal = api
        .request(Method::GET, "/assets/..%2F..%2Fetc%2Fpasswd")
        .send()
        .await
        .unwrap();
    assert_eq!(traversal.status(), StatusCode::NOT_FOUND);
    let unknown = api
        .request(Method::GET, "/api/v1/unknown")
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn open_socket(api: &Api, origin: Option<&str>, key: Option<&str>) -> Result<Socket, String> {
    let mut request = format!("ws://127.0.0.1:{}/api/v1/events", api.port)
        .into_client_request()
        .unwrap();
    if let Some(origin) = origin {
        request
            .headers_mut()
            .insert("origin", origin.parse().unwrap());
    }
    if let Some(key) = key {
        request
            .headers_mut()
            .insert("authorization", format!("Bearer {key}").parse().unwrap());
    }
    tokio_tungstenite::connect_async(request)
        .await
        .map(|(socket, _)| socket)
        .map_err(|error| error.to_string())
}

/// The next JSON message of type `wanted`.
async fn next_event(socket: &mut Socket, wanted: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match socket.next().await.expect("socket open").unwrap() {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    if value["type"] == wanted {
                        return value;
                    }
                }
                Message::Close(frame) => panic!("closed: {frame:?}"),
                _ => {}
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no {wanted} event"))
}

async fn closes(socket: &mut Socket) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(Ok(message)) = socket.next().await {
            if message.is_close() {
                break;
            }
        }
    })
    .await
    .expect("socket closes");
}

#[tokio::test]
async fn streams_events_to_the_dashboard_only() {
    let api = start().await;
    assert!(
        open_socket(&api, Some("https://evil.example"), None)
            .await
            .is_err(),
        "cross-site WebSocket hijacking"
    );
    assert!(
        open_socket(&api, Some("http://localhost:3000"), None)
            .await
            .is_err()
    );
    let mut socket = open_socket(&api, Some(&api.origin()), None).await.unwrap();

    let (_, email) = api.seed().await;
    let received = next_event(&mut socket, "emailReceived").await;
    assert_eq!(received["email"]["id"], email.as_str());
    assert_eq!(received["email"]["projectName"], "Shop");
    api.core
        .clear_emails(locmail_core::Scope::All)
        .await
        .unwrap();
    let changed = next_event(&mut socket, "emailsChanged").await;
    assert!(changed.get("projectId").is_some(), "{changed}");

    // Only native programs may claim to present notifications.
    for key in [None, Some("lmc_wrong")] {
        let mut socket = open_socket(&api, None, key).await.unwrap();
        socket
            .send(Message::Text(r#"{"type":"presenter.register"}"#.into()))
            .await
            .unwrap();
        closes(&mut socket).await;
        assert!(!api.presenters.is_active());
    }
}

#[tokio::test]
async fn native_clients_can_take_over_notifications() {
    let api = start().await;
    let mut socket = open_socket(&api, None, Some(api.key.reveal()))
        .await
        .unwrap();
    socket
        .send(Message::Text(r#"{"type":"presenter.register"}"#.into()))
        .await
        .unwrap();
    next_event(&mut socket, "presenter.registered").await;
    assert!(api.presenters.is_active());

    api.core.send_test_notification().await.unwrap();
    let event = next_event(&mut socket, "notification").await;
    assert_eq!(event["notification"]["title"], "LOC MAIL");

    socket.close(None).await.unwrap();
    for _ in 0..500 {
        if !api.presenters.is_active() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("presenter was not released");
}

#[tokio::test]
async fn shutdown_stops_the_server_and_closes_sockets() {
    let api = start().await;
    let mut socket = open_socket(&api, None, None).await.unwrap();

    let status = api
        .dashboard(Method::POST, "/api/v1/system/shutdown")
        .bearer_auth(api.key.reveal())
        .send()
        .await
        .unwrap()
        .status();
    assert_eq!(status, StatusCode::ACCEPTED);
    closes(&mut socket).await;
    tokio::time::timeout(Duration::from_secs(15), api.server)
        .await
        .expect("server stops")
        .unwrap();
}

#[test]
fn the_documented_api_uses_camel_case_names() {
    fn check(value: &Value, path: &str) {
        match value {
            Value::Object(map) => {
                if let Some(properties) = map.get("properties").and_then(Value::as_object) {
                    for name in properties.keys() {
                        assert!(!name.contains('_'), "{path}.{name}");
                    }
                }
                if let (Some(Value::String(name)), Some(_)) = (map.get("name"), map.get("in")) {
                    assert!(!name.contains('_'), "parameter {path}.{name}");
                }
                for (key, child) in map {
                    check(child, &format!("{path}.{key}"));
                }
            }
            Value::Array(items) => items.iter().for_each(|item| check(item, path)),
            _ => {}
        }
    }
    check(&serde_json::to_value(locmail_http::openapi()).unwrap(), "$");
}

#[test]
fn committed_openapi_document_is_current() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/dashboard/openapi.json"
    );
    let mut generated = serde_json::to_string_pretty(&locmail_http::openapi()).unwrap();
    generated.push('\n');
    if std::env::var_os("LOCMAIL_UPDATE_OPENAPI").is_some() {
        std::fs::create_dir_all(std::path::Path::new(path).parent().unwrap()).unwrap();
        std::fs::write(path, &generated).unwrap();
    }
    let committed = std::fs::read_to_string(path).unwrap_or_default();
    // Git may check the file out with CRLF line endings on Windows.
    assert!(
        committed.replace("\r\n", "\n") == generated,
        "apps/dashboard/openapi.json is stale; run: LOCMAIL_UPDATE_OPENAPI=1 cargo test -p locmail-http openapi"
    );
}
