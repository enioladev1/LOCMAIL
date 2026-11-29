//! Operating-system notifications shown by the engine itself, so that mail is
//! announced even when no dashboard or desktop window is open.

use locmail_core::{Event, Notification};
use locmail_http::Presenters;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio_util::sync::CancellationToken;

/// A way of putting a notification in front of the user.
pub trait Notifier: Send + Sync + 'static {
    fn deliver(
        &self,
        notification: Notification,
    ) -> impl Future<Output = Result<(), String>> + Send;
}

/// The notification facility of the host operating system.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemNotifier;

#[cfg(target_os = "macos")]
impl Notifier for SystemNotifier {
    async fn deliver(&self, notification: Notification) -> Result<(), String> {
        use std::process::Stdio;
        use std::time::Duration;
        use tokio::process::Command;

        // The text comes from email and is untrusted. It is passed as process
        // arguments after `--` and read with `argv`, so it is never parsed as
        // AppleScript.
        const SILENT: &str = "display notification (item 2 of argv) with title (item 1 of argv)";
        const AUDIBLE: &str = "display notification (item 2 of argv) with title (item 1 of argv) \
                               sound name \"Pop\"";
        let script = if notification.sound { AUDIBLE } else { SILENT };
        let child = Command::new("/usr/bin/osascript")
            .args(["-e", "on run argv", "-e", script, "-e", "end run", "--"])
            .arg(&notification.title)
            .arg(&notification.body)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .output();
        let output = tokio::time::timeout(Duration::from_secs(10), child)
            .await
            .map_err(|_| "osascript timed out".to_owned())?
            .map_err(|error| error.to_string())?;
        if output.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
impl Notifier for SystemNotifier {
    async fn deliver(&self, notification: Notification) -> Result<(), String> {
        tokio::task::spawn_blocking(move || {
            #[cfg(target_os = "linux")]
            let body = escape_markup(&notification.body);
            // The Windows toast API takes plain text.
            #[cfg(target_os = "windows")]
            let body = notification.body.clone();
            let mut message = notify_rust::Notification::new();
            message
                .appname("LOC MAIL")
                .summary(&notification.title)
                .body(&body);
            #[cfg(target_os = "linux")]
            if notification.sound {
                message.sound_name("message-new-email");
            }
            #[cfg(target_os = "windows")]
            if notification.sound {
                message.sound_name("Mail");
            }
            message.show().map(drop).map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| error.to_string())?
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
impl Notifier for SystemNotifier {
    async fn deliver(&self, _notification: Notification) -> Result<(), String> {
        Err("native notifications are not supported on this platform".to_owned())
    }
}

/// Many Linux notification servers interpret a subset of HTML in bodies.
#[cfg(any(target_os = "linux", test))]
fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Delivers notification events natively unless the user turned them off or a
/// connected desktop application is already showing them.
pub(crate) async fn deliver_notifications<N: Notifier>(
    mut events: Receiver<Event>,
    notifier: N,
    presenters: Presenters,
    shutdown: CancellationToken,
) {
    let mut reported_failure = false;
    loop {
        let event = tokio::select! {
            () = shutdown.cancelled() => return,
            event = events.recv() => event,
        };
        match event {
            Ok(Event::Notification { notification })
                if notification.desktop && !presenters.is_active() =>
            {
                if let Err(error) = notifier.deliver(notification).await {
                    // One warning is enough; a headless host fails every time.
                    if reported_failure {
                        tracing::debug!(%error, "could not show a notification");
                    } else {
                        tracing::warn!(%error, "could not show a notification");
                        reported_failure = true;
                    }
                }
            }
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_is_neutralised() {
        assert_eq!(
            escape_markup("<a href=x>&</a>"),
            "&lt;a href=x&gt;&amp;&lt;/a&gt;"
        );
    }
}
