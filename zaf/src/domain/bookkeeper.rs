//! The Bookkeeper's rules that need no backend (design 0.6.2, M2): when a batch is due (D2),
//! which questions two empty runs took (D11), the answer set and its checks, the markers of a
//! question's cause, and the state of a re-plan a ruling asks for (D18).

pub mod answer_check;
pub mod answer_set;
mod batch;
mod cause_marker;
mod empty_run;
mod failed;
mod waits_on;

pub use cause_marker::CauseMarker;

use std::time::SystemTime;

pub use batch::{BatchDue, BatchRule, StartAt, due};
pub use empty_run::{BookkeeperRun, did_not_run};
pub use failed::{BookkeeperFailure, failed, left_twice};
pub use waits_on::{WaitsOn, waits_on};

/// Where a re-plan a Bookkeeper's ruling asks for stands (design 0.6.2, D18). It is worked out
/// from the ruling's time and the epic's planning facts, never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplanState {
    /// No planning launch on the epic is newer than the ruling: the epic is a candidate for
    /// planning.
    Due,
    /// A planning run launched after the ruling has not ended.
    Launched,
    /// A plan record on the epic is newer than the ruling.
    Filed,
    /// The planning run launched after the ruling ended with no newer plan record: zaf escalates
    /// it to the Engineer (I10).
    NotFiled,
    /// The ruling has no time to compare: zaf escalates it, and the rule fails closed.
    NoTime,
}

/// The state of the re-plan a ruling made at `ruled_at` asks for, given the epic's planning
/// launches, whether the newest planning launch after the ruling has ended, and its plan records'
/// times (D18). Newer means strictly after the ruling.
///
/// The first that holds wins (#1892): no time, as the rule fails closed; then filed, so a newer
/// plan record is filed even while a run has not ended; then launched; then not filed; then due.
pub fn replan_state(
    ruled_at: Option<SystemTime>,
    planning_launches: &[SystemTime],
    planning_ended: bool,
    plan_records: &[SystemTime],
) -> ReplanState {
    let Some(ruled_at) = ruled_at else {
        return ReplanState::NoTime;
    };
    let any_newer = |times: &[SystemTime]| times.iter().any(|&at| at > ruled_at);
    if any_newer(plan_records) {
        ReplanState::Filed
    } else if !any_newer(planning_launches) {
        ReplanState::Due
    } else if planning_ended {
        ReplanState::NotFiled
    } else {
        ReplanState::Launched
    }
}

#[cfg(test)]
mod tests;
