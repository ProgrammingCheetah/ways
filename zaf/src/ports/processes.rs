//! Processes: the ones a task's workspace left running, found by folder and ended (0.6.1).

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::PortError;
use crate::domain::Pid;

/// A process found under a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// Its id.
    pub pid: Pid,
    /// It holds a terminal: someone may be at it, so it is warned about and left.
    pub terminal: bool,
}

/// The machine's processes, as far as cleaning a task's workspace needs them.
pub trait Processes {
    /// Every process, once each, that names a path inside `dir` (`dir` itself or under it): its
    /// working folder, its executable or one of its command-line arguments.
    fn under(&self, dir: &Path) -> Result<Vec<Found>, PortError>;

    /// Ends exactly `pids`: asks each to stop, and stops any still running after `grace`.
    /// A process already gone is ended quietly.
    fn end(&self, pids: &[Pid], grace: Duration) -> Result<(), PortError>;

    /// The run folder the process carries in its environment as `ZAF_RUN`, which tells a run's
    /// process from one someone else started there. None when it carries none, or when its
    /// environment cannot be read (another user's process, a platform where it is not read). The
    /// default reads none, so no process is told as a run's.
    fn run_of(&self, pid: Pid) -> Option<PathBuf> {
        let _ = pid;
        None
    }
}
