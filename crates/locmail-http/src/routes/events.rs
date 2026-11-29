//! The real-time event stream.
//!
//! Server messages are [`locmail_core::Event`] objects, plus `{"type":"resync"}`
//! when a slow client has missed events and should refetch. Browsers may only
//! connect from an allowed origin. A native client that presented the control
//! key may send `{"type":"presenter.register"}` to take over showing
//! notifications.

use axum::extract::State;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code};
use axum::http::HeaderMap;
use axum::response::Response;
use serde::Deserialize;
use tokio::sync::broadcast::error::RecvError;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::control::holds_control_key;
use crate::error::ErrorBody;
use crate::state::{AppState, PresenterGuard};

/// Clients only ever send tiny control messages.
const MAX_CLIENT_MESSAGE_BYTES: usize = 4 * 1024;
const PING_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);
const RESYNC: &str = r#"{"type":"resync"}"#;
const PRESENTER_REGISTERED: &str = r#"{"type":"presenter.registered"}"#;

pub(super) fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(events))
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum ClientMessage {
    #[serde(rename = "presenter.register")]
    RegisterPresenter,
}

/// Upgrades to a WebSocket that streams engine events.
#[utoipa::path(
    get, path = "/api/v1/events", tag = "events",
    responses(
        (status = 101, description = "Switching to the WebSocket protocol"),
        (status = 403, body = ErrorBody, description = "The origin is not allowed"),
    )
)]
async fn events(
    State(state): State<AppState>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    let may_present = holds_control_key(&headers, &state);
    upgrade
        .max_message_size(MAX_CLIENT_MESSAGE_BYTES)
        .max_frame_size(MAX_CLIENT_MESSAGE_BYTES)
        .on_upgrade(move |socket| stream(state, may_present, socket))
}

async fn stream(state: AppState, may_present: bool, mut socket: WebSocket) {
    let mut events = state.core.subscribe();
    let mut presenter: Option<PresenterGuard> = None;
    let mut ping = tokio::time::interval(PING_INTERVAL);
    ping.tick().await;

    let close = loop {
        let outgoing = tokio::select! {
            () = state.shutdown.cancelled() => break Some((close_code::AWAY, "engine stopping")),
            _ = ping.tick() => Message::Ping(Default::default()),
            event = events.recv() => match event {
                Ok(event) => match serde_json::to_string(&event) {
                    Ok(json) => Message::Text(json.into()),
                    Err(error) => {
                        tracing::error!(%error, "could not serialise an event");
                        continue;
                    }
                },
                Err(RecvError::Lagged(_)) => Message::Text(RESYNC.into()),
                Err(RecvError::Closed) => break None,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => match serde_json::from_str(text.as_str()) {
                    Ok(ClientMessage::RegisterPresenter) if may_present => {
                        presenter.get_or_insert_with(|| state.presenters.register());
                        Message::Text(PRESENTER_REGISTERED.into())
                    }
                    _ => break Some((close_code::POLICY, "unsupported message")),
                },
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                Some(Ok(Message::Binary(_))) => {
                    break Some((close_code::UNSUPPORTED, "text messages only"));
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => break None,
            },
        };
        // A client that stops reading must not hold the task forever.
        match tokio::time::timeout(PING_INTERVAL, socket.send(outgoing)).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) | Err(_) => break None,
        }
    };

    drop(presenter);
    if let Some((code, reason)) = close {
        let frame = CloseFrame {
            code,
            reason: reason.into(),
        };
        // The connection is ending; a failure to say goodbye changes nothing.
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            socket.send(Message::Close(Some(frame))),
        )
        .await;
    }
}
