//! Dashboard aggregates.

use axum::extract::State;
use locmail_core::Overview;
use serde::Deserialize;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::error::ApiError;
use crate::extract::{Json, Query};
use crate::state::AppState;

const DEFAULT_ACTIVITY_DAYS: i64 = 14;

pub(super) fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(overview))
}

#[derive(Deserialize, utoipa::IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
struct OverviewQuery {
    /// Days of activity to include, between 1 and 90.
    days: Option<i64>,
}

#[utoipa::path(
    get, path = "/api/v1/overview", tag = "overview",
    params(OverviewQuery),
    responses((status = 200, body = Overview))
)]
async fn overview(
    State(state): State<AppState>,
    Query(query): Query<OverviewQuery>,
) -> Result<Json<Overview>, ApiError> {
    let days = query.days.unwrap_or(DEFAULT_ACTIVITY_DAYS);
    Ok(Json(state.core.overview(days).await?))
}
