//! Lifecycle tests against the real bundled engine binary.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use locmail_local::{DataDir, ManagedBy};

use crate::engine::{EngineController, EngineError};

fn sidecar() -> PathBuf {
    let extension = if cfg!(windows) { ".exe" } else { "" };
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("binaries")
        .join(format!(
            "locmaild-{}{extension}",
            env!("TAURI_ENV_TARGET_TRIPLE")
        ))
}

/// A data directory whose engine uses free ports and stays silent.
fn isolated() -> (tempfile::TempDir, DataDir) {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let config = "[smtp]\nport = 0\nbind = [\"127.0.0.1\"]\n\
                  [http]\nport = 0\nbind = [\"127.0.0.1\"]\n\
                  [notifications]\nnative = false\n";
    std::fs::write(dir.path().join("config.toml"), config)
        .unwrap_or_else(|error| panic!("{error}"));
    let data_dir = DataDir::at(dir.path());
    (dir, data_dir)
}

#[tokio::test]
async fn starts_reuses_and_stops_its_own_engine() {
    let (_dir, data_dir) = isolated();
    let controller = EngineController::new(data_dir.clone(), sidecar());

    let first = controller
        .ensure_running()
        .await
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(first.info().managed_by, ManagedBy::Desktop);

    // A second request connects to the same process.
    let second = controller
        .ensure_running()
        .await
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(second.info().instance_id, first.info().instance_id);

    // So does another instance of the application.
    let other = EngineController::new(data_dir, sidecar());
    let third = other
        .ensure_running()
        .await
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(third.info().pid, first.info().pid);

    assert!(controller.status().await.is_ok_and(|s| s.is_stoppable()));
    controller
        .stop()
        .await
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(controller.status().await.is_ok_and(|s| !s.running));
}

struct Independent(Child);

impl Drop for Independent {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test]
async fn connects_to_but_never_stops_an_independent_engine() {
    let (_dir, data_dir) = isolated();
    let service = Independent(
        Command::new(sidecar())
            .arg("--data-dir")
            .arg(data_dir.root())
            .args(["--managed-by", "service"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|error| panic!("{error}")),
    );
    // The application finds the running service instead of starting another,
    // even though its own binary is missing here.
    let controller = EngineController::new(data_dir, PathBuf::from("/nonexistent/locmaild"));
    let mut found = None;
    for _ in 0..200 {
        if controller.status().await.is_ok_and(|s| s.running) {
            found = controller.ensure_running().await.ok();
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let client = found.unwrap_or_else(|| panic!("the service did not start"));
    assert_eq!(client.info().managed_by, ManagedBy::Service);
    assert_eq!(client.info().pid, service.0.id());

    assert!(matches!(controller.stop().await, Err(EngineError::NotOurs)));
    assert!(controller.status().await.is_ok_and(|s| s.running));
}
