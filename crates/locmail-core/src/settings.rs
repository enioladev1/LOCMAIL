//! Application-wide and notification settings.

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::Core;
use crate::error::Result;
use crate::events::Event;
use crate::types::{Retention, Timestamp};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneralSettings {
    /// Applies to every project without its own retention period.
    pub retention_days: Retention,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NotificationSettings {
    pub desktop_enabled: bool,
    pub sound_enabled: bool,
    pub show_sender: bool,
    pub show_subject: bool,
    /// Include the beginning of the message body.
    pub show_preview: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub general: GeneralSettings,
    pub notifications: NotificationSettings,
}

impl Core {
    pub async fn settings(&self) -> Result<Settings> {
        let general = sqlx::query_as("SELECT retention_days FROM application_settings")
            .fetch_one(self.db().reader())
            .await?;
        Ok(Settings {
            general,
            notifications: self.notification_settings().await?,
        })
    }

    pub async fn notification_settings(&self) -> Result<NotificationSettings> {
        Ok(sqlx::query_as(
            "SELECT desktop_enabled, sound_enabled, show_sender, show_subject, show_preview \
             FROM notification_settings",
        )
        .fetch_one(self.db().reader())
        .await?)
    }

    pub async fn update_settings(&self, settings: Settings) -> Result<Settings> {
        let now = Timestamp::now();
        let mut tx = self.db().begin().await?;
        sqlx::query("UPDATE application_settings SET retention_days = ?1, updated_at = ?2")
            .bind(settings.general.retention_days)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        let notifications = settings.notifications;
        sqlx::query(
            "UPDATE notification_settings SET desktop_enabled = ?1, sound_enabled = ?2, \
             show_sender = ?3, show_subject = ?4, show_preview = ?5, updated_at = ?6",
        )
        .bind(notifications.desktop_enabled)
        .bind(notifications.sound_enabled)
        .bind(notifications.show_sender)
        .bind(notifications.show_subject)
        .bind(notifications.show_preview)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.events().publish(Event::SettingsChanged);
        self.settings().await
    }
}
