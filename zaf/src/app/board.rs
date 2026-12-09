//! `zaf board ready|claim|report|handoff|question|ruling|done|file|lint`: reading and writing
//! the board, and the hand-off on a task's pull request.

use std::path::Path;

use crate::app::actions::{
    Phase, PhaseUnreadable, RecordUnreadable, SliceRecords, derive_phase, gather_phase_facts,
};
use crate::app::plan::tickets::page_entries;
use crate::app::spawn::runs;
use crate::domain::plan::read::PlanGraph;
use crate::domain::pretty::{
    PrettyReview, PrincipleName, ReviewPhase, parse_review, principles, review_comment,
};
use crate::domain::{
    CHALLENGER_ROLE, CauseMarker, Instance, NewTask, PageId, QuestionText, RoleName, RulingRecord,
    TaskBody, TaskField, TaskProblem, TaskTemplateError, Ticket, TicketId, TicketState, TicketType,
    holds_a_zaf_line,
};
use crate::ports::{Board, ClaimOutcome, Design, Forge, NewQuestion, PortError, PrNumber, Vcs};

/// Why a board verb stopped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BoardError {
    /// The instance already holds as many claims as its batch allows.
    #[error("{instance} already holds {} of {batch} claims: {}", held.len(), list(held))]
    BatchFull {
        /// Who asked.
        instance: Instance,
        /// The batch size the manifest gives its role.
        batch: u32,
        /// The tasks it holds.
        held: Vec<TicketId>,
    },
    /// `board done` found the task outside `land` with no merged pull request to show for it.
    #[error("{task} is in {phase}, not land")]
    NotInLand {
        /// The task.
        task: TicketId,
        /// The phase it is in.
        phase: Phase,
    },
    /// The task's phase could not be read, so nothing was changed.
    #[error(transparent)]
    Unreadable(#[from] PhaseUnreadable),
    /// `board handoff` found no pull request recorded for the task; nothing was written.
    #[error("{0} has no recorded pull request")]
    NoPullRequest(TicketId),
    /// The task's pull request record is there but cannot be read; nothing was written.
    #[error("the pull request record cannot be read: {0}")]
    Record(#[from] RecordUnreadable),
    /// `board file` was given a body outside the task template; nothing was filed.
    #[error("the body is not a task: {0}")]
    NotATask(#[from] TaskTemplateError),
    /// `board file` was given a state a task does not open in.
    #[error("a task opens ready or blocked, not {0}")]
    NotAnOpeningState(TicketState),
    /// `board file` was given a type the repository does not define; nothing was filed. It
    /// prints as `zaf board file: <repo> has no issue type <name>; it has <types>`.
    #[error("{repo} has no issue type {name}; it has {}", type_list(types))]
    NoSuchType {
        /// The repository, as the board names it.
        repo: String,
        /// The type asked for.
        name: TicketType,
        /// The types the repository does define.
        types: Vec<TicketType>,
    },
    /// `board file` named an epic that has a plan record: its tasks are the plan's graph, and a
    /// hand-filed one would edit it (D20, M12); nothing was filed.
    #[error("this epic is planned as a graph; re-plan with `plan file`")]
    PlannedAsGraph,
    /// A challenger's report on its epic was refused: the epic's graph is not the one it was
    /// launched on (M12); nothing was written.
    #[error(
        "the graph changed since the launch ({launch}, now {now}); the report was not written; question {question} is open on the epic"
    )]
    GraphChanged {
        /// The hash in the launch record, `sha256:<hex>`.
        launch: String,
        /// The hash of the graph now, `sha256:<hex>`.
        now: String,
        /// The question raised on the epic, or the one already open for this pair.
        question: TicketId,
    },
    /// The challenger's launch record cannot be read, so its report was not checked or written.
    #[error("the launch record cannot be read: {0}")]
    LaunchUnreadable(String),
    /// `board ruling` on an escalated question from a seat that is not the Engineer's: inside
    /// Claude Code or with no terminal (D17); nothing was written.
    #[error(
        "{0} is escalated to the Engineer, who rules it in zaf's chair or a terminal of their own; nothing was written"
    )]
    EscalatedElsewhere(TicketId),
    /// `board ruling` while the Bookkeeper is on, from a seat that is not the Engineer's: inside
    /// Claude Code or with no terminal (D17); nothing was written.
    #[error(
        "the Bookkeeper is on, so no ruling is taken inside Claude Code or with no terminal; rule in zaf's chair or a terminal of your own; nothing was written"
    )]
    BookkeeperOn,
    /// `board review` was given text that is not a review, one line per refusal; nothing was
    /// posted.
    #[error("the review is refused; nothing was posted:\n{}", .0.join("\n"))]
    BadReview(Vec<String>),
    /// `board review` could not read principles from its page: the project has no design source,
    /// or the page is missing or has no `###` heading; nothing was posted.
    #[error("the review's page `{page}` gives no principles: {reason}; nothing was posted")]
    NoPrinciples {
        /// The page, from `[pretty] page`.
        page: String,
        /// Why it gives none.
        reason: String,
    },
    /// The board refused or failed.
    #[error(transparent)]
    Port(#[from] PortError),
}

