//! `zaf bookkeeper file` and `zaf bookkeeper check` (design 0.6.2, D6 and D7): the Bookkeeper's
//! one write to the board. A set is parsed and checked whole against the run's batch and the
//! board, then filed in order, each escalation first, or nothing is filed.
//!
//! The facts the checks read are gathered here, from the run folder's `batch`, the board and the
//! rulings cache; the checks themselves are the domain's ([`answer_check::check`]), and the set's
//! shape is the parse's ([`answer_set::parse`]). Nothing is stored between calls: what this run
//! already filed is read back from the board, so filing a set again after a board failure files
//! the rest.

use std::path::Path;

use super::rulings;
use super::runs::{BATCH_FILE, BOOKKEEPER_ROLE};
use crate::app::board::marker_of;
use crate::app::chair::ReleaseVersion;
use crate::app::releases::release_key;
use crate::composition::Composition;
use crate::domain::answer_check::{self, AnswerFacts, EpicStanding};
use crate::domain::answer_set::{self, AnswerEntry};
use crate::domain::{
    AnswerRefusal, Caller, Epic, EpicStage, Escalation, Escalator, InstanceName, RuledQuestion,
    RulingBy, RulingRecord, RulingText, TicketId,
};
use crate::ports::{Board, NewQuestion, PortError};

/// The environment variable that names the release a run builds toward; the rulings cache is
/// built for it.
const VERSION_VAR: &str = "ZAF_VERSION";

/// What a filed answer set did, by question.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AnswersFiled {
    /// The questions ruled.
    pub ruled: Vec<TicketId>,
    /// The questions escalated.
    pub escalated: Vec<TicketId>,
    /// The questions skipped, because this same run already filed them with the same text, or
    /// because an escalation's question was escalated already.
    pub skipped: Vec<TicketId>,
}

/// Why an answer set was not filed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRefusal {
    /// The caller is not brokered with the role `bookkeeper` (D7, check 1).
    NotTheBookkeeper,
    /// No Bookkeeper run of that name has a run folder to check against.
    NoSuchRun(InstanceName),
    /// The set was refused: every refusal, and nothing filed.
    Refused(Vec<AnswerRefusal>),
    /// The board could not be read or written.
    Board(PortError),
}

/// Files the answer set `set`, its TOML, for `caller`'s run: refused unless the caller is the
/// Bookkeeper and the whole set passes its checks.
///
/// Interface: `bookkeeper.file`, `pub fn file(composition: &Composition, caller: &Caller, set:
/// &str) -> Result<AnswersFiled, FileRefusal>`.
///
/// # Errors
///
/// [`FileRefusal::NotTheBookkeeper`] before anything is read for a caller not brokered with the
/// role `bookkeeper`; [`FileRefusal::Refused`] with every refusal, nothing filed;
/// [`FileRefusal::Board`] when the board fails, whatever it filed before standing, so filing the
/// same set again files the rest.
pub fn file(
    composition: &Composition,
    caller: &Caller,
    set: &str,
) -> Result<AnswersFiled, FileRefusal> {
    let run = bookkeeper_run(caller)?;
    let board = board_of(composition)?;
    let ruled = ruled_of(composition)?;
    file_run(board.as_ref(), &composition.state_dir(), &ruled, &run, set)
}

/// The run a caller files for: its own instance, when it is brokered with the role `bookkeeper`
/// (D7, check 1). Nothing else is the Bookkeeper: not the Engineer, not another role, not the
/// role `bookkeeper` outside the broker.
fn bookkeeper_run(caller: &Caller) -> Result<InstanceName, FileRefusal> {
    match caller {
        Caller::Brokered(instance) if instance.role.as_str() == BOOKKEEPER_ROLE => {
            Ok(InstanceName::from(instance.to_string()))
        }
        _ => Err(FileRefusal::NotTheBookkeeper),
    }
}

