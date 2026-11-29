//! A capture-only SMTP receiver.
//!
//! The server authenticates every sender, hands accepted messages to the core
//! engine and does nothing else. It contains no SMTP client and opens no
//! outbound connections, so it cannot relay mail by construction.
//!
//! TLS is intentionally not offered: the server is meant for loopback use, and
//! test applications are configured with `MAIL_ENCRYPTION=null`.

mod command;
mod data;
mod limits;
mod reply;
mod session;
mod wire;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use locmail_core::Core;
use tokio::io::AsyncWriteExt as _;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::limits::{AuthLimiter, ConnectionRegistry};

#[derive(Debug, Clone)]
pub struct SmtpConfig {
    /// Name announced in the greeting.
    pub hostname: String,
    pub max_message_bytes: usize,
    /// Ceiling on message bytes held in memory across all connections.
    pub max_buffered_bytes: usize,
    pub max_recipients: usize,
    pub max_connections: usize,
    pub max_connections_per_ip: usize,
    /// Longest wait for the next command or the next piece of data.
    pub idle_timeout: Duration,
    /// Longest time allowed to transfer one message.
    pub data_timeout: Duration,
    /// Longest lifetime of a connection.
    pub session_timeout: Duration,
    /// Time given to in-flight messages during shutdown.
    pub shutdown_grace: Duration,
    /// Pause before reporting a failed authentication.
    pub auth_failure_delay: Duration,
}

impl Default for SmtpConfig {
    fn default() -> Self {
        Self {
            hostname: "locmail.localhost".to_owned(),
            max_message_bytes: 25 * 1024 * 1024,
            max_buffered_bytes: 128 * 1024 * 1024,
            // RFC 5321 requires accepting at least 100.
            max_recipients: 100,
            max_connections: 128,
            max_connections_per_ip: 64,
            idle_timeout: Duration::from_secs(60),
            data_timeout: Duration::from_secs(300),
            session_timeout: Duration::from_secs(30 * 60),
            shutdown_grace: Duration::from_secs(10),
            auth_failure_delay: Duration::from_millis(500),
        }
    }
}

pub(crate) struct Shared {
    pub(crate) core: Core,
    pub(crate) config: SmtpConfig,
    /// One permit per KiB of buffered message data.
    pub(crate) buffer_budget: Arc<Semaphore>,
    pub(crate) auth_limiter: AuthLimiter,
}

pub struct SmtpServer {
    shared: Arc<Shared>,
    connections: ConnectionRegistry,
}

impl SmtpServer {
    pub fn new(core: Core, mut config: SmtpConfig) -> Self {
        // One maximum-size message must always fit in the budget.
        config.max_buffered_bytes = config.max_buffered_bytes.max(config.max_message_bytes);
        let permits = data::budget_permits(config.max_buffered_bytes);
        let connections =
            ConnectionRegistry::new(config.max_connections, config.max_connections_per_ip);
        Self {
            shared: Arc::new(Shared {
                core,
                buffer_budget: Arc::new(Semaphore::new(permits)),
                auth_limiter: AuthLimiter::default(),
                config,
            }),
            connections,
        }
    }

    /// Accepts connections on every listener until `shutdown` is cancelled,
    /// then drains: idle sessions are closed and messages already in flight
    /// get [`SmtpConfig::shutdown_grace`] to finish.
    pub async fn serve(self, listeners: Vec<TcpListener>, shutdown: CancellationToken) {
        let server = Arc::new(self);
        let sessions = TaskTracker::new();
        // Cancelled when the grace period is over.
        let abort = CancellationToken::new();
        let accepting = TaskTracker::new();
        for listener in listeners {
            accepting.spawn(Arc::clone(&server).accept(
                listener,
                sessions.clone(),
                shutdown.clone(),
                abort.clone(),
            ));
        }
        accepting.close();
        accepting.wait().await;
        sessions.close();

        let grace = server.shared.config.shutdown_grace;
        if tokio::time::timeout(grace, sessions.wait()).await.is_err() {
            tracing::warn!(
                remaining = sessions.len(),
                "closing SMTP sessions that did not finish in time"
            );
            abort.cancel();
            sessions.wait().await;
        }
    }

    async fn accept(
        self: Arc<Self>,
        listener: TcpListener,
        sessions: TaskTracker,
        shutdown: CancellationToken,
        abort: CancellationToken,
    ) {
        loop {
            let accepted = tokio::select! {
                () = shutdown.cancelled() => return,
                accepted = listener.accept() => accepted,
            };
            let (stream, peer) = match accepted {
                Ok(connection) => connection,
                Err(error) => {
                    // Typically a transient lack of file descriptors.
                    tracing::warn!(%error, "failed to accept an SMTP connection");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            let Some(permit) = self.connections.try_register(peer.ip()) else {
                tracing::warn!(%peer, "SMTP connection limit reached");
                reject_busy(stream, &sessions);
                continue;
            };
            let shared = Arc::clone(&self.shared);
            let shutdown = shutdown.clone();
            let abort = abort.clone();
            sessions.spawn(async move {
                let _permit = permit;
                handle(shared, stream, peer, shutdown, abort).await;
            });
        }
    }
}

async fn handle(
    shared: Arc<Shared>,
    stream: TcpStream,
    peer: SocketAddr,
    shutdown: CancellationToken,
    abort: CancellationToken,
) {
    if let Err(error) = stream.set_nodelay(true) {
        tracing::debug!(%error, "could not disable Nagle's algorithm");
    }
    let lifetime = shared.config.session_timeout;
    let session = session::run(shared, stream, peer.ip(), shutdown);
    tokio::select! {
        () = abort.cancelled() => {}
        outcome = tokio::time::timeout(lifetime, session) => match outcome {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::debug!(%peer, %error, "SMTP session ended"),
            Err(_) => tracing::debug!(%peer, "SMTP session exceeded its lifetime"),
        },
    }
}

fn reject_busy(mut stream: TcpStream, sessions: &TaskTracker) {
    // Bounded: if too many rejections are already pending, just drop.
    if sessions.len() > 1_024 {
        return;
    }
    sessions.spawn(async move {
        let farewell = async {
            stream
                .write_all(b"421 4.7.0 Too many connections, try again later\r\n")
                .await?;
            stream.shutdown().await
        };
        // The peer may already be gone; nothing useful can be done then.
        let _ = tokio::time::timeout(Duration::from_secs(2), farewell).await;
    });
}
