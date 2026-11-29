//! Engine health, information, control and settings.

use axum::extract::State;
use axum::http::StatusCode;
use locmail_core::{Settings, Timestamp};
use locmail_local::ManagedBy;
use serde::{Deserialize, Serialize};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::control::LocalOwner;
use crate::error::{ApiError, ErrorBody};
use crate::extract::Json;
use crate::state::AppState;

const MAX_NONCE_LENGTH: usize = 128;

pub(super) fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(health))
        .routes(routes!(challenge))
        .routes(routes!(system_info))
        .routes(routes!(shutdown))
        .routes(routes!(settings, update_settings))
        .routes(routes!(test_notification))
}

#[derive(Serialize, utoipa::ToSchema)]
struct Health {
    status: &'static str,
}

/// Liveness probe.
#[utoipa::path(
    get, path = "/api/v1/health", tag = "system",
    responses((status = 200, body = Health))
)]
async fn health() -> Json<Health> {
    Json(Health { status: "ok" })
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChallengeRequest {
    nonce: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
struct ChallengeResponse {
    proof: String,
    instance_id: Uuid,
}

/// Proves that this engine holds the local control key, without revealing it.
/// Native clients check this before sending the key.
#[utoipa::path(
    post, path = "/api/v1/system/challenge", tag = "system",
    request_body = ChallengeRequest,
    responses((status = 200, body = ChallengeResponse), (status = 400, body = ErrorBody))
)]
async fn challenge(
    State(state): State<AppState>,
    Json(request): Json<ChallengeRequest>,
) -> Result<Json<ChallengeResponse>, ApiError> {
    if request.nonce.is_empty() || request.nonce.len() > MAX_NONCE_LENGTH {
        return Err(ApiError::BadRequest("nonce has an invalid length".into()));
    }
    Ok(Json(ChallengeResponse {
        proof: state.control_key.identity_proof(&request.nonce),
        instance_id: state.info.instance_id,
    }))
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
enum EngineOwner {
    Cli,
    Service,
    Desktop,
}

#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
struct SystemInfo {
    version: String,
    instance_id: Uuid,
    smtp_host: String,
    smtp_port: u16,
    http_port: u16,
    /// Who controls the engine's lifecycle.
    managed_by: EngineOwner,
    data_directory: String,
    max_message_bytes: usize,
    started_at: Timestamp,
    /// True when the SMTP server accepts connections from other machines.
    exposed_to_network: bool,
}

#[utoipa::path(
    get, path = "/api/v1/system", tag = "system",
    responses((status = 200, body = SystemInfo))
)]
async fn system_info(State(state): State<AppState>) -> Json<SystemInfo> {
    let info = &state.info;
    Json(SystemInfo {
        version: info.version.clone(),
        instance_id: info.instance_id,
        smtp_host: info.smtp_host(),
        smtp_port: info.smtp_addr.port(),
        http_port: info.http_addr.port(),
        managed_by: match info.managed_by {
            ManagedBy::Cli => EngineOwner::Cli,
            ManagedBy::Service => EngineOwner::Service,
            ManagedBy::Desktop => EngineOwner::Desktop,
        },
        data_directory: state.data_dir.root().display().to_string(),
        max_message_bytes: info.max_message_bytes,
        started_at: info.started_at,
        exposed_to_network: !info.smtp_addr.ip().is_loopback(),
    })
}

/// Stops the engine gracefully. Reserved for programs holding the control key.
#[utoipa::path(
    post, path = "/api/v1/system/shutdown", tag = "system",
    security(("controlKey" = [])),
    responses((status = 202), (status = 401, body = ErrorBody))
)]
async fn shutdown(_owner: LocalOwner, State(state): State<AppState>) -> StatusCode {
    tracing::info!("shutdown requested over the local API");
    // In-flight requests, including this one, complete before the server stops.
    state.shutdown.cancel();
    StatusCode::ACCEPTED
}

#[utoipa::path(
    get, path = "/api/v1/settings", tag = "settings",
    responses((status = 200, body = Settings))
)]
async fn settings(State(state): State<AppState>) -> Result<Json<Settings>, ApiError> {
    Ok(Json(state.core.settings().await?))
}

#[utoipa::path(
    put, path = "/api/v1/settings", tag = "settings",
    request_body = Settings,
    responses((status = 200, body = Settings), (status = 400, body = ErrorBody))
)]
async fn update_settings(
    State(state): State<AppState>,
    Json(settings): Json<Settings>,
) -> Result<Json<Settings>, ApiError> {
    Ok(Json(state.core.update_settings(settings).await?))
}

#[utoipa::path(
    post, path = "/api/v1/settings/notifications/test", tag = "settings",
    responses((status = 204))
)]
async fn test_notification(State(state): State<AppState>) -> Result<StatusCode, ApiError> {
    state.core.send_test_notification().await?;
    Ok(StatusCode::NO_CONTENT)
}
