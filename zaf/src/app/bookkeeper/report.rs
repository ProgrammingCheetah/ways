//! The Bookkeeper's report (design 0.6.2, D20): every question of a version in its section and
//! each run's tally, worked out from the board and the run folders on each call. The vocabulary's
//! `bookkeeper.report`. Nothing is stored.
//!
//! A question is in one section only: escalated (answered or not, QA C12), else ruled by the
//! Bookkeeper, else ruled by the Engineer without escalation, else open. What a section's entry
//! needs beside its record (the wait, what a ruling went by, the state of its re-plan, the
//! Engineer's ruling on an escalation) is in [`BookkeeperReport::notes`], keyed by question.

mod render;

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use crate::app::bookkeeper::rulings::version_questions;
use crate::app::chair::ReleaseVersion;
use crate::domain::{
    BookkeeperRun, Epic, Escalated, Escalator, InstanceName, ReplanState, RuledQuestion, RulingBy,
    RulingSource, TicketId, replan_state,
};
use crate::ports::{Board, PortError};

/// One Bookkeeper run against its batch: ruled, escalated and left make up the batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunTally {
    /// The run's instance.
    pub run: InstanceName,
    /// The questions of its batch.
    pub batch: Vec<TicketId>,
    /// Those it ruled.
    pub ruled: Vec<TicketId>,
    /// Those it escalated.
    pub escalated: Vec<TicketId>,
    /// Those it left.
    pub left: Vec<TicketId>,
}

/// What a section's entry shows beside its record (D20); every field is "the board does not say"
/// when it is `None` or empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestionNotes {
    /// How long the question waited: from its opening to its ruling, the Engineer's for an
    /// escalated one. None while it waits for the Engineer, and when the board has no time for
    /// the opening or the ruling.
    pub wait: Option<Duration>,
    /// What a Bookkeeper's ruling went by: its `Per:` and `Precedent:` lines.
    pub went_by: Vec<RulingSource>,
    /// Where the re-plan a Bookkeeper's ruling asks for stands, read from the plan records on the
    /// epic alone: a planning launch is in a run folder this report does not read, so `Due`
    /// means no plan record newer than the ruling yet. None when the ruling asks for none, or
    /// its epic is not among the open ones.
    pub replan: Option<ReplanState>,
    /// The Engineer's ruling on an escalated question, once given.
    pub engineer_ruling: Option<RuledQuestion>,
}

/// A version's questions, each in one section, and each Bookkeeper run's tally (D20).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookkeeperReport {
    /// Ruled by the Bookkeeper.
    pub ruled: Vec<RuledQuestion>,
    /// Escalated, answered or not.
    pub escalated: Vec<Escalated>,
    /// Ruled by the Engineer without escalation.
    pub engineer_ruled: Vec<RuledQuestion>,
    /// Still open.
    pub open: Vec<TicketId>,
    /// Each Bookkeeper run's tally.
    pub runs: Vec<RunTally>,
    /// What the entries of `ruled` and `escalated` show beside their records.
    pub notes: BTreeMap<TicketId, QuestionNotes>,
}

impl BookkeeperReport {
    /// What the entry of `question` shows beside its record.
    pub fn notes_of(&self, question: TicketId) -> QuestionNotes {
        self.notes.get(&question).cloned().unwrap_or_default()
    }
}

/// The report on `version`'s questions from `board`, with `runs` as their run folders tell them
/// (D20).
///
/// # Errors
///
/// A board that cannot list the version's questions, its rulings, its escalations or its epics:
/// never an empty section for a read that failed.
pub fn report(
    board: &dyn Board,
    runs: &[BookkeeperRun],
    version: &ReleaseVersion,
) -> Result<BookkeeperReport, PortError> {
    let questions = version_questions(board, version)?;
    let rulings: BTreeMap<TicketId, RuledQuestion> = board
        .rulings(None)?
        .into_iter()
        .map(|ruled| (ruled.question, ruled))
        .collect();
    let escalations: BTreeMap<TicketId, Escalated> = board
        .escalations()?
        .into_iter()
        .map(|escalated| (escalated.question, escalated))
        .collect();
    let epics = if rulings.values().any(|ruled| ruled.ruling.replan.is_some()) {
        board.epics()?
    } else {
        Vec::new()
    };

    let mut sections = Sections::default();
    for &question in &questions {
        let opened = board.opened_at(question)?;
        let ruling = rulings.get(&question);
        if let Some(escalated) = escalations.get(&question) {
            let notes = QuestionNotes {
                wait: ruling.and_then(|ruled| waited(opened, ruled.at)),
                engineer_ruling: ruling.cloned(),
                ..QuestionNotes::default()
            };
            sections.notes.insert(question, notes);
            sections.escalated.push(escalated.clone());
        } else if let Some(ruled) = ruling {
            match ruled.ruling.by {
                RulingBy::Bookkeeper(_) => {
                    let notes = QuestionNotes {
                        wait: waited(opened, ruled.at),
                        went_by: went_by(ruled.ruling.text.as_str()),
                        replan: replan_of(ruled, &epics),
                        engineer_ruling: None,
                    };
                    sections.notes.insert(question, notes);
                    sections.ruled.push(ruled.clone());
                }
                RulingBy::Engineer => sections.engineer_ruled.push(ruled.clone()),
            }
        } else {
            sections.open.push(question);
        }
    }

    Ok(BookkeeperReport {
        ruled: sections.ruled,
        escalated: sections.escalated,
        engineer_ruled: sections.engineer_ruled,
        open: sections.open,
        runs: runs
            .iter()
            .map(|run| tally(run, &rulings, &escalations))
            .collect(),
        notes: sections.notes,
    })
}

