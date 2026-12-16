//! Gathers what [`derive_phase`](super::derive_phase) decides on, from the board, the slice and
//! check records, the forge and the workspace (docs/zaf-actions.md §3).
//!
//! This guards the merge path, so nothing here reads the environment: a process can set a
//! variable, and no variable can move a task into `land`.

use super::{PhaseFacts, PrFacts, WorkspaceFacts};
use crate::app::actions::{RunOutcome, SliceRecords, Tier};
use crate::domain::{CommitId, TicketId, TicketState};
use crate::ports::{Board, Forge, PortError, Vcs};

/// A read the phase needs that failed: the board, the forge or the workspace could not say.
///
/// A failed read is not a fact about the task, so the phase is not derived and the action is
/// refused (`NOT_RUN`, exit 125): a guard that cannot see the state lets nothing through.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{task}'s phase cannot be read: {source}")]
pub struct PhaseUnreadable {
    /// The task whose phase was being derived.
    pub task: TicketId,
    /// What the failed read answered.
    pub source: PortError,
}

impl PhaseUnreadable {
    /// The refusal of the action `name`: it never ran, exit 125.
    pub fn not_run(&self, name: &str, tier: Option<Tier>) -> RunOutcome {
        RunOutcome::not_run(name, tier, self.to_string())
    }
}

/// The facts about `task` as they stand now.
///
/// A workspace record that does not hold, or whose directory is gone, is no workspace, and a
/// recorded pull request the forge reports no head for is no head, so each falls to an earlier
/// phase. A read the board, the forge or the workspace fails is not a fact: it is the
/// [`PhaseUnreadable`] error, for the caller to refuse with; so is a pull request record that is
/// there but cannot be read or holds no number.
pub fn gather_phase_facts(
    board: &dyn Board,
    forge: &dyn Forge,
    vcs: &dyn Vcs,
    records: &SliceRecords,
    task: TicketId,
) -> Result<PhaseFacts, PhaseUnreadable> {
    read_facts(board, forge, vcs, records, task, || {
        Ok(board.claims()?.iter().any(|claim| claim.task == task))
    })
}

/// [`gather_phase_facts`] for a view that draws many tasks and has read the claims already:
/// `held` says whether one of them is on `task`. The claims are a list and the comments of every
/// claimed task, so reading them again for each task drawn is slow. A guard reads them itself.
pub fn gather_phase_facts_held(
    board: &dyn Board,
    forge: &dyn Forge,
    vcs: &dyn Vcs,
    records: &SliceRecords,
    task: TicketId,
    held: bool,
) -> Result<PhaseFacts, PhaseUnreadable> {
    read_facts(board, forge, vcs, records, task, || Ok(held))
}

/// The facts, `held` asked only of a task labelled claimed.
fn read_facts(
    board: &dyn Board,
    forge: &dyn Forge,
    vcs: &dyn Vcs,
    records: &SliceRecords,
    task: TicketId,
    held: impl FnOnce() -> Result<bool, PortError>,
) -> Result<PhaseFacts, PhaseUnreadable> {
    let unreadable = |source| PhaseUnreadable { task, source };
    let label = board.task(task).map_err(unreadable)?.state;
    let claimed = label == Some(TicketState::Claimed);
    let claim_comment = claimed && held().map_err(unreadable)?;
    let workspace_dir = records.workspace(task);
    // A record that cannot be read is no fact: the guard would fall to an earlier phase and let
    // `slice-pr` open a second pull request.
    let pr_number = records
        .pr(task)
        .map_err(|error| unreadable(PortError::Backend(error.to_string())))?;
    let pr = match pr_number {
        Some(pr) => Some(PrFacts {
            recorded_at: records.pr_recorded_at(task),
            head: forge.head(pr).map_err(unreadable)?,
        }),
        None => None,
    };
    let workspace = match workspace_dir {
        Some(dir) => {
            let latest_commit = vcs.latest_commit(&dir).map_err(unreadable)?.to_string();
            // No head, or an empty one, is held by nothing; a head the repository does not have
            // is not held either (the port answers `false`), and nothing is fetched to find out.
            let holds_head = match pr.as_ref().and_then(|pr| pr.head.as_deref()) {
                Some(head) if !head.is_empty() => {
                    vcs.holds(&dir, &CommitId::from(head)).map_err(unreadable)?
                }
                _ => false,
            };
            Some(WorkspaceFacts {
                latest_commit: Some(latest_commit),
                holds_head,
            })
        }
        None => None,
    };
    let facts = PhaseFacts {
        done: label == Some(TicketState::Done),
        claimed,
        claim_comment,
        workspace,
        pr,
        task_check: records.task_check(task),
        pr_check: pr_number.and_then(|pr| records.pr_check(pr)),
    };
    Ok(facts)
}

#[cfg(test)]
mod tests;
