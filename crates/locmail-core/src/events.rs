//! In-process publish/subscribe for things interfaces want to react to.
//!
//! The channel is bounded: a subscriber that falls behind loses the oldest
//! events and is told so (`RecvError::Lagged`), after which it should refetch
//! rather than rely on the stream.

use serde::Serialize;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::emails::EmailSummary;
use crate::notifications::Notification;

const CAPACITY: usize = 256;

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    /// A message was accepted over SMTP and durably stored.
    EmailReceived {
        email: Box<EmailSummary>,
    },
    /// Messages were deleted, expired, stripped or marked read. `projectId`
    /// is `null` when several projects may be affected.
    EmailsChanged {
        // Spelled out because the schema generator ignores `rename_all_fields`.
        #[serde(rename = "projectId")]
        project_id: Option<Uuid>,
    },
    /// A project was created, edited or removed, or its credentials rotated.
    ProjectsChanged,
    SettingsChanged,
    /// A user-facing notification, already filtered by the privacy settings.
    Notification {
        notification: Notification,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct EventBus(broadcast::Sender<Event>);

impl Default for EventBus {
    fn default() -> Self {
        Self(broadcast::Sender::new(CAPACITY))
    }
}

impl EventBus {
    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.0.subscribe()
    }

    pub(crate) fn publish(&self, event: Event) {
        // Sending only fails when nobody is listening, which is fine.
        let _ = self.0.send(event);
    }
}
