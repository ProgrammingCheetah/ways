//! The hub as a systemd user service (`zaf hub service install | remove`, docs/zaf-actions.md §5).
//!
//! Install writes the unit [`UNIT_NAME`] under the user's systemd folder, running
//! `zaf hub --port <n>` with `Restart=on-failure` under a start limit and the environment file
//! [`env_file_path`] names, and enables and starts it; remove stops and
//! disables it and deletes the file. The unit's name and path are what the doctor's hub line
//! reads: [`UNIT_NAME`] and [`unit_path`]. The hub's machine lock (`lock`) keeps a second hub
//! from serving beside the service's.
//!
//! `systemctl` is the caller's to run, behind [`Systemctl`], so a test stands a fake in for it.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The unit's file name, and the name `systemctl --user` knows it by.
pub const UNIT_NAME: &str = "zaf-hub.service";

/// The port the service serves when the command line names none.
pub const DEFAULT_PORT: u16 = 7777;

/// The environment variable that moves the user's config folder.
pub const XDG_CONFIG_HOME: &str = "XDG_CONFIG_HOME";

/// What `systemctl --user <args>` does, so a test can stand in for it.
pub trait Systemctl {
    /// Runs it; the reason it failed, or could not run, as the error.
    fn user(&self, args: &[&str]) -> Result<(), String>;
}

/// Why install or remove stopped.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// The unit's folder cannot be found: neither `XDG_CONFIG_HOME` nor `HOME` is set.
    #[error("no place for a systemd user unit: neither XDG_CONFIG_HOME nor HOME is set")]
    NoHome,
    /// The unit file could not be written or removed.
    #[error("cannot use {}: {source}", path.display())]
    Io {
        /// The unit file.
        path: PathBuf,
        /// What the system said.
        source: io::Error,
    },
    /// A token variable of a registered project is not set in the installer's environment.
    #[error("{0} is not set: export it and run the install again")]
    UnsetToken(String),
    /// `systemctl --user` failed, or is not there.
    #[error("systemctl --user {args}: {reason}")]
    Systemctl {
        /// The arguments it was given.
        args: String,
        /// What went wrong.
        reason: String,
    },
}

/// The folder user units live in: under `XDG_CONFIG_HOME`, else `~/.config`. An empty value
/// counts as unset.
pub fn unit_dir(config_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let set = |value: Option<OsString>| value.filter(|value| !value.is_empty());
    set(config_home)
        .map(PathBuf::from)
        .or_else(|| set(home).map(|home| PathBuf::from(home).join(".config")))
        .map(|dir| dir.join("systemd").join("user"))
}

/// The unit file in `dir`, which is [`unit_dir`]'s.
pub fn unit_path(dir: &Path) -> PathBuf {
    dir.join(UNIT_NAME)
}

/// What the unit runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    /// The installed binary.
    pub exe: PathBuf,
    /// The port the hub serves.
    pub port: u16,
    /// The project's root: the hub reads the board from the project it is started in.
    pub project: PathBuf,
    /// The zaf home, when the environment moved it; the service gets the same one.
    pub zaf_home: Option<PathBuf>,
}

impl Unit {
    /// The unit file's text.
    pub fn render(&self) -> String {
        let mut text = String::from(
            "[Unit]\nDescription=zaf hub: the live view of the work, served on the LAN\n\
             StartLimitIntervalSec=300\nStartLimitBurst=5\n\n\
             [Service]\nEnvironmentFile=%h/.config/zaf/hub.env\n",
        );
        text.push_str(&format!(
            "ExecStart={} hub --port {}\n",
            quote(&self.exe),
            self.port
        ));
        text.push_str(&format!("WorkingDirectory={}\n", setting(&self.project)));
        if let Some(home) = &self.zaf_home {
            text.push_str(&format!(
                "Environment={}\n",
                quote_assignment("ZAF_HOME", home)
            ));
        }
        text.push_str("Restart=on-failure\nRestartSec=5\n\n[Install]\nWantedBy=default.target\n");
        text
    }
}

/// A path as systemd reads it as a whole setting (`WorkingDirectory=`): the rest of the line,
/// which it neither unquotes nor reads a `$` in, so only `%` is doubled. Quoted, it would not be
/// an absolute path and the unit would be refused.
fn setting(path: &Path) -> String {
    path.to_string_lossy().replace('%', "%%")
}

