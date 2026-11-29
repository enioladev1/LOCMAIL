//! Structured logging. Message contents and credentials are never logged.

use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal as _};
use std::path::Path;
use std::sync::Mutex;

use tracing_subscriber::EnvFilter;

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

pub(crate) fn init(level: &str, file: Option<&Path>) -> anyhow::Result<()> {
    // Library crates are quiet unless asked for.
    let filter = if level.contains('=') || level.contains(',') {
        EnvFilter::try_new(level)?
    } else {
        EnvFilter::try_new(format!(
            "warn,locmail_engine={level},locmail_core={level},locmail_smtp={level},locmail_http={level}"
        ))?
    };
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    let result = match file {
        Some(path) => builder
            .with_ansi(false)
            .with_writer(Mutex::new(open(path)?))
            .try_init(),
        None => builder
            .with_ansi(io::stderr().is_terminal())
            .with_writer(io::stderr)
            .try_init(),
    };
    result.map_err(|error| anyhow::anyhow!("cannot initialise logging: {error}"))
}

/// Opens the log, keeping one previous file once it grows large.
fn open(path: &Path) -> io::Result<File> {
    if fs::metadata(path).is_ok_and(|metadata| metadata.len() > MAX_LOG_BYTES) {
        fs::rename(path, path.with_extension("log.old"))?;
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut options = OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)
}
