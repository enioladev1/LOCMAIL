//! Encryption of values that must be shown again, currently SMTP passwords.
//!
//! The key lives in its own owner-only file, apart from the database, so that a
//! copy of the database (a backup, an attachment to a bug report) does not
//! reveal them. It cannot protect against someone who can read the whole data
//! directory.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use chacha20poly1305::aead::{Aead as _, Payload};
use chacha20poly1305::{KeyInit as _, XChaCha20Poly1305, XNonce};
use locmail_local::{fsutil, random};
use uuid::Uuid;

use crate::error::{CoreError, Result};

const KEY_BYTES: usize = 32;
/// Long enough that random nonces never repeat in practice.
const NONCE_BYTES: usize = 24;

pub(crate) struct Vault(XChaCha20Poly1305);

impl fmt::Debug for Vault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Vault(<key redacted>)")
    }
}

impl Vault {
    /// Loads the key at `path`, creating it on first use. The caller must hold
    /// the instance lock so that two processes cannot race to create it.
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let key = match fs::read(path) {
            Ok(key) => {
                fsutil::restrict(path, 0o600)?;
                key
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let key = random::bytes::<KEY_BYTES>()?.to_vec();
                fsutil::write_private(path, &key)?;
                key
            }
            Err(error) => return Err(error.into()),
        };
        XChaCha20Poly1305::new_from_slice(&key)
            .map(Self)
            .map_err(|_| {
                CoreError::internal(format_args!(
                    "{} is not a valid key; delete it and rotate the SMTP credentials",
                    path.display()
                ))
            })
    }

    /// Encrypts `secret` so that it can only be read back for the same
    /// `context`, which stops a ciphertext being moved to another record.
    pub(crate) fn seal(&self, context: Uuid, secret: &str) -> Result<Vec<u8>> {
        let nonce = random::bytes::<NONCE_BYTES>()?;
        let ciphertext = self
            .0
            .encrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: secret.as_bytes(),
                    aad: context.as_bytes(),
                },
            )
            .map_err(|_| CoreError::internal("encryption failed"))?;
        Ok([nonce.as_slice(), &ciphertext].concat())
    }

    /// Returns `None` if the value was altered, belongs to another context, or
    /// was sealed with a different key.
    pub(crate) fn unseal(&self, context: Uuid, sealed: &[u8]) -> Option<String> {
        let (nonce, ciphertext) = sealed.split_at_checked(NONCE_BYTES)?;
        let nonce = <[u8; NONCE_BYTES]>::try_from(nonce).ok()?;
        let plaintext = self
            .0
            .decrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: ciphertext,
                    aad: context.as_bytes(),
                },
            )
            .ok()?;
        String::from_utf8(plaintext).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_and_unseals_with_a_persistent_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets.key");
        let context = Uuid::now_v7();
        let sealed = Vault::open(&path)
            .unwrap()
            .seal(context, "pässword")
            .unwrap();
        assert!(!sealed.windows(8).any(|w| w == &"pässword".as_bytes()[..8]));
        let reopened = Vault::open(&path).unwrap();
        assert_eq!(
            reopened.unseal(context, &sealed).as_deref(),
            Some("pässword")
        );
        // Fresh nonces give different ciphertexts for the same input.
        assert_ne!(reopened.seal(context, "pässword").unwrap(), sealed);
    }

    #[test]
    fn rejects_other_contexts_keys_and_tampering() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(&dir.path().join("a.key")).unwrap();
        let other = Vault::open(&dir.path().join("b.key")).unwrap();
        let context = Uuid::now_v7();
        let mut sealed = vault.seal(context, "secret").unwrap();
        assert_eq!(vault.unseal(Uuid::now_v7(), &sealed), None);
        assert_eq!(other.unseal(context, &sealed), None);
        assert_eq!(vault.unseal(context, &sealed[..10]), None);
        *sealed.last_mut().unwrap() ^= 1;
        assert_eq!(vault.unseal(context, &sealed), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_key_file_is_private_and_a_damaged_one_is_reported() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets.key");
        Vault::open(&path).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        fs::write(&path, b"short").unwrap();
        assert!(Vault::open(&path).is_err());
    }
}
