//! The shell adapter for [`Gate`]: the manifest's gate command lines, run by `sh -c`.
//!
//! Each run writes stdout and stderr, interleaved as printed, to a fresh file in the runs
//! folder it is given, the project's `<state>/runs` (0.6.1 D8), wherever the gate runs. That
//! folder carries a `.gitignore` of `*`, so a gate run never shows up as uncommitted work.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use super::shell::Launcher;
use super::slot::Slot;
use crate::manifest::{CommandLine, GateSection};
use crate::ports::{Gate, GateLevel, GateRun, GateVerdict, PortError};

/// A finished gate run as the shell saw it: the exit code and the captured output's file.
///
/// A custom shape beside [`GateRun`]: the port carries the verdict and the text,
/// while a caller that keeps the log (the check verb) needs the code and the path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateLog {
    /// The exit code; `None` when a signal ended the command.
    pub exit_code: Option<i32>,
    /// The file holding stdout and stderr.
    pub path: PathBuf,
}

/// The project's gate as shell command lines, run in one directory (a slice's workspace).
#[derive(Debug, Clone)]
pub struct ShellGate {
    dir: PathBuf,
    /// Where each run's output file goes.
    runs: PathBuf,
    gate: GateSection,
    /// The whole environment each run gets; `None` inherits zaf's own.
    environment: Option<BTreeMap<String, String>>,
    slot: Option<Slot>,
    launcher: Option<Launcher>,
}

impl ShellGate {
    /// The gate `[gate]` declares, run in `dir`, its output kept in `runs`.
    ///
    /// An inherent constructor: it joins two directories and a manifest section,
    /// which no std conversion takes.
    pub fn new(dir: &Path, runs: &Path, gate: &GateSection) -> Self {
        Self {
            dir: dir.to_owned(),
            runs: runs.to_owned(),
            gate: gate.clone(),
            environment: None,
            slot: None,
            launcher: None,
        }
    }

    /// The same gate with every line started through `launcher` (inside the build's container),
    /// which then owns the folder and the environment; with none, lines run on the host. A slot
    /// still records the run, but its prefix wraps nothing: it names a host command.
    #[must_use]
    pub fn with_launcher(mut self, launcher: Option<Launcher>) -> Self {
        self.launcher = launcher;
        self
    }

    /// The same gate with every line run inside `slot`; without one, lines run as they are.
    #[must_use]
    pub fn with_slot(mut self, slot: Option<Slot>) -> Self {
        self.slot = slot;
        self
    }

    /// The same gate with `environment` as the whole environment of every run: nothing of
    /// zaf's own is inherited beside it. The caller decides what it holds (release 0.6.1, D12:
    /// `environment_for` with the gate as consumer, so no `token_env` name reaches a run); the
    /// adapter reads no token itself.
    #[must_use]
    pub fn with_environment(mut self, environment: BTreeMap<String, String>) -> Self {
        self.environment = Some(environment);
        self
    }

    /// Runs a level and keeps its output in a file; an undeclared level is [`PortError::Unavailable`].
    pub fn run_logged(&self, level: GateLevel) -> Result<GateLog, PortError> {
        let command_line = self.command_line(level)?;
        let path = self.new_log(level)?;
        let stdout = OpenOptions::new()
            .append(true)
            .open(&path)
            .map_err(|error| file_error(&path, &error))?;
        let stderr = stdout
            .try_clone()
            .map_err(|error| file_error(&path, &error))?;
        // The record lives as long as the run: it drops when this function returns.
        let (_held, script) = match &self.slot {
            Some(slot) if self.launcher.is_some() => (
                Some(slot.hold(&level.to_string())?),
                command_line.as_ref().to_owned(),
            ),
            Some(slot) => (
                Some(slot.hold(&level.to_string())?),
                // A run inside a phase's run folder records its wait there (D46).
                match std::env::var_os(crate::ports::RUN_VAR).filter(|dir| !dir.is_empty()) {
                    Some(run) => slot.command_recording(
                        command_line.as_ref(),
                        &Path::new(&run).join(crate::domain::GATE_WAITS_FILE),
                        SystemTime::now(),
                    ),
                    None => slot.command(command_line.as_ref()),
                },
            ),
            None => (None, command_line.as_ref().to_owned()),
        };
        let mut command = if let Some(launcher) = &self.launcher {
            launcher.command(&script)?
        } else {
            let mut command = Command::new("sh");
            command.arg("-c").arg(script).current_dir(&self.dir);
            if let Some(environment) = &self.environment {
                command.env_clear().envs(environment);
            }
            command
        };
        let status = command
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr)
            .status()
            .map_err(|error| PortError::Unavailable(format!("sh: {error}")))?;
        let gate_log = GateLog {
            exit_code: status.code(),
            path,
        };
        Ok(gate_log)
    }

    fn command_line(&self, level: GateLevel) -> Result<&CommandLine, PortError> {
        let declared = match level {
            GateLevel::Full => Some(&self.gate.full),
            GateLevel::Light => self.gate.light.as_ref(),
        };
        declared.ok_or_else(|| PortError::Unavailable(format!("the {level} gate is not declared")))
    }

    /// Creates an empty, never-before-used log file for one run.
    fn new_log(&self, level: GateLevel) -> Result<PathBuf, PortError> {
        let runs = &self.runs;
        std::fs::create_dir_all(runs).map_err(|error| file_error(runs, &error))?;
        let ignore = runs.join(".gitignore");
        if !ignore.exists() {
            std::fs::write(&ignore, "*\n").map_err(|error| file_error(&ignore, &error))?;
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        let mut attempt = 0_u64;
        loop {
            let path = runs.join(format!("{level}-{stamp}-{attempt}.log"));
            match File::create_new(&path) {
                Ok(_) => return Ok(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => attempt += 1,
                Err(error) => return Err(file_error(&path, &error)),
            }
        }
    }
}

impl Gate for ShellGate {
    fn run(&self, level: GateLevel) -> Result<GateRun, PortError> {
        let gate_log = self.run_logged(level)?;
        let output = std::fs::read_to_string(&gate_log.path)
            .map_err(|error| file_error(&gate_log.path, &error))?;
        let verdict = match gate_log.exit_code {
            Some(0) => GateVerdict::Passed,
            _ => GateVerdict::Failed,
        };
        Ok(GateRun { verdict, output })
    }
}

fn file_error(path: &Path, error: &std::io::Error) -> PortError {
    PortError::Backend(format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests;
