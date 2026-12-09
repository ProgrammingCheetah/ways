//! The escalations every gather of the tick makes, with no model (design 0.6.2, D9 and D11).
//!
//! - **A gate question** (D9): while the Bookkeeper is on, every open question whose marker
//!   ([`CauseMarker::of`], the domain's one reader) lets work go on past a check (`No check:`,
//!   `Red base:`, `Base deadline:`) is escalated, whoever raised it, with its marker's fixed reason
//!   and recommended answer. With the Bookkeeper off, nothing is.
//! - **The Bookkeeper did not run** (D11): every open question not escalated that two empty
//!   Bookkeeper runs took ([`did_not_run`], over the runs [`bookkeeper_runs`] reads) is escalated,
//!   its reason naming the runs and quoting the last one's end and output.
//! - **The Bookkeeper failed** (0.6.3, D10): every other open question of the failed run's batch
//!   ([`failure_of`]), and each two runs took and both left ([`left_twice`]), through
//!   [`failure_escalations`].
//!
//! A question already escalated is passed over, so escalating again writes nothing; and the board
//! is asked for its escalations only when there is something to escalate. Nothing is stored.

use std::collections::BTreeSet;
use std::path::Path;

use crate::app::board::marker_of;
use crate::app::bookkeeper::runs::failure_of;
use crate::app::bookkeeper::{RunRead, bookkeeper_runs_ruled};
use crate::domain::{
    BookkeeperFailure, CauseMarker, Escalation, EscalationReason, Escalator, InstanceName,
    RuledQuestion, RulingText, Ticket, TicketId, did_not_run, left_twice,
};
use crate::manifest::BookkeeperSection;
use crate::ports::{Board, Holder, PortError};

/// Why a `No check:` question is escalated (D9).
pub const NO_CHECK_REASON: &str =
    "No check is registered at the head: a gate question, which only the Engineer rules.";

/// The recommended answer to a `No check:` question: the design's text (D9).
pub const NO_CHECK_RECOMMENDED: &str = "Look at the runner and the workflow's path filter first; \
     rule it only if this change truly needs no check.";

/// Why a `Red base:` question is escalated (D9).
pub const RED_BASE_REASON: &str =
    "The integration branch is red: a gate question, which only the Engineer rules.";

/// The recommended answer to a `Red base:` question (D9).
pub const RED_BASE_RECOMMENDED: &str = "Look at the base's failing checks first; \
     rule it only if this change truly does not need a green base.";

/// Why a `Base deadline:` question is escalated (D9).
pub const BASE_DEADLINE_REASON: &str =
    "The integration branch's checks are overdue: a gate question, which only the Engineer rules.";

/// The recommended answer to a `Base deadline:` question (D9).
pub const BASE_DEADLINE_RECOMMENDED: &str = "Look at the runner and the base's checks first; \
     rule it only if this change truly need not wait for them.";

/// Why a `Pretty:` question is escalated (0.6.3, D63).
pub const PRETTY_REASON: &str = "A pretty run raised this question: only the Engineer rules it.";

/// The recommended answer to a `Pretty:` question (D63).
pub const PRETTY_RECOMMENDED: &str = "Look at the pretty run's findings first, then rule it.";

/// The recommended answer to a question the Bookkeeper did not run on (D11).
pub const DID_NOT_RUN_RECOMMENDED: &str = "none: the Bookkeeper did not run";

/// What the gather's escalations did: one line for each question escalated, and one for each
/// read or write that failed, which the next gather tries again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OnSight {
    /// The questions escalated, one line each.
    pub escalated: Vec<String>,
    /// What failed, one line each.
    pub failed: Vec<String>,
}

/// zaf's escalation of a question with the gate marker `marker` (D9); none for a marker that is
/// not a gate's.
pub fn gate_escalation(marker: CauseMarker) -> Option<Escalation> {
    let (reason, recommended) = match marker {
        CauseMarker::NoCheck => (NO_CHECK_REASON, NO_CHECK_RECOMMENDED),
        CauseMarker::RedBase => (RED_BASE_REASON, RED_BASE_RECOMMENDED),
        CauseMarker::BaseDeadline => (BASE_DEADLINE_REASON, BASE_DEADLINE_RECOMMENDED),
        _ => return None,
    };
    Some(zaf_escalation(reason.to_owned(), recommended))
}

