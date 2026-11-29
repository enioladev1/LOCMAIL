//! Single-instance enforcement.
//!
//! The engine holds an exclusive advisory lock for as long as it runs. The
//! operating system releases it when the process exits for any reason, so a
//! crash never leaves a stale lock behind (unlike PID files).

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;

/// A client probing for a running engine holds the lock for an instant, so a
/// starting engine retries briefly before concluding that another one exists.
const ACQUIRE_ATTEMPTS: u32 = 10;
const RETRY_DELAY: Duration = Duration::from_millis(50);

#[derive(Debug, thiserror::Error)]
pub enum LockError {
    #[error("another LOC MAIL engine is already using this data directory")]
    AlreadyRunning,
    #[error("cannot lock the data directory: {0}")]
    Io(#[from] io::Error),
}

/// Exclusive ownership of a data directory; released on drop.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

impl InstanceLock {
    pub fn acquire(path: &Path) -> Result<Self, LockError> {
        let file = open(path)?;
        for attempt in 1..=ACQUIRE_ATTEMPTS {
            match file.try_lock() {
                Ok(()) => return Ok(Self { _file: file }),
                Err(TryLockError::WouldBlock) if attempt < ACQUIRE_ATTEMPTS => {
                    thread::sleep(RETRY_DELAY);
                }
                Err(TryLockError::WouldBlock) => break,
                Err(TryLockError::Error(error)) => return Err(error.into()),
            }
        }
        Err(LockError::AlreadyRunning)
    }
}

/// Reports whether some process currently holds the engine lock.
pub fn is_locked(path: &Path) -> io::Result<bool> {
    if !path.try_exists()? {
        return Ok(false);
    }
    let file = open(path)?;
    match file.try_lock() {
        Ok(()) => {
            file.unlock()?;
            Ok(false)
        }
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_instance_is_rejected_until_the_first_exits() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("engine.lock");
        assert!(!is_locked(&path).unwrap());
        let first = InstanceLock::acquire(&path).unwrap();
        assert!(is_locked(&path).unwrap());
        assert!(matches!(
            InstanceLock::acquire(&path),
            Err(LockError::AlreadyRunning)
        ));
        drop(first);
        assert!(!is_locked(&path).unwrap());
        InstanceLock::acquire(&path).unwrap();
    }
}
