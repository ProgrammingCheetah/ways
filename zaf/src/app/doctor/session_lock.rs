//! Doctor's line on the planning sessions' box (0.6.5 D41): whether `bubblewrap` is present and
//! the box works, or why sessions open unlocked. It asks the [`SessionLock`] port, never `bwrap`
//! itself, and no answer fails the report.

use super::paint::{bold, piece};
use crate::domain::screen::{Line, Meaning};
use crate::ports::{LockPlan, SessionLock};
use std::path::PathBuf;
use std::process::Command;

/// Whether planning sessions on this machine run locked.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SessionLockCheck {
    /// The box works: sessions run locked.
    Locked,
    /// There is no box: sessions open unlocked, or not at all.
    Unlocked {
        /// Why, in one sentence.
        why: String,
    },
}

impl SessionLockCheck {
    /// Asks `lock` whether a box can be made, by having it wrap a command that is never run.
    /// The port keeps its one method; readiness is told here, beside it.
    pub fn check(lock: &dyn SessionLock) -> Self {
        let plan = LockPlan {
            root: PathBuf::from("."),
            writable: Vec::new(),
            read_only: Vec::new(),
            hidden: Vec::new(),
            unset: Vec::new(),
        };
        match lock.wrap(Command::new("true"), &plan) {
            Ok(_) => Self::Locked,
            Err(error) => Self::Unlocked {
                why: error.to_string(),
            },
        }
    }

    /// The one line the check prints.
    pub fn painted(&self) -> Line {
        let head = bold("planning sessions: ");
        match self {
            Self::Locked => vec![head, piece(Meaning::Done, "locked")],
            Self::Unlocked { why } => vec![
                head,
                piece(Meaning::Waiting, "unlocked (warning)"),
                piece(Meaning::Dim, format!(": {why}")),
            ],
        }
    }
}
