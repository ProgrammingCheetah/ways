//! The system shell: a command line run by `sh -c` in one directory, under a time bound.
//!
//! The line's stdout and stderr come back interleaved as printed. The shell owns a
//! process group of its own, so a run past the bound takes its children down with it.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use super::slot::Slot;
use crate::manifest::CommandLine;
use crate::ports::{GateRun, GateVerdict, PortError, Shell};

/// How often the run looks at the child.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// What a [`Launcher`] wraps: the script in, the command that runs it out.
type Build = dyn Fn(&str) -> Result<Command, PortError>;

/// Builds the command that runs a script somewhere other than the host's own `sh`: inside the
/// build's container (D68), where the runtime has set the folder and the whole environment.
/// Built and never started; a failure to reach the place is the run's.
#[derive(Clone)]
pub struct Launcher(Rc<Build>);

impl Launcher {
    /// A launcher that builds its command with `build`.
    ///
    /// An inherent constructor: it wraps a closure, which no std conversion takes.
    pub fn new(build: impl Fn(&str) -> Result<Command, PortError> + 'static) -> Self {
        Self(Rc::new(build))
    }

    /// The command that runs `script`.
    pub fn command(&self, script: &str) -> Result<Command, PortError> {
        (self.0)(script)
    }
}

impl std::fmt::Debug for Launcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Launcher")
    }
}

impl PartialEq for Launcher {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Launcher {}

/// Runs command lines through `sh -c` in `dir`, killing a run past `timeout`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemShell {
    dir: PathBuf,
    timeout: Duration,
    env: BTreeMap<String, String>,
    /// Whether `env` is set on top of zaf's own environment (`true`) or is the whole of it.
    inherit: bool,
    slot: Option<(Slot, String)>,
    launcher: Option<Launcher>,
}

impl SystemShell {
    /// A shell that runs in `dir` and gives each line `timeout`.
    ///
    /// An inherent constructor: it pairs a directory with a bound, which no std conversion takes.
    pub fn new(dir: &Path, timeout: Duration) -> Self {
        Self {
            dir: dir.to_owned(),
            timeout,
            env: BTreeMap::new(),
            inherit: true,
            slot: None,
            launcher: None,
        }
    }

    /// The same shell with every line started through `launcher` (inside the build's
    /// container), which then owns the folder and the environment; with none, lines run on the
    /// host. A slot still records the run, but its prefix wraps nothing: it names a host command.
    #[must_use]
    pub fn with_launcher(mut self, launcher: Option<Launcher>) -> Self {
        self.launcher = launcher;
        self
    }

    /// The same shell with every line run inside `slot`, its record naming `level`; with no
    /// slot, lines run as they are.
    #[must_use]
    pub fn with_slot(mut self, slot: Option<Slot>, level: &str) -> Self {
        self.slot = slot.map(|slot| (slot, level.to_owned()));
        self
    }

    /// The same shell with `env` set on every line, on top of the inherited environment: a
    /// name in `env` replaces an inherited one of the same name.
    #[must_use]
    pub fn with_env(mut self, env: BTreeMap<String, String>) -> Self {
        self.env = env;
        self.inherit = true;
        self
    }

    /// The same shell with `environment` as the whole environment of every line: nothing of
    /// zaf's own is inherited beside it. The caller decides what it holds (a gate's named
    /// tests get `environment_for`'s gate environment, release 0.6.1, D12).
    #[must_use]
    pub fn with_environment(mut self, environment: BTreeMap<String, String>) -> Self {
        self.env = environment;
        self.inherit = false;
        self
    }
}

impl Shell for SystemShell {
    fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
        // `exec 2>&1` first, so even a syntax error in the line is reported on the captured stream.
        // The record lives as long as the run: it drops when this function returns.
        let (_held, line_to_run) = match &self.slot {
            Some((slot, level)) if self.launcher.is_some() => {
                (Some(slot.hold(level)?), line.as_ref().to_owned())
            }
            Some((slot, level)) => (Some(slot.hold(level)?), slot.command(line.as_ref())),
            None => (None, line.as_ref().to_owned()),
        };
        let script = format!("exec 2>&1\n{line_to_run}");
        let mut command = if let Some(launcher) = &self.launcher {
            launcher.command(&script)?
        } else {
            let mut command = Command::new("sh");
            command.arg("-c").arg(&script).current_dir(&self.dir);
            if !self.inherit {
                command.env_clear();
            }
            command.envs(&self.env);
            command
        };
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command
            .spawn()
            .map_err(|error| PortError::Unavailable(format!("sh: {error}")))?;
        let mut stdout = child
            .stdout
            .take()
            .ok_or_else(|| PortError::Backend("sh: no output pipe".to_owned()))?;
        let reader = thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = stdout.read_to_end(&mut bytes);
            bytes
        });
        let deadline = Instant::now() + self.timeout;
        let status = loop {
            let waited = child
                .try_wait()
                .map_err(|error| PortError::Backend(format!("cannot wait for sh: {error}")))?;
            if let Some(status) = waited {
                break Some(status);
            }
            if Instant::now() >= deadline {
                kill_group(child.id());
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            thread::sleep(POLL_INTERVAL);
        };
        let bytes = reader
            .join()
            .map_err(|_| PortError::Backend("the output thread panicked".to_owned()))?;
        let Some(status) = status else {
            return Err(PortError::Unavailable(format!(
                "timed out after {}s: {}",
                self.timeout.as_secs_f64(),
                line.as_ref()
            )));
        };
        let verdict = match status.code() {
            Some(0) => GateVerdict::Passed,
            _ => GateVerdict::Failed,
        };
        Ok(GateRun {
            verdict,
            output: String::from_utf8_lossy(&bytes).into_owned(),
        })
    }
}

/// Best effort: kills the whole process group, so `sh -c 'sleep 5'` leaves no orphan.
fn kill_group(pid: u32) {
    let mut kill = Command::new("kill");
    // Its own group: a Ctrl-C meant for zaf does not stop the kill.
    std::os::unix::process::CommandExt::process_group(&mut kill, 0);
    let _ = kill
        .arg("-KILL")
        .arg("--")
        .arg(format!("-{pid}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(test)]
mod tests;