/// zaf's escalation of a question with the marker `marker` when it is a `Pretty:` one, whatever
/// the Bookkeeper's setting (0.6.3, D63); none for any other marker.
pub fn pretty_escalation(marker: CauseMarker) -> Option<Escalation> {
    matches!(marker, CauseMarker::Pretty(_))
        .then(|| zaf_escalation(PRETTY_REASON.to_owned(), PRETTY_RECOMMENDED))
}

/// D11's reason for a question the runs `took` took, the last of them quoted from `runs`:
/// `the Bookkeeper did not run: runs <a> and <b> took it and filed nothing (<exit>; "<line>")`.
pub fn did_not_run_reason(took: &[InstanceName], runs: &[RunRead]) -> String {
    let last = took
        .last()
        .and_then(|name| runs.iter().find(|read| &read.run.name == name));
    let ended = last
        .and_then(|read| read.ended_as.as_deref())
        .unwrap_or("lost");
    let line = last.map_or(crate::app::bookkeeper::runs::NO_OUTPUT, |read| {
        read.last_line.as_str()
    });
    let names: Vec<&str> = took.iter().map(InstanceName::as_str).collect();
    let names = match names.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    };
    let reason = format!(
        "the Bookkeeper did not run: runs {names} took it and filed nothing ({ended}; \"{line}\")"
    );
    one_line(&reason)
}

/// Escalates, at a gather, each gate question of `questions` (the open questions) while
/// `section` has the Bookkeeper on (D9), and each one two empty Bookkeeper runs of the run
/// folders under `state_dir` took (D11), read with `alive` and the rulings `rulings` reads (the
/// caller's cache, so no gather lists every ruling on the board). A question already escalated is
/// passed over.
pub fn escalate_on_sight(
    board: &dyn Board,
    section: &BookkeeperSection,
    questions: &[Ticket],
    state_dir: &Path,
    alive: &dyn Fn(&Holder) -> bool,
    rulings: &dyn Fn() -> Result<Vec<RuledQuestion>, PortError>,
) -> OnSight {
    let mut done = OnSight::default();
    let mut gates: Vec<(TicketId, Escalation, &str)> = Vec::new();
    for ticket in questions {
        let marker = match marker_of(board, ticket) {
            Ok(Some(marker)) => marker,
            Ok(None) => continue,
            Err(error) => {
                done.failed.push(format!(
                    "{}'s opener could not be read, so it was not escalated on sight: {error}",
                    ticket.id
                ));
                continue;
            }
        };
        if let Some(escalation) = pretty_escalation(marker) {
            gates.push((ticket.id, escalation, "a pretty question"));
        } else if let Some(escalation) = gate_escalation(marker).filter(|_| section.enabled) {
            gates.push((ticket.id, escalation, "a gate question"));
        }
    }
    let runs = match bookkeeper_runs_ruled(state_dir, board, alive, rulings) {
        Ok(runs) => runs,
        Err(error) => {
            done.failed.push(format!(
                "the Bookkeeper's runs could not be read, so none was counted: {error}"
            ));
            Vec::new()
        }
    };
    // D10: the failed run's batch and the questions two runs left, from the one derivation.
    let failure = match failure_of(state_dir, &runs) {
        Ok(failure) => failure,
        Err(error) => {
            done.failed.push(format!(
                "the Bookkeeper's resume could not be read, so no failure was escalated: {error}"
            ));
            None
        }
    };
    let all: Vec<_> = runs.iter().map(|read| read.run.clone()).collect();
    let ids: Vec<TicketId> = questions.iter().map(|ticket| ticket.id).collect();
    let left = left_twice(&all, &ids);
    if gates.is_empty()
        && failure.is_none()
        && left.is_empty()
        && !runs.iter().any(|read| read.run.empty())
    {
        return done;
    }
    let escalated: BTreeSet<TicketId> = match board.escalations() {
        Ok(escalated) => escalated.iter().map(|entry| entry.question).collect(),
        Err(error) => {
            done.failed.push(format!(
                "the escalations could not be read, so nothing was escalated on sight: {error}"
            ));
            return done;
        }
    };
    let mut passed: BTreeSet<TicketId> = escalated;
    for (question, escalation, why) in gates {
        if !passed.insert(question) {
            continue;
        }
        escalate(board, question, &escalation, why, &mut done);
    }
    let open: Vec<TicketId> = ids
        .into_iter()
        .filter(|question| !passed.contains(question))
        .collect();
    for (question, took) in did_not_run(&all, &open) {
        passed.insert(question);
        let escalation = zaf_escalation(did_not_run_reason(&took, &runs), DID_NOT_RUN_RECOMMENDED);
        escalate(
            board,
            question,
            &escalation,
            "the Bookkeeper did not run",
            &mut done,
        );
    }
    let open: Vec<TicketId> = open
        .into_iter()
        .filter(|question| !passed.contains(question))
        .collect();
    for (question, escalation) in failure_escalations(failure.as_ref(), &left, &open) {
        let why = if escalation.reason.as_str() == LEFT_TWICE_REASON {
            LEFT_TWICE_REASON
        } else {
            "the Bookkeeper failed"
        };
        escalate(board, question, &escalation, why, &mut done);
    }
    done
}

