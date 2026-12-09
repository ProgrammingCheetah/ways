//! Which epics are done (0.6.3 design D25).

use crate::domain::TicketId;

/// What the board holds of one epic's tasks, counted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicTasks {
    /// The epic.
    pub epic: TicketId,
    /// Its tasks that are done.
    pub done: u32,
    /// Its tasks that were dropped.
    pub dropped: u32,
    /// Its tasks still open.
    pub open: u32,
    /// Whether a question on it or on one of its tasks is still open.
    pub questions_open: bool,
}

/// The epics among `epics` that are done, in the order given: no task open, at least one done
/// (so an epic with no task, or with every task dropped, is not) and no question open.
///
/// Interface: `done_epics(epics)`; consumed by the gather.
pub fn done_epics(epics: &[EpicTasks]) -> Vec<TicketId> {
    epics
        .iter()
        .filter(|tasks| tasks.open == 0 && tasks.done > 0 && !tasks.questions_open)
        .map(|tasks| tasks.epic)
        .collect()
}