fn type_list(types: &[TicketType]) -> String {
    if types.is_empty() {
        return "none".to_owned();
    }
    let names: Vec<&str> = types.iter().map(TicketType::as_str).collect();
    names.join(", ")
}

fn list(numbers: &[TicketId]) -> String {
    let numbers: Vec<String> = numbers.iter().map(ToString::to_string).collect();
    numbers.join(", ")
}

/// `zaf board ready`: the tasks open for a claim, in issue order.
pub fn ready(board: &dyn Board) -> Result<Vec<Ticket>, BoardError> {
    Ok(board.ready()?)
}

/// `zaf board lint`: every problem the body of a task has, a planned body against I2 and an
/// older one against the template; none when it parses. A task the board cannot read is an
/// error, not a clean body.
///
/// With a design source, an entry of `Design pages` whose first word is not an id in the design
/// index is one more problem, naming that id.
pub fn lint(
    board: &dyn Board,
    design: Option<&dyn Design>,
    issue: TicketId,
) -> Result<Vec<TaskProblem>, BoardError> {
    let ticket = board.task(issue)?;
    let mut problems = TaskBody::problems(ticket.body.as_str());
    if let (Some(design), Ok(body)) = (design, TaskBody::parse(ticket.body.as_str())) {
        problems.extend(unknown_pages(design, &body)?);
    }
    Ok(problems)
}

/// One problem for each page id a body's `Design pages` names that the design index lacks.
///
/// The field is prose after its first word: an entry's first word is its id, unless it is `none`
/// or does not open with a letter or digit.
fn unknown_pages(design: &dyn Design, body: &TaskBody) -> Result<Vec<TaskProblem>, PortError> {
    let known: Vec<PageId> = design.index()?.into_iter().map(|(id, ..)| id).collect();
    let mut seen: Vec<&str> = Vec::new();
    let mut problems = Vec::new();
    for field in body.design_pages() {
        for entry in page_entries(field) {
            let Some(word) = entry.split_whitespace().next() else {
                continue;
            };
            let id = word.trim_end_matches(['.', ':']);
            let is_id = id.starts_with(|c: char| c.is_alphanumeric()) && id != "none";
            if !is_id || seen.contains(&id) {
                continue;
            }
            seen.push(id);
            if !id.parse::<PageId>().is_ok_and(|id| known.contains(&id)) {
                problems.push(TaskProblem::Bad {
                    field: TaskField::DesignPages,
                    value: id.to_owned(),
                    accepts: "a page id in the design index".to_owned(),
                });
            }
        }
    }
    Ok(problems)
}

/// `zaf board drop`: posts `reason` on the task, then closes it as not planned
/// ([`Board::drop_task`]). The reason goes first, so a comment that fails leaves the task open
/// and the verb can be run again.
pub fn drop_task(board: &dyn Board, task: TicketId, reason: &str) -> Result<(), BoardError> {
    board.comment(task, &format!("Dropped: {reason}"))?;
    board.drop_task(task)?;
    Ok(())
}

/// The command `zaf board claim` runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimCommand {
    /// The task.
    pub task: TicketId,
    /// Who claims it.
    pub instance: Instance,
    /// How many claims the instance may hold at once: its role's batch size.
    pub batch: u32,
}

/// `zaf board claim`: claims a ready task, up to the instance's batch size.
///
/// Claiming one's own claim again succeeds with [`ClaimOutcome::AlreadyHeld`]
/// and never counts against the batch; a task held by another instance is a conflict.
pub fn claim(board: &dyn Board, command: &ClaimCommand) -> Result<ClaimOutcome, BoardError> {
    let held: Vec<TicketId> = board
        .claims()?
        .into_iter()
        .filter(|claim| claim.instance == command.instance)
        .map(|claim| claim.task)
        .collect();
    let already_held = held.contains(&command.task);
    let batch_full = usize::try_from(command.batch).is_ok_and(|batch| held.len() >= batch);
    if !already_held && batch_full {
        let batch_full_error = BoardError::BatchFull {
            instance: command.instance.clone(),
            batch: command.batch,
            held,
        };
        return Err(batch_full_error);
    }
    Ok(board.claim(command.task, &command.instance)?)
}

