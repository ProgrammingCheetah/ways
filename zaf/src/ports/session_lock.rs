//! The box a planning session runs in (0.6.5 D37, D38), behind a port: `bubblewrap` is one
//! adapter.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

/// What the box leaves open: everything is closed unless named (D38).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockPlan {
    /// The project's root.
    pub root: PathBuf,
    /// The paths the session may write.
    pub writable: Vec<PathBuf>,
    /// The paths it may only read, inside a writable one too.
    pub read_only: Vec<PathBuf>,
    /// The paths it cannot see.
    pub hidden: Vec<PathBuf>,
    /// The environment variables it does not get.
    pub unset: Vec<OsString>,
}

/// Why a command could not be put in a box, in one sentence.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct NoLock(pub String);

/// Puts a command in a box.
pub trait SessionLock {
    /// The command that runs `command` in the box `plan` describes, or why there is no box.
    fn wrap(&self, command: Command, plan: &LockPlan) -> Result<Command, NoLock>;
}
