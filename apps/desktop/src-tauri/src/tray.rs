//! The system tray icon: open the dashboard, see and control the engine, quit.

use std::time::Duration;

use locmail_local::ManagedBy;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager as _, Runtime};

use crate::engine::{EngineController, EngineStatus};

const TRAY: &str = "locmail";
const OPEN: &str = "open";
const START: &str = "start";
const STOP: &str = "stop";
const QUIT: &str = "quit";
const REFRESH: Duration = Duration::from_secs(3);

pub struct TrayItems<R: Runtime> {
    status: MenuItem<R>,
    start: MenuItem<R>,
    stop: MenuItem<R>,
}

pub fn create<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, OPEN, "Open Dashboard", true, None::<&str>)?;
    let status = MenuItem::with_id(app, "status", "Engine: checking…", false, None::<&str>)?;
    let start = MenuItem::with_id(app, START, "Start Engine", false, None::<&str>)?;
    let stop = MenuItem::with_id(app, STOP, "Stop Engine", false, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit LOC MAIL", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &PredefinedMenuItem::separator(app)?,
            &status,
            &start,
            &stop,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let mut tray = TrayIconBuilder::with_id(TRAY)
        .menu(&menu)
        .tooltip("LOC MAIL")
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN => crate::show_dashboard(app),
            START => crate::start_engine(app.clone()),
            STOP => crate::stop_engine(app.clone()),
            QUIT => crate::request_quit(app.clone()),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    app.manage(TrayItems {
        status,
        start,
        stop,
    });
    Ok(())
}

/// Keeps the status line and controls in step with the engine, which can also
/// be started and stopped from outside this application.
pub async fn follow_status<R: Runtime>(app: AppHandle<R>) {
    let mut last = None;
    loop {
        let status = app
            .state::<EngineController>()
            .status()
            .await
            .unwrap_or(EngineStatus::STOPPED);
        if last.as_ref() != Some(&status) {
            match apply(&app, &status) {
                Ok(()) => last = Some(status),
                #[allow(clippy::print_stderr)]
                Err(error) => eprintln!("locmail-desktop: could not update the tray: {error}"),
            }
        }
        tokio::time::sleep(REFRESH).await;
    }
}

fn apply<R: Runtime>(app: &AppHandle<R>, status: &EngineStatus) -> tauri::Result<()> {
    let items = app.state::<TrayItems<R>>();
    let text = label(status);
    items.status.set_text(text)?;
    items.start.set_enabled(!status.running)?;
    items.stop.set_enabled(status.is_stoppable())?;
    if let Some(tray) = app.tray_by_id(TRAY) {
        tray.set_tooltip(Some(format!("LOC MAIL ({text})")))?;
    }
    Ok(())
}

fn label(status: &EngineStatus) -> &'static str {
    match (status.running, status.managed_by) {
        (false, _) => "Engine: stopped",
        (true, Some(ManagedBy::Service)) => "Engine: running (service)",
        (true, Some(ManagedBy::Cli)) => "Engine: running (terminal)",
        (true, _) => "Engine: running",
    }
}
