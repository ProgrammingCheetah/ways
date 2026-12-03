//! MachineProcesses: the [`Processes`] port over this machine's process table.
//!
//! A process is under a folder when a path it names lies inside it: its working folder, its
//! executable, or one of its command-line arguments that is an absolute path (ruling #1443). A
//! path is read resolved where it exists, so a link cannot lead in or out unseen; one that does not
//! exist counts only as written, and never with a `..` in it. zaf's own process is never listed.
//!
//! What each process names, and whether it holds a terminal, is read per platform, chosen at build
//! time. On Linux: the `cwd` and `exe` links and the `cmdline` of each `/proc/<pid>`, and field 7
//! (`tty_nr`) of its `stat`, which is 0 for a process with no controlling terminal. Elsewhere:
//! `lsof -d cwd` for the folders, `ps -o command=` for the command lines (whose first word is the
//! executable) and `ps -o tty=` for the terminals, where `??` or `-` is none. A process another
//! user owns, whose folder cannot be read, is not listed.
//!
//! The run a process carries (`ZAF_RUN`, [`Processes::run_of`]) is read from its environment on
//! Linux alone ([`process::run_of`]); elsewhere none is read, so no process there is told as a
//! run's.
//!
//! Ending is the same everywhere: `SIGTERM` to each pid, then `SIGKILL` to any still running after
//! the grace. Each pid is read with its start time first (a [`crate::ports::Holder`]), so a pid
//! the OS hands to another process meanwhile is never signalled. Pid 0 and 1 and zaf's own pid
//! are refused before anything is sent: `kill(0)` would reach zaf's whole group.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use super::process::{self, Signal};
use crate::domain::Pid;
use crate::ports::{Found, PortError, Processes};

/// How often [`MachineProcesses::end`] looks whether the processes it asked to stop have gone.
const POLL: Duration = Duration::from_millis(50);

/// This machine's processes.
#[derive(Debug, Clone, Copy, Default)]
pub struct MachineProcesses;

impl Processes for MachineProcesses {
    fn under(&self, dir: &Path) -> Result<Vec<Found>, PortError> {
        // A process's folder is read resolved, so the folder asked about is resolved too (a
        // temporary folder on macOS is under `/var`, a link to `/private/var`).
        let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
        let own = std::process::id();
        let mut found: Vec<Found> = platform::named()?
            .into_iter()
            .filter(|(pid, paths)| *pid != own && paths.iter().any(|path| inside(path, &dir)))
            .map(|(pid, _)| Found {
                pid: Pid::from(pid),
                terminal: platform::has_terminal(pid),
            })
            .collect();
        found.sort_by_key(|found| found.pid);
        found.dedup_by_key(|found| found.pid);
        Ok(found)
    }

    fn end(&self, pids: &[Pid], grace: Duration) -> Result<(), PortError> {
        let own = std::process::id();
        if let Some(refused) = pids.iter().find(|pid| pid.get() <= 1 || pid.get() == own) {
            return Err(PortError::Rejected(format!(
                "pid {refused} is not a process zaf may end"
            )));
        }
        let holders: Vec<_> = pids
            .iter()
            .filter_map(|pid| process::holder_of(pid.get()))
            .collect();
        for holder in &holders {
            process::signal(holder, None, Signal::Terminate);
        }
        let deadline = Instant::now() + grace;
        let mut left: Vec<_> = holders;
        loop {
            left.retain(process::alive);
            if left.is_empty() || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(POLL.min(deadline.saturating_duration_since(Instant::now())));
        }
        for holder in &left {
            process::signal(holder, None, Signal::Kill);
        }
        Ok(())
    }

    fn run_of(&self, pid: Pid) -> Option<PathBuf> {
        process::run_of(pid.get()).map(PathBuf::from)
    }
}

/// The suffix Linux gives the `cwd` link of a process whose folder was removed.
#[cfg(target_os = "linux")]
const DELETED: &str = " (deleted)";

/// Linux: `/proc`.
#[cfg(target_os = "linux")]
mod platform {
    use std::path::PathBuf;

    use super::DELETED;
    use crate::ports::PortError;

    /// Every process whose folder can be read, with the paths it names: that folder, its
    /// executable where it can be read, and the absolute paths among its arguments.
    pub fn named() -> Result<Vec<(u32, Vec<PathBuf>)>, PortError> {
        let entries = std::fs::read_dir("/proc")
            .map_err(|error| PortError::Unavailable(format!("/proc: {error}")))?;
        Ok(entries
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok())
            .filter_map(|pid| {
                let cwd = std::fs::read_link(format!("/proc/{pid}/cwd")).ok()?;
                let mut paths = vec![undeleted(cwd)];
                paths.extend(
                    std::fs::read_link(format!("/proc/{pid}/exe"))
                        .ok()
                        .map(undeleted),
                );
                if let Ok(cmdline) = std::fs::read(format!("/proc/{pid}/cmdline")) {
                    paths.extend(super::paths_of_cmdline(&cmdline));
                }
                Some((pid, paths))
            })
            .collect())
    }

    /// The path a `cwd` or `exe` link names, without the mark of a removed one.
    fn undeleted(link: PathBuf) -> PathBuf {
        match link.to_str().and_then(|text| text.strip_suffix(DELETED)) {
            Some(text) => PathBuf::from(text),
            None => link,
        }
    }

    /// Whether the process has a controlling terminal: `tty_nr` in its `stat` is not 0.
    pub fn has_terminal(pid: u32) -> bool {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .is_some_and(|stat| super::terminal_of_stat(&stat))
    }
}

