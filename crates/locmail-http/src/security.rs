//! Request screening and response hardening applied to every route.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Mutex, PoisonError};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tokio::time::Instant;

use locmail_local::CLIENT_HEADER;

use crate::error::ApiError;
use crate::state::{AccessPolicy, AppState};

const MAX_TRACKED_ADDRESSES: usize = 4_096;

/// The address a request came from.
pub(crate) fn peer_address(extensions: &axum::http::Extensions) -> IpAddr {
    extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |info| info.0.ip())
}

/// A token bucket per client address.
pub(crate) struct RateLimiter {
    capacity: f64,
    per_second: f64,
    buckets: Mutex<HashMap<IpAddr, (f64, Instant)>>,
}

impl RateLimiter {
    pub(crate) fn new(capacity: u32, per_second: f64) -> Self {
        Self {
            capacity: f64::from(capacity),
            per_second,
            buckets: Mutex::default(),
        }
    }

    /// Takes one token, or reports how many seconds until one is available.
    pub(crate) fn check(&self, address: IpAddr) -> Result<(), u64> {
        self.check_at(address, Instant::now())
    }

    fn check_at(&self, address: IpAddr, now: Instant) -> Result<(), u64> {
        let mut buckets = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        let refill = |(tokens, at): (f64, Instant)| {
            let elapsed = now.saturating_duration_since(at).as_secs_f64();
            (tokens + elapsed * self.per_second).min(self.capacity)
        };
        if buckets.len() >= MAX_TRACKED_ADDRESSES {
            buckets.retain(|_, bucket| refill(*bucket) < self.capacity);
        }
        let tokens = buckets.get(&address).copied().map_or(self.capacity, refill);
        if tokens >= 1.0 {
            buckets.insert(address, (tokens - 1.0, now));
            Ok(())
        } else {
            buckets.insert(address, (tokens, now));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let wait = ((1.0 - tokens) / self.per_second).ceil() as u64;
            Err(wait.max(1))
        }
    }
}

enum Caller {
    /// No `Origin`: a native client or a top-level navigation.
    Unspecified,
    /// The dashboard served by this engine.
    SameOrigin,
    /// The desktop webview or a configured development server.
    AllowedCrossOrigin(HeaderValue),
}

/// Rejects requests that did not come from where they should have, then adds
/// security headers to whatever is returned.
pub(crate) async fn guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let is_api = path.starts_with("/api/");
    let caller = match screen(&state, &request, is_api) {
        Ok(caller) => caller,
        Err(error) => {
            let mut response = error.into_response();
            harden(&state.policy, &mut response, is_api);
            return response;
        }
    };

    let preflight = request.method() == Method::OPTIONS
        && request
            .headers()
            .contains_key(header::ACCESS_CONTROL_REQUEST_METHOD);
    let method = request.method().clone();
    let mut response = match &caller {
        Caller::AllowedCrossOrigin(_) if preflight => StatusCode::NO_CONTENT.into_response(),
        _ => next.run(request).await,
    };
    // Paths only: query strings are not logged.
    tracing::debug!(
        %method,
        path = path.as_str(),
        status = response.status().as_u16(),
        desktop = matches!(caller, Caller::AllowedCrossOrigin(_)),
        "request"
    );

    if let Caller::AllowedCrossOrigin(origin) = caller {
        let headers = response.headers_mut();
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        headers.append(header::VARY, HeaderValue::from_static("Origin"));
        if preflight {
            headers.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE"),
            );
            headers.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("content-type, x-locmail-client"),
            );
            headers.insert(
                header::ACCESS_CONTROL_MAX_AGE,
                HeaderValue::from_static("600"),
            );
        }
    }
    harden(&state.policy, &mut response, is_api);
    response
}

