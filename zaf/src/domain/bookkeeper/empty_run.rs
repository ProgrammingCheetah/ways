//! The Bookkeeper did not run (design 0.6.2, D11): the questions two empty runs took. The
//! vocabulary's `bookkeeper.did-not-run`.

use std::time::SystemTime;

use crate::domain::schedule::ExitCode;
use crate::domain::{InstanceName, TicketId};

/// One Bookkeeper run as its run folder tells it, read afresh on each count and never stored
/// (D11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookkeeperRun {
    /// The run's instance.
    pub name: InstanceName,
    /// The questions of its batch, from its run folder's `batch`.
    pub batch: Vec<TicketId>,
    /// Whether its model started: a model holder was recorded in its run folder.
    pub model_started: bool,
    /// Whether it ended: an exit was recorded, or it timed out or was lost.
    pub ended: bool,
    /// Whether it filed an answer set at all.
    pub filed: bool,
    /// Whether it failed on the model login, so it is no run to count (0.6.3, D59).
    pub failed_on_login: bool,
    /// Its exit code, when one was recorded.
    pub exit: Option<ExitCode>,
    /// When it ended, when its run folder tells.
    pub ended_at: Option<SystemTime>,
    /// The last line of its log, when it left one.
    pub last_line: Option<String>,
}

impl BookkeeperRun {
    /// Whether the run is empty: its model started and it ended having filed nothing (D11). A
    /// launch refused before a model started is not a run, and a run that filed anything, even
    /// short of its batch, is not empty. Nor is a run that failed on the model login.
    #[must_use]
    pub const fn empty(&self) -> bool {
        self.model_started && self.ended && !self.filed && !self.failed_on_login
    }
}

/// Each of the `open` questions (open and not escalated) that two empty runs took, with the
/// names of every empty run that took it, in the order of `runs` (D11). The questions come in
/// the order of `open`.
#[must_use]
pub fn did_not_run(
    runs: &[BookkeeperRun],
    open: &[TicketId],
) -> Vec<(TicketId, Vec<InstanceName>)> {
    let empty: Vec<&BookkeeperRun> = runs.iter().filter(|run| run.empty()).collect();
    open.iter()
        .filter_map(|&question| {
            let took: Vec<InstanceName> = empty
                .iter()
                .filter(|run| run.batch.contains(&question))
                .map(|run| run.name.clone())
                .collect();
            (took.len() >= 2).then_some((question, took))
        })
        .collect()
}
