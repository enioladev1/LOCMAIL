//! The credential local programs use to control the engine.
//!
//! The dashboard has no sign-in, but stopping the engine and claiming its
//! notifications are reserved for programs that can read this owner-only file,
//! that is, programs run by the same operating-system user. The key also lets a
//! client check that the process on the port really is the engine. It is never
//! stored in the database or written to logs.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;

use crate::{fsutil, random};

const PREFIX: &str = "lmc_";
const PROOF_CONTEXT: &[u8] = b"locmail-engine-identity-v1";

#[derive(Debug, thiserror::Error)]
pub enum ControlKeyError {
    #[error("control key file error: {0}")]
    Io(#[from] io::Error),
    #[error("the control key file is malformed; delete it and restart the engine")]
    Malformed,
    #[error(transparent)]
    Random(#[from] random::RandomError),
}

/// A secret that is redacted from `Debug` output.
#[derive(Clone)]
pub struct ControlKey(String);

impl ControlKey {
    pub fn generate() -> Result<Self, ControlKeyError> {
        Ok(Self(format!("{PREFIX}{}", random::token()?)))
    }

    pub fn parse(value: &str) -> Result<Self, ControlKeyError> {
        let value = value.trim();
        let valid = value.strip_prefix(PREFIX).is_some_and(|body| {
            body.len() == 43
                && body
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
        if valid {
            Ok(Self(value.to_owned()))
        } else {
            Err(ControlKeyError::Malformed)
        }
    }

    pub fn load(path: &Path) -> Result<Self, ControlKeyError> {
        Self::parse(&fs::read_to_string(path)?)
    }

    /// Loads the key, creating one on first use. Callers must hold the
    /// instance lock so that two processes cannot race to create it.
    pub fn load_or_create(path: &Path) -> Result<Self, ControlKeyError> {
        match Self::load(path) {
            Ok(key) => {
                fsutil::restrict(path, 0o600)?;
                Ok(key)
            }
            Err(ControlKeyError::Io(error)) if error.kind() == io::ErrorKind::NotFound => {
                let key = Self::generate()?;
                key.store(path)?;
                Ok(key)
            }
            Err(error) => Err(error),
        }
    }

    pub fn store(&self, path: &Path) -> Result<(), ControlKeyError> {
        fsutil::write_private(path, format!("{}\n", self.0).as_bytes())?;
        Ok(())
    }

    /// The secret itself. Only expose this to the owning user.
    pub fn reveal(&self) -> &str {
        &self.0
    }

    /// Constant-time check of a candidate supplied by a client. Both sides are
    /// hashed first so that timing does not depend on the candidate's length.
    pub fn matches(&self, candidate: &str) -> bool {
        let expected = Sha256::digest(self.0.as_bytes());
        let actual = Sha256::digest(candidate.trim().as_bytes());
        bool::from(expected.as_slice().ct_eq(actual.as_slice()))
    }

    /// Proof that the holder knows the key, bound to a caller-chosen nonce.
    /// Lets a client authenticate the engine *before* sending it any secret.
    pub fn identity_proof(&self, nonce: &str) -> String {
        URL_SAFE_NO_PAD.encode(self.proof_mac(nonce).finalize().into_bytes())
    }

    pub fn verify_identity_proof(&self, nonce: &str, proof: &str) -> bool {
        URL_SAFE_NO_PAD
            .decode(proof)
            .is_ok_and(|bytes| self.proof_mac(nonce).verify_slice(&bytes).is_ok())
    }

    fn proof_mac(&self, nonce: &str) -> Hmac<Sha256> {
        // HMAC accepts keys of any length, so construction cannot fail.
        #[allow(clippy::expect_used)]
        let mut mac =
            Hmac::<Sha256>::new_from_slice(self.0.as_bytes()).expect("HMAC accepts any key length");
        mac.update(PROOF_CONTEXT);
        mac.update(&[0]);
        mac.update(nonce.as_bytes());
        mac
    }
}

impl fmt::Debug for ControlKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ControlKey(<redacted>)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_keys_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control-key");
        let first = ControlKey::load_or_create(&path).unwrap();
        let second = ControlKey::load_or_create(&path).unwrap();
        assert_eq!(first.reveal(), second.reveal());
        assert!(first.matches(second.reveal()));
        assert!(first.matches(&format!("  {}\n", first.reveal())));
    }

    #[test]
    fn rejects_wrong_and_malformed_keys() {
        let key = ControlKey::generate().unwrap();
        let other = ControlKey::generate().unwrap();
        assert!(!key.matches(other.reveal()));
        assert!(!key.matches(""));
        assert!(ControlKey::parse("lmk_short").is_err());
        assert!(ControlKey::parse(&"a".repeat(47)).is_err());
    }

    #[test]
    fn corrupt_file_is_not_silently_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control-key");
        std::fs::write(&path, "garbage").unwrap();
        assert!(matches!(
            ControlKey::load_or_create(&path),
            Err(ControlKeyError::Malformed)
        ));
    }

    #[test]
    fn identity_proof_is_bound_to_key_and_nonce() {
        let key = ControlKey::generate().unwrap();
        let proof = key.identity_proof("nonce");
        assert!(key.verify_identity_proof("nonce", &proof));
        assert!(!key.verify_identity_proof("other", &proof));
        assert!(
            !ControlKey::generate()
                .unwrap()
                .verify_identity_proof("nonce", &proof)
        );
    }

    #[test]
    fn debug_never_leaks_the_secret() {
        let key = ControlKey::generate().unwrap();
        assert!(!format!("{key:?}").contains(key.reveal()));
    }
}
