//! Turning received mail into user-facing notifications.
//!
//! Notifications are composed here, in the engine, so that every surface
//! (native, browser, desktop) shows the same text and obeys the same privacy
//! settings, whether or not a dashboard is open.
//!
//! A burst of mail produces one notification immediately and then a single
//! summary, rather than one per message.

use std::collections::HashSet;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::Instant;
use uuid::Uuid;

use crate::Core;
use crate::emails::EmailSummary;
use crate::error::Result;
use crate::events::Event;
use crate::settings::NotificationSettings;
use crate::text;

const BURST_WINDOW: Duration = Duration::from_secs(4);
const TITLE_CHARS: usize = 80;
const SUBJECT_CHARS: usize = 120;
const PREVIEW_CHARS: usize = 140;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: Uuid,
    pub title: String,
    pub body: String,
    /// Whether the user wants a sound with it.
    pub sound: bool,
    /// Whether native desktop notifications are enabled.
    pub desktop: bool,
    /// The message to open, when the notification is about exactly one.
    pub email_id: Option<Uuid>,
    /// How many messages it stands for.
    pub count: u32,
}

impl Notification {
    pub fn for_email(email: &EmailSummary, settings: NotificationSettings) -> Self {
        let title = if settings.show_sender {
            let sender = email.from_name.as_deref().unwrap_or(&email.from_address);
            text::single_line(sender, TITLE_CHARS)
        } else {
            String::new()
        };
        let title = if title.is_empty() {
            "New email".to_owned()
        } else {
            title
        };

        let mut lines = Vec::new();
        if settings.show_subject {
            lines.push(if email.subject.is_empty() {
                "(no subject)".to_owned()
            } else {
                text::single_line(&email.subject, SUBJECT_CHARS)
            });
        }
        if settings.show_preview && !email.preview.is_empty() {
            lines.push(text::single_line(&email.preview, PREVIEW_CHARS));
        }
        if lines.is_empty() {
            lines.push(format!("Received in {}", email.project_name));
        }

        Self {
            id: Uuid::now_v7(),
            title,
            body: lines.join("\n"),
            sound: settings.sound_enabled,
            desktop: settings.desktop_enabled,
            email_id: Some(email.id),
            count: 1,
        }
    }

    fn summary(count: u32, projects: &HashSet<String>, settings: NotificationSettings) -> Self {
        let body = match projects.iter().next() {
            Some(name) if projects.len() == 1 => format!("Received in {name}"),
            _ => format!("Received across {} projects", projects.len()),
        };
        Self {
            id: Uuid::now_v7(),
            title: format!("{count} new emails"),
            body,
            sound: settings.sound_enabled,
            desktop: settings.desktop_enabled,
            email_id: None,
            count,
        }
    }
}

/// Rate limiter for notifications: the first message after a quiet period is
/// announced at once; followers within the window are merged.
#[derive(Debug, Default)]
struct Coalescer {
    window_ends: Option<Instant>,
    held: Vec<EmailSummary>,
}

impl Coalescer {
    /// Returns the message if it should be announced immediately.
    fn offer(&mut self, email: EmailSummary, now: Instant) -> Option<EmailSummary> {
        if self.window_ends.is_some_and(|end| now < end) {
            self.held.push(email);
            None
        } else {
            self.window_ends = Some(now + BURST_WINDOW);
            Some(email)
        }
    }

    /// When held messages are due.
    fn deadline(&self) -> Option<Instant> {
        self.window_ends.filter(|_| !self.held.is_empty())
    }

    /// Releases held messages, keeping the window open while mail continues.
    fn flush(&mut self, now: Instant) -> Vec<EmailSummary> {
        self.window_ends = Some(now + BURST_WINDOW);
        std::mem::take(&mut self.held)
    }
}

