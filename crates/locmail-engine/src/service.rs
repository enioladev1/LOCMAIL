//! Registration of the engine as a per-user background service.
//!
//! A per-user service (rather than a system daemon) runs with no extra
//! privileges, keeps its data in the user's profile and can show notifications.
//!
//! | Platform | Mechanism                                  |
//! |----------|--------------------------------------------|
//! | macOS    | launchd agent in `~/Library/LaunchAgents`  |
//! | Linux    | systemd user unit                          |
//! | Windows  | Task Scheduler task triggered at sign-in   |

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, bail};
use locmail_local::DataDir;

/// What the service manager should run.
pub(crate) struct ServiceSpec {
    /// The `locmail` executable.
    pub(crate) executable: PathBuf,
    pub(crate) data_dir: DataDir,
}

impl ServiceSpec {
    fn arguments(&self) -> Result<Vec<String>> {
        let text = |path: &Path| {
            let value = path
                .to_str()
                .with_context(|| format!("path is not valid UTF-8: {}", path.display()))?;
            // Line breaks could inject directives into service definitions.
            if value.chars().any(char::is_control) {
                bail!("path contains control characters");
            }
            Ok(value.to_owned())
        };
        Ok(vec![
            "serve".to_owned(),
            "--managed-by".to_owned(),
            "service".to_owned(),
            "--data-dir".to_owned(),
            text(self.data_dir.root())?,
            "--log-file".to_owned(),
            text(&self.data_dir.logs_dir().join("engine.log"))?,
        ])
    }
}

