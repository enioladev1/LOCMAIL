//! Engine configuration: defaults, then `config.toml` in the data directory,
//! then environment variables and command-line flags.

use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

const DEFAULT_SMTP_PORT: u16 = 1025;
const DEFAULT_HTTP_PORT: u16 = 8025;
const DEFAULT_MESSAGE_MB: usize = 25;
const MAX_MESSAGE_MB: usize = 100;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid configuration in {path}: {message}")]
    Parse { path: PathBuf, message: String },
    #[error(
        "refusing to listen on {0}, which other machines can reach. SMTP is unencrypted; if this \
         is intentional pass --allow-remote or set network.allow_remote = true"
    )]
    RemoteNotAllowed(IpAddr),
    #[error(
        "refusing to serve the dashboard on {0}. It has no sign-in, so it only listens on this \
         computer; use loopback addresses in http.bind"
    )]
    DashboardMustBeLocal(IpAddr),
    #[error("{0}")]
    Invalid(String),
}

/// Values given on the command line or through the environment.
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    pub smtp_bind: Option<Vec<IpAddr>>,
    pub smtp_port: Option<u16>,
    pub http_port: Option<u16>,
    pub allow_remote: bool,
    pub log_level: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub smtp_bind: Vec<IpAddr>,
    pub smtp_port: u16,
    pub max_message_bytes: usize,
    pub max_smtp_connections: usize,
    pub http_bind: Vec<IpAddr>,
    pub http_port: u16,
    pub allowed_hosts: Vec<String>,
    pub allowed_origins: Vec<String>,
    pub maintenance_interval: Duration,
    /// Whether the engine shows operating-system notifications itself.
    pub native_notifications: bool,
    pub log_level: String,
}

