//! The sandboxed HTML preview and file downloads. These return documents and
//! files rather than JSON, so they live outside `/api`.

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderName, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use locmail_core::StoredFile;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use tokio_util::io::ReaderStream;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::error::{ApiError, ErrorBody};
use crate::extract::{Path, Query};
use crate::state::AppState;

/// RFC 5987 `attr-char`: everything else is percent-encoded.
const FILENAME_ENCODING: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'!')
    .remove(b'#')
    .remove(b'$')
    .remove(b'&')
    .remove(b'+')
    .remove(b'-')
    .remove(b'.')
    .remove(b'^')
    .remove(b'_')
    .remove(b'`')
    .remove(b'|')
    .remove(b'~');

pub(super) fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(preview))
        .routes(routes!(download_raw))
        .routes(routes!(download_attachment))
}

#[derive(Deserialize, utoipa::IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
struct PreviewQuery {
    /// Load images from remote servers, which tells them the message was opened.
    remote: Option<bool>,
}

/// The message's sanitised HTML, for display in a sandboxed frame.
#[utoipa::path(
    get, path = "/content/emails/{emailId}/preview", tag = "content",
    params(("emailId" = Uuid, Path), PreviewQuery),
    responses(
        (status = 200, content_type = "text/html", body = String),
        (status = 404, body = ErrorBody),
    )
)]
async fn preview(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<PreviewQuery>,
) -> Result<Response, ApiError> {
    let allow_remote = query.remote.unwrap_or(false);
    let document = state.core.email_html(id, allow_remote).await?;
    let images = if allow_remote {
        "data: https: http:"
    } else {
        "data:"
    };
    let mut ancestors: Vec<&str> = state
        .policy
        .cross_origins
        .iter()
        .map(String::as_str)
        .collect();
    ancestors.sort_unstable();
    // No scripts, forms, plugins or framing by others, and no network unless
    // asked for.
    let policy = format!(
        "default-src 'none'; img-src {images}; style-src 'unsafe-inline'; base-uri 'none'; \
         form-action 'none'; frame-ancestors 'self' {}; \
         sandbox allow-popups allow-popups-to-escape-sandbox",
        ancestors.join(" ")
    );
    let policy = HeaderValue::from_str(&policy).map_err(ApiError::internal)?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            ),
            (header::CONTENT_SECURITY_POLICY, policy),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
            // The desktop webview frames this from another origin;
            // `frame-ancestors` decides who may.
            (
                HeaderName::from_static("cross-origin-resource-policy"),
                HeaderValue::from_static("cross-origin"),
            ),
        ],
        document,
    )
        .into_response())
}

/// Downloads the complete `.eml` source.
#[utoipa::path(
    get, path = "/content/emails/{emailId}/raw", tag = "content",
    params(("emailId" = Uuid, Path)),
    responses(
        (status = 200, content_type = "application/octet-stream", body = Vec<u8>),
        (status = 404, body = ErrorBody),
    )
)]
async fn download_raw(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    download(state.core.email_raw_file(id).await?).await
}

/// Downloads one attachment.
#[utoipa::path(
    get, path = "/content/emails/{emailId}/attachments/{attachmentId}", tag = "content",
    params(("emailId" = Uuid, Path), ("attachmentId" = Uuid, Path)),
    responses(
        (status = 200, content_type = "application/octet-stream", body = Vec<u8>),
        (status = 404, body = ErrorBody),
    )
)]
async fn download_attachment(
    State(state): State<AppState>,
    Path((email_id, attachment_id)): Path<(Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    download(state.core.attachment_file(email_id, attachment_id).await?).await
}

/// Streams a stored file as an opaque download. The declared media type of an
/// attachment is never used, so the browser cannot be tricked into running it.
async fn download(file: StoredFile) -> Result<Response, ApiError> {
    let StoredFile { path, filename, .. } = file;
    let file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(ApiError::NotFound("file"));
        }
        Err(error) => return Err(ApiError::internal(error)),
    };
    let length = file.metadata().await.map_err(ApiError::internal)?.len();
    let disposition =
        HeaderValue::from_str(&content_disposition(&filename)).map_err(ApiError::internal)?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/octet-stream"),
            ),
            (header::CONTENT_LENGTH, HeaderValue::from(length)),
            (header::CONTENT_DISPOSITION, disposition),
            (
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; sandbox"),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        Body::from_stream(ReaderStream::new(file)),
    )
        .into_response())
}

fn content_disposition(filename: &str) -> String {
    let ascii: String = filename
        .chars()
        .map(|c| match c {
            '"' | '\\' => '_',
            c if c.is_ascii_graphic() || c == ' ' => c,
            _ => '_',
        })
        .collect();
    let encoded = utf8_percent_encode(filename, FILENAME_ENCODING);
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disposition_cannot_be_broken_out_of() {
        let value = content_disposition("a\"; filename=evil.exe\r\nX: y é.txt");
        assert!(!value.contains('\r') && !value.contains('\n'));
        assert!(value.starts_with("attachment; filename=\"a_; filename=evil.exe__X: y _.txt\""));
        assert!(value.contains("filename*=UTF-8''a%22%3B%20filename%3Devil.exe%0D%0A"));
        assert!(HeaderValue::from_str(&value).is_ok());
    }
}
