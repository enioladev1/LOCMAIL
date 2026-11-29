//! Native notifications for captured mail.
//!
//! The application subscribes to the engine's event stream and registers as the
//! notification presenter, which stops the engine from showing a second copy.
//! When the application quits, the engine takes over again.

use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use locmail_local::client::EventsEndpoint;
use serde::Deserialize;
use tauri::{AppHandle, Manager as _, Runtime};
use tauri_plugin_notification::NotificationExt as _;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::AUTHORIZATION;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::engine::EngineController;

const RETRY: Duration = Duration::from_secs(3);
const REGISTER: &str = r#"{"type":"presenter.register"}"#;
const MAX_EVENT_BYTES: usize = 256 * 1024;

#[cfg(target_os = "macos")]
const SOUND: &str = "Ping";
#[cfg(target_os = "windows")]
const SOUND: &str = "Mail";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const SOUND: &str = "message-new-email";

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Notification {
    title: String,
    body: String,
    sound: bool,
    desktop: bool,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Event {
    Notification {
        notification: Notification,
    },
    #[serde(other)]
    Other,
}

/// The notification to show for a message from the engine, if any.
fn to_show(text: &str) -> Option<Notification> {
    match serde_json::from_str(text) {
        Ok(Event::Notification { notification }) if notification.desktop => Some(notification),
        _ => None,
    }
}

/// Follows the engine for as long as the application runs.
pub async fn run<R: Runtime>(app: AppHandle<R>) {
    loop {
        if let Err(error) = follow(&app).await {
            // Expected whenever the engine is stopped.
            log::debug(&format!("event stream unavailable: {error}"));
        }
        tokio::time::sleep(RETRY).await;
    }
}

async fn follow<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let client = app
        .state::<EngineController>()
        .client()
        .await
        .map_err(|error| error.to_string())?;
    let request = authorised(client.events_endpoint())?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_EVENT_BYTES))
        .max_frame_size(Some(MAX_EVENT_BYTES));
    let (mut socket, _) =
        tokio_tungstenite::connect_async_with_config(request, Some(config), false)
            .await
            .map_err(|error| error.to_string())?;
    socket
        .send(Message::Text(REGISTER.into()))
        .await
        .map_err(|error| error.to_string())?;
    while let Some(message) = socket.next().await {
        let message = message.map_err(|error| error.to_string())?;
        if let Message::Text(text) = message
            && let Some(notification) = to_show(&text)
        {
            show(app, notification);
        }
    }
    Ok(())
}

/// The upgrade request. Presenting the control key is what entitles this
/// connection to take over notifications.
fn authorised(endpoint: EventsEndpoint) -> Result<Request, String> {
    let mut request = endpoint
        .url
        .into_client_request()
        .map_err(|error| error.to_string())?;
    let mut value =
        HeaderValue::from_str(&endpoint.authorization).map_err(|error| error.to_string())?;
    value.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, value);
    Ok(request)
}

fn show<R: Runtime>(app: &AppHandle<R>, notification: Notification) {
    let mut builder = app
        .notification()
        .builder()
        .title(notification.title)
        .body(notification.body);
    if notification.sound {
        builder = builder.sound(SOUND);
    }
    if let Err(error) = builder.show() {
        log::warn(&format!("could not show a notification: {error}"));
    }
}

/// The desktop shell's diagnostics go to standard error.
mod log {
    #![allow(clippy::print_stderr)]

    pub(super) fn warn(message: &str) {
        eprintln!("locmail-desktop: {message}");
    }

    pub(super) fn debug(message: &str) {
        if cfg!(debug_assertions) {
            eprintln!("locmail-desktop: {message}");
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn the_event_stream_request_carries_the_key() {
        let request = authorised(EventsEndpoint {
            url: "ws://127.0.0.1:8025/api/v1/events".into(),
            authorization: "Bearer lmc_secret".into(),
        })
        .unwrap();
        assert_eq!(request.headers()["authorization"], "Bearer lmc_secret");
        assert!(request.headers()["authorization"].is_sensitive());
        assert!(!request.uri().to_string().contains("secret"));
    }

    #[test]
    fn shows_only_enabled_desktop_notifications() {
        let event = |desktop: bool| {
            format!(
                r#"{{"type":"notification","notification":{{"id":"x","title":"Ann","body":"Hi",
                "sound":true,"desktop":{desktop},"emailId":null,"count":1}}}}"#
            )
        };
        assert_eq!(
            to_show(&event(true)).map(|n| (n.title, n.sound)),
            Some(("Ann".to_owned(), true))
        );
        assert_eq!(to_show(&event(false)), None);
        for other in [
            r#"{"type":"projectsChanged"}"#,
            r#"{"type":"presenter.registered"}"#,
            "x",
        ] {
            assert_eq!(to_show(other), None);
        }
    }
}