/// The command `zaf board report` runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportCommand {
    /// The task or epic reported on.
    pub task: TicketId,
    /// Who reports.
    pub instance: Instance,
    /// The status.
    pub body: String,
}

/// What `zaf board report` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportOutcome {
    /// Whether the report also touched the instance's claim on the task.
    pub heartbeat: bool,
}

/// `zaf board report`: writes the instance's status comment, replacing its last one,
/// and touches its claim when it holds the task, so the lease stays live.
///
/// Reporting on an issue the instance holds no claim on (its epic) writes the report only.
pub fn report(board: &dyn Board, command: &ReportCommand) -> Result<ReportOutcome, BoardError> {
    board.report(command.task, &command.instance, &command.body)?;
    let heartbeat = match board.heartbeat(command.task, &command.instance) {
        Ok(()) => true,
        Err(PortError::Conflict(_)) => false,
        Err(error) => return Err(error.into()),
    };
    Ok(ReportOutcome { heartbeat })
}

/// `zaf board report` as the instance's role asks (M12): a challenger's report on its own epic is
/// accepted only while the epic's graph still hashes as it did at the launch.
///
/// The launch hash is `graph` in the challenger's own run folder under `state_dir`. When the
/// graph's hash now is the same, the report is written with `graph sha256:<hex>` as its last line.
/// When it differs nothing is written: one question naming both hashes is raised on the epic (the
/// same pair twice is the question already open) and the refusal is [`BoardError::GraphChanged`].
/// A launch record with no `graph` (an older launch), another role, and another issue are
/// [`report`], as before.
pub fn report_checked(
    board: &dyn Board,
    state_dir: &Path,
    command: &ReportCommand,
) -> Result<ReportOutcome, BoardError> {
    let challenger = command.instance.role.as_str() == CHALLENGER_ROLE;
    if !challenger || command.task != command.instance.epic {
        return report(board, command);
    }
    let launch = runs::read_launch(state_dir, &command.instance)
        .map_err(|error| BoardError::LaunchUnreadable(error.to_string()))?;
    let Some(launch) = launch.and_then(|record| record.graph) else {
        return report(board, command);
    };
    let epics = board.epics()?;
    let epic = epics
        .iter()
        .find(|epic| epic.id == command.task)
        .ok_or_else(|| PortError::NotFound(format!("{} is not an open epic", command.task)))?;
    let now = runs::graph_text(&PlanGraph::read(epic, &epics).hash());
    if now != launch {
        let text = format!(
            "The graph of {} changed while {} checked it: it hashed {launch} at the launch and \
             {now} now. Its report was refused and nothing was written.",
            command.task, command.instance
        );
        let question = question(
            board,
            &NewQuestion {
                on: command.task,
                text,
                door: false,
            },
        )?;
        return Err(BoardError::GraphChanged {
            launch,
            now,
            question,
        });
    }
    let stamped = ReportCommand {
        body: format!("{}\ngraph {launch}", command.body.trim_end()),
        ..command.clone()
    };
    report(board, &stamped)
}

/// `zaf board handoff`: writes the one hand-off comment on the task's recorded pull request,
/// replacing the one it has, and returns that pull request.
///
/// A task with no recorded pull request is [`BoardError::NoPullRequest`] and nothing is written.
pub fn handoff(
    forge: &dyn Forge,
    records: &SliceRecords,
    task: TicketId,
    text: &str,
) -> Result<PrNumber, BoardError> {
    let pr = records.pr(task)?.ok_or(BoardError::NoPullRequest(task))?;
    forge.set_handoff(pr, text)?;
    Ok(pr)
}

/// The role whose questions are marked as Pretty's (0.6.3, D63).
const PRETTY_ROLE: &str = "pretty";

/// `command` as the instance of `role` raises it: a `pretty` run's question ends with
/// `Pretty: #<task>.`, the task being the issue it is raised on; any other role's, and one asked
/// by hand, is left as it is.
pub fn marked_for(role: Option<&RoleName>, command: NewQuestion) -> NewQuestion {
    if role != Some(&RoleName::from(PRETTY_ROLE)) {
        return command;
    }
    NewQuestion {
        text: CauseMarker::with_pretty(&command.text, command.on),
        ..command
    }
}

