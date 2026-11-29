//! Global storage management.

use axum::extract::State;
use locmail_core::{Affected, MaintenanceReport, Scope, StorageReport, Timestamp};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::error::ApiError;
use crate::extract::Json;
use crate::state::AppState;

pub(super) fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(storage_report))
        .routes(routes!(clear_emails))
        .routes(routes!(clear_attachments))
        .routes(routes!(clean_up))
}

#[utoipa::path(
    get, path = "/api/v1/storage", tag = "storage",
    responses((status = 200, body = StorageReport))
)]
async fn storage_report(State(state): State<AppState>) -> Result<Json<StorageReport>, ApiError> {
    Ok(Json(state.core.storage_report().await?))
}

/// Deletes every captured message in every project.
#[utoipa::path(
    delete, path = "/api/v1/storage/emails", tag = "storage",
    responses((status = 200, body = Affected))
)]
async fn clear_emails(State(state): State<AppState>) -> Result<Json<Affected>, ApiError> {
    let affected = state.core.clear_emails(Scope::All).await?;
    state.core.reclaim_space().await?;
    Ok(Json(affected))
}

/// Removes all attachment data while keeping the messages.
#[utoipa::path(
    delete, path = "/api/v1/storage/attachments", tag = "storage",
    responses((status = 200, body = Affected))
)]
async fn clear_attachments(State(state): State<AppState>) -> Result<Json<Affected>, ApiError> {
    Ok(Json(state.core.clear_attachments(Scope::All).await?))
}

/// Deletes expired messages and orphaned files now.
#[utoipa::path(
    post, path = "/api/v1/storage/cleanup", tag = "storage",
    responses((status = 200, body = MaintenanceReport))
)]
async fn clean_up(State(state): State<AppState>) -> Result<Json<MaintenanceReport>, ApiError> {
    Ok(Json(state.core.run_maintenance(Timestamp::now()).await?))
}