/// [`file`] for the run `run`, over `board` and the ruled questions `ruled`.
fn file_run(
    board: &dyn Board,
    state_dir: &Path,
    ruled: &[RuledQuestion],
    run: &InstanceName,
    set: &str,
) -> Result<AnswersFiled, FileRefusal> {
    let (parsed, facts) = read(board, state_dir, ruled, run, set)?;
    answer_check::check(&parsed, &facts).map_err(FileRefusal::Refused)?;
    write(board, run, &parsed.entries, &facts)
}

/// Checks the answer set `set` against the batch of the Bookkeeper run `run`, filing nothing.
/// Open to every caller.
///
/// # Errors
///
/// [`FileRefusal::NoSuchRun`] when `run` has no run folder, [`FileRefusal::Refused`] with every
/// refusal, [`FileRefusal::Board`] when the board cannot be read.
pub fn check_only(
    composition: &Composition,
    run: &InstanceName,
    set: &str,
) -> Result<(), FileRefusal> {
    let board = board_of(composition)?;
    let ruled = ruled_of(composition)?;
    check_run(board.as_ref(), &composition.state_dir(), &ruled, run, set)
}

/// [`check_only`] over `board` and the ruled questions `ruled`.
fn check_run(
    board: &dyn Board,
    state_dir: &Path,
    ruled: &[RuledQuestion],
    run: &InstanceName,
    set: &str,
) -> Result<(), FileRefusal> {
    let (parsed, facts) = read(board, state_dir, ruled, run, set)?;
    answer_check::check(&parsed, &facts).map_err(FileRefusal::Refused)
}

fn board_of(composition: &Composition) -> Result<Box<dyn Board>, FileRefusal> {
    composition.board().map_err(|error| {
        FileRefusal::Board(PortError::Unavailable(format!(
            "the board is not set up: {error}"
        )))
    })
}

/// The key of the release `named` names, the text of `ZAF_VERSION` (0.6.6 D8, D31).
fn filing_release(composition: &Composition, named: &str) -> ReleaseVersion {
    release_key(composition, named.trim())
}

/// Every ruled question, through the rulings cache of the release `ZAF_VERSION` names, kept by
/// its key (the cache rebuilds itself whole for another one).
fn ruled_of(composition: &Composition) -> Result<Vec<RuledQuestion>, FileRefusal> {
    let version = std::env::var(VERSION_VAR).unwrap_or_default();
    rulings::rulings(composition, &filing_release(composition, &version))
        .map_err(FileRefusal::Board)
}

/// Parses `set` and gathers the facts its checks read, for the run `run`.
fn read(
    board: &dyn Board,
    state_dir: &Path,
    ruled: &[RuledQuestion],
    run: &InstanceName,
    set: &str,
) -> Result<(answer_set::AnswerSet, AnswerFacts), FileRefusal> {
    let parsed = answer_set::parse(set).map_err(FileRefusal::Refused)?;
    let batch = batch_of(state_dir, run)?;
    let facts = gather(board, ruled, batch, run, &parsed.entries).map_err(FileRefusal::Board)?;
    Ok((parsed, facts))
}

/// The questions of `run`'s `batch`, one number per line (I7).
fn batch_of(state_dir: &Path, run: &InstanceName) -> Result<Vec<TicketId>, FileRefusal> {
    let dir = state_dir
        .join("runs")
        .join(crate::domain::Instance::slug_of(run.as_str()));
    let path = dir.join(BATCH_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(FileRefusal::NoSuchRun(run.clone()));
        }
        Err(error) => {
            return Err(FileRefusal::Board(PortError::Unavailable(format!(
                "cannot read {}: {error}",
                path.display()
            ))));
        }
    };
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            line.parse::<TicketId>().map_err(|_| {
                FileRefusal::Board(PortError::Unavailable(format!(
                    "{} holds `{line}`, which is no question number",
                    path.display()
                )))
            })
        })
        .collect()
}

