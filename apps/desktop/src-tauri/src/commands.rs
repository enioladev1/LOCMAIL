//! The complete IPC surface of the application. Each command is listed in
//! `build.rs` and must be granted in `capabilities/`.

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_opener::OpenerExt as _;
use url::Url;

use crate::engine::{EngineController, EngineStatus};
use crate::settings::{DesktopSettings, SettingsStore};

type CommandResult<T> = Result<T, String>;

fn describe(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    /// The webview gets the address only; the control key never reaches it.
    base_url: String,
}

#[tauri::command]
pub async fn engine_connect(engine: State<'_, EngineController>) -> CommandResult<Connection> {
    // `client` verifies that it really is this user's engine at that address.
    let client = engine.client().await.map_err(describe)?;
    Ok(Connection {
        base_url: client.base_url(),
    })
}

#[tauri::command]
pub async fn engine_status(engine: State<'_, EngineController>) -> CommandResult<EngineStatus> {
    engine.status().await.map_err(describe)
}

#[tauri::command]
pub async fn engine_start(engine: State<'_, EngineController>) -> CommandResult<()> {
    engine.ensure_running().await.map(drop).map_err(describe)
}

#[tauri::command]
pub async fn engine_stop(engine: State<'_, EngineController>) -> CommandResult<()> {
    engine.stop().await.map_err(describe)
}

#[tauri::command]
pub fn desktop_settings(app: AppHandle, store: State<'_, SettingsStore>) -> DesktopSettings {
    let mut settings = store.get();
    // The operating system is the authority on whether sign-in start is on.
    if let Ok(enabled) = app.autolaunch().is_enabled() {
        settings.launch_at_login = enabled;
    }
    settings
}

#[tauri::command]
pub fn save_desktop_settings(
    app: AppHandle,
    store: State<'_, SettingsStore>,
    settings: DesktopSettings,
) -> CommandResult<DesktopSettings> {
    let autolaunch = app.autolaunch();
    let enabled = autolaunch.is_enabled().map_err(describe)?;
    if settings.launch_at_login != enabled {
        if settings.launch_at_login {
            autolaunch.enable().map_err(describe)?;
        } else {
            autolaunch.disable().map_err(describe)?;
        }
    }
    store.save(settings).map_err(describe)?;
    Ok(settings)
}

#[tauri::command]
pub fn open_external(app: AppHandle, url: String) -> CommandResult<()> {
    let url = external_url(&url).ok_or("only web and mail links can be opened")?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(describe)
}

/// Links that may be handed to the operating system. Anything that could launch
/// a local program (`file:`, custom schemes) is refused.
pub fn external_url(candidate: &str) -> Option<Url> {
    Url::parse(candidate)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https" | "mailto"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_links_leave_the_app() {
        for ok in [
            "https://example.com/a?b=1",
            "http://127.0.0.1:8025/content/emails/x/raw",
            "mailto:a@example.com",
        ] {
            assert!(external_url(ok).is_some(), "{ok}");
        }
        for refused in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
            "smb://host/share",
            "vscode://x",
            "/bin/sh",
            "C:\\Windows\\System32\\calc.exe",
            "",
        ] {
            assert!(external_url(refused).is_none(), "{refused}");
        }
    }
}