/// The recommended answer to a question the Bookkeeper left twice (D10).
pub const LEFT_TWICE_RECOMMENDED: &str = "none: the Bookkeeper left it twice";

/// The reason a question is escalated at once when the Bookkeeper failed (D10): 0.6.2's "did not
/// run", now after one run, naming the run and quoting its last line.
pub fn failed_reason(failure: &BookkeeperFailure) -> String {
    let line = failure
        .last_line
        .as_deref()
        .unwrap_or(crate::app::bookkeeper::runs::NO_OUTPUT);
    one_line(&format!(
        "the Bookkeeper did not run: run {} failed (\"{line}\")",
        failure.run.as_str()
    ))
}

/// The reason for a question two Bookkeeper runs took and both left (D10).
pub const LEFT_TWICE_REASON: &str = "the Bookkeeper left it twice";

/// The escalations a failed Bookkeeper makes (D10), from the answers of `bookkeeper.failed` and
/// `bookkeeper.left_twice` taken as values: each of `open` (the still-open questions) that the
/// failed run's batch holds is escalated as "did not run", and each that `left_twice` names as
/// "left it twice". Questions outside `open` (ruled, or already escalated) and outside both sets
/// are left alone, and a question is escalated once. [`escalate_on_sight`] calls it at every
/// gather.
pub fn failure_escalations(
    failure: Option<&BookkeeperFailure>,
    left_twice: &[TicketId],
    open: &[TicketId],
) -> Vec<(TicketId, Escalation)> {
    let mut seen = BTreeSet::new();
    let mut made = Vec::new();
    if let Some(failure) = failure {
        for question in open.iter().filter(|q| failure.batch.contains(q)) {
            if seen.insert(*question) {
                made.push((
                    *question,
                    zaf_escalation(failed_reason(failure), DID_NOT_RUN_RECOMMENDED),
                ));
            }
        }
    }
    for question in open.iter().filter(|q| left_twice.contains(q)) {
        if seen.insert(*question) {
            made.push((
                *question,
                zaf_escalation(LEFT_TWICE_REASON.to_owned(), LEFT_TWICE_RECOMMENDED),
            ));
        }
    }
    made
}

/// Escalates `question` with `escalation`, its line in `done` saying `why`.
fn escalate(
    board: &dyn Board,
    question: TicketId,
    escalation: &Escalation,
    why: &str,
    done: &mut OnSight,
) {
    match board.escalate(question, escalation) {
        Ok(()) => done.escalated.push(format!("escalated {question}: {why}")),
        Err(error) => done.failed.push(format!(
            "{question} could not be escalated ({why}): {error}"
        )),
    }
}

/// zaf's escalation for `reason` with `recommended`, resting on nothing.
fn zaf_escalation(reason: String, recommended: &str) -> Escalation {
    Escalation {
        by: Escalator::Zaf,
        reason: EscalationReason::from(reason),
        recommended: RulingText::from(recommended),
        rests_on: Vec::new(),
    }
}

/// `text` on one line: an escalation's texts each hold one (I3).
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests;
