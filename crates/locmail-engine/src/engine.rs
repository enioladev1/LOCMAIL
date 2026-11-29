//! Starting, running and stopping the engine.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use locmail_core::{Core, CoreError, Timestamp};
use locmail_http::{AppState, EngineInfo, Presenters, StateOptions};
use locmail_local::control_key::ControlKeyError;
use locmail_local::lock::LockError;
use locmail_local::paths::DataDirError;
use locmail_local::{ControlKey, DataDir, InstanceLock, ManagedBy, RuntimeInfo};
use locmail_smtp::{SmtpConfig, SmtpServer};
use tokio::net::TcpListener;
use tokio::task::{JoinError, JoinHandle};
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::config::Config;
use crate::notify::{Notifier, deliver_notifications};

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    DataDir(#[from] DataDirError),
    #[error(transparent)]
    Lock(#[from] LockError),
    #[error(transparent)]
    ControlKey(#[from] ControlKeyError),
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error(
        "cannot listen for {service} on {address}: {source}. Is another program (or another mail \
         catcher) using the port? Change it with --{flag} or in config.toml"
    )]
    Bind {
        service: &'static str,
        flag: &'static str,
        address: SocketAddr,
        #[source]
        source: io::Error,
    },
    #[error("cannot write engine state: {0}")]
    Io(#[from] io::Error),
    #[error("the {0} server stopped unexpectedly: {1}")]
    ServerStopped(&'static str, String),
}

/// A running engine. Dropping it without calling [`Engine::wait`] leaves the
/// servers running until the process exits.
pub struct Engine {
    info: RuntimeInfo,
    data_dir: DataDir,
    core: Core,
    shutdown: CancellationToken,
    smtp: JoinHandle<()>,
    http: JoinHandle<()>,
    background: Vec<JoinHandle<()>>,
    lock: InstanceLock,
}

impl Engine {
    /// Takes ownership of `data_dir` and starts serving. Returns once both
    /// servers are listening.
    pub async fn start<N: Notifier>(
        data_dir: DataDir,
        config: Config,
        managed_by: ManagedBy,
        notifier: N,
    ) -> Result<Self, EngineError> {
        data_dir.ensure()?;
        // First, before anything touches shared state.
        let lock = InstanceLock::acquire(&data_dir.lock_path())?;
        // Ports are claimed before the database is opened, so that a port
        // conflict fails fast and changes nothing.
        let smtp_listeners = bind("SMTP", "smtp-port", &config.smtp_bind, config.smtp_port).await?;
        let http_listeners = bind("HTTP", "http-port", &config.http_bind, config.http_port).await?;
        let smtp_addr = first_address(&smtp_listeners)?;
        let http_addr = first_address(&http_listeners)?;
        if config
            .smtp_bind
            .iter()
            .any(|address| !address.is_loopback())
        {
            tracing::warn!(
                "listening on a non-loopback address: other machines can connect, and SMTP \
                 credentials travel unencrypted"
            );
        }

        let control_key = ControlKey::load_or_create(&data_dir.control_key_path())?;
        let core = Core::open(data_dir.clone()).await?;
        let shutdown = CancellationToken::new();
        let presenters = Presenters::default();
        let info = RuntimeInfo {
            instance_id: Uuid::now_v7(),
            pid: std::process::id(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            http_addr,
            smtp_addr,
            managed_by,
        };

        let state = AppState::new(StateOptions {
            core: core.clone(),
            info: EngineInfo {
                instance_id: info.instance_id,
                version: info.version.clone(),
                http_addr,
                smtp_addr,
                managed_by,
                max_message_bytes: config.max_message_bytes,
                started_at: Timestamp::now(),
            },
            control_key,
            allowed_hosts: config.allowed_hosts.clone(),
            allowed_origins: config.allowed_origins.clone(),
            presenters: presenters.clone(),
            shutdown: shutdown.clone(),
        });

        // Subscribers must exist before the first message can arrive.
        let mut background = vec![tokio::spawn(until_cancelled(
            shutdown.clone(),
            core.notification_service(),
        ))];
        if config.native_notifications {
            background.push(tokio::spawn(deliver_notifications(
                core.subscribe(),
                notifier,
                presenters,
                shutdown.clone(),
            )));
        }
        background.push(tokio::spawn(maintain(
            core.clone(),
            config.maintenance_interval,
            shutdown.clone(),
        )));

        let smtp_config = SmtpConfig {
            max_message_bytes: config.max_message_bytes,
            max_connections: config.max_smtp_connections,
            ..SmtpConfig::default()
        };
        let smtp = tokio::spawn(
            SmtpServer::new(core.clone(), smtp_config).serve(smtp_listeners, shutdown.clone()),
        );
        let http = tokio::spawn(locmail_http::serve(
            http_listeners,
            locmail_http::router(state),
            shutdown.clone(),
        ));

        // Published last: clients may connect as soon as they see it.
        info.write(&data_dir.runtime_path())?;
        tracing::info!(%smtp_addr, %http_addr, data = %data_dir.root().display(), "engine started");

        Ok(Self {
            info,
            data_dir,
            core,
            shutdown,
            smtp,
            http,
            background,
            lock,
        })
    }

    pub fn info(&self) -> &RuntimeInfo {
        &self.info
    }

    pub fn core(&self) -> &Core {
        &self.core
    }

    /// Cancel this to stop the engine; the API's shutdown endpoint does too.
    pub fn shutdown_token(&self) -> CancellationToken {
        self.shutdown.clone()
    }

    /// Runs until shutdown is requested, then stops cleanly: stop accepting,
    /// finish deliveries in progress, close the database, release the lock.
    pub async fn wait(self) -> Result<(), EngineError> {
        let Self {
            info: _,
            data_dir,
            core,
            shutdown,
            mut smtp,
            mut http,
            background,
            lock,
        } = self;

        let finished = tokio::select! {
            () = shutdown.cancelled() => None,
            result = &mut smtp => Some(("SMTP", result)),
            result = &mut http => Some(("HTTP", result)),
        };
        // A server can obey a shutdown request before this task sees it, so
        // returning is a failure only if nothing had asked it to stop.
        let requested = shutdown.is_cancelled();
        shutdown.cancel();
        tracing::info!("stopping");
        // Withdraw the descriptor first so new clients do not connect.
        RuntimeInfo::remove(&data_dir.runtime_path())?;
        for (name, server) in [("SMTP", smtp), ("HTTP", http)] {
            let already_joined = finished.as_ref().is_some_and(|(done, _)| *done == name);
            if !already_joined && let Err(error) = server.await {
                tracing::error!(%error, server = name, "server task failed");
            }
        }
        for task in background {
            if let Err(error) = task.await {
                tracing::error!(%error, "background task failed");
            }
        }
        core.close().await;
        drop(lock);
        tracing::info!("engine stopped");
        match finished {
            Some((name, result)) if !requested || result.is_err() => {
                Err(EngineError::ServerStopped(name, describe(result)))
            }
            _ => Ok(()),
        }
    }
}

fn describe(result: Result<(), JoinError>) -> String {
    match result {
        Ok(()) => "it returned".to_owned(),
        Err(error) => error.to_string(),
    }
}

async fn until_cancelled(shutdown: CancellationToken, work: impl Future<Output = ()>) {
    tokio::select! {
        () = shutdown.cancelled() => {}
        () = work => {}
    }
}

/// Runs housekeeping shortly after start and then periodically. A pass that
/// has begun is allowed to finish.
async fn maintain(core: Core, every: Duration, shutdown: CancellationToken) {
    let mut interval = tokio::time::interval(every);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            _ = interval.tick() => {}
        }
        match core.run_maintenance(Timestamp::now()).await {
            Ok(report) => {
                if report.expired_emails > 0 || report.removed_orphans > 0 {
                    tracing::info!(
                        expired = report.expired_emails,
                        orphans = report.removed_orphans,
                        "maintenance completed"
                    );
                }
            }
            Err(error) => tracing::error!(%error, "maintenance failed; will retry"),
        }
    }
}

/// Binds every address. An address family the host lacks is skipped, as long
/// as at least one listener results.
async fn bind(
    service: &'static str,
    flag: &'static str,
    addresses: &[IpAddr],
    port: u16,
) -> Result<Vec<TcpListener>, EngineError> {
    let mut listeners = Vec::new();
    let mut unsupported = None;
    for ip in addresses {
        let address = SocketAddr::new(*ip, port);
        match TcpListener::bind(address).await {
            Ok(listener) => listeners.push(listener),
            Err(error)
                if ip.is_ipv6()
                    && matches!(
                        error.kind(),
                        io::ErrorKind::AddrNotAvailable | io::ErrorKind::Unsupported
                    ) =>
            {
                tracing::warn!(%address, %error, "IPv6 is unavailable; skipping");
                unsupported = Some((address, error));
            }
            Err(source) => {
                return Err(EngineError::Bind {
                    service,
                    flag,
                    address,
                    source,
                });
            }
        }
    }
    match unsupported {
        Some((address, source)) if listeners.is_empty() => Err(EngineError::Bind {
            service,
            flag,
            address,
            source,
        }),
        _ => Ok(listeners),
    }
}

fn first_address(listeners: &[TcpListener]) -> io::Result<SocketAddr> {
    listeners
        .first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no address to listen on"))?
        .local_addr()
}