impl Default for Config {
    fn default() -> Self {
        // Both loopback families: `localhost` may resolve to either, and
        // holding both stops another process from answering on one of them.
        let loopback = vec![
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
        ];
        Self {
            smtp_bind: loopback.clone(),
            smtp_port: DEFAULT_SMTP_PORT,
            max_message_bytes: DEFAULT_MESSAGE_MB * 1024 * 1024,
            max_smtp_connections: 128,
            http_bind: loopback,
            http_port: DEFAULT_HTTP_PORT,
            allowed_hosts: Vec::new(),
            allowed_origins: Vec::new(),
            maintenance_interval: Duration::from_secs(15 * 60),
            native_notifications: true,
            log_level: "info".to_owned(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct FileConfig {
    smtp: SmtpSection,
    http: HttpSection,
    network: NetworkSection,
    maintenance: MaintenanceSection,
    notifications: NotificationsSection,
    log: LogSection,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct SmtpSection {
    bind: Option<Vec<IpAddr>>,
    port: Option<u16>,
    max_message_size_mb: Option<usize>,
    max_connections: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct HttpSection {
    bind: Option<Vec<IpAddr>>,
    port: Option<u16>,
    allowed_hosts: Vec<String>,
    allowed_origins: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct NetworkSection {
    allow_remote: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct MaintenanceSection {
    interval_minutes: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct NotificationsSection {
    native: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LogSection {
    level: Option<String>,
}

impl Config {
    pub fn load(path: &Path, overrides: &Overrides) -> Result<Self, ConfigError> {
        let file = match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).map_err(|error| ConfigError::Parse {
                path: path.to_owned(),
                message: error.to_string(),
            })?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => FileConfig::default(),
            Err(source) => {
                return Err(ConfigError::Read {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        Self::merge(file, overrides)
    }

    fn merge(file: FileConfig, overrides: &Overrides) -> Result<Self, ConfigError> {
        let defaults = Self::default();
        let message_mb = file.smtp.max_message_size_mb.unwrap_or(DEFAULT_MESSAGE_MB);
        if !(1..=MAX_MESSAGE_MB).contains(&message_mb) {
            return Err(ConfigError::Invalid(format!(
                "smtp.max_message_size_mb must be between 1 and {MAX_MESSAGE_MB}"
            )));
        }
        let interval = file.maintenance.interval_minutes.unwrap_or(15);
        if !(1..=24 * 60).contains(&interval) {
            return Err(ConfigError::Invalid(
                "maintenance.interval_minutes must be between 1 and 1440".to_owned(),
            ));
        }
        let config = Self {
            smtp_bind: overrides
                .smtp_bind
                .clone()
                .or(file.smtp.bind)
                .unwrap_or(defaults.smtp_bind),
            smtp_port: overrides
                .smtp_port
                .or(file.smtp.port)
                .unwrap_or(defaults.smtp_port),
            max_message_bytes: message_mb * 1024 * 1024,
            max_smtp_connections: file
                .smtp
                .max_connections
                .unwrap_or(defaults.max_smtp_connections)
                .clamp(1, 10_000),
            http_bind: file.http.bind.unwrap_or(defaults.http_bind),
            http_port: overrides
                .http_port
                .or(file.http.port)
                .unwrap_or(defaults.http_port),
            allowed_hosts: file.http.allowed_hosts,
            allowed_origins: file.http.allowed_origins,
            maintenance_interval: Duration::from_secs(interval * 60),
            native_notifications: file.notifications.native.unwrap_or(true),
            log_level: overrides
                .log_level
                .clone()
                .or(file.log.level)
                .unwrap_or(defaults.log_level),
        };
        if config.smtp_bind.is_empty() || config.http_bind.is_empty() {
            return Err(ConfigError::Invalid(
                "at least one bind address is required".to_owned(),
            ));
        }
        if let Some(exposed) = config.http_bind.iter().find(|a| !a.is_loopback()) {
            return Err(ConfigError::DashboardMustBeLocal(*exposed));
        }
        if !(overrides.allow_remote || file.network.allow_remote)
            && let Some(exposed) = config.smtp_bind.iter().find(|a| !a.is_loopback())
        {
            return Err(ConfigError::RemoteNotAllowed(*exposed));
        }
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(toml: &str, overrides: &Overrides) -> Result<Config, ConfigError> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, toml).unwrap();
        Config::load(&path, overrides)
    }

    #[test]
    fn defaults_listen_on_loopback_only() {
        let config =
            Config::load(Path::new("/nonexistent/config.toml"), &Overrides::default()).unwrap();
        assert_eq!(config, Config::default());
        assert!(config.smtp_bind.iter().all(IpAddr::is_loopback));
        assert!(config.http_bind.iter().all(IpAddr::is_loopback));
        assert_eq!((config.smtp_port, config.http_port), (1025, 8025));
    }

    #[test]
    fn flags_override_the_file() {
        let overrides = Overrides {
            smtp_port: Some(2000),
            ..Overrides::default()
        };
        let config = load("[smtp]\nport = 1111\n[http]\nport = 2222\n", &overrides).unwrap();
        assert_eq!((config.smtp_port, config.http_port), (2000, 2222));
    }

    #[test]
    fn remote_listening_requires_explicit_consent() {
        let file = "[smtp]\nbind = [\"0.0.0.0\"]\n";
        assert!(matches!(
            load(file, &Overrides::default()),
            Err(ConfigError::RemoteNotAllowed(_))
        ));
        assert!(
            load(
                &format!("{file}[network]\nallow_remote = true\n"),
                &Overrides::default()
            )
            .is_ok()
        );
        let flag = Overrides {
            allow_remote: true,
            smtp_bind: Some(vec!["0.0.0.0".parse().unwrap()]),
            ..Overrides::default()
        };
        assert!(load("", &flag).is_ok());
    }

    #[test]
    fn the_dashboard_never_listens_beyond_this_computer() {
        let file = "[network]\nallow_remote = true\n[http]\nbind = [\"127.0.0.1\", \"0.0.0.0\"]\n";
        let consent = Overrides {
            allow_remote: true,
            ..Overrides::default()
        };
        assert!(matches!(
            load(file, &consent),
            Err(ConfigError::DashboardMustBeLocal(_))
        ));
    }

    #[test]
    fn mistakes_are_reported_rather_than_ignored() {
        for file in [
            "[smtp]\nprot = 1\n",
            "[smtp]\nport = 70000\n",
            "[smtp]\nbind = []\n",
            "[smtp]\nmax_message_size_mb = 0\n",
            "[maintenance]\ninterval_minutes = 0\n",
            "not toml",
        ] {
            assert!(load(file, &Overrides::default()).is_err(), "{file}");
        }
    }
}