/// The sections as they fill, in question order.
#[derive(Default)]
struct Sections {
    ruled: Vec<RuledQuestion>,
    escalated: Vec<Escalated>,
    engineer_ruled: Vec<RuledQuestion>,
    open: Vec<TicketId>,
    notes: BTreeMap<TicketId, QuestionNotes>,
}

/// From a question's opening to its ruling; none when either time is not known, or the ruling is
/// before the opening.
fn waited(opened: Option<SystemTime>, ruled: Option<SystemTime>) -> Option<Duration> {
    ruled?.duration_since(opened?).ok()
}

/// `run` against the board: what of its batch it ruled, what it escalated, and the rest it left.
/// Each question of the batch is in one of the three, a ruling first.
fn tally(
    run: &BookkeeperRun,
    rulings: &BTreeMap<TicketId, RuledQuestion>,
    escalations: &BTreeMap<TicketId, Escalated>,
) -> RunTally {
    let ruled_by_run = |question: &TicketId| {
        rulings.get(question).is_some_and(
            |ruled| matches!(&ruled.ruling.by, RulingBy::Bookkeeper(name) if *name == run.name),
        )
    };
    let escalated_by_run = |question: &TicketId| {
        escalations.get(question).is_some_and(
            |escalated| matches!(&escalated.escalation.by, Escalator::Bookkeeper(name) if *name == run.name),
        )
    };
    let mut seen = BTreeSet::new();
    let (mut ruled, mut escalated, mut left) = (Vec::new(), Vec::new(), Vec::new());
    for &question in run.batch.iter().filter(|&&question| seen.insert(question)) {
        if ruled_by_run(&question) {
            ruled.push(question);
        } else if escalated_by_run(&question) {
            escalated.push(question);
        } else {
            left.push(question);
        }
    }
    RunTally {
        run: run.name.clone(),
        batch: run.batch.clone(),
        ruled,
        escalated,
        left,
    }
}

/// What `text` went by: its `Per:` and `Precedent:` entries, each with its label, in the order
/// written. A line may hold both (`Per: #1790. Precedent: #1799.`).
fn went_by(text: &str) -> Vec<RulingSource> {
    const LABELS: [&str; 2] = ["Per:", "Precedent:"];
    let mut found = Vec::new();
    for line in text.lines().map(str::trim) {
        let mut starts: Vec<(usize, &str)> = LABELS
            .iter()
            .flat_map(|label| {
                line.match_indices(label)
                    .filter(|&(at, _)| at == 0 || line[..at].ends_with(". "))
                    .map(move |(at, _)| (at, *label))
            })
            .collect();
        starts.sort_unstable();
        for (index, &(at, label)) in starts.iter().enumerate() {
            let end = starts.get(index + 1).map_or(line.len(), |&(next, _)| next);
            let value = line[at + label.len()..end].trim().trim_end_matches('.');
            if !value.is_empty() {
                found.push(RulingSource::from(format!("{label} {value}")));
            }
        }
    }
    found
}

/// Where the re-plan `ruled` asks for stands, from the plan records on its epic among `epics`.
fn replan_of(ruled: &RuledQuestion, epics: &[Epic]) -> Option<ReplanState> {
    let replan = ruled.ruling.replan.as_ref()?;
    let epic = epics.iter().find(|epic| epic.id == replan.epic)?;
    let records: Vec<SystemTime> = epic
        .records
        .iter()
        .filter_map(|record| record.posted_at)
        .collect();
    Some(replan_state(ruled.at, &[], false, &records))
}

#[cfg(test)]
mod tests;
