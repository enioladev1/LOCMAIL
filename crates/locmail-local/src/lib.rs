//! Everything that processes on the same machine need in order to find, trust
//! and talk to a LOC MAIL engine: the data directory layout, owner-only secret
//! files, the single-instance lock, the runtime descriptor and the identity
//! challenge.
//!
//! The engine, the `locmail` CLI and the desktop shell all build on this crate,
//! so they cannot disagree about where state lives or how it is protected.

#[cfg(feature = "client")]
pub mod client;
pub mod control_key;
pub mod fsutil;
pub mod lock;
pub mod paths;
pub mod random;
pub mod runtime;

pub use control_key::ControlKey;
pub use lock::InstanceLock;
pub use paths::DataDir;
pub use runtime::{ManagedBy, RuntimeInfo};

/// Origins used by the bundled desktop webview, which the engine accepts in
/// addition to its own.
pub const DESKTOP_ORIGINS: [&str; 2] = ["tauri://localhost", "http://tauri.localhost"];

/// Header every state-changing API request must carry. A browser will not send a
/// custom header to another origin without asking the engine first, which is
/// what stops web pages from forging requests.
pub const CLIENT_HEADER: &str = "x-locmail-client";