/// The facts of D7's checks 2 to 8, read from the board and the rulings, for the entries of one
/// set. A question's ticket is read only when the check goes on to need it: when it is in the
/// batch and open.
///
/// Escalated is the label or, failing it, a trusted escalation comment a dying write left without
/// its label (D13): zaf fails closed until the gather's heal labels it. A door's precedent is ruled,
/// so closed, and the open doors no longer list it: its own `door` label is read
/// ([`Board::is_door`]) for each precedent a ruling of an open door names.
fn gather(
    board: &dyn Board,
    ruled: &[RuledQuestion],
    batch: Vec<TicketId>,
    run: &InstanceName,
    entries: &[AnswerEntry],
) -> Result<AnswerFacts, PortError> {
    let open: Vec<TicketId> = board
        .questions()?
        .into_iter()
        .map(|ticket| ticket.id)
        .collect();
    let mut escalations: Vec<(TicketId, Escalation)> = board
        .escalations()?
        .into_iter()
        .map(|escalated| (escalated.question, escalated.escalation))
        .collect();
    escalations.extend(board.unlabelled_escalations()?);
    let mut doors = board.open_doors()?;
    let precedents: Vec<TicketId> = entries
        .iter()
        .filter_map(|entry| match entry {
            AnswerEntry::Rule {
                question,
                precedent: Some(precedent),
                ..
            } if doors.contains(question) && !doors.contains(&precedent.question) => {
                Some(precedent.question)
            }
            _ => None,
        })
        .collect();
    for precedent in precedents {
        let door = match board.is_door(precedent) {
            Ok(door) => door,
            Err(PortError::NotFound(_)) => false,
            Err(error) => return Err(error),
        };
        if door && !doors.contains(&precedent) {
            doors.push(precedent);
        }
    }
    let epics = board.epics()?;
    let mut markers = Vec::new();
    let mut epic_of = Vec::new();
    let mut raised_on = Vec::new();
    for question in entries.iter().map(question_of) {
        if !(batch.contains(&question) && open.contains(&question)) {
            continue;
        }
        let ticket = board.task(question)?;
        if let Some(marker) = marker_of(board, &ticket)? {
            markers.push((question, marker));
        }
        if let Some(held) = NewQuestion::raised_on(ticket.body.as_str()) {
            raised_on.push((question, held));
            let held = board.task(held)?;
            let epic = held.epic.or_else(|| {
                epics
                    .iter()
                    .find(|epic| epic.id == held.id)
                    .map(|epic| epic.id)
            });
            if let Some(epic) = epic {
                epic_of.push((question, epic));
            }
        }
    }
    let escalated_by_run = |question: TicketId| {
        escalations
            .iter()
            .find(|(escalated, _)| *escalated == question)
            .map(|(_, escalation)| escalation)
            .filter(|escalation| escalation.by == Escalator::Bookkeeper(run.clone()))
    };
    // A ruling counts as filed only once its question is closed: one whose comment posted and
    // whose close died is filed again, which closes it and frees its ticket.
    let filed_by_this_run = entries
        .iter()
        .filter(|entry| match entry {
            AnswerEntry::Escalate { question, .. } => escalated_by_run(*question)
                .is_some_and(|filed| same_escalation(filed, &escalation_of(run, entry))),
            AnswerEntry::Rule { question, .. } => {
                !open.contains(question)
                    && ruled
                        .iter()
                        .find(|ruled| ruled.question == *question)
                        .is_some_and(|ruled| same_ruling(&ruled.ruling, &ruling_of(run, entry)))
            }
        })
        .cloned()
        .collect();
    let mut escalated: Vec<TicketId> = escalations.iter().map(|(question, _)| *question).collect();
    escalated.sort();
    escalated.dedup();
    Ok(AnswerFacts {
        batch,
        open,
        escalated,
        doors,
        ruled: ruled.to_vec(),
        markers,
        epic_of,
        raised_on,
        epics: epics.iter().map(standing).collect(),
        filed_by_this_run,
    })
}

fn standing(epic: &Epic) -> EpicStanding {
    EpicStanding {
        epic: epic.id,
        signed: epic.signed(),
        done: epic.stage() == EpicStage::Done,
    }
}

fn question_of(entry: &AnswerEntry) -> TicketId {
    match entry {
        AnswerEntry::Rule { question, .. } | AnswerEntry::Escalate { question, .. } => *question,
    }
}

