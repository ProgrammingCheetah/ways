//! A Bookkeeper run that failed (design 0.6.3, D10): worked out from the runs alone, never
//! stored. The vocabulary's `bookkeeper.failed`.

use std::time::SystemTime;

use super::BookkeeperRun;
use crate::domain::{InstanceName, TicketId};

/// The Bookkeeper run that failed and has not been resumed past.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookkeeperFailure {
    /// The failed run's instance.
    pub run: InstanceName,
    /// The last line of its log, when it left one.
    pub last_line: Option<String>,
    /// The questions of the failed run's batch: the ones its failure escalates.
    pub batch: Vec<TicketId>,
}

/// The failure, when the newest ended run (the last of `runs`, oldest first, that ended) filed
/// nothing, whether or not its model started, and no resume is newer (D10). A resume at
/// `resumed_at` covers a run that ended at or before it, and a run with no end time.
#[must_use]
pub fn failed(runs: &[BookkeeperRun], resumed_at: Option<SystemTime>) -> Option<BookkeeperFailure> {
    let newest = runs.iter().rev().find(|run| run.ended)?;
    if newest.filed {
        return None;
    }
    if let Some(resumed) = resumed_at
        && newest.ended_at.is_none_or(|ended| ended <= resumed)
    {
        return None;
    }
    Some(BookkeeperFailure {
        run: newest.name.clone(),
        last_line: newest.last_line.clone(),
        batch: newest.batch.clone(),
    })
}

/// Each of the `open` questions that two runs took and both left while filing others (D10), in
/// the order of `open`. A run that filed nothing is the empty-run rule's (D11), not this one's.
#[must_use]
pub fn left_twice(runs: &[BookkeeperRun], open: &[TicketId]) -> Vec<TicketId> {
    open.iter()
        .copied()
        .filter(|question| {
            runs.iter()
                .filter(|run| run.ended && run.filed && run.batch.contains(question))
                .count()
                >= 2
        })
        .collect()
}
