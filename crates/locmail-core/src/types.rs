//! Small value types shared across the engine.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const MILLIS_PER_DAY: i64 = 86_400_000;

/// A UTC instant with millisecond precision. Stored as an integer and
/// serialised as RFC 3339.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, sqlx::Type)]
#[sqlx(transparent)]
pub struct Timestamp(i64);

impl Timestamp {
    pub fn now() -> Self {
        let nanos = OffsetDateTime::now_utc().unix_timestamp_nanos();
        Self(i64::try_from(nanos / 1_000_000).unwrap_or(i64::MAX))
    }

    pub const fn from_millis(millis: i64) -> Self {
        Self(millis)
    }

    pub const fn millis(self) -> i64 {
        self.0
    }

    #[must_use]
    pub const fn plus_millis(self, millis: i64) -> Self {
        Self(self.0.saturating_add(millis))
    }

    #[must_use]
    pub const fn plus_days(self, days: i64) -> Self {
        self.plus_millis(days.saturating_mul(MILLIS_PER_DAY))
    }

    pub fn to_rfc3339(self) -> String {
        OffsetDateTime::from_unix_timestamp_nanos(i128::from(self.0) * 1_000_000)
            .ok()
            .and_then(|value| value.format(&Rfc3339).ok())
            .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_owned())
    }

    pub fn parse_rfc3339(value: &str) -> Option<Self> {
        let parsed = OffsetDateTime::parse(value, &Rfc3339).ok()?;
        i64::try_from(parsed.unix_timestamp_nanos() / 1_000_000)
            .ok()
            .map(Self)
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_rfc3339())
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse_rfc3339(&value)
            .ok_or_else(|| serde::de::Error::custom("expected an RFC 3339 timestamp"))
    }
}

impl utoipa::PartialSchema for Timestamp {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        utoipa::openapi::ObjectBuilder::new()
            .schema_type(utoipa::openapi::schema::Type::String)
            .format(Some(utoipa::openapi::SchemaFormat::KnownFormat(
                utoipa::openapi::KnownFormat::DateTime,
            )))
            .into()
    }
}

impl utoipa::ToSchema for Timestamp {}

/// A value that the owner may see but that must never end up in a log.
#[derive(Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct Secret(String);

impl Secret {
    pub(crate) fn new(value: String) -> Self {
        Self(value)
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Secret(<redacted>)")
    }
}

/// How long messages are kept, in days. `0` means they never expire.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type, utoipa::ToSchema,
)]
#[serde(try_from = "u16", into = "u16")]
#[sqlx(transparent)]
#[schema(value_type = u16, description = "Days to keep messages: 0 (never expire), 1, 3, 7, 14 or 30")]
pub struct Retention(i64);

impl Retention {
    pub const NEVER: Self = Self(0);
    pub const DEFAULT: Self = Self(7);
    pub const ALLOWED_DAYS: [u16; 6] = [0, 1, 3, 7, 14, 30];

    /// Days to keep messages, or `None` when they never expire.
    pub fn days(self) -> Option<i64> {
        (self.0 > 0).then_some(self.0)
    }
}

impl TryFrom<u16> for Retention {
    type Error = String;

    fn try_from(days: u16) -> Result<Self, Self::Error> {
        if Self::ALLOWED_DAYS.contains(&days) {
            Ok(Self(i64::from(days)))
        } else {
            Err(format!(
                "retention must be one of {:?} days (0 = never)",
                Self::ALLOWED_DAYS
            ))
        }
    }
}

impl From<Retention> for u16 {
    fn from(value: Retention) -> Self {
        // Only values from `ALLOWED_DAYS` can be constructed or stored.
        u16::try_from(value.0).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_round_trip_through_rfc3339() {
        let value = Timestamp::from_millis(1_764_000_000_123);
        let text = value.to_rfc3339();
        assert_eq!(Timestamp::parse_rfc3339(&text), Some(value));
    }

    #[test]
    fn retention_accepts_only_supported_values() {
        assert!(Retention::try_from(7).is_ok());
        assert!(Retention::try_from(2).is_err());
        assert_eq!(Retention::NEVER.days(), None);
        assert_eq!(Retention::DEFAULT.days(), Some(7));
    }
}