/// A path as systemd reads it in a command line (`ExecStart=`): quoted when it holds a space or
/// a character systemd gives a meaning, with `%` and `$` doubled.
fn quote(path: &Path) -> String {
    let text = path.to_string_lossy().replace('%', "%%").replace('$', "$$");
    let plain = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+=:,@%$".contains(c));
    if plain {
        text
    } else {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// `NAME=value` as one quoted `Environment=` word.
fn quote_assignment(name: &str, value: &Path) -> String {
    let text = value.to_string_lossy().replace('%', "%%");
    format!(
        "\"{name}={}\"",
        text.replace('\\', "\\\\").replace('"', "\\\"")
    )
}

/// What install did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// The unit file written.
    pub path: PathBuf,
    /// Whether it replaced one.
    pub replaced: bool,
}

/// Writes `unit` in `dir` and enables and starts it. A unit already there is replaced and its
/// running hub stopped first, so the new one starts with the new port; a stop that fails is the
/// error, since the old hub may still serve the old port.
pub fn install(
    dir: &Path,
    unit: &Unit,
    systemctl: &dyn Systemctl,
) -> Result<Installed, ServiceError> {
    let path = unit_path(dir);
    let io = |source| ServiceError::Io {
        path: path.clone(),
        source,
    };
    let replaced = path.exists();
    fs::create_dir_all(dir).map_err(io)?;
    fs::write(&path, unit.render()).map_err(io)?;
    run(systemctl, &["daemon-reload"])?;
    if replaced {
        // The unit is loaded by now, so stopping one that was not running succeeds: a failure
        // here is a hub that did not stop.
        run(systemctl, &["stop", UNIT_NAME])?;
    }
    run(systemctl, &["enable", UNIT_NAME])?;
    run(systemctl, &["start", UNIT_NAME])?;
    Ok(Installed { path, replaced })
}

/// What remove did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removed {
    /// There was no unit.
    Absent(PathBuf),
    /// The unit was stopped, disabled and deleted.
    Gone(PathBuf),
}

/// Stops and disables the unit in `dir` and deletes it; none installed is no failure. A stop or
/// a disable that fails still leaves the file deleted, since a unit that cannot be stopped is
/// no reason to keep it, and the failure is the error.
///
/// A unit file already gone (deleted by hand) may have left its hub running and its unit
/// enabled, so the manager is still asked to stop and disable it. It refuses both for a unit it
/// does not know, which is [`Removed::Absent`]; a stop it carries out is [`Removed::Gone`].
pub fn remove(dir: &Path, systemctl: &dyn Systemctl) -> Result<Removed, ServiceError> {
    let path = unit_path(dir);
    if !path.exists() {
        let stopped = systemctl.user(&["stop", UNIT_NAME]).is_ok();
        let _ = systemctl.user(&["disable", UNIT_NAME]);
        let _ = systemctl.user(&["daemon-reload"]);
        return Ok(if stopped {
            Removed::Gone(path)
        } else {
            Removed::Absent(path)
        });
    }
    let stopped = run(systemctl, &["stop", UNIT_NAME]);
    let disabled = run(systemctl, &["disable", UNIT_NAME]);
    fs::remove_file(&path).map_err(|source| ServiceError::Io {
        path: path.clone(),
        source,
    })?;
    // A unit already gone from disk is forgotten by the manager on its next reload.
    let _ = systemctl.user(&["daemon-reload"]);
    stopped.and(disabled).map(|()| Removed::Gone(path))
}

fn run(systemctl: &dyn Systemctl, args: &[&str]) -> Result<(), ServiceError> {
    systemctl
        .user(args)
        .map_err(|reason| ServiceError::Systemctl {
            args: args.join(" "),
            reason,
        })
}

/// The environment file's name.
pub const ENV_FILE_NAME: &str = "hub.env";

/// The hub's environment file under `home`: `~/.config/zaf/hub.env`, the path the unit names as
/// `EnvironmentFile=%h/.config/zaf/hub.env`. An empty `home` counts as unset.
pub fn env_file_path(home: Option<OsString>) -> Option<PathBuf> {
    home.filter(|home| !home.is_empty()).map(|home| {
        PathBuf::from(home)
            .join(".config")
            .join("zaf")
            .join(ENV_FILE_NAME)
    })
}

/// The value of each variable in `names`, each once and in name order, read through `lookup`.
/// A variable that is unset or empty refuses the install and is named; a value is never part of
/// an error.
pub fn env_file_vars<'a>(
    names: impl IntoIterator<Item = &'a str>,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<(String, String)>, ServiceError> {
    let names: std::collections::BTreeSet<&str> = names.into_iter().collect();
    names
        .into_iter()
        .map(
            |name| match lookup(name).filter(|value| !value.is_empty()) {
                Some(value) => Ok((name.to_owned(), value)),
                None => Err(ServiceError::UnsetToken(name.to_owned())),
            },
        )
        .collect()
}

/// `value` as one `EnvironmentFile=` right-hand side: as it is when plain, else double-quoted
/// with `\` and `"` escaped. A line break cannot be written on one line and is refused.
fn env_value(name: &str, value: &str) -> io::Result<String> {
    if value.contains(['\n', '\r']) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name} holds a line break, which hub.env cannot carry"),
        ));
    }
    let plain = value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+=:,@".contains(c));
    Ok(if plain {
        value.to_owned()
    } else {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    })
}

/// Writes the hub's environment file whole, private to its owner (release 0.6.3, E1 D11): a
/// file there is replaced, never added to, and the new one is never readable by anyone else, not
/// even for a moment. The folder is made when missing. No value is ever printed or put in an
/// error.
///
/// Interface `hub.env-file`: `pub fn write_env_file(path: &Path, vars: &[(String, String)]) ->
/// std::io::Result<()>`.
pub fn write_env_file(path: &Path, vars: &[(String, String)]) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let mut text = String::new();
    for (name, value) in vars {
        text.push_str(&format!("{name}={}\n", env_value(name, value)?));
    }
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".{ENV_FILE_NAME}.{}.tmp", std::process::id()));
    let _ = fs::remove_file(&temp);
    let written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())
                .and_then(|()| file.sync_all())
        })
        .and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

#[cfg(test)]
mod tests;
