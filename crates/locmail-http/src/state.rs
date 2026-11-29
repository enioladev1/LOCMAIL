//! Shared state of the HTTP layer.

use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use locmail_core::{Core, Timestamp};
use locmail_local::{ControlKey, DESKTOP_ORIGINS, DataDir, ManagedBy};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::security::RateLimiter;

/// Facts about the running engine.
#[derive(Debug, Clone)]
pub struct EngineInfo {
    pub instance_id: Uuid,
    pub version: String,
    pub http_addr: SocketAddr,
    pub smtp_addr: SocketAddr,
    pub managed_by: ManagedBy,
    pub max_message_bytes: usize,
    pub started_at: Timestamp,
}

impl EngineInfo {
    /// Host name or address applications should use to reach the SMTP server.
    pub(crate) fn smtp_host(&self) -> String {
        match self.smtp_addr.ip() {
            address if address.is_loopback() || address.is_unspecified() => "127.0.0.1".to_owned(),
            address => address.to_string(),
        }
    }
}

/// Counts native clients that are showing notifications themselves, so the
/// engine does not show a second copy.
#[derive(Debug, Clone, Default)]
pub struct Presenters(Arc<AtomicUsize>);

impl Presenters {
    pub fn is_active(&self) -> bool {
        self.0.load(Ordering::Acquire) > 0
    }

    pub(crate) fn register(&self) -> PresenterGuard {
        self.0.fetch_add(1, Ordering::AcqRel);
        PresenterGuard(self.clone())
    }
}

#[derive(Debug)]
pub(crate) struct PresenterGuard(Presenters);

impl Drop for PresenterGuard {
    fn drop(&mut self) {
        (self.0).0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Hosts and origins the engine answers to.
#[derive(Debug, Clone)]
pub(crate) struct AccessPolicy {
    /// Lowercase `Host` header values.
    pub(crate) hosts: HashSet<String>,
    /// Origins of the dashboard served by this engine.
    pub(crate) same_origins: HashSet<String>,
    /// Other origins allowed to call the API: the desktop webview and any
    /// configured development server.
    pub(crate) cross_origins: HashSet<String>,
}

impl AccessPolicy {
    fn new(http_addr: SocketAddr, extra_hosts: &[String], extra_origins: &[String]) -> Self {
        let port = http_addr.port();
        let mut hosts: HashSet<String> = ["localhost", "127.0.0.1", "[::1]"]
            .iter()
            .map(|host| format!("{host}:{port}"))
            .collect();
        // An explicitly bound non-loopback address is also a valid name.
        let ip = http_addr.ip();
        if !ip.is_loopback() && !ip.is_unspecified() {
            hosts.insert(match ip {
                IpAddr::V4(ip) => format!("{ip}:{port}"),
                IpAddr::V6(ip) => format!("[{ip}]:{port}"),
            });
        }
        hosts.extend(extra_hosts.iter().map(|host| host.to_ascii_lowercase()));
        if port == 80 {
            let bare: Vec<String> = hosts
                .iter()
                .filter_map(|host| host.strip_suffix(":80").map(str::to_owned))
                .collect();
            hosts.extend(bare);
        }
        let same_origins = hosts.iter().map(|host| format!("http://{host}")).collect();
        let cross_origins = DESKTOP_ORIGINS
            .iter()
            .map(|origin| (*origin).to_owned())
            .chain(extra_origins.iter().cloned())
            .collect();
        Self {
            hosts,
            same_origins,
            cross_origins,
        }
    }
}

/// Public only because `Deref` requires it; the module is private and every
/// field is crate-visible.
#[allow(unreachable_pub)]
pub struct Inner {
    pub(crate) core: Core,
    pub(crate) info: EngineInfo,
    pub(crate) data_dir: DataDir,
    pub(crate) control_key: ControlKey,
    pub(crate) policy: AccessPolicy,
    pub(crate) api_limiter: RateLimiter,
    pub(crate) presenters: Presenters,
    /// Cancelling this stops the engine.
    pub(crate) shutdown: CancellationToken,
}

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

/// Everything needed to build an [`AppState`].
pub struct StateOptions {
    pub core: Core,
    pub info: EngineInfo,
    pub control_key: ControlKey,
    /// Additional `Host` values to accept, for explicitly configured names.
    pub allowed_hosts: Vec<String>,
    /// Additional cross-origin callers, such as a frontend development server.
    pub allowed_origins: Vec<String>,
    pub presenters: Presenters,
    pub shutdown: CancellationToken,
}

impl AppState {
    pub fn new(options: StateOptions) -> Self {
        let policy = AccessPolicy::new(
            options.info.http_addr,
            &options.allowed_hosts,
            &options.allowed_origins,
        );
        Self(Arc::new(Inner {
            data_dir: options.core.data_dir().clone(),
            core: options.core,
            info: options.info,
            control_key: options.control_key,
            policy,
            // A dashboard bursts a few dozen requests; runaway loops do more.
            api_limiter: RateLimiter::new(400, 100.0),
            presenters: options.presenters,
            shutdown: options.shutdown,
        }))
    }
}

impl std::ops::Deref for AppState {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}
