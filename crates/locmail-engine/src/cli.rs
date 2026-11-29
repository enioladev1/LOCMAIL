//! The `locmail` command line.

// A command-line program talks to its user on standard output.
#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::net::IpAddr;
use std::path::PathBuf;
use std::process::{Command as Process, ExitCode, Stdio};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use locmail_local::client::{ClientError, EngineClient};
use locmail_local::lock::LockError;
use locmail_local::{DataDir, ManagedBy, lock};

use crate::config::{Config, Overrides};
use crate::engine::{Engine, EngineError};
use crate::notify::SystemNotifier;
use crate::{logging, service};

const START_TIMEOUT: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(200);

#[derive(Debug, Parser)]
#[command(
    name = "locmail",
    version,
    about = "Capture the email your applications send, without delivering it."
)]
pub struct Cli {
    /// Where the database, attachments and keys are kept.
    #[arg(long, global = true, env = "LOCMAIL_DATA_DIR", value_name = "DIR")]
    data_dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the engine in the foreground (the default).
    Serve(ServeArgs),
    /// Show whether the engine is running and where.
    Status,
    /// Open the dashboard in your browser.
    Open {
        /// Print the dashboard address instead of opening it.
        #[arg(long)]
        print: bool,
    },
    /// Stop the running engine.
    Stop,
    /// Manage the background service.
    #[command(subcommand)]
    Service(ServiceCommand),
    /// Print the OpenAPI description of the engine's API.
    Openapi,
}

#[derive(Debug, Default, Args)]
pub struct ServeArgs {
    /// Address the SMTP server listens on; repeat for several. Defaults to
    /// loopback only. The dashboard always stays on this computer.
    #[arg(
        long,
        env = "LOCMAIL_SMTP_BIND",
        value_delimiter = ',',
        value_name = "IP"
    )]
    smtp_bind: Vec<IpAddr>,
    #[arg(long, env = "LOCMAIL_SMTP_PORT", value_name = "PORT")]
    smtp_port: Option<u16>,
    #[arg(long, env = "LOCMAIL_HTTP_PORT", value_name = "PORT")]
    http_port: Option<u16>,
    /// Permit SMTP to listen on addresses other machines can reach.
    #[arg(long, env = "LOCMAIL_ALLOW_REMOTE")]
    allow_remote: bool,
    /// Log level (error, warn, info, debug, trace) or a filter expression.
    #[arg(long, env = "LOCMAIL_LOG", value_name = "LEVEL")]
    log_level: Option<String>,
    /// Write the log to a file instead of standard error.
    #[arg(long, value_name = "FILE")]
    log_file: Option<PathBuf>,
    /// Who controls this engine's lifecycle.
    #[arg(long, value_enum, default_value_t, hide = true)]
    managed_by: Owner,
}

#[derive(Debug, Clone, Copy, Default, ValueEnum)]
enum Owner {
    #[default]
    Cli,
    Service,
    Desktop,
}

impl From<Owner> for ManagedBy {
    fn from(owner: Owner) -> Self {
        match owner {
            Owner::Cli => Self::Cli,
            Owner::Service => Self::Service,
            Owner::Desktop => Self::Desktop,
        }
    }
}

#[derive(Debug, Subcommand)]
enum ServiceCommand {
    /// Start the engine now and every time you sign in.
    Install {
        /// Register the service without starting it.
        #[arg(long)]
        no_start: bool,
    },
    /// Start the installed service.
    Start,
    /// Stop and remove the service. Captured mail is kept.
    Uninstall,
    /// Show the state of the service.
    Status,
}

/// Parses arguments and runs the requested command.
pub async fn main() -> ExitCode {
    run(Cli::parse()).await
}

/// Entry point of the windowless daemon: `serve` with the given arguments.
pub async fn daemon_main() -> ExitCode {
    #[derive(Parser)]
    #[command(name = "locmaild", version, about = "The LOC MAIL background engine.")]
    struct Daemon {
        #[arg(long, env = "LOCMAIL_DATA_DIR", value_name = "DIR")]
        data_dir: Option<PathBuf>,
        #[command(flatten)]
        serve: ServeArgs,
    }
    let daemon = Daemon::parse();
    run(Cli {
        data_dir: daemon.data_dir,
        command: Some(Command::Serve(daemon.serve)),
    })
    .await
}

