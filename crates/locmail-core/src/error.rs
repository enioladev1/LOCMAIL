use std::io;

/// Errors surfaced by the core engine. Interfaces map these onto their own
/// protocol (HTTP status codes, SMTP replies); only `Validation`, `NotFound`
/// and `Conflict` carry messages that are safe to show to a client.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    Conflict(String),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("storage error: {0}")]
    Storage(#[from] io::Error),
    #[error("{0}")]
    Internal(String),
}

pub type Result<T, E = CoreError> = std::result::Result<T, E>;

impl CoreError {
    pub(crate) fn validation(message: impl Into<String>) -> Self {
        Self::Validation(message.into())
    }

    pub(crate) fn internal(message: impl std::fmt::Display) -> Self {
        Self::Internal(message.to_string())
    }
}

impl From<tokio::task::JoinError> for CoreError {
    fn from(error: tokio::task::JoinError) -> Self {
        Self::internal(format_args!("background task failed: {error}"))
    }
}

impl From<locmail_local::random::RandomError> for CoreError {
    fn from(error: locmail_local::random::RandomError) -> Self {
        Self::internal(error)
    }
}
