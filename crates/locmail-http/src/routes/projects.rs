//! Projects and their SMTP credentials.

use axum::extract::State;
use axum::http::StatusCode;
use locmail_core::{Affected, Project, ProjectDetails, ProjectSettings, Scope};
use serde::Serialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::error::{ApiError, ErrorBody};
use crate::extract::{Json, Path};
use crate::state::AppState;

pub(super) fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_projects, create_project))
        .routes(routes!(project, update_project, delete_project))
        .routes(routes!(update_project_settings))
        .routes(routes!(rotate_credentials))
        .routes(routes!(clear_project_emails))
        .routes(routes!(clear_project_attachments))
}

/// A project and the SMTP server its applications connect to.
#[derive(Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
struct ProjectView {
    #[serde(flatten)]
    project: Project,
    smtp_host: String,
    smtp_port: u16,
}

fn view(state: &AppState, project: Project) -> ProjectView {
    ProjectView {
        project,
        smtp_host: state.info.smtp_host(),
        smtp_port: state.info.smtp_addr.port(),
    }
}

#[utoipa::path(
    get, path = "/api/v1/projects", tag = "projects",
    responses((status = 200, body = [ProjectView]))
)]
async fn list_projects(State(state): State<AppState>) -> Result<Json<Vec<ProjectView>>, ApiError> {
    let projects = state.core.list_projects().await?;
    Ok(Json(
        projects
            .into_iter()
            .map(|project| view(&state, project))
            .collect(),
    ))
}

/// Creates a project and generates its SMTP credentials.
#[utoipa::path(
    post, path = "/api/v1/projects", tag = "projects",
    request_body = ProjectDetails,
    responses(
        (status = 201, body = ProjectView),
        (status = 400, body = ErrorBody),
        (status = 409, body = ErrorBody),
    )
)]
async fn create_project(
    State(state): State<AppState>,
    Json(details): Json<ProjectDetails>,
) -> Result<(StatusCode, Json<ProjectView>), ApiError> {
    let project = state.core.create_project(details).await?;
    Ok((StatusCode::CREATED, Json(view(&state, project))))
}

#[utoipa::path(
    get, path = "/api/v1/projects/{projectId}", tag = "projects",
    params(("projectId" = Uuid, Path)),
    responses(
        (status = 200, body = ProjectView),
        (status = 404, body = ErrorBody),
    )
)]
async fn project(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<ProjectView>, ApiError> {
    let project = state.core.project(id).await?;
    Ok(Json(view(&state, project)))
}

#[utoipa::path(
    put, path = "/api/v1/projects/{projectId}", tag = "projects",
    params(("projectId" = Uuid, Path)),
    request_body = ProjectDetails,
    responses(
        (status = 200, body = ProjectView),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody),
    )
)]
async fn update_project(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(details): Json<ProjectDetails>,
) -> Result<Json<ProjectView>, ApiError> {
    let project = state.core.update_project(id, details).await?;
    Ok(Json(view(&state, project)))
}

/// Deletes the project with its credentials, messages and attachments.
#[utoipa::path(
    delete, path = "/api/v1/projects/{projectId}", tag = "projects",
    params(("projectId" = Uuid, Path)),
    responses(
        (status = 204),
        (status = 404, body = ErrorBody),
    )
)]
async fn delete_project(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    state.core.delete_project(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put, path = "/api/v1/projects/{projectId}/settings", tag = "projects",
    params(("projectId" = Uuid, Path)),
    request_body = ProjectSettings,
    responses(
        (status = 200, body = ProjectView),
        (status = 400, body = ErrorBody),
        (status = 404, body = ErrorBody),
    )
)]
async fn update_project_settings(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(settings): Json<ProjectSettings>,
) -> Result<Json<ProjectView>, ApiError> {
    let project = state.core.update_project_settings(id, settings).await?;
    Ok(Json(view(&state, project)))
}

/// Issues new SMTP credentials and revokes the old ones immediately.
#[utoipa::path(
    post, path = "/api/v1/projects/{projectId}/credentials/rotate", tag = "projects",
    params(("projectId" = Uuid, Path)),
    responses(
        (status = 200, body = ProjectView),
        (status = 404, body = ErrorBody),
    )
)]
async fn rotate_credentials(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<ProjectView>, ApiError> {
    let project = state.core.rotate_credentials(id).await?;
    Ok(Json(view(&state, project)))
}

#[utoipa::path(
    delete, path = "/api/v1/projects/{projectId}/emails", tag = "projects",
    params(("projectId" = Uuid, Path)),
    responses(
        (status = 200, body = Affected),
        (status = 404, body = ErrorBody),
    )
)]
async fn clear_project_emails(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Affected>, ApiError> {
    Ok(Json(state.core.clear_emails(Scope::Project(id)).await?))
}

#[utoipa::path(
    delete, path = "/api/v1/projects/{projectId}/attachments", tag = "projects",
    params(("projectId" = Uuid, Path)),
    responses(
        (status = 200, body = Affected),
        (status = 404, body = ErrorBody),
    )
)]
async fn clear_project_attachments(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Affected>, ApiError> {
    Ok(Json(
        state.core.clear_attachments(Scope::Project(id)).await?,
    ))
}
