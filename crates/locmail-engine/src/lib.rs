//! The composition root: one process that owns a data directory and runs the
//! SMTP receiver, the HTTP server and the background services on top of it.

pub mod cli;
mod config;
mod engine;
mod logging;
mod notify;
mod service;

pub use config::{Config, ConfigError, Overrides};
pub use engine::{Engine, EngineError};
pub use notify::{Notifier, SystemNotifier};
