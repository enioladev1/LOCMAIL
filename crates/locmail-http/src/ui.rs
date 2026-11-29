//! The web dashboard, compiled into the engine binary.

use axum::http::{HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

use crate::error::ApiError;

#[derive(RustEmbed)]
#[folder = "../../apps/dashboard/dist"]
#[allow_missing = true]
struct Assets;

const INDEX: &str = "index.html";
const NOT_BUILT: &str = "<!doctype html><meta charset=utf-8><title>LOC MAIL</title>\
    <p>The dashboard is not included in this build. Run <code>pnpm build</code>, then rebuild \
    the engine.</p>";

/// Serves static files, answering unknown page paths with the application shell
/// so that client-side routes can be opened directly.
pub(crate) async fn serve(method: Method, uri: Uri) -> Response {
    if method != Method::GET && method != Method::HEAD {
        return ApiError::NotFound("route").into_response();
    }
    let path = uri.path().trim_start_matches('/');
    if path == "api" || path.starts_with("api/") || path.starts_with("content/") {
        return ApiError::NotFound("route").into_response();
    }
    // Lookups are against the embedded table, never the file system.
    if let Some(file) = Assets::get(path) {
        // Build output under `assets/` has content hashes in its names.
        let cache = if path.starts_with("assets/") {
            "public, max-age=31536000, immutable"
        } else {
            "no-cache"
        };
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        return respond(mime.as_ref(), cache, file.data.into_owned());
    }
    if path.starts_with("assets/") {
        return ApiError::NotFound("asset").into_response();
    }
    match Assets::get(INDEX) {
        Some(file) => respond(
            "text/html; charset=utf-8",
            "no-cache",
            file.data.into_owned(),
        ),
        None => respond(
            "text/html; charset=utf-8",
            "no-store",
            NOT_BUILT.as_bytes().to_vec(),
        ),
    }
}

fn respond(content_type: &str, cache: &'static str, body: Vec<u8>) -> Response {
    let content_type = HeaderValue::from_str(content_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, HeaderValue::from_static(cache)),
        ],
        body,
    )
        .into_response()
}
