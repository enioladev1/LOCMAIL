//! Captured messages.

use axum::extract::State;
use axum::http::StatusCode;
use locmail_core::{Affected, EmailDetail, EmailPage, EmailQuery, RawSource};
use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::error::{ApiError, ErrorBody};
use crate::extract::{Json, Path, Query};
use crate::state::AppState;

const MAX_BULK_DELETE: usize = 500;

pub(super) fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_emails))
        .routes(routes!(delete_emails))
        .routes(routes!(email, update_email, delete_email))
        .routes(routes!(raw_source))
}

#[utoipa::path(
    get, path = "/api/v1/emails", tag = "emails",
    params(EmailQuery),
    responses(
        (status = 200, body = EmailPage),
        (status = 400, body = ErrorBody),
    )
)]
async fn list_emails(
    State(state): State<AppState>,
    Query(query): Query<EmailQuery>,
) -> Result<Json<EmailPage>, ApiError> {
    Ok(Json(state.core.list_emails(&query).await?))
}

#[utoipa::path(
    get, path = "/api/v1/emails/{emailId}", tag = "emails",
    params(("emailId" = Uuid, Path)),
    responses(
        (status = 200, body = EmailDetail),
        (status = 404, body = ErrorBody),
    )
)]
async fn email(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<EmailDetail>, ApiError> {
    Ok(Json(state.core.email(id).await?))
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EmailUpdate {
    is_read: bool,
}

#[utoipa::path(
    patch, path = "/api/v1/emails/{emailId}", tag = "emails",
    params(("emailId" = Uuid, Path)),
    request_body = EmailUpdate,
    responses(
        (status = 204),
        (status = 404, body = ErrorBody),
    )
)]
async fn update_email(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(update): Json<EmailUpdate>,
) -> Result<StatusCode, ApiError> {
    state.core.set_email_read(id, update.is_read).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path = "/api/v1/emails/{emailId}", tag = "emails",
    params(("emailId" = Uuid, Path)),
    responses(
        (status = 204),
        (status = 404, body = ErrorBody),
    )
)]
async fn delete_email(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.core.delete_email(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
struct BulkDelete {
    ids: Vec<Uuid>,
}

#[utoipa::path(
    post, path = "/api/v1/emails/delete", tag = "emails",
    request_body = BulkDelete,
    responses(
        (status = 200, body = Affected),
        (status = 400, body = ErrorBody),
    )
)]
async fn delete_emails(
    State(state): State<AppState>,
    Json(request): Json<BulkDelete>,
) -> Result<Json<Affected>, ApiError> {
    if request.ids.len() > MAX_BULK_DELETE {
        return Err(ApiError::BadRequest(format!(
            "at most {MAX_BULK_DELETE} messages can be deleted at once"
        )));
    }
    Ok(Json(state.core.delete_emails(&request.ids).await?))
}

/// The beginning of the raw message source.
#[utoipa::path(
    get, path = "/api/v1/emails/{emailId}/raw", tag = "emails",
    params(("emailId" = Uuid, Path)),
    responses(
        (status = 200, body = RawSource),
        (status = 404, body = ErrorBody),
    )
)]
async fn raw_source(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<RawSource>, ApiError> {
    Ok(Json(state.core.email_raw_preview(id).await?))
}