async fn run(cli: Cli) -> ExitCode {
    match execute(cli).await {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn execute(cli: Cli) -> Result<ExitCode> {
    let command = cli
        .command
        .unwrap_or_else(|| Command::Serve(ServeArgs::default()));
    if matches!(command, Command::Openapi) {
        println!(
            "{}",
            serde_json::to_string_pretty(&locmail_http::openapi())?
        );
        return Ok(ExitCode::SUCCESS);
    }
    let data_dir = DataDir::resolve(cli.data_dir)?;
    match command {
        Command::Serve(arguments) => serve(data_dir, arguments).await,
        Command::Status => status(&data_dir).await,
        Command::Open { print } => open(&data_dir, print).await,
        Command::Stop => stop(&data_dir).await,
        Command::Service(command) => manage_service(data_dir, command).await,
        Command::Openapi => Ok(ExitCode::SUCCESS),
    }
}

async fn serve(data_dir: DataDir, arguments: ServeArgs) -> Result<ExitCode> {
    let overrides = Overrides {
        smtp_bind: (!arguments.smtp_bind.is_empty()).then_some(arguments.smtp_bind),
        smtp_port: arguments.smtp_port,
        http_port: arguments.http_port,
        allow_remote: arguments.allow_remote,
        log_level: arguments.log_level,
    };
    data_dir.ensure()?;
    let config = Config::load(&data_dir.config_path(), &overrides)?;
    logging::init(&config.log_level, arguments.log_file.as_deref())?;
    let managed_by = ManagedBy::from(arguments.managed_by);

    let engine = match Engine::start(data_dir, config, managed_by, SystemNotifier).await {
        Ok(engine) => engine,
        // Not a failure for a supervised start: the work is already being done,
        // and a failure exit would make the service manager retry forever.
        Err(EngineError::Lock(LockError::AlreadyRunning)) if managed_by != ManagedBy::Cli => {
            tracing::info!("another engine is already running; nothing to do");
            return Ok(ExitCode::SUCCESS);
        }
        Err(error) => {
            tracing::error!(%error, "the engine could not start");
            return Err(error.into());
        }
    };
    if managed_by == ManagedBy::Cli {
        let info = engine.info();
        println!("LOC MAIL is running.");
        println!("  Dashboard  http://localhost:{}", info.http_addr.port());
        println!("  SMTP       {}", info.smtp_addr);
        println!("Press Ctrl+C to stop.");
    }
    tokio::spawn(stop_on_signal(engine.shutdown_token()));
    engine.wait().await?;
    Ok(ExitCode::SUCCESS)
}

async fn stop_on_signal(shutdown: tokio_util::sync::CancellationToken) {
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::error!(%error, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        result = tokio::signal::ctrl_c() => {
            if let Err(error) = result {
                tracing::error!(%error, "cannot listen for Ctrl+C");
                shutdown.cancelled().await;
            }
        }
        () = terminate => {}
    }
    shutdown.cancel();
}

async fn connect(data_dir: &DataDir) -> Result<EngineClient> {
    EngineClient::discover(data_dir)
        .await
        .map_err(|error| match error {
            ClientError::NotRunning => anyhow::anyhow!(
                "the engine is not running; start it with `locmail serve` or `locmail service install`"
            ),
            other => other.into(),
        })
}

async fn status(data_dir: &DataDir) -> Result<ExitCode> {
    match EngineClient::discover(data_dir).await {
        Ok(client) => {
            let info = client.info();
            println!(
                "LOC MAIL {} is running (process {}).",
                info.version, info.pid
            );
            println!("  Dashboard   {}", client.dashboard_url());
            println!("  SMTP        {}", info.smtp_addr);
            println!(
                "  Managed by  {}",
                match info.managed_by {
                    ManagedBy::Cli => "a terminal session",
                    ManagedBy::Service => "the background service",
                    ManagedBy::Desktop => "the desktop application",
                }
            );
            println!("  Data        {}", data_dir.root().display());
            Ok(ExitCode::SUCCESS)
        }
        Err(ClientError::NotRunning) => {
            println!("LOC MAIL is not running.");
            // Distinct from errors, so scripts can tell the cases apart.
            Ok(ExitCode::from(3))
        }
        Err(error) => Err(error.into()),
    }
}

async fn open(data_dir: &DataDir, print: bool) -> Result<ExitCode> {
    let url = connect(data_dir).await?.dashboard_url();
    if print {
        println!("{url}");
    } else if let Err(error) = open_in_browser(&url) {
        eprintln!("Could not open a browser ({error:#}). Open this address:");
        println!("{url}");
    } else {
        println!("Opened the dashboard in your browser.");
    }
    Ok(ExitCode::SUCCESS)
}

fn open_in_browser(url: &str) -> Result<()> {
    // The URL is built by the engine client, never from outside input.
    #[cfg(target_os = "macos")]
    let mut command = Process::new("/usr/bin/open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Process::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = Process::new("xdg-open");
    let status = command
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("no browser launcher is available")?;
    if !status.success() {
        bail!("the browser launcher reported {status}");
    }
    Ok(())
}

async fn stop(data_dir: &DataDir) -> Result<ExitCode> {
    match EngineClient::discover(data_dir).await {
        Ok(client) => {
            client.shutdown().await?;
            wait_for_exit(data_dir).await?;
            println!("LOC MAIL has stopped.");
        }
        Err(ClientError::NotRunning) => println!("LOC MAIL is not running."),
        Err(error) => return Err(error.into()),
    }
    Ok(ExitCode::SUCCESS)
}

async fn wait_for_exit(data_dir: &DataDir) -> Result<()> {
    let deadline = tokio::time::Instant::now() + START_TIMEOUT;
    while lock::is_locked(&data_dir.lock_path())? {
        if tokio::time::Instant::now() > deadline {
            bail!("the engine did not stop in time");
        }
        tokio::time::sleep(POLL).await;
    }
    Ok(())
}

async fn wait_for_start(data_dir: &DataDir) -> Result<EngineClient> {
    let deadline = tokio::time::Instant::now() + START_TIMEOUT;
    loop {
        match EngineClient::discover(data_dir).await {
            Ok(client) => return Ok(client),
            Err(error) if tokio::time::Instant::now() > deadline => {
                return Err(error).with_context(|| {
                    format!(
                        "the service did not start; see {}",
                        data_dir.logs_dir().join("engine.log").display()
                    )
                });
            }
            Err(_) => tokio::time::sleep(POLL).await,
        }
    }
}

async fn manage_service(data_dir: DataDir, command: ServiceCommand) -> Result<ExitCode> {
    match command {
        ServiceCommand::Install { no_start } => {
            data_dir.ensure()?;
            let executable = std::env::current_exe()
                .context("cannot locate this executable")?
                .canonicalize()?;
            // A running engine would keep the new service from starting.
            if let Ok(client) = EngineClient::discover(&data_dir).await {
                match client.info().managed_by {
                    ManagedBy::Service => {}
                    ManagedBy::Cli | ManagedBy::Desktop => {
                        bail!("an engine is already running; stop it with `locmail stop` first")
                    }
                }
            }
            service::install(&service::ServiceSpec {
                executable,
                data_dir: data_dir.clone(),
            })?;
            println!("Background service installed.");
            if !no_start {
                service::start()?;
                let client = wait_for_start(&data_dir).await?;
                println!("LOC MAIL is running at {}", client.dashboard_url());
            }
        }
        ServiceCommand::Start => {
            service::start()?;
            let client = wait_for_start(&data_dir).await?;
            println!("LOC MAIL is running at {}", client.dashboard_url());
        }
        ServiceCommand::Uninstall => {
            if let Ok(client) = EngineClient::discover(&data_dir).await
                && client.info().managed_by == ManagedBy::Service
            {
                client.shutdown().await?;
                wait_for_exit(&data_dir).await?;
            }
            service::uninstall()?;
            println!(
                "Background service removed. Your data remains in {}",
                data_dir.root().display()
            );
        }
        ServiceCommand::Status => {
            println!(
                "Service: {}",
                if service::is_installed()? {
                    "installed"
                } else {
                    "not installed"
                }
            );
            return status(&data_dir).await;
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory as _;

    #[test]
    fn command_line_definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn serve_is_the_default_and_parses_flags() {
        assert!(Cli::try_parse_from(["locmail"]).unwrap().command.is_none());
        let cli = Cli::try_parse_from([
            "locmail",
            "serve",
            "--smtp-bind",
            "127.0.0.1,::1",
            "--smtp-port",
            "2525",
            "--managed-by",
            "service",
        ])
        .unwrap();
        let Some(Command::Serve(arguments)) = cli.command else {
            panic!("expected serve");
        };
        assert_eq!(arguments.smtp_bind.len(), 2);
        assert_eq!(arguments.smtp_port, Some(2525));
    }
}
