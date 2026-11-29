//! The REST API, event stream and web dashboard.
//!
//! Browsers, the desktop shell and the CLI all reach the engine through this
//! crate. There is no sign-in: any program on this machine can use the API. Web
//! pages cannot, because every request is checked for the expected `Host` and
//! `Origin`, and changes need a header that browsers will not send across
//! origins. Controlling the engine additionally requires the control key.

mod control;
mod error;
mod extract;
mod routes;
mod security;
mod serve;
mod state;
mod ui;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::middleware;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::timeout::TimeoutLayer;
use utoipa::OpenApi as _;
use utoipa::openapi::security::{Http, HttpAuthScheme, SecurityScheme};
use utoipa_axum::router::OpenApiRouter;

pub use serve::serve;
pub use state::{AppState, EngineInfo, Presenters, StateOptions};

use std::time::Duration;

/// Requests carry only small JSON documents.
const MAX_BODY_BYTES: usize = 64 * 1024;
/// Generous because clearing a large mailbox is a legitimate request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(utoipa::OpenApi)]
#[openapi(
    info(
        title = "LOC MAIL engine API",
        description = "Local API of the LOC MAIL capture engine. Every POST, PUT, PATCH and DELETE \
                       request under /api needs an `X-LocMail-Client` header with any value.",
        license(name = "MIT OR Apache-2.0")
    ),
    components(schemas(locmail_core::Event, error::ErrorBody)),
    modifiers(&SecuritySchemes)
)]
struct ApiDoc;

struct SecuritySchemes;

impl utoipa::Modify for SecuritySchemes {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        openapi
            .components
            .get_or_insert_default()
            .add_security_scheme(
                "controlKey",
                SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
            );
    }
}

fn api() -> OpenApiRouter<AppState> {
    OpenApiRouter::with_openapi(ApiDoc::openapi()).merge(routes::api())
}

/// The OpenAPI description generated from the handlers.
pub fn openapi() -> utoipa::openapi::OpenApi {
    let mut document = api().into_openapi();
    document.info.version = env!("CARGO_PKG_VERSION").to_owned();
    document
}

/// The complete application, with its security layers applied.
pub fn router(state: AppState) -> Router {
    let (api, _) = api().split_for_parts();
    api.fallback(ui::serve)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            REQUEST_TIMEOUT,
        ))
        .layer(CatchPanicLayer::new())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security::guard,
        ))
        .with_state(state)
}