impl Core {
    /// Publishes a [`Event::Notification`] for incoming mail until the event
    /// bus closes. The engine runs exactly one of these.
    pub fn notification_service(&self) -> impl Future<Output = ()> + Send + 'static {
        // Subscribe now, so mail arriving before the first poll is not missed.
        let mut events = self.events().subscribe();
        let core = self.clone();
        async move {
            let mut coalescer = Coalescer::default();
            loop {
                let deadline = coalescer.deadline();
                tokio::select! {
                    event = events.recv() => match event {
                        Ok(Event::EmailReceived { email }) => {
                            if let Some(email) = coalescer.offer(*email, Instant::now()) {
                                core.announce(vec![email]).await;
                            }
                        }
                        Ok(_) => {}
                        Err(RecvError::Lagged(missed)) => {
                            tracing::warn!(missed, "notification service fell behind");
                        }
                        Err(RecvError::Closed) => return,
                    },
                    () = tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now)),
                        if deadline.is_some() =>
                    {
                        let held = coalescer.flush(Instant::now());
                        core.announce(held).await;
                    }
                }
            }
        }
    }

    /// Publishes a sample notification so users can check their setup.
    pub async fn send_test_notification(&self) -> Result<()> {
        let settings = self.notification_settings().await?;
        let notification = Notification {
            id: Uuid::now_v7(),
            title: "LOC MAIL".to_owned(),
            body: "Notifications are working.".to_owned(),
            sound: settings.sound_enabled,
            desktop: settings.desktop_enabled,
            email_id: None,
            count: 1,
        };
        self.events().publish(Event::Notification { notification });
        Ok(())
    }

    async fn announce(&self, emails: Vec<EmailSummary>) {
        let settings = match self.notification_settings().await {
            Ok(settings) => settings,
            Err(error) => {
                tracing::error!(%error, "cannot read notification settings");
                return;
            }
        };
        let notification = match emails.as_slice() {
            [] => return,
            [email] => Notification::for_email(email, settings),
            many => {
                let projects = many.iter().map(|e| e.project_name.clone()).collect();
                let count = u32::try_from(many.len()).unwrap_or(u32::MAX);
                Notification::summary(count, &projects, settings)
            }
        };
        self.events().publish(Event::Notification { notification });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Timestamp;

    fn email(subject: &str) -> EmailSummary {
        EmailSummary {
            id: Uuid::now_v7(),
            project_id: Uuid::now_v7(),
            project_name: "Shop".into(),
            subject: subject.into(),
            from_name: Some("Ann".into()),
            from_address: "ann@example.com".into(),
            to_summary: String::new(),
            preview: "secret preview".into(),
            received_at: Timestamp::now(),
            size: 1,
            attachment_count: 0,
            is_read: false,
        }
    }

    const ALL: NotificationSettings = NotificationSettings {
        desktop_enabled: true,
        sound_enabled: true,
        show_sender: true,
        show_subject: true,
        show_preview: true,
    };

    #[test]
    fn privacy_settings_control_the_text() {
        let full = Notification::for_email(&email("Hello"), ALL);
        assert_eq!(full.title, "Ann");
        assert_eq!(full.body, "Hello\nsecret preview");

        let private = Notification::for_email(
            &email("Hello"),
            NotificationSettings {
                show_sender: false,
                show_subject: false,
                show_preview: false,
                sound_enabled: false,
                ..ALL
            },
        );
        assert_eq!(private.title, "New email");
        assert_eq!(private.body, "Received in Shop");
        assert!(!private.sound);
        let text = format!("{} {}", private.title, private.body);
        for secret in ["Ann", "ann@", "Hello", "secret"] {
            assert!(!text.contains(secret), "{secret} leaked");
        }
    }

    #[test]
    fn bursts_are_coalesced() {
        let mut coalescer = Coalescer::default();
        let start = Instant::now();
        assert!(coalescer.offer(email("1"), start).is_some());
        assert!(coalescer.deadline().is_none());
        assert!(coalescer.offer(email("2"), start).is_none());
        assert!(coalescer.offer(email("3"), start).is_none());
        assert_eq!(coalescer.deadline(), Some(start + BURST_WINDOW));
        assert_eq!(coalescer.flush(start + BURST_WINDOW).len(), 2);
        // Still inside the renewed window.
        assert!(coalescer.offer(email("4"), start + BURST_WINDOW).is_none());
        coalescer.flush(start + BURST_WINDOW * 2);
        assert!(
            coalescer
                .offer(email("5"), start + BURST_WINDOW * 4)
                .is_some()
        );
    }

    #[test]
    fn summaries_name_the_scope() {
        let one = HashSet::from(["Shop".to_owned()]);
        assert_eq!(Notification::summary(3, &one, ALL).body, "Received in Shop");
        let two = HashSet::from(["Shop".to_owned(), "Blog".to_owned()]);
        let summary = Notification::summary(5, &two, ALL);
        assert_eq!(summary.title, "5 new emails");
        assert_eq!(summary.body, "Received across 2 projects");
        assert_eq!(summary.email_id, None);
    }
}
