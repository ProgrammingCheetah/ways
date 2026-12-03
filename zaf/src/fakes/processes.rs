//! The in-memory processes: each one running in a folder the test names, with any other paths
//! its executable and arguments name, ended when asked.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::domain::Pid;
use crate::ports::{Found, PortError, Processes};

/// Processes a test arranges: each with the paths it names, and the ends asked for.
#[derive(Debug, Default)]
pub struct FakeProcesses {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    /// Each process with the paths it names: its working folder first.
    running: Vec<(Vec<PathBuf>, Found)>,
    /// The run folder each process carries as `ZAF_RUN`, for those that carry one.
    runs: Vec<(Pid, PathBuf)>,
    ends: Vec<(Vec<Pid>, Duration)>,
}

impl FakeProcesses {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts `found` with its working folder at `dir`.
    pub fn run(&self, dir: &Path, found: Found) {
        self.run_naming(dir, &[], found);
    }

    /// Starts `found` with its working folder at `dir`, its executable or arguments naming
    /// `named`.
    pub fn run_naming(&self, dir: &Path, named: &[&Path], found: Found) {
        let paths = std::iter::once(dir)
            .chain(named.iter().copied())
            .map(Path::to_owned)
            .collect();
        self.state().running.push((paths, found));
    }

    /// Starts `found` with its working folder at `dir`, carrying `run` as its `ZAF_RUN`: a
    /// process a run started.
    pub fn run_carrying(&self, dir: &Path, run: &Path, found: Found) {
        self.run(dir, found);
        self.state().runs.push((found.pid, run.to_owned()));
    }

    /// The processes still running, in the order they started.
    pub fn running(&self) -> Vec<Found> {
        self.state()
            .running
            .iter()
            .map(|(_, found)| *found)
            .collect()
    }

    /// Every end asked for: the pids and the grace, in order.
    pub fn ends(&self) -> Vec<(Vec<Pid>, Duration)> {
        self.state().ends.clone()
    }
}

impl Processes for FakeProcesses {
    fn under(&self, dir: &Path) -> Result<Vec<Found>, PortError> {
        Ok(self
            .state()
            .running
            .iter()
            .filter(|(paths, _)| paths.iter().any(|path| path.starts_with(dir)))
            .map(|(_, found)| *found)
            .collect())
    }

    fn end(&self, pids: &[Pid], grace: Duration) -> Result<(), PortError> {
        let mut state = self.state();
        state.ends.push((pids.to_vec(), grace));
        state
            .running
            .retain(|(_, found)| !pids.contains(&found.pid));
        Ok(())
    }

    fn run_of(&self, pid: Pid) -> Option<PathBuf> {
        let state = self.state();
        let running = state.running.iter().any(|(_, found)| found.pid == pid);
        state
            .runs
            .iter()
            .find(|(of, _)| running && *of == pid)
            .map(|(_, run)| run.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(pid: u32) -> Found {
        Found {
            pid: Pid::from(pid),
            terminal: false,
        }
    }

    #[test]
    fn under_finds_a_process_by_its_folder_or_a_named_path_once() {
        let processes = FakeProcesses::default();
        processes.run(Path::new("/w/task/deeper"), found(10));
        processes.run_naming(
            Path::new("/home"),
            &[Path::new("/w/task/run.sh"), Path::new("/w/task/data")],
            found(11),
        );
        processes.run_naming(
            Path::new("/home"),
            &[Path::new("/w/task-other/x")],
            found(12),
        );

        assert_eq!(
            processes.under(Path::new("/w/task")).expect("reads"),
            vec![found(10), found(11)]
        );
    }
}