/// The cause marker of the question `question`, as zaf honours it: a `Pretty:` marker counts only
/// on a question a trusted login opened ([`Board::opened_by`], [`Board::trusted_logins`]). Any
/// other is read as though it did not end with it. The board is asked only for a `Pretty:` one.
pub fn marker_of(board: &dyn Board, question: &Ticket) -> Result<Option<CauseMarker>, PortError> {
    let text = NewQuestion::text_of(question);
    let marker = CauseMarker::of(&QuestionText::from(text));
    if !matches!(marker, Some(CauseMarker::Pretty(_))) {
        return Ok(marker);
    }
    let trusted = match board.opened_by(question.id)? {
        Some(login) => board.trusted_logins()?.contains(&login),
        None => false,
    };
    if trusted {
        return Ok(marker);
    }
    let unmarked = CauseMarker::without_pretty(text);
    Ok(CauseMarker::of(&QuestionText::from(unmarked)))
}

/// `zaf board question`: opens a question ticket for the Engineer and labels
/// the issue it is raised on `question`, so that issue waits.
///
/// Asking the same text on the same issue again reuses the question still open
/// instead of opening a second one, and returns its number.
pub fn question(board: &dyn Board, command: &NewQuestion) -> Result<TicketId, BoardError> {
    question_among(board, command, &board.questions()?)
}

/// [`question`] with the open questions already read: `open`, as the caller read them just before
/// (step 5 of the tick reads them under the spawner's lock, so they are current). The same question
/// open among them is given back; else it is raised. Either way its issue is made to wait.
pub fn question_among(
    board: &dyn Board,
    command: &NewQuestion,
    open: &[Ticket],
) -> Result<TicketId, BoardError> {
    let open = open.iter().find(|ticket| command.is_asked_by(ticket));
    let number = match open {
        Some(ticket) => ticket.id,
        None => board.open_question(command)?,
    };
    board.set_state(command.on, TicketState::Question)?;
    Ok(number)
}

/// The command `zaf board ruling` runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulingCommand {
    /// The question ruled on.
    pub question: TicketId,
    /// The Engineer's ruling.
    pub ruling: String,
}

/// `zaf board ruling`: records the ruling, closes the question and returns the task
/// it was raised on to `ready`; that task is the one returned, if there was one.
/// The same ruling again succeeds quietly; a different one is a conflict.
///
/// A ruling holding a zaf machine line (`<!-- zaf:`) is [`PortError::Rejected`] and nothing is
/// written, whichever seat sent it: no text may forge a mark (D12, D17).
pub fn ruling(board: &dyn Board, command: &RulingCommand) -> Result<Option<TicketId>, BoardError> {
    if holds_a_zaf_line(&command.ruling) {
        return Err(BoardError::Port(PortError::Rejected(format!(
            "the ruling of {} holds a zaf machine line (`<!-- zaf:`), which no ruling may",
            command.question
        ))));
    }
    let record = RulingRecord::engineer(command.ruling.as_str());
    Ok(board.record_ruling(command.question, &record)?)
}

/// Where a typed ruling comes from, as its guard reads it (design 0.6.2, D17): facts the command
/// line reads once, so the guard is tested without a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RulingSeat {
    /// The seat refuses the Engineer's word: inside Claude Code, or with no terminal on stdin.
    pub refuses_the_engineers_word: bool,
    /// The project's questions go to the Bookkeeper.
    pub bookkeeper_on: bool,
}

/// `zaf board ruling` as typed at `seat`: [`ruling`], once the seat may rule `command`'s
/// question (D17). A seat that refuses the Engineer's word (inside Claude Code, or with no
/// terminal) takes no ruling while the Bookkeeper is on, and may not rule an escalated question,
/// open or answered, while it is off. The board's escalations are read only for such a seat, and
/// a read that fails refuses the ruling. The chair and the hub rule through [`ruling`] directly.
pub fn ruling_at(
    board: &dyn Board,
    command: &RulingCommand,
    seat: RulingSeat,
) -> Result<Option<TicketId>, BoardError> {
    if seat.bookkeeper_on && seat.refuses_the_engineers_word {
        return Err(BoardError::BookkeeperOn);
    }
    if seat.refuses_the_engineers_word
        && board
            .escalations()?
            .iter()
            .any(|escalated| escalated.question == command.question)
    {
        return Err(BoardError::EscalatedElsewhere(command.question));
    }
    ruling(board, command)
}

/// What `zaf board done` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoneOutcome {
    /// The task is now labelled `done`.
    Marked,
    /// The task was `done` already; nothing changed.
    AlreadyDone,
}