fn run(program: &str, arguments: &[&str]) -> Result<()> {
    let output = Command::new(program)
        .args(arguments)
        .output()
        .with_context(|| format!("cannot run {program}"))?;
    if !output.status.success() {
        bail!(
            "{program} {} failed: {}",
            arguments.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn home() -> Result<PathBuf> {
    std::env::home_dir().context("cannot determine the home directory")
}

#[cfg(any(target_os = "macos", test))]
mod launchd {
    pub(super) const LABEL: &str = "dev.locmail.engine";

    pub(super) fn escape(value: &str) -> String {
        value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    pub(super) fn plist(executable: &str, arguments: &[String]) -> String {
        let items: String = std::iter::once(executable)
            .chain(arguments.iter().map(String::as_str))
            .map(|argument| format!("        <string>{}</string>\n", escape(argument)))
            .collect();
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LABEL}</string>
    <key>ProgramArguments</key>
    <array>
{items}    </array>
    <key>RunAtLoad</key>
    <true/>
    <!-- Restart after a crash, but stay stopped after a clean exit. -->
    <key>KeepAlive</key>
    <dict>
        <key>SuccessfulExit</key>
        <false/>
    </dict>
    <key>ProcessType</key>
    <string>Interactive</string>
    <key>Umask</key>
    <integer>63</integer>
</dict>
</plist>
"#
        )
    }

    #[cfg(target_os = "macos")]
    pub(super) fn domain() -> anyhow::Result<String> {
        use anyhow::Context as _;

        let output = std::process::Command::new("/usr/bin/id")
            .arg("-u")
            .output()
            .context("cannot determine the user id")?;
        let uid = String::from_utf8(output.stdout)?.trim().to_owned();
        uid.parse::<u32>().context("unexpected output from id")?;
        Ok(format!("gui/{uid}"))
    }
}

#[cfg(any(target_os = "linux", test))]
mod systemd {
    #[cfg(target_os = "linux")]
    pub(super) const UNIT: &str = "locmail.service";

    /// Quotes one argument of an `ExecStart=` line.
    pub(super) fn quote(value: &str) -> String {
        let escaped = value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
            .replace('$', "$$");
        format!("\"{escaped}\"")
    }

    pub(super) fn unit(executable: &str, arguments: &[String]) -> String {
        let command = std::iter::once(executable)
            .chain(arguments.iter().map(String::as_str))
            .map(quote)
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "[Unit]\n\
             Description=LOC MAIL email capture engine\n\
             \n\
             [Service]\n\
             Type=simple\n\
             ExecStart={command}\n\
             Restart=on-failure\n\
             RestartSec=5\n\
             UMask=0077\n\
             NoNewPrivileges=yes\n\
             \n\
             [Install]\n\
             WantedBy=default.target\n"
        )
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::fs;

    fn definition() -> Result<PathBuf> {
        Ok(home()?
            .join("Library/LaunchAgents")
            .join(format!("{}.plist", launchd::LABEL)))
    }

    fn target() -> Result<String> {
        Ok(format!("{}/{}", launchd::domain()?, launchd::LABEL))
    }

    fn loaded() -> Result<bool> {
        Ok(Command::new("/bin/launchctl")
            .args(["print", &target()?])
            .output()
            .context("cannot run launchctl")?
            .status
            .success())
    }

    pub(crate) fn install(spec: &ServiceSpec) -> Result<()> {
        let path = definition()?;
        let executable = spec
            .executable
            .to_str()
            .context("executable path is not valid UTF-8")?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        if loaded()? {
            run("/bin/launchctl", &["bootout", &target()?])?;
        }
        fs::write(&path, launchd::plist(executable, &spec.arguments()?))?;
        Ok(())
    }

    pub(crate) fn start() -> Result<()> {
        let path = definition()?;
        if !path.is_file() {
            bail!("the service is not installed; run `locmail service install`");
        }
        if loaded()? {
            run("/bin/launchctl", &["kickstart", &target()?])
        } else {
            let path = path.to_str().context("path is not valid UTF-8")?;
            run("/bin/launchctl", &["bootstrap", &launchd::domain()?, path])
        }
    }

    pub(crate) fn uninstall() -> Result<()> {
        if loaded()? {
            run("/bin/launchctl", &["bootout", &target()?])?;
        }
        remove_if_present(&definition()?)
    }

    pub(crate) fn is_installed() -> Result<bool> {
        Ok(definition()?.is_file())
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::fs;

    fn definition() -> Result<PathBuf> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .map_or_else(|| home().map(|home| home.join(".config")), Ok)?;
        Ok(config.join("systemd/user").join(systemd::UNIT))
    }

    fn systemctl(arguments: &[&str]) -> Result<()> {
        let mut all = vec!["--user"];
        all.extend_from_slice(arguments);
        run("systemctl", &all)
    }

    pub(crate) fn install(spec: &ServiceSpec) -> Result<()> {
        let path = definition()?;
        let executable = spec
            .executable
            .to_str()
            .context("executable path is not valid UTF-8")?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, systemd::unit(executable, &spec.arguments()?))?;
        systemctl(&["daemon-reload"])?;
        systemctl(&["enable", systemd::UNIT])
    }

    pub(crate) fn start() -> Result<()> {
        systemctl(&["start", systemd::UNIT])
    }

    pub(crate) fn uninstall() -> Result<()> {
        if definition()?.is_file() {
            systemctl(&["disable", "--now", systemd::UNIT])?;
        }
        remove_if_present(&definition()?)?;
        systemctl(&["daemon-reload"])
    }

    pub(crate) fn is_installed() -> Result<bool> {
        Ok(definition()?.is_file())
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;

    const TASK: &str = "LOC MAIL Engine";

    fn exists() -> Result<bool> {
        Ok(Command::new("schtasks.exe")
            .args(["/Query", "/TN", TASK])
            .output()
            .context("cannot run schtasks")?
            .status
            .success())
    }

    pub(crate) fn install(spec: &ServiceSpec) -> Result<()> {
        // `locmaild` is `locmail serve` without a console window.
        let daemon = spec.executable.with_file_name("locmaild.exe");
        if !daemon.is_file() {
            bail!("{} was not found next to locmail.exe", daemon.display());
        }
        let mut command = quote(daemon.to_str().context("path is not valid UTF-8")?)?;
        for argument in spec.arguments()?.into_iter().skip(1) {
            command.push(' ');
            command.push_str(&quote(&argument)?);
        }
        run(
            "schtasks.exe",
            &[
                "/Create", "/F", "/SC", "ONLOGON", "/RL", "LIMITED", "/TN", TASK, "/TR", &command,
            ],
        )
    }

    /// Windows paths cannot contain quotes, so quoting is sufficient.
    fn quote(argument: &str) -> Result<String> {
        if argument.contains('"') {
            bail!("argument contains a quote character");
        }
        // A trailing backslash would escape the closing quote.
        let trimmed = argument.trim_end_matches('\\');
        Ok(format!("\"{trimmed}\""))
    }

    pub(crate) fn start() -> Result<()> {
        run("schtasks.exe", &["/Run", "/TN", TASK])
    }

    pub(crate) fn uninstall() -> Result<()> {
        if exists()? {
            run("schtasks.exe", &["/Delete", "/F", "/TN", TASK])?;
        }
        Ok(())
    }

    pub(crate) fn is_installed() -> Result<bool> {
        exists()
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
mod platform {
    use super::*;

    pub(crate) fn install(_: &ServiceSpec) -> Result<()> {
        bail!("background services are not supported on this platform; run `locmail serve`")
    }

    pub(crate) fn start() -> Result<()> {
        bail!("background services are not supported on this platform")
    }

    pub(crate) fn uninstall() -> Result<()> {
        Ok(())
    }

    pub(crate) fn is_installed() -> Result<bool> {
        Ok(false)
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn remove_if_present(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("cannot remove {}", path.display()))
        }
        _ => Ok(()),
    }
}

pub(crate) use platform::{install, is_installed, start, uninstall};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_arguments_reject_line_breaks() {
        let spec = ServiceSpec {
            executable: PathBuf::from("/usr/local/bin/locmail"),
            data_dir: DataDir::at("/tmp/a\nExecStartPost=/bin/evil"),
        };
        assert!(spec.arguments().is_err());
    }

    #[test]
    fn launchd_definition_escapes_paths() {
        let plist = launchd::plist(
            "/Apps/<B&MAIL>/locmail",
            &["serve".to_owned(), "</string>".to_owned()],
        );
        assert!(plist.contains("<string>/Apps/&lt;B&amp;MAIL&gt;/locmail</string>"));
        assert!(plist.contains("<string>&lt;/string&gt;</string>"));
    }

    #[test]
    fn systemd_definition_quotes_arguments() {
        let unit = systemd::unit("/opt/LOC MAIL/locmail", &["a\"b%c$d\\".to_owned()]);
        assert!(unit.contains(r#"ExecStart="/opt/LOC MAIL/locmail" "a\"b%%c$$d\\""#));
    }
}
