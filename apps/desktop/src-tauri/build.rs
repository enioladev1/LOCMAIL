//! Declares the application's IPC commands, so that each one needs an explicit
//! permission in `capabilities/` before the webview may call it.

/// Must list every command registered in `src/lib.rs`.
const COMMANDS: &[&str] = &[
    "engine_connect",
    "engine_status",
    "engine_start",
    "engine_stop",
    "desktop_settings",
    "save_desktop_settings",
    "open_external",
];

fn main() {
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    if let Err(error) = tauri_build::try_build(attributes) {
        eprintln!("tauri build failed: {error:#}");
        std::process::exit(1);
    }
}