/// Elsewhere: `lsof` and `ps`.
#[cfg(not(target_os = "linux"))]
mod platform {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    use crate::ports::PortError;

    /// Every process whose folder `lsof` can read, with the paths it names: that folder, then
    /// the absolute paths among the words of its command line as `ps` prints it.
    pub fn named() -> Result<Vec<(u32, Vec<PathBuf>)>, PortError> {
        let mut commands: HashMap<u32, Vec<PathBuf>> =
            super::paths_of_ps(&commands()?).into_iter().collect();
        Ok(folders()?
            .into_iter()
            .map(|(pid, cwd)| {
                let mut paths = vec![cwd];
                paths.extend(commands.remove(&pid).unwrap_or_default());
                (pid, paths)
            })
            .collect())
    }

    /// Every process's pid and whole command line, as `ps -ww` prints them unshortened.
    fn commands() -> Result<String, PortError> {
        let output = Command::new("ps")
            .args(["-ax", "-ww", "-o", "pid=,command="])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|error| PortError::Unavailable(format!("ps: {error}")))?;
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Every process whose folder `lsof` can read, with that folder. `lsof` exits 1 when some
    /// process could not be read, so what it printed is used whatever its status.
    fn folders() -> Result<Vec<(u32, PathBuf)>, PortError> {
        let output = Command::new("lsof")
            .args(["-n", "-P", "-a", "-d", "cwd", "-F", "pn"])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|error| PortError::Unavailable(format!("lsof: {error}")))?;
        Ok(super::folders_of_lsof(&String::from_utf8_lossy(
            &output.stdout,
        )))
    }

    /// Whether `ps` names a terminal for the process.
    pub fn has_terminal(pid: u32) -> bool {
        Command::new("ps")
            .args(["-o", "tty=", "-p", &pid.to_string()])
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .is_some_and(|output| super::terminal_of_ps(&String::from_utf8_lossy(&output.stdout)))
    }
}

/// Whether a `/proc/<pid>/stat` line names a controlling terminal: field 7, `tty_nr`, the fifth
/// after the command's closing parenthesis, is not 0.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn terminal_of_stat(stat: &str) -> bool {
    stat.rsplit_once(')')
        .and_then(|(_, after)| after.split_whitespace().nth(4))
        .and_then(|tty| tty.parse::<i64>().ok())
        .is_some_and(|tty| tty != 0)
}

/// Whether `ps -o tty=` printed a terminal: `??` and `-` are none.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn terminal_of_ps(tty: &str) -> bool {
    let tty = tty.trim();
    !tty.is_empty() && tty != "??" && tty != "-"
}

/// The processes and folders of `lsof -F pn` output: a `p<pid>` line, then its `n<path>` line.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn folders_of_lsof(output: &str) -> Vec<(u32, PathBuf)> {
    let mut folders = Vec::new();
    let mut pid = None;
    for line in output.lines() {
        if let Some(number) = line.strip_prefix('p') {
            pid = number.parse::<u32>().ok();
        } else if let (Some(path), Some(at)) = (line.strip_prefix('n'), pid) {
            folders.push((at, PathBuf::from(path)));
        }
    }
    folders
}

/// Whether `path` lies in `dir`, a resolved folder: `path` is absolute, and lies in `dir` resolved
/// where it exists, else as written with no `..` in it.
fn inside(path: &Path, dir: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    match std::fs::canonicalize(path) {
        Ok(resolved) => resolved.starts_with(dir),
        Err(_) => {
            !path
                .components()
                .any(|component| component == Component::ParentDir)
                && path.starts_with(dir)
        }
    }
}

/// The absolute paths among the arguments of a `/proc/<pid>/cmdline`, each ended by a NUL.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn paths_of_cmdline(cmdline: &[u8]) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    cmdline
        .split(|byte| *byte == 0)
        .filter(|argument| argument.starts_with(b"/"))
        .map(|argument| PathBuf::from(std::ffi::OsStr::from_bytes(argument)))
        .collect()
}

/// Each process of `ps -o pid=,command=` output, with the absolute paths among its command
/// line's words. A path with a space in it is read as words, of which only the first is absolute.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn paths_of_ps(output: &str) -> Vec<(u32, Vec<PathBuf>)> {
    output
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let pid = words.next()?.parse::<u32>().ok()?;
            let paths = words
                .filter(|word| word.starts_with('/'))
                .map(PathBuf::from)
                .collect();
            Some((pid, paths))
        })
        .collect()
}

#[cfg(test)]
mod tests;
