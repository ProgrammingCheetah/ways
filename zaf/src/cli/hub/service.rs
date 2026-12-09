//! `zaf hub service install | remove`: the hub as a systemd user service (docs/zaf-actions.md §5).
//!
//! The unit and what is done to it are `app::hub::service`'s; this is where the machine is read
//! and the outcome printed. macOS has no service yet: each verb says so and exits 64.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

use super::super::ServiceAction;
use super::super::exit::{BACKEND, NOT_IMPLEMENTED, OK, REFUSED};
use crate::app::hub::service::{
    DEFAULT_PORT, Installed, Removed, ServiceError, Systemctl, Unit, XDG_CONFIG_HOME,
    env_file_path, env_file_vars, install, remove, unit_dir, write_env_file,
};
use crate::app::projects::Projects;
use crate::composition::{ZAF_HOME_VAR, zaf_home};
use crate::manifest::Manifest;

/// What the verb reads of the machine.
pub struct Host {
    /// The operating system, as `std::env::consts::OS` names it.
    pub os: &'static str,
    /// The folder user units live in; none when the environment names no home.
    pub unit_dir: Option<PathBuf>,
    /// The running binary, which the unit runs.
    pub exe: PathBuf,
    /// The directory the verb runs in: the project root.
    pub project: PathBuf,
    /// The zaf home, when the environment moved it.
    pub zaf_home: Option<PathBuf>,
    /// The hub's environment file; none when the environment names no home.
    pub env_file: Option<PathBuf>,
    /// The names of the variables holding the board and forge token of every registered project.
    pub token_envs: Vec<String>,
    /// The installer's environment, as far as `token_envs` reads it.
    pub environment: BTreeMap<String, String>,
}

impl Host {
    /// This machine and this process.
    fn this() -> std::io::Result<Self> {
        let var = |name: &str| std::env::var_os(name);
        let project = std::env::current_dir()?;
        let home = zaf_home();
        let mut folders: Vec<PathBuf> = home
            .as_deref()
            .map(Projects::read)
            .unwrap_or_default()
            .into_iter()
            .filter(|entry| !entry.missing)
            .map(|entry| entry.folder)
            .collect();
        if !folders.contains(&project) {
            folders.push(project.clone());
        }
        let mut token_envs = Vec::new();
        for folder in &folders {
            let manifest = Manifest::load_layers(folder, home.as_deref()).map_err(|error| {
                std::io::Error::other(format!("cannot read {}: {error}", folder.display()))
            })?;
            token_envs.push(manifest.board.token_env().as_str().to_owned());
            if let Some(forge) = &manifest.forge {
                token_envs.push(forge.token_env().as_str().to_owned());
            }
        }
        let environment = token_envs
            .iter()
            .filter_map(|name| Some((name.clone(), std::env::var(name).ok()?)))
            .collect();
        Ok(Self {
            os: std::env::consts::OS,
            unit_dir: unit_dir(var(XDG_CONFIG_HOME), var("HOME")),
            exe: std::env::current_exe()?,
            project,
            zaf_home: var(ZAF_HOME_VAR)
                .filter(|value| !value.is_empty())
                .and_then(|_| zaf_home()),
            env_file: env_file_path(var("HOME")),
            token_envs,
            environment,
        })
    }
}

/// `systemctl --user`, run for real.
struct RealSystemctl;

impl Systemctl for RealSystemctl {
    fn user(&self, args: &[&str]) -> Result<(), String> {
        let output = Command::new("systemctl")
            .arg("--user")
            .args(args)
            .output()
            .map_err(|error| format!("cannot run systemctl: {error}"))?;
        if output.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&output.stderr);
        let said = said.trim();
        Err(if said.is_empty() {
            format!("{}", output.status)
        } else {
            said.to_owned()
        })
    }
}

/// Runs `zaf hub service <action>` on this machine.
pub fn run(action: &ServiceAction, path: &str) -> u8 {
    let host = match Host::this() {
        Ok(host) => host,
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return BACKEND;
        }
    };
    run_with(
        action,
        path,
        &host,
        &RealSystemctl,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
}

/// Runs the verb against `host`, with `systemctl` and the two streams given.
pub fn run_with(
    action: &ServiceAction,
    path: &str,
    host: &Host,
    systemctl: &dyn Systemctl,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    if host.os != "linux" {
        let _ = writeln!(err, "zaf {path}: not built on {}", host.os);
        return NOT_IMPLEMENTED;
    }
    let Some(dir) = host.unit_dir.as_deref() else {
        let _ = writeln!(err, "zaf {path}: {}", ServiceError::NoHome);
        return BACKEND;
    };
    let outcome = match action {
        ServiceAction::Install { port } => {
            let port = port.unwrap_or(DEFAULT_PORT);
            let unit = Unit {
                exe: host.exe.clone(),
                port,
                project: host.project.clone(),
                zaf_home: host.zaf_home.clone(),
            };
            write_hub_env(host)
                .and_then(|()| install(dir, &unit, systemctl))
                .map(|Installed { path, replaced }| {
                    let verb = if replaced { "replaced" } else { "installed" };
                    format!("{verb} {} on port {port}", path.display())
                })
        }
        ServiceAction::Remove => remove(dir, systemctl).map(|removed| match removed {
            Removed::Absent(_) => "no hub service installed".to_owned(),
            Removed::Gone(path) => format!("removed {}", path.display()),
        }),
    };
    match outcome {
        Ok(message) => {
            let _ = writeln!(out, "zaf {path}: {message}");
            OK
        }
        Err(error) => {
            let _ = writeln!(err, "zaf {path}: {error}");
            match error {
                ServiceError::UnsetToken(_) => REFUSED,
                _ => BACKEND,
            }
        }
    }
}

/// Writes hub.env from the installer's environment before anything else of the install is done:
/// an unset token variable refuses the install, named, with nothing written.
fn write_hub_env(host: &Host) -> Result<(), ServiceError> {
    let vars = env_file_vars(host.token_envs.iter().map(String::as_str), &|name| {
        host.environment.get(name).cloned()
    })?;
    let path = host.env_file.as_deref().ok_or(ServiceError::NoHome)?;
    write_env_file(path, &vars).map_err(|source| ServiceError::Io {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests;
