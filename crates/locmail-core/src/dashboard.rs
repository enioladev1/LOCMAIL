//! Aggregates for the dashboard overview.

use serde::Serialize;
use sqlx::{FromRow, QueryBuilder, Sqlite};

use crate::Core;
use crate::emails::{EmailSummary, SUMMARY_COLUMNS};
use crate::error::Result;
use crate::storage::stats::StorageReport;
use crate::types::Timestamp;

const RECENT_EMAILS: i64 = 8;
const MAX_ACTIVITY_DAYS: i64 = 90;

/// Messages received during one UTC hour. Clients group these into local days.
#[derive(Debug, Clone, Serialize, FromRow, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActivityPoint {
    pub hour_start: Timestamp,
    pub count: i64,
    pub bytes: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    /// All messages ever received by the current projects, including expired ones.
    pub total_received: i64,
    pub unread_count: i64,
    pub project_count: i64,
    pub storage: StorageReport,
    pub activity: Vec<ActivityPoint>,
    pub recent: Vec<EmailSummary>,
}

impl Core {
    pub async fn overview(&self, activity_days: i64) -> Result<Overview> {
        let days = activity_days.clamp(1, MAX_ACTIVITY_DAYS);
        let (total_received, unread_count, project_count): (i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT COALESCE(SUM(received_count), 0) FROM activity_hourly), \
             (SELECT COUNT(*) FROM emails WHERE is_read = 0), \
             (SELECT COUNT(*) FROM projects)",
        )
        .fetch_one(self.db().reader())
        .await?;
        let activity = sqlx::query_as(
            "SELECT hour_start, SUM(received_count) AS count, SUM(received_bytes) AS bytes \
             FROM activity_hourly WHERE hour_start >= ?1 \
             GROUP BY hour_start ORDER BY hour_start",
        )
        .bind(Timestamp::now().plus_days(-days))
        .fetch_all(self.db().reader())
        .await?;
        let mut recent = QueryBuilder::<Sqlite>::new(SUMMARY_COLUMNS);
        recent
            .push(" ORDER BY e.received_at DESC, e.id DESC LIMIT ")
            .push_bind(RECENT_EMAILS);
        let recent = recent
            .build_query_as()
            .fetch_all(self.db().reader())
            .await?;

        Ok(Overview {
            total_received,
            unread_count,
            project_count,
            storage: self.storage_report().await?,
            activity,
            recent,
        })
    }
}
