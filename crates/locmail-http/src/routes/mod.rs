//! Endpoint handlers, grouped by resource.

mod content;
mod emails;
mod events;
mod overview;
mod projects;
mod storage;
mod system;

use utoipa_axum::router::OpenApiRouter;

use crate::state::AppState;

pub(crate) fn api() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .merge(system::router())
        .merge(overview::router())
        .merge(projects::router())
        .merge(emails::router())
        .merge(storage::router())
        .merge(content::router())
        .merge(events::router())
}
