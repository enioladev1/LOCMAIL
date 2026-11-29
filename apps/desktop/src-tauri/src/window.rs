//! The dashboard window.

use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager as _, Runtime, Url, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_opener::OpenerExt as _;

use crate::commands::external_url;

pub const MAIN: &str = "main";

pub fn create<R: Runtime>(app: &AppHandle<R>, visible: bool) -> tauri::Result<()> {
    let opener = app.clone();
    WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()))
        .title("LOC MAIL")
        .inner_size(1280.0, 820.0)
        .min_inner_size(760.0, 520.0)
        .visible(visible)
        // Email previews are frames served by the engine on loopback; nothing
        // else may be navigated to inside the application.
        .on_navigation(is_internal)
        // Links clicked in an email open in the system browser, never in a new
        // application window.
        .on_new_window(move |url, _features| {
            if let Some(url) = external_url(url.as_str())
                && let Err(error) = opener.opener().open_url(url.as_str(), None::<&str>)
            {
                #[allow(clippy::print_stderr)]
                {
                    eprintln!("locmail-desktop: could not open a link: {error}");
                }
            }
            NewWindowResponse::Deny
        })
        .build()?;
    Ok(())
}

pub fn show<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    match app.get_webview_window(MAIN) {
        Some(window) => {
            window.show()?;
            window.unminimize()?;
            window.set_focus()
        }
        None => create(app, true),
    }
}

fn is_internal(url: &Url) -> bool {
    match url.scheme() {
        "tauri" | "about" => true,
        "http" => matches!(
            url.host_str(),
            Some("tauri.localhost" | "127.0.0.1" | "localhost")
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_app_and_the_local_engine_can_be_navigated_to() {
        let internal = |url: &str| Url::parse(url).is_ok_and(|url| is_internal(&url));
        assert!(internal("tauri://localhost/projects"));
        assert!(internal("http://tauri.localhost/"));
        assert!(internal("http://127.0.0.1:8025/content/preview/x"));
        assert!(!internal("https://evil.example/"));
        assert!(!internal("http://evil.example/"));
        assert!(!internal("http://127.0.0.1.evil.example/"));
        assert!(!internal("file:///etc/passwd"));
    }
}
