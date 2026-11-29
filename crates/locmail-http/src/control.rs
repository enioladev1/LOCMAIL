//! The few operations reserved for programs of the engine's own user.
//!
//! The dashboard has no sign-in. Controlling the engine still requires the key in
//! its owner-only file, which the CLI and the desktop app read themselves.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{HeaderMap, header};

use crate::error::ApiError;
use crate::state::AppState;

/// Extracting this requires the control key as a bearer token.
pub(crate) struct LocalOwner;

impl FromRequestParts<AppState> for LocalOwner {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        holds_control_key(&parts.headers, state)
            .then_some(Self)
            .ok_or(ApiError::Unauthorized)
    }
}

pub(crate) fn holds_control_key(headers: &HeaderMap, state: &AppState) -> bool {
    bearer(headers).is_some_and(|candidate| state.control_key.matches(candidate))
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn reads_only_bearer_credentials() {
        let mut headers = HeaderMap::new();
        assert_eq!(bearer(&headers), None);
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("bearer token"),
        );
        assert_eq!(bearer(&headers), Some("token"));
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Basic dXNlcg=="),
        );
        assert_eq!(bearer(&headers), None);
    }
}