fn screen(state: &AppState, request: &Request, is_api: bool) -> Result<Caller, ApiError> {
    let headers = request.headers();
    // DNS rebinding: a hostile site resolving to 127.0.0.1 still sends its own
    // name as the host.
    let host = requested_host(headers, request).ok_or(ApiError::MisdirectedRequest)?;
    if !state.policy.hosts.contains(&host) {
        return Err(ApiError::MisdirectedRequest);
    }

    let mut origins = headers.get_all(header::ORIGIN).iter();
    let origin = origins.next();
    if origins.next().is_some() {
        return Err(ApiError::Forbidden("origin is not allowed"));
    }
    let caller = match origin {
        None => Caller::Unspecified,
        Some(value) => {
            let origin = value
                .to_str()
                .map_err(|_| ApiError::Forbidden("origin is not allowed"))?;
            if state.policy.same_origins.contains(origin) {
                Caller::SameOrigin
            } else if state.policy.cross_origins.contains(origin) {
                Caller::AllowedCrossOrigin(value.clone())
            } else {
                return Err(ApiError::Forbidden("origin is not allowed"));
            }
        }
    };

    if is_api {
        // Another port on localhost is "same-site" but not trusted.
        let foreign = headers
            .get("sec-fetch-site")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|site| site == "cross-site" || site == "same-site");
        if foreign && !matches!(caller, Caller::AllowedCrossOrigin(_)) {
            return Err(ApiError::Forbidden("cross-site requests are not allowed"));
        }
        // A forged cross-origin request cannot carry a custom header without
        // the browser asking first, and only allowed origins get permission.
        let changes_state = !matches!(
            *request.method(),
            Method::GET | Method::HEAD | Method::OPTIONS
        );
        if changes_state && !headers.contains_key(CLIENT_HEADER) {
            return Err(ApiError::Forbidden(
                "the X-LocMail-Client header is required",
            ));
        }
        state
            .api_limiter
            .check(peer_address(request.extensions()))
            .map_err(|retry_after_seconds| ApiError::TooManyRequests {
                retry_after_seconds,
            })?;
    }
    Ok(caller)
}

fn requested_host(headers: &HeaderMap, request: &Request) -> Option<String> {
    let mut values = headers.get_all(header::HOST).iter();
    let from_header = values.next();
    // Several `Host` headers are a smuggling attempt.
    if values.next().is_some() {
        return None;
    }
    match from_header {
        Some(value) => value.to_str().ok().map(str::to_ascii_lowercase),
        None => request
            .uri()
            .authority()
            .map(|authority| authority.as_str().to_ascii_lowercase()),
    }
}

fn harden(policy: &AccessPolicy, response: &mut Response, is_api: bool) {
    let headers = response.headers_mut();
    let mut set = |name: &'static str, value: &'static str| {
        headers
            .entry(HeaderName::from_static(name))
            .or_insert(HeaderValue::from_static(value));
    };
    set("x-content-type-options", "nosniff");
    set("referrer-policy", "no-referrer");
    set("cross-origin-opener-policy", "same-origin");
    set("cross-origin-resource-policy", "same-origin");
    set(
        "permissions-policy",
        "camera=(), geolocation=(), microphone=(), payment=(), usb=()",
    );
    if is_api {
        set("cache-control", "no-store");
    }
    // Routes with stricter needs (the preview) set their own policy.
    if !headers.contains_key(header::CONTENT_SECURITY_POLICY) {
        if let Ok(value) = HeaderValue::from_str(&dashboard_csp(policy)) {
            headers.insert(header::CONTENT_SECURITY_POLICY, value);
        }
        headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    }
}

fn dashboard_csp(policy: &AccessPolicy) -> String {
    // Older WebKit does not include WebSockets in 'self'. CSP source lists
    // cannot express IPv6 literals; 'self' covers those in current browsers.
    let mut sockets: Vec<String> = policy
        .hosts
        .iter()
        .filter(|host| !host.starts_with('['))
        .map(|host| format!("ws://{host}"))
        .collect();
    sockets.sort();
    format!(
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data:; font-src 'self'; connect-src 'self' {}; frame-src 'self'; \
         object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'",
        sockets.join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn buckets_refill_over_time() {
        let limiter = RateLimiter::new(2, 1.0);
        let address: IpAddr = "127.0.0.1".parse().unwrap();
        let start = Instant::now();
        assert!(limiter.check_at(address, start).is_ok());
        assert!(limiter.check_at(address, start).is_ok());
        assert_eq!(limiter.check_at(address, start), Err(1));
        assert!(
            limiter
                .check_at(address, start + Duration::from_secs(1))
                .is_ok()
        );
    }
}
