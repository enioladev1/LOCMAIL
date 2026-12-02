//! The LOC MAIL desktop shell: a window onto the dashboard, a tray icon, native
//! notifications and control over the engine's lifecycle. All email handling
//! happens in the engine.

mod commands;
mod engine;
#[cfg(test)]
mod engine_lifecycle_tests;
mod presenter;
mod settings;
mod tray;
mod window;

use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};

use locmail_local::DataDir;
use tauri::{AppHandle, Manager as _, RunEvent, Runtime, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use crate::engine::{EngineController, engine_binary};
use crate::settings::SettingsStore;

/// Passed by the start-at-sign-in entry so that it can stay out of the way.
const LAUNCHED_AT_LOGIN: &str = "--hidden";

/// Set once quitting has been decided and the engine dealt with.
#[derive(Default)]
struct Quitting {
    requested: AtomicBool,
    ready: AtomicBool,
}

// A desktop application without a console reports start-up failures here.
#[allow(clippy::print_stderr)]
fn report(context: &str, error: impl std::fmt::Display) {
    eprintln!("locmail-desktop: {context}: {error}");
}

pub fn run() -> ExitCode {
    let app = tauri::Builder::default()
        // Must come first: a second launch only focuses the existing window.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_dashboard(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![LAUNCHED_AT_LOGIN]),
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            commands::engine_connect,
            commands::engine_status,
            commands::engine_start,
            commands::engine_stop,
            commands::desktop_settings,
            commands::save_desktop_settings,
            commands::open_external,
        ])
        .setup(setup)
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.label() == window::MAIN
                && window.state::<SettingsStore>().get().background_engine
            {
                // Stay in the tray so mail keeps arriving with notifications.
                api.prevent_close();
                if let Err(error) = window.hide() {
                    report("could not hide the window", error);
                }
            }
            // Otherwise the window closes, which requests an exit below.
        })
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(error) => {
            report("could not start", error);
            return ExitCode::FAILURE;
        }
    };
    app.run(|app, event| match event {
        RunEvent::ExitRequested { api, .. }
            if !app.state::<Quitting>().ready.load(Ordering::Acquire) =>
        {
            api.prevent_exit();
            request_quit(app.clone());
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_dashboard(app),
        _ => {}
    });
    ExitCode::SUCCESS
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    let (store, problem) = SettingsStore::load(app.path().app_config_dir()?.join("desktop.json"));
    if let Some(problem) = problem {
        report("settings", problem);
    }
    let hidden = store.get().start_hidden || std::env::args().any(|arg| arg == LAUNCHED_AT_LOGIN);

    // The same directory the CLI and a service installation use, so there is
    // only ever one database.
    let data_dir = DataDir::resolve(None)?;
    let binary = engine_binary(&std::env::current_exe()?);
    app.manage(store);
    app.manage(Quitting::default());
    app.manage(EngineController::new(data_dir, binary));

    tray::create(&handle)?;
    window::create(&handle, !hidden)?;

    start_engine(handle.clone());
    tauri::async_runtime::spawn(tray::follow_status(handle.clone()));
    tauri::async_runtime::spawn(presenter::run(handle));
    Ok(())
}

pub(crate) fn show_dashboard<R: Runtime>(app: &AppHandle<R>) {
    if let Err(error) = window::show(app) {
        report("could not show the dashboard", error);
    }
}

pub(crate) fn start_engine<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        if let Err(error) = app.state::<EngineController>().ensure_running().await {
            report("engine", error);
        }
    });
}

pub(crate) fn stop_engine<R: Runtime>(app: AppHandle<R>) {
    tauri::async_runtime::spawn(async move {
        if let Err(error) = app.state::<EngineController>().stop().await {
            report("engine", error);
        }
    });
}

/// Quits, first stopping the engine this application started unless the user
/// wants it to keep running. Independent engines are never touched.
pub(crate) fn request_quit<R: Runtime>(app: AppHandle<R>) {
    if app
        .state::<Quitting>()
        .requested
        .swap(true, Ordering::AcqRel)
    {
        return;
    }
    tauri::async_runtime::spawn(async move {
        if !app.state::<SettingsStore>().get().background_engine {
            match app.state::<EngineController>().stop().await {
                Ok(()) | Err(engine::EngineError::NotOurs) => {}
                Err(error) => report("could not stop the engine", error),
            }
        }
        app.state::<Quitting>().ready.store(true, Ordering::Release);
        app.exit(0);
    });
}

#[cfg(test)]
mod tests {
    /// Freezing `Object.prototype` makes libraries that set `toString` or
    /// `valueOf` on their own objects fail while loading. The chart library did,
    /// which broke the dashboard's home page.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn the_page_may_extend_built_in_objects() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert!(config["app"]["security"].get("freezePrototype").is_none());
    }
}
