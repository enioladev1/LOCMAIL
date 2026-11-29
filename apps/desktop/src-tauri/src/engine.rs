//! Finding, starting and stopping the engine.
//!
//! The engine is always a separate process. This application either connects to
//! one that is already running (a background service or a terminal session) or
//! starts the copy bundled with it. It only ever stops an engine that a desktop
//! application started.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use locmail_local::client::{ClientError, EngineClient};
use locmail_local::{DataDir, ManagedBy, lock};
use serde::Serialize;
use tokio::sync::Mutex;
use tokio::time::Instant;

const START_TIMEOUT: Duration = Duration::from_secs(25);
const STOP_TIMEOUT: Duration = Duration::from_secs(25);
const POLL: Duration = Duration::from_millis(150);
/// The bundled engine binary, placed next to the application by the bundler.
const SIDECAR: &str = if cfg!(windows) {
    "locmaild.exe"
} else {
    "locmaild"
};

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    Client(#[from] ClientError),
    #[error("cannot prepare the data directory: {0}")]
    DataDir(#[from] locmail_local::paths::DataDirError),
    #[error("the bundled engine was not found at {0}")]
    Missing(PathBuf),
    #[error("could not start the engine: {0}")]
    Start(std::io::Error),
    #[error("the engine failed to start: {0}")]
    Exited(String),
    #[error("the engine did not start in time; see {0}")]
    StartTimeout(PathBuf),
    #[error("the engine did not stop in time")]
    StopTimeout,
    #[error(
        "this engine was installed or started separately, so the app will not stop it. \
         Use `locmail stop`"
    )]
    NotOurs,
    #[error("file system error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub running: bool,
    pub managed_by: Option<ManagedBy>,
    pub version: Option<String>,
}

impl EngineStatus {
    pub const STOPPED: Self = Self {
        running: false,
        managed_by: None,
        version: None,
    };

    /// Whether this application is allowed to stop the engine.
    pub fn is_stoppable(&self) -> bool {
        self.managed_by == Some(ManagedBy::Desktop)
    }
}

pub struct EngineController {
    data_dir: DataDir,
    binary: PathBuf,
    /// One start or stop at a time.
    transition: Mutex<()>,
}

impl EngineController {
    pub fn new(data_dir: DataDir, binary: PathBuf) -> Self {
        Self {
            data_dir,
            binary,
            transition: Mutex::new(()),
        }
    }

    pub async fn client(&self) -> Result<EngineClient, EngineError> {
        Ok(EngineClient::discover(&self.data_dir).await?)
    }

    pub async fn status(&self) -> Result<EngineStatus, EngineError> {
        match EngineClient::discover(&self.data_dir).await {
            Ok(client) => Ok(EngineStatus {
                running: true,
                managed_by: Some(client.info().managed_by),
                version: Some(client.info().version.clone()),
            }),
            Err(ClientError::NotRunning) => Ok(EngineStatus::STOPPED),
            Err(error) => Err(error.into()),
        }
    }

    /// Connects to the running engine, starting the bundled one if none is.
    pub async fn ensure_running(&self) -> Result<EngineClient, EngineError> {
        let _transition = self.transition.lock().await;
        match EngineClient::discover(&self.data_dir).await {
            Ok(client) => return Ok(client),
            // Another engine may be half way through starting.
            Err(ClientError::NotRunning) => {}
            Err(error) => return Err(error.into()),
        }
        let mut child = if lock::is_locked(&self.data_dir.lock_path())? {
            None
        } else {
            Some(self.spawn()?)
        };

        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            match EngineClient::discover(&self.data_dir).await {
                Ok(client) => {
                    if let Some(child) = child.take() {
                        reap(child);
                    }
                    return Ok(client);
                }
                Err(ClientError::NotRunning) => {}
                Err(error) => return Err(error.into()),
            }
            if let Some(process) = &mut child
                && let Some(status) = process.try_wait()?
            {
                // A clean exit means another engine won the race; keep waiting
                // for it.
                if !status.success() {
                    return Err(EngineError::Exited(self.last_error(status.to_string())));
                }
                child = None;
            }
            if Instant::now() >= deadline {
                return Err(EngineError::StartTimeout(self.data_dir.logs_dir()));
            }
            tokio::time::sleep(POLL).await;
        }
    }

    /// Stops an engine that a desktop application started.
    pub async fn stop(&self) -> Result<(), EngineError> {
        let _transition = self.transition.lock().await;
        let client = match EngineClient::discover(&self.data_dir).await {
            Ok(client) => client,
            Err(ClientError::NotRunning) => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        if client.info().managed_by != ManagedBy::Desktop {
            return Err(EngineError::NotOurs);
        }
        client.shutdown().await?;
        // The lock is released only after the database has been closed.
        let deadline = Instant::now() + STOP_TIMEOUT;
        while lock::is_locked(&self.data_dir.lock_path())? {
            if Instant::now() >= deadline {
                return Err(EngineError::StopTimeout);
            }
            tokio::time::sleep(POLL).await;
        }
        Ok(())
    }

    fn spawn(&self) -> Result<Child, EngineError> {
        if !self.binary.is_file() {
            return Err(EngineError::Missing(self.binary.clone()));
        }
        self.data_dir.ensure()?;
        let logs = self.data_dir.logs_dir();
        // Captures failures that happen before the engine opens its own log.
        let stderr = std::fs::File::create(self.stderr_path())?;
        let mut command = Command::new(&self.binary);
        command
            .arg("--data-dir")
            .arg(self.data_dir.root())
            .arg("--managed-by")
            .arg("desktop")
            .arg("--log-file")
            .arg(logs.join("engine.log"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr);
        detach(&mut command);
        command.spawn().map_err(EngineError::Start)
    }

    fn stderr_path(&self) -> PathBuf {
        self.data_dir.logs_dir().join("engine.stderr.log")
    }

    fn last_error(&self, status: String) -> String {
        std::fs::read_to_string(self.stderr_path())
            .ok()
            .and_then(|text| {
                text.lines()
                    .rev()
                    .find(|line| !line.trim().is_empty())
                    .map(str::to_owned)
            })
            .unwrap_or(status)
    }
}

/// Lets the engine outlive this application and ignore its terminal signals.
fn detach(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
}

/// Waits for the child on a thread so that it never lingers as a zombie.
fn reap(mut child: Child) {
    std::thread::spawn(move || {
        // Nothing to do with the status: the engine's state is polled.
        let _ = child.wait();
    });
}

/// Where the engine binary lives. The environment override exists for
/// development builds only.
pub fn engine_binary(application: &Path) -> PathBuf {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("LOCMAIL_ENGINE_BIN") {
        return PathBuf::from(path);
    }
    application.with_file_name(SIDECAR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_desktop_engines_may_be_stopped() {
        let status = |managed_by| EngineStatus {
            running: true,
            managed_by: Some(managed_by),
            version: None,
        };
        assert!(status(ManagedBy::Desktop).is_stoppable());
        assert!(!status(ManagedBy::Service).is_stoppable());
        assert!(!status(ManagedBy::Cli).is_stoppable());
        assert!(!EngineStatus::STOPPED.is_stoppable());
    }

    #[tokio::test]
    async fn reports_a_stopped_engine_and_a_missing_binary() {
        let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let controller =
            EngineController::new(DataDir::at(dir.path()), dir.path().join("does-not-exist"));
        assert_eq!(controller.status().await.ok(), Some(EngineStatus::STOPPED));
        assert!(matches!(
            controller.ensure_running().await,
            Err(EngineError::Missing(_))
        ));
        assert!(controller.stop().await.is_ok());
    }
}
