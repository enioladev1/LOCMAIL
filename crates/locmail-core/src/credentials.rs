//! SMTP credentials: generation, storage format and verification.

use std::fmt;

use locmail_local::random;
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;
use uuid::Uuid;

use crate::Core;
use crate::error::Result;

const USERNAME_ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
const USERNAME_PREFIX: &str = "lm_";
const USERNAME_RANDOM_LENGTH: usize = 20;
/// Letters and digits only, so passwords never need quoting in `.env` files.
const PASSWORD_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const PASSWORD_LENGTH: usize = 32;
/// Longer inputs cannot match a generated credential.
const MAX_INPUT_LENGTH: usize = 256;

/// A freshly generated credential, before it is stored.
#[derive(Clone)]
pub(crate) struct NewCredential {
    pub(crate) id: Uuid,
    pub(crate) username: String,
    pub(crate) password: String,
}

impl NewCredential {
    pub(crate) fn generate() -> Result<Self> {
        Ok(Self {
            id: Uuid::now_v7(),
            username: format!(
                "{USERNAME_PREFIX}{}",
                random::string(USERNAME_ALPHABET, USERNAME_RANDOM_LENGTH)?
            ),
            password: random::string(PASSWORD_ALPHABET, PASSWORD_LENGTH)?,
        })
    }

    pub(crate) fn password_hash(&self) -> [u8; 32] {
        hash_password(&self.password)
    }
}

impl fmt::Debug for NewCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NewCredential")
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish_non_exhaustive()
    }
}

/// The identity established by a successful SMTP `AUTH`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmtpIdentity {
    pub project_id: Uuid,
    pub credential_id: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpAuthOutcome {
    Accepted(SmtpIdentity),
    /// Unknown username or wrong password; deliberately indistinguishable.
    Invalid,
    /// The credential is correct but the project has SMTP access switched off.
    Disabled,
}

pub(crate) fn hash_password(password: &str) -> [u8; 32] {
    Sha256::digest(password.as_bytes()).into()
}

impl Core {
    /// Verifies an SMTP username and password.
    ///
    /// The comparison is constant-time, and an unknown username performs the
    /// same work as a wrong password.
    pub async fn authenticate_smtp(
        &self,
        username: &str,
        password: &str,
    ) -> Result<SmtpAuthOutcome> {
        if username.len() > MAX_INPUT_LENGTH || password.len() > MAX_INPUT_LENGTH {
            return Ok(SmtpAuthOutcome::Invalid);
        }
        let row: Option<(Uuid, Uuid, Vec<u8>, bool)> = sqlx::query_as(
            "SELECT c.id, c.project_id, c.password_hash, s.smtp_enabled \
             FROM smtp_credentials c \
             JOIN project_settings s ON s.project_id = c.project_id \
             WHERE c.username = ?1",
        )
        .bind(username)
        .fetch_optional(self.db().reader())
        .await?;

        let candidate = hash_password(password);
        let stored = row
            .as_ref()
            .map_or(&[0_u8; 32][..], |(_, _, hash, _)| hash.as_slice());
        let matches = bool::from(candidate.as_slice().ct_eq(stored));

        Ok(match row {
            Some((credential_id, project_id, _, enabled)) if matches => {
                if enabled {
                    SmtpAuthOutcome::Accepted(SmtpIdentity {
                        project_id,
                        credential_id,
                    })
                } else {
                    SmtpAuthOutcome::Disabled
                }
            }
            _ => SmtpAuthOutcome::Invalid,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_credentials_are_long_random_and_redacted() {
        let first = NewCredential::generate().unwrap();
        let second = NewCredential::generate().unwrap();
        assert!(first.username.starts_with("lm_"));
        assert_eq!(first.username.len(), 23);
        assert_eq!(first.password.len(), 32);
        assert_ne!(first.username, second.username);
        assert_ne!(first.password, second.password);
        assert!(!format!("{first:?}").contains(&first.password));
    }
}
