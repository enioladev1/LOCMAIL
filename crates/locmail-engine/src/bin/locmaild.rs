//! The background engine, built without a console window on Windows.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[tokio::main]
async fn main() -> std::process::ExitCode {
    locmail_engine::cli::daemon_main().await
}
