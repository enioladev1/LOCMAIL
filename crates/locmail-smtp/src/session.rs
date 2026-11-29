//! The state machine of one SMTP connection.
//!
//! greeting → `EHLO` → `AUTH` → (`MAIL` → `RCPT`+ → `DATA`)* → `QUIT`
//!
//! Nothing about an envelope is accepted before authentication succeeds.

use std::net::IpAddr;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use locmail_core::{Envelope, IngestError, SmtpAuthOutcome, SmtpIdentity};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::command::{self, Command};
use crate::data::{self, Received};
use crate::wire::{Wire, WireError};
use crate::{Shared, reply};

const MAX_ERRORS: u32 = 10;
const MAX_AUTH_FAILURES: u32 = 3;

#[derive(Default)]
struct Transaction {
    /// Set by `MAIL FROM`; may be empty (the null sender).
    sender: Option<String>,
    recipients: Vec<String>,
}

enum Flow {
    Continue,
    Close,
}

struct Session<S> {
    shared: Arc<Shared>,
    wire: Wire<S>,
    peer: IpAddr,
    shutdown: CancellationToken,
    greeted: bool,
    identity: Option<SmtpIdentity>,
    transaction: Transaction,
    errors: u32,
    auth_failures: u32,
}

pub(crate) async fn run<S: AsyncRead + AsyncWrite + Unpin>(
    shared: Arc<Shared>,
    stream: S,
    peer: IpAddr,
    shutdown: CancellationToken,
) -> Result<(), String> {
    let wire = Wire::new(stream, shared.config.idle_timeout);
    let mut session = Session {
        shared,
        wire,
        peer,
        shutdown,
        greeted: false,
        identity: None,
        transaction: Transaction::default(),
        errors: 0,
        auth_failures: 0,
    };
    let result = session.converse().await;
    if let Err(error) = &result {
        let farewell = match error {
            WireError::TimedOut => Some(reply::IDLE_TIMEOUT),
            WireError::LineTooLong => Some(reply::LINE_TOO_LONG),
            WireError::Closed | WireError::Io(_) => None,
        };
        if let Some(farewell) = farewell {
            // We are closing either way.
            let _ = session.wire.send(farewell).await;
        }
    }
    session.wire.close().await;
    match result {
        Ok(()) | Err(WireError::Closed) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> Session<S> {
    async fn converse(&mut self) -> Result<(), WireError> {
        let greeting = format!("220 {} ESMTP LOC MAIL\r\n", self.shared.config.hostname);
        self.wire.send(&greeting).await?;
        loop {
            // Shutdown only interrupts the wait between commands, never a
            // command being processed.
            let line = tokio::select! {
                biased;
                () = self.shutdown.cancelled() => {
                    return self.wire.send(reply::SHUTTING_DOWN).await;
                }
                line = self.wire.read_line() => line?,
            };
            let flow = match command::parse(&line) {
                Ok(command) => self.execute(command).await?,
                Err(rejection) => self.reject(rejection).await?,
            };
            if matches!(flow, Flow::Close) {
                return Ok(());
            }
        }
    }

    async fn reply(&mut self, text: &str) -> Result<Flow, WireError> {
        self.wire.send(text).await?;
        Ok(Flow::Continue)
    }

    /// Replies with an error and closes clients that keep making them.
    async fn reject(&mut self, text: &str) -> Result<Flow, WireError> {
        self.wire.send(text).await?;
        self.errors += 1;
        if self.errors >= MAX_ERRORS {
            self.wire.send(reply::TOO_MANY_ERRORS).await?;
            return Ok(Flow::Close);
        }
        Ok(Flow::Continue)
    }

    async fn execute(&mut self, command: Command) -> Result<Flow, WireError> {
        match command {
            Command::Ehlo => {
                self.greet();
                let capabilities = format!(
                    "250-{}\r\n250-PIPELINING\r\n250-SIZE {}\r\n250-8BITMIME\r\n\
                     250-SMTPUTF8\r\n250-ENHANCEDSTATUSCODES\r\n250 AUTH PLAIN LOGIN\r\n",
                    self.shared.config.hostname, self.shared.config.max_message_bytes
                );
                self.reply(&capabilities).await
            }
            Command::Helo => {
                self.greet();
                let hello = format!("250 {}\r\n", self.shared.config.hostname);
                self.reply(&hello).await
            }
            Command::Auth { mechanism, initial } => self.authenticate(&mechanism, initial).await,
            Command::Mail { from, size } => self.mail(from, size).await,
            Command::Rcpt { to } => self.recipient(to).await,
            Command::Data => self.data().await,
            Command::Rset => {
                self.transaction = Transaction::default();
                self.reply(reply::OK).await
            }
            Command::Noop => self.reply(reply::OK).await,
            Command::Help => self.reply(reply::HELP).await,
            Command::Vrfy => self.reply(reply::CANNOT_VERIFY).await,
            Command::Unsupported => self.reject(reply::NOT_IMPLEMENTED).await,
            Command::Quit => {
                self.wire.send(reply::BYE).await?;
                Ok(Flow::Close)
            }
            // A web page can make a browser POST to this port; stop reading
            // before the request body can be interpreted as commands.
            Command::Http => {
                tracing::warn!("dropped an HTTP request sent to the SMTP port");
                self.wire.send(reply::WRONG_PROTOCOL).await?;
                Ok(Flow::Close)
            }
        }
    }

    fn greet(&mut self) {
        self.greeted = true;
        self.transaction = Transaction::default();
    }

    async fn authenticate(
        &mut self,
        mechanism: &str,
        initial: Option<String>,
    ) -> Result<Flow, WireError> {
        if !self.greeted {
            return self.reject(reply::HELLO_FIRST).await;
        }
        if self.identity.is_some() {
            return self.reject(reply::ALREADY_AUTHENTICATED).await;
        }
        if self.transaction.sender.is_some() {
            return self.reject(reply::BAD_SEQUENCE).await;
        }
        let credentials = match mechanism {
            "PLAIN" => {
                let response = match initial {
                    Some(response) => response,
                    None => self.challenge(reply::AUTH_CONTINUE).await?,
                };
                decode_plain(&response)
            }
            "LOGIN" => {
                let username = match initial {
                    Some(response) => response,
                    None => self.challenge(reply::AUTH_USERNAME).await?,
                };
                if username == "*" {
                    Err(reply::AUTH_CANCELLED)
                } else {
                    let password = self.challenge(reply::AUTH_PASSWORD).await?;
                    decode_text(&username)
                        .and_then(|user| decode_text(&password).map(|pass| (user, pass)))
                }
            }
            _ => return self.reject(reply::UNKNOWN_MECHANISM).await,
        };
        match credentials {
            Ok((username, password)) => self.verify(&username, &password).await,
            Err(rejection) => self.reject(rejection).await,
        }
    }

    async fn challenge(&mut self, prompt: &str) -> Result<String, WireError> {
        self.wire.send(prompt).await?;
        let line = self.wire.read_line().await?;
        // Non-UTF-8 input cannot be valid base64 and is rejected by decoding.
        Ok(String::from_utf8_lossy(&line).into_owned())
    }

    async fn verify(&mut self, username: &str, password: &str) -> Result<Flow, WireError> {
        if !self
            .shared
            .auth_limiter
            .is_allowed(self.peer, Instant::now())
        {
            return self.reject(reply::AUTH_UNAVAILABLE).await;
        }
        match self.shared.core.authenticate_smtp(username, password).await {
            Ok(SmtpAuthOutcome::Accepted(identity)) => {
                self.identity = Some(identity);
                self.reply(reply::AUTH_OK).await
            }
            Ok(SmtpAuthOutcome::Disabled) => self.reject(reply::AUTH_DISABLED).await,
            Ok(SmtpAuthOutcome::Invalid) => {
                self.shared
                    .auth_limiter
                    .record_failure(self.peer, Instant::now());
                self.auth_failures += 1;
                tracing::warn!(peer = %self.peer, "SMTP authentication failed");
                tokio::time::sleep(self.shared.config.auth_failure_delay).await;
                if self.auth_failures >= MAX_AUTH_FAILURES {
                    self.wire.send(reply::TOO_MANY_AUTH_FAILURES).await?;
                    return Ok(Flow::Close);
                }
                self.reject(reply::AUTH_FAILED).await
            }
            Err(error) => {
                tracing::error!(%error, "could not verify SMTP credentials");
                self.reply(reply::AUTH_UNAVAILABLE).await
            }
        }
    }

    async fn mail(&mut self, from: String, size: Option<u64>) -> Result<Flow, WireError> {
        if !self.greeted {
            return self.reject(reply::HELLO_FIRST).await;
        }
        if self.identity.is_none() {
            return self.reject(reply::AUTH_REQUIRED).await;
        }
        if self.transaction.sender.is_some() {
            return self.reject(reply::BAD_SEQUENCE).await;
        }
        let limit = self.shared.config.max_message_bytes as u64;
        if size.is_some_and(|size| size > limit) {
            return self.reply(reply::MESSAGE_TOO_BIG).await;
        }
        self.transaction.sender = Some(from);
        self.reply(reply::SENDER_OK).await
    }

    async fn recipient(&mut self, to: String) -> Result<Flow, WireError> {
        if self.identity.is_none() {
            return self.reject(reply::AUTH_REQUIRED).await;
        }
        if self.transaction.sender.is_none() {
            return self.reject(reply::NEED_MAIL).await;
        }
        if self.transaction.recipients.len() >= self.shared.config.max_recipients {
            return self.reply(reply::TOO_MANY_RECIPIENTS).await;
        }
        self.transaction.recipients.push(to);
        self.reply(reply::RECIPIENT_OK).await
    }

    async fn data(&mut self) -> Result<Flow, WireError> {
        let Some(identity) = self.identity else {
            return self.reject(reply::AUTH_REQUIRED).await;
        };
        if self.transaction.sender.is_none() {
            return self.reject(reply::NEED_MAIL).await;
        }
        if self.transaction.recipients.is_empty() {
            return self.reject(reply::NEED_RECIPIENT).await;
        }
        let transaction = std::mem::take(&mut self.transaction);
        self.wire.send(reply::START_DATA).await?;

        let limit = self.shared.config.max_message_bytes;
        let budget = Arc::clone(&self.shared.buffer_budget);
        let received = tokio::time::timeout(
            self.shared.config.data_timeout,
            data::receive(&mut self.wire, limit, budget),
        )
        .await
        .map_err(|_| WireError::TimedOut)??;

        let (raw, reservation) = match received {
            Received::Message { raw, reservation } => (raw, reservation),
            Received::TooLarge => return self.reply(reply::MESSAGE_TOO_BIG).await,
            Received::NoCapacity => return self.reply(reply::BUFFERS_FULL).await,
        };
        let size = raw.len();
        let envelope = Envelope {
            identity,
            mail_from: transaction.sender.unwrap_or_default(),
            recipients: transaction.recipients,
        };
        let outcome = self.shared.core.ingest(envelope, raw).await;
        drop(reservation);
        match outcome {
            Ok(id) => {
                tracing::info!(
                    email_id = %id,
                    project_id = %identity.project_id,
                    size,
                    "captured message"
                );
                let accepted = format!("250 2.0.0 OK: captured as {id}\r\n");
                self.reply(&accepted).await
            }
            Err(IngestError::CredentialRevoked) => {
                self.identity = None;
                self.reply(reply::AUTH_FAILED).await
            }
            Err(IngestError::SmtpDisabled) => self.reply(reply::DELIVERY_DISABLED).await,
            Err(IngestError::Core(error)) => {
                tracing::error!(%error, "failed to store a message");
                self.reply(reply::STORAGE_ERROR).await
            }
        }
    }
}

/// `authorization-id NUL authentication-id NUL password`, base64 encoded.
fn decode_plain(response: &str) -> Result<(String, String), &'static str> {
    if response == "*" {
        return Err(reply::AUTH_CANCELLED);
    }
    let decoded = decode_text(response)?;
    let mut fields = decoded.split('\0');
    match (fields.next(), fields.next(), fields.next(), fields.next()) {
        (Some(authorization), Some(username), Some(password), None)
            if authorization.is_empty() || authorization == username =>
        {
            Ok((username.to_owned(), password.to_owned()))
        }
        _ => Err(reply::BAD_BASE64),
    }
}

fn decode_text(response: &str) -> Result<String, &'static str> {
    if response == "*" {
        return Err(reply::AUTH_CANCELLED);
    }
    // A single "=" stands for an empty response.
    if response == "=" {
        return Ok(String::new());
    }
    STANDARD
        .decode(response)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or(reply::BAD_BASE64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_plain_responses() {
        let encode = |value: &str| STANDARD.encode(value);
        assert_eq!(
            decode_plain(&encode("\0user\0pass")).unwrap(),
            ("user".into(), "pass".into())
        );
        assert!(decode_plain(&encode("user\0user\0pass")).is_ok());
        assert!(decode_plain(&encode("other\0user\0pass")).is_err());
        assert!(decode_plain(&encode("\0user")).is_err());
        assert!(decode_plain(&encode("\0user\0pa\0ss")).is_err());
        assert!(decode_plain("not base64!").is_err());
        assert_eq!(decode_plain("*"), Err(reply::AUTH_CANCELLED));
    }
}
