//! `bubblewrap` as the box a phase session runs in (0.6.5 D37, D38): everything read-only, the
//! plan's writable paths open, its hidden paths gone, its unset variables not passed.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ports::{LockPlan, NoLock, SessionLock};

/// The `bwrap` program, found on the `PATH`.
pub struct Bubblewrap {
    /// Where the program is; none when `PATH` holds none.
    program: Option<PathBuf>,
}

impl Bubblewrap {
    /// The box through the `bwrap` the `PATH` holds.
    pub fn from_path() -> Self {
        let program = std::env::var_os("PATH").and_then(|path| {
            std::env::split_paths(&path)
                .map(|folder| folder.join("bwrap"))
                .find(|file| file.is_file())
        });
        Self { program }
    }
}

/// The arguments `bwrap` takes for `plan`, up to the command.
fn arguments(plan: &LockPlan) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    let mut put =
        |parts: &[&std::ffi::OsStr]| args.extend(parts.iter().map(|part| (*part).to_owned()));
    put(&["--die-with-parent".as_ref(), "--new-session".as_ref()]);
    put(&["--ro-bind".as_ref(), "/".as_ref(), "/".as_ref()]);
    put(&["--dev".as_ref(), "/dev".as_ref()]);
    put(&["--proc".as_ref(), "/proc".as_ref()]);
    put(&["--tmpfs".as_ref(), "/tmp".as_ref()]);
    for path in plan.writable.iter().filter(|path| path.exists()) {
        put(&["--bind".as_ref(), path.as_os_str(), path.as_os_str()]);
    }
    for path in plan.read_only.iter().filter(|path| path.exists()) {
        put(&["--ro-bind".as_ref(), path.as_os_str(), path.as_os_str()]);
    }
    for path in plan.hidden.iter().filter(|path| path.exists()) {
        if path.is_dir() {
            put(&["--tmpfs".as_ref(), path.as_os_str()]);
        } else {
            put(&["--ro-bind".as_ref(), "/dev/null".as_ref(), path.as_os_str()]);
        }
    }
    for name in &plan.unset {
        put(&["--unsetenv".as_ref(), name.as_os_str()]);
    }
    args
}

impl SessionLock for Bubblewrap {
    fn wrap(&self, command: Command, plan: &LockPlan) -> Result<Command, NoLock> {
        let Some(program) = &self.program else {
            return Err(NoLock(
                "bubblewrap is not installed: install `bubblewrap` (the `bwrap` program)"
                    .to_owned(),
            ));
        };
        let mut wrapped = Command::new(program);
        wrapped.args(arguments(plan));
        if let Some(dir) = command.get_current_dir() {
            wrapped.arg("--chdir").arg(dir);
            wrapped.current_dir(dir);
        }
        wrapped.arg("--").arg(command.get_program());
        wrapped.args(command.get_args());
        for (name, value) in command.get_envs() {
            match value {
                Some(value) => wrapped.env(name, value),
                None => wrapped.env_remove(name),
            };
        }
        Ok(wrapped)
    }
}

/// Fetches the remote of the project at `root`: nothing to do where it has none.
pub fn fetch_project(root: &Path) -> Result<(), String> {
    let remotes = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("remote")
        .output()
        .map_err(|error| format!("git: {error}"))?;
    if String::from_utf8_lossy(&remotes.stdout).trim().is_empty() {
        return Ok(());
    }
    let fetched = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["fetch", "--quiet", "--no-tags"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|error| format!("git: {error}"))?;
    if fetched.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&fetched.stderr).trim().to_owned())
    }
}

/// The commit the project at `root` stands on.
pub fn head_commit(root: &Path) -> Result<String, String> {
    let head = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|error| format!("git: {error}"))?;
    if head.status.success() {
        Ok(String::from_utf8_lossy(&head.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&head.stderr).trim().to_owned())
    }
}