/// Files `entries` in order, each escalation first (D13), then each ruling with the Bookkeeper's
/// mark (D12). An entry this run already filed is skipped, and so is an escalation of a question
/// already escalated, by zaf or by any run: it is the Engineer's already, and a second escalation
/// would be a conflict that stops the rest. Every write is safe to repeat.
fn write(
    board: &dyn Board,
    run: &InstanceName,
    entries: &[AnswerEntry],
    facts: &AnswerFacts,
) -> Result<AnswersFiled, FileRefusal> {
    let mut filed = AnswersFiled::default();
    let escalating = entries
        .iter()
        .filter(|entry| matches!(entry, AnswerEntry::Escalate { .. }));
    let ruling = entries
        .iter()
        .filter(|entry| matches!(entry, AnswerEntry::Rule { .. }));
    for entry in escalating {
        let question = question_of(entry);
        if facts.filed_by_this_run.contains(entry) || facts.escalated.contains(&question) {
            filed.skipped.push(question);
            continue;
        }
        board
            .escalate(question, &escalation_of(run, entry))
            .map_err(FileRefusal::Board)?;
        filed.escalated.push(question);
    }
    for entry in ruling {
        let question = question_of(entry);
        if facts.filed_by_this_run.contains(entry) {
            filed.skipped.push(question);
            continue;
        }
        board
            .record_ruling(question, &ruling_of(run, entry))
            .map_err(FileRefusal::Board)?;
        filed.ruled.push(question);
    }
    Ok(filed)
}

/// The escalation an escalating entry files, by `run`. A ruling entry has none, so it reads as
/// zaf's own empty one, which nothing files.
fn escalation_of(run: &InstanceName, entry: &AnswerEntry) -> Escalation {
    match entry {
        AnswerEntry::Escalate {
            reason,
            recommended,
            rests_on,
            ..
        } => Escalation {
            by: Escalator::Bookkeeper(run.clone()),
            reason: reason.clone(),
            recommended: recommended.clone(),
            rests_on: rests_on.clone(),
        },
        AnswerEntry::Rule { .. } => Escalation::not_recorded(),
    }
}

/// The ruling a ruling entry files, by `run`: its text, then its `Per:` and `Precedent:` line
/// and its `Re-plan scope:` line (D12), each only when the entry has it.
fn ruling_of(run: &InstanceName, entry: &AnswerEntry) -> RulingRecord {
    let AnswerEntry::Rule {
        text,
        per,
        precedent,
        replan,
        ..
    } = entry
    else {
        return RulingRecord::engineer("");
    };
    let mut sources = Vec::new();
    if !per.is_empty() {
        let per: Vec<&str> = per.iter().map(AsRef::as_ref).collect();
        sources.push(format!("Per: {}.", per.join(", ")));
    }
    if let Some(precedent) = precedent {
        sources.push(format!("Precedent: {}.", precedent.question));
    }
    let mut lines = vec![text.as_str().trim_end().to_owned()];
    if !sources.is_empty() {
        lines.push(sources.join(" "));
    }
    if let Some(replan) = replan {
        lines.push(format!("Re-plan scope: {}", replan.scope.as_str()));
    }
    RulingRecord {
        text: RulingText::from(lines.join("\n")),
        by: RulingBy::Bookkeeper(run.clone()),
        replan: replan.clone(),
    }
}

/// Whether the board's escalation is the one filed, its texts trimmed as a board keeps them.
fn same_escalation(on_board: &Escalation, filing: &Escalation) -> bool {
    on_board.by == filing.by
        && on_board.reason.as_str().trim() == filing.reason.as_str().trim()
        && on_board.recommended.as_str().trim() == filing.recommended.as_str().trim()
        && on_board.rests_on == filing.rests_on
}

/// Whether the board's ruling is the one filed, its text trimmed as a board keeps it.
fn same_ruling(on_board: &RulingRecord, filing: &RulingRecord) -> bool {
    on_board.by == filing.by
        && on_board.text.as_str().trim() == filing.text.as_str().trim()
        && on_board.replan == filing.replan
}

#[cfg(test)]
mod tests;