/// `zaf board done`: marks a task `done` once its work has landed.
///
/// In `land` the label is set, which takes `ready` and `claimed` off. Outside `land` it is set
/// only when the pull request recorded for the task has merged: the work has landed, whatever
/// took the task out of `land` since (a head that moved, a run that stopped before the mark). A
/// task already `done` is left alone. Every other case, an open pull request and a task with no
/// recorded one included, is [`BoardError::NotInLand`], and a read that fails is an error:
/// either way nothing is changed.
pub fn done(
    board: &dyn Board,
    forge: &dyn Forge,
    vcs: &dyn Vcs,
    records: &SliceRecords,
    task: TicketId,
) -> Result<DoneOutcome, BoardError> {
    let facts = gather_phase_facts(board, forge, vcs, records, task)?;
    let phase = derive_phase(&facts);
    match phase {
        Phase::Done => return Ok(DoneOutcome::AlreadyDone),
        Phase::Land => {}
        _ => {
            let merged = match records.pr(task)? {
                Some(pr) => forge.merged(pr)?,
                None => false,
            };
            if !merged {
                return Err(BoardError::NotInLand { task, phase });
            }
        }
    }
    board.set_state(task, TicketState::Done)?;
    Ok(DoneOutcome::Marked)
}

#[cfg(test)]
mod tests;

/// What `zaf board file` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOutcome {
    /// The task was opened under its epic.
    Filed(TicketId),
    /// The epic already has an open or done task with that title; nothing was opened.
    AlreadyFiled(TicketId),
}

impl FileOutcome {
    /// The task, filed now or before.
    pub fn task(self) -> TicketId {
        match self {
            Self::Filed(task) | Self::AlreadyFiled(task) => task,
        }
    }
}

/// `zaf board file`: opens a task under an open epic, in the task template, ready or blocked.
///
/// A body outside the template, or a type the repository does not define
/// ([`BoardError::NoSuchType`], naming the types it does), is refused before anything is
/// written. An epic with a plan record is refused whoever asks ([`BoardError::PlannedAsGraph`]):
/// its graph changes by a re-plan, never by a task filed by hand. Filing a title the epic already counts (open or done) returns that task, so a
/// planning instance run again files nothing twice.
pub fn file(board: &dyn Board, task: &NewTask) -> Result<FileOutcome, BoardError> {
    if !matches!(task.state, TicketState::Ready | TicketState::Blocked) {
        return Err(BoardError::NotAnOpeningState(task.state));
    }
    TaskBody::parse(task.body.as_str())?;
    let types = board.issue_types()?;
    if !types.defines(&task.kind) {
        return Err(BoardError::NoSuchType {
            repo: types.repo,
            name: task.kind.clone(),
            types: types.names,
        });
    }
    let epic = board.epic(task.epic)?;
    if !epic.records.is_empty() {
        return Err(BoardError::PlannedAsGraph);
    }
    if let Some(filed) = epic
        .tasks
        .iter()
        .find(|filed| filed.counts() && filed.title == task.title)
    {
        return Ok(FileOutcome::AlreadyFiled(filed.number));
    }
    Ok(FileOutcome::Filed(board.file_task(task)?))
}

/// `zaf board review`: parses `text` as a review for `phase` and, only when it parses, posts it on
/// `task` under its mark (D62, D64). Pretty's findings name a principle of `page`; Fast's are
/// tagged `fast`. The review is parsed once, here, before anything is posted.
pub fn review(
    board: &dyn Board,
    design: Option<&dyn Design>,
    page: &str,
    task: TicketId,
    phase: ReviewPhase,
    text: &str,
) -> Result<PrettyReview, BoardError> {
    let tags = match phase {
        ReviewPhase::Fast => phase.tags(&[]),
        ReviewPhase::Pretty => phase.tags(&page_principles(design, page)?),
    };
    let review = parse_review(text, &tags).map_err(BoardError::BadReview)?;
    board.comment(task, &review_comment(phase, text))?;
    Ok(review)
}

/// The principles of the design page `page`.
fn page_principles(
    design: Option<&dyn Design>,
    page: &str,
) -> Result<Vec<PrincipleName>, BoardError> {
    let none = |reason: String| BoardError::NoPrinciples {
        page: page.to_owned(),
        reason,
    };
    let design = design.ok_or_else(|| none("the project has no design source".to_owned()))?;
    let id: PageId = page
        .parse()
        .map_err(|error: crate::domain::IdError| none(error.to_string()))?;
    let text = design
        .page(&id)
        .map_err(|error| none(error.to_string()))?
        .text;
    let found = principles(&text);
    if found.is_empty() {
        return Err(none("it has no `###` heading".to_owned()));
    }
    Ok(found)
}
