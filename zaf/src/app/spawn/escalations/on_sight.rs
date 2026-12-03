//! The escalations every gather of the tick makes, with no model (design 0.6.2, D9 and D11).
//!
//! - **A gate question** (D9): while the Bookkeeper is on, every open question whose marker
//!   ([`CauseMarker::of`], the domain's one reader) lets work go on past a check (`No check:`,
//!   `Red base:`, `Base deadline:`) is escalated, whoever raised it, with its marker's fixed reason
//!   and recommended answer. With the Bookkeeper off, nothing is.
//! - **The Bookkeeper did not run** (D11): every open question not escalated that two empty
//!   Bookkeeper runs took ([`did_not_run`], over the runs [`bookkeeper_runs`] reads) is escalated,
//!   its reason naming the runs and quoting the last one's end and output.
//!
//! A question already escalated is passed over, so escalating again writes nothing; and the board
//! is asked for its escalations only when there is something to escalate. Nothing is stored.

use std::collections::BTreeSet;
use std::path::Path;

use crate::app::bookkeeper::{RunRead, bookkeeper_runs_ruled};
use crate::domain::{
    CauseMarker, Escalation, EscalationReason, Escalator, InstanceName, QuestionText,
    RuledQuestion, RulingText, Ticket, TicketId, did_not_run,
};
use crate::manifest::BookkeeperSection;
use crate::ports::{Board, Holder, NewQuestion, PortError};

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
    let gates: Vec<(TicketId, Escalation)> = if section.enabled {
        questions
            .iter()
            .filter_map(|ticket| {
                let text = QuestionText::from(NewQuestion::text_of(ticket));
                let escalation = gate_escalation(CauseMarker::of(&text)?)?;
                Some((ticket.id, escalation))
            })
            .collect()
    } else {
        Vec::new()
    };
    let runs = match bookkeeper_runs_ruled(state_dir, board, alive, rulings) {
        Ok(runs) => runs,
        Err(error) => {
            done.failed.push(format!(
                "the Bookkeeper's runs could not be read, so none was counted: {error}"
            ));
            Vec::new()
        }
    };
    if gates.is_empty() && !runs.iter().any(|read| read.run.empty()) {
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
    for (question, escalation) in gates {
        if !passed.insert(question) {
            continue;
        }
        escalate(board, question, &escalation, "a gate question", &mut done);
    }
    let open: Vec<TicketId> = questions
        .iter()
        .map(|ticket| ticket.id)
        .filter(|question| !passed.contains(question))
        .collect();
    let all: Vec<_> = runs.iter().map(|read| read.run.clone()).collect();
    for (question, took) in did_not_run(&all, &open) {
        let escalation = zaf_escalation(did_not_run_reason(&took, &runs), DID_NOT_RUN_RECOMMENDED);
        escalate(
            board,
            question,
            &escalation,
            "the Bookkeeper did not run",
            &mut done,
        );
    }
    done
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
