//! The board's contract: what every backend behind [`Board`] does, checked the same way on
//! each.
//!
//! Each check takes an [`Arrange`]: a backend's own way to put epics and tasks on its board
//! and close them, which the port itself does not offer. The checks run on the in-memory
//! board and on the board on disk, in a new folder each, on every test run. They run on the
//! GitHub issues board too when `ZAF_CONTRACT_REPO` names a scratch repository (`owner/name`)
//! that gh can write to; each check opens its own issues there and closes them as not planned
//! when it ends. Without the
//! variable the GitHub checks pass without running. They run on the GitHub Projects board as
//! well when `ZAF_CONTRACT_PROJECT` also names a Project (`owner/number`) linked to that
//! repository: states then live in its `zaf state` field, created on the first write.
//!
//! They run on the Forgejo board when `ZAF_CONTRACT_FORGEJO_URL` names an instance,
//! `ZAF_CONTRACT_FORGEJO_REPO` a scratch repository on it and `ZAF_CONTRACT_FORGEJO_TOKEN_ENV`
//! the variable holding a token that can write there (the token itself is never in a test's
//! variables); without all three the Forgejo checks pass without running. Each check opens
//! its own issues there and closes them, labelled `not planned`, when it ends.
//!
//! A backend's lists may lag behind its writes: GitHub lists a new issue, label or comment a
//! few seconds after the write. A check that reads a list after a write reads it again until
//! it shows the write, for as long as the backend's [`Arrange::patience`], and then asserts
//! on the last read. A read of one ticket by its id does not lag.

use std::cell::{Cell, RefCell};
use std::fmt::Debug;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use std::sync::{Mutex, OnceLock};

use serde_json::json;
use zaf::adapters::forgejo::{
    ForgejoApi, ForgejoBoard, Method, NOT_PLANNED_LABEL, state_label, type_label,
};
use zaf::adapters::github::{GhCommand, GithubBoard, GithubProjectBoard, ProjectRef};
use zaf::adapters::local_board::author::Authored;
use zaf::adapters::local_board::change::{Change, ChangeKind, CloseReason, Label};
use zaf::adapters::local_board::store::{TicketNumber, TicketStore};
use zaf::adapters::local_board::{self, LocalBoard};

use zaf::domain::plan::read::PlanGraph;
use zaf::domain::plan::record::{FilingMark, GraphHash, PlanRecord};
use zaf::domain::schedule::Priority;
use zaf::domain::{
    BodyHash, Epic, EpicStage, Escalated, Escalation, EscalationReason, Escalator, Instance,
    InstanceName, Login, NewEpic, NewTask, Replan, RuledQuestion, RulingBy, RulingRecord,
    RulingText, ScopeLine, Signature, Standing, Ticket, TicketId, TicketState, TicketType,
};
use zaf::fakes::FakeBoard;
use zaf::manifest::{DEFAULT_STATE_FIELD, EnvVarName, ForgeUrl, RepoName};
use zaf::ports::{Board, ClaimOutcome, NewQuestion, PortError};

/// The environment variable naming the scratch repository the GitHub checks write to.
const REPO_VAR: &str = "ZAF_CONTRACT_REPO";

/// The environment variable naming the scratch Project (`owner/number`) the Projects checks
/// keep states in.
const PROJECT_VAR: &str = "ZAF_CONTRACT_PROJECT";

/// The environment variable naming the Forgejo instance the Forgejo checks write to.
const FORGEJO_URL_VAR: &str = "ZAF_CONTRACT_FORGEJO_URL";

/// The environment variable naming the scratch repository (`owner/name`) on that instance.
const FORGEJO_REPO_VAR: &str = "ZAF_CONTRACT_FORGEJO_REPO";

/// The environment variable naming the variable that holds the Forgejo token.
const FORGEJO_TOKEN_ENV_VAR: &str = "ZAF_CONTRACT_FORGEJO_TOKEN_ENV";

/// A backend's way to arrange its board for one check.
trait Arrange {
    /// The board under test.
    fn board(&self) -> &dyn Board;
    /// Opens an epic.
    fn epic(&self, title: &str) -> TicketId;
    /// Opens a task under `epic` in `state`.
    fn task(&self, epic: TicketId, title: &str, body: &str, state: TicketState) -> TicketId;
    /// Closes a ticket, as completed or as not planned.
    fn close(&self, id: TicketId, completed: bool);
    /// How a ticket is closed, read past the board: none while it is open, `Some(true)` closed
    /// as completed, `Some(false)` closed as not planned.
    fn closed(&self, id: TicketId) -> Option<bool>;
    /// Opens a closed ticket again, as a person reopening it would; an open one stays as it is.
    fn reopen(&self, id: TicketId);
    /// Gives a ticket the issue type `kind`, as a person choosing it on the forge would.
    fn set_type(&self, id: TicketId, kind: &str);
    /// Replaces a ticket's body, as a person editing it would.
    fn edit_body(&self, id: TicketId, body: &str);
    /// Puts the label `name` on a ticket, as a person would on the forge (`priority/1`), creating
    /// it when the repository lacks it.
    fn put_label(&self, id: TicketId, name: &str);
    /// Takes a ticket the board itself opened into the arranger's care, to close at the end.
    fn adopt(&self, id: TicketId);
    /// How many comments on a ticket open with the escalation's marker, read past the board.
    fn escalation_comments(&self, id: TicketId) -> usize;
    /// An id no ticket has.
    fn missing(&self) -> TicketId;
    /// How long its lists may lag behind its writes.
    fn patience(&self) -> Duration;
    /// Lets the board's clock move on far enough that a write made after this reads as later than
    /// one made before it, at the finest time the board keeps.
    fn let_time_pass(&self);
    /// Edits the ruling the Engineer recorded on `question` to say `text` and a line break, as a
    /// person editing its comment would: what it says is the same, the time the board changed it
    /// is later.
    fn edit_ruling(&self, question: TicketId, text: &str);
    /// Records the Engineer's ruling `text` on the open `question` and leaves it open, as a write
    /// that died between the ruling and the close leaves it.
    fn half_rule(&self, question: TicketId, text: &str);
    /// Adds a later ruling-marked note saying `text` on the ruled `question`, as anyone may: a
    /// comment opening with the ruling marker, on disk a second `ruling` change.
    fn mark_again(&self, question: TicketId, text: &str);
}

/// The ruling marker a ruling comment opens with.
const RULING_MARKER: &str = "<!-- zaf:ruling -->";

/// Reads with `read` until `shows` holds of what it returns, or the backend's patience runs
/// out, and returns the last read for the check to assert on.
fn settled<T: Debug>(arrange: &dyn Arrange, read: impl Fn() -> T, shows: impl Fn(&T) -> bool) -> T {
    let deadline = Instant::now() + arrange.patience();
    loop {
        let value = read();
        if shows(&value) || Instant::now() >= deadline {
            return value;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// A team instance for the checks, on `epic`.
fn instance(n: u32, epic: TicketId) -> Instance {
    role_instance("team", n, epic)
}

/// An instance of `role` for the checks, on `epic`.
fn role_instance(role: &str, n: u32, epic: TicketId) -> Instance {
    format!("{role} instance {n} on {epic}")
        .parse()
        .expect("an instance")
}

const BODY: &str = "Goal: hold to the contract.";

/// The first line of an escalation's comment (design 0.6.2, I3).
const ESCALATION_MARKER: &str = "<!-- zaf:escalation -->";

/// How many of `bodies` open with [`ESCALATION_MARKER`].
fn count_escalations<'a>(bodies: impl IntoIterator<Item = &'a str>) -> usize {
    bodies
        .into_iter()
        .filter(|body| body.lines().next().map(str::trim_end) == Some(ESCALATION_MARKER))
        .count()
}

// The checks.

fn a_task_reads_back_as_arranged(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let task = arrange.task(epic, "contract task", BODY, TicketState::Ready);
    let ticket = arrange.board().task(task).expect("the task reads");
    assert_eq!(ticket.id, task);
    assert_eq!(ticket.epic, Some(epic));
    assert_eq!(ticket.title.as_str(), "contract task");
    assert_eq!(ticket.body.as_str().trim(), BODY);
    assert_eq!(ticket.state, Some(TicketState::Ready));
    assert!(!ticket.url.as_str().is_empty(), "a ticket carries its link");
}

fn a_ticket_reads_its_issue_type(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let task = arrange.task(epic, "a task", BODY, TicketState::Ready);
    let bug = arrange.task(epic, "a bug", BODY, TicketState::Ready);
    arrange.set_type(task, "Task");
    arrange.set_type(bug, "Bug");
    let read = |id| arrange.board().task(id).expect("the ticket reads").kind;
    assert_eq!(read(task), Some(TicketType::from("Task")));
    assert_eq!(read(bug), Some(TicketType::from("Bug")));
}

fn an_untyped_ticket_has_no_type(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let task = arrange.task(epic, "untyped", BODY, TicketState::Ready);
    let ticket = arrange.board().task(task).expect("the task reads");
    assert_eq!(ticket.kind, None);
    assert_eq!(ticket.summary().kind, None);
}

fn a_missing_ticket_is_not_found(arrange: &dyn Arrange) {
    let read = arrange.board().task(arrange.missing());
    assert!(matches!(read, Err(PortError::NotFound(_))), "got {read:?}");
}

fn ready_lists_ready_tasks_only_in_id_order(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let first = arrange.task(epic, "first", BODY, TicketState::Ready);
    let blocked = arrange.task(epic, "blocked", BODY, TicketState::Blocked);
    let second = arrange.task(epic, "second", BODY, TicketState::Ready);
    let ready_of_these = || -> Vec<TicketId> {
        arrange
            .board()
            .ready()
            .expect("ready reads")
            .iter()
            .map(|ticket| ticket.id)
            .filter(|id| [first, blocked, second].contains(id))
            .collect()
    };
    let ready = settled(arrange, ready_of_these, |ready| ready == &[first, second]);
    assert_eq!(ready, [first, second]);
}

fn blocked_lists_open_blocked_tasks_only_in_id_order(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let first = arrange.task(epic, "first", "Blocked by: #1", TicketState::Blocked);
    let ready = arrange.task(epic, "ready", BODY, TicketState::Ready);
    let closed = arrange.task(epic, "closed", BODY, TicketState::Blocked);
    let second = arrange.task(epic, "second", BODY, TicketState::Blocked);
    arrange.close(closed, true);
    let blocked_of_these = || -> Vec<Ticket> {
        arrange
            .board()
            .blocked()
            .expect("blocked reads")
            .into_iter()
            .filter(|ticket| [first, ready, closed, second].contains(&ticket.id))
            .collect()
    };
    let ids = |tickets: &[Ticket]| -> Vec<TicketId> { tickets.iter().map(|t| t.id).collect() };
    let blocked = settled(arrange, blocked_of_these, |blocked| {
        ids(blocked) == [first, second]
    });
    assert_eq!(ids(&blocked), [first, second]);
    // The body comes with each, so its `Blocked by:` line reads without another call.
    assert_eq!(blocked[0].body.as_str().trim(), "Blocked by: #1");
    assert_eq!(blocked[0].state, Some(TicketState::Blocked));
    assert_eq!(blocked[0].epic, Some(epic));
}

fn open_tickets_lists_blocked_and_questioned_tasks_and_no_done_one(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let blocked = arrange.task(epic, "blocked", "Blocked by: #1", TicketState::Blocked);
    let questioned = arrange.task(epic, "questioned", BODY, TicketState::Question);
    let claimed = arrange.task(epic, "claimed", BODY, TicketState::Claimed);
    let ready = arrange.task(epic, "ready", BODY, TicketState::Ready);
    let done = arrange.task(epic, "done", BODY, TicketState::Done);
    let closed = arrange.task(epic, "closed", BODY, TicketState::Ready);
    arrange.close(closed, true);
    let board = arrange.board();
    let question = board
        .open_question(&NewQuestion {
            on: questioned,
            text: "Which way does the open list go?".to_owned(),
            door: false,
        })
        .expect("the question opens");
    let these = [
        epic, blocked, questioned, claimed, ready, done, closed, question,
    ];
    let open_of_these = || -> Vec<Ticket> {
        board
            .open_tickets()
            .expect("open tickets read")
            .into_iter()
            .map(|open| open.ticket)
            .filter(|ticket| these.contains(&ticket.id))
            .collect()
    };
    let ids = |tickets: &[Ticket]| -> Vec<TicketId> { tickets.iter().map(|t| t.id).collect() };
    let expected = [blocked, questioned, claimed, ready];
    let open = settled(arrange, open_of_these, |open| ids(open) == expected);
    assert_eq!(
        ids(&open),
        expected,
        "no done, closed, epic or question ticket"
    );
    let states: Vec<Option<TicketState>> = open.iter().map(|ticket| ticket.state).collect();
    assert_eq!(
        states,
        [
            Some(TicketState::Blocked),
            Some(TicketState::Question),
            Some(TicketState::Claimed),
            Some(TicketState::Ready),
        ]
    );
    // As `ready` gives it: the body and the epic come with each.
    assert_eq!(open[0].body.as_str().trim(), "Blocked by: #1");
    assert!(open.iter().all(|ticket| ticket.epic == Some(epic)));
    // The question is closed by its ruling, so the check leaves nothing open.
    board
        .record_ruling(question, &RulingRecord::engineer("this way"))
        .expect("the ruling closes it");
}

fn a_claim_is_held_by_one_instance(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let task = arrange.task(epic, "claimed", BODY, TicketState::Ready);
    let (holder, other) = (instance(901, epic), instance(902, epic));
    let board = arrange.board();
    assert_eq!(board.claim(task, &holder), Ok(ClaimOutcome::Claimed));
    assert_eq!(board.claim(task, &holder), Ok(ClaimOutcome::AlreadyHeld));
    let by_other = board.claim(task, &other);
    assert!(
        matches!(by_other, Err(PortError::Conflict(_))),
        "got {by_other:?}"
    );
    let ticket = board.task(task).expect("the task reads");
    assert_eq!(ticket.state, Some(TicketState::Claimed));
    let holders = || -> Vec<Instance> {
        let claims = board.claims().expect("claims read");
        claims
            .into_iter()
            .filter(|claim| claim.task == task)
            .map(|claim| claim.instance)
            .collect()
    };
    let held = settled(arrange, holders, |held| !held.is_empty());
    assert_eq!(held, [holder]);
}

fn a_released_task_is_ready_again(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let task = arrange.task(epic, "released", BODY, TicketState::Ready);
    let holder = instance(903, epic);
    let board = arrange.board();
    board.claim(task, &holder).expect("the claim");
    board.release(task, &holder).expect("the release");
    let ticket = board.task(task).expect("the task reads");
    assert_eq!(ticket.state, Some(TicketState::Ready));
    let claims = settled(
        arrange,
        || board.claims().expect("claims read"),
        |claims| claims.iter().all(|claim| claim.task != task),
    );
    assert!(claims.iter().all(|claim| claim.task != task));
}

fn a_new_state_replaces_the_old(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let task = arrange.task(epic, "moved", BODY, TicketState::Ready);
    let board = arrange.board();
    for state in [TicketState::Blocked, TicketState::Done] {
        board.set_state(task, state).expect("the state is set");
        let ticket = board.task(task).expect("the task reads");
        assert_eq!(ticket.state, Some(state));
    }
}

fn done_closes_the_issue_as_completed(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let task = arrange.task(epic, "finished", BODY, TicketState::Claimed);
    let board = arrange.board();
    board
        .set_state(task, TicketState::Done)
        .expect("done is set");
    assert_eq!(arrange.closed(task), Some(true), "closed as completed");
    let ticket = board.task(task).expect("a closed task still reads");
    assert_eq!(ticket.state, Some(TicketState::Done));
    assert_eq!(board.standing(task), Ok(Standing::Done));
    // Done again on the closed issue changes nothing and fails nothing.
    board
        .set_state(task, TicketState::Done)
        .expect("done again");
    assert_eq!(arrange.closed(task), Some(true));
    let open = settled(
        arrange,
        || board.open_tickets().expect("the open tasks read"),
        |open| open.iter().all(|open| open.ticket.id != task),
    );
    assert!(open.iter().all(|open| open.ticket.id != task), "{open:?}");
}

fn an_open_issue_labelled_done_still_reads_as_done(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic with an open done task");
    let task = arrange.task(epic, "labelled done", BODY, TicketState::Done);
    // Done before it closed the issue: an issue a person reopened, or one labelled by hand.
    arrange.reopen(task);
    assert_eq!(arrange.closed(task), None, "the issue is open");
    let board = arrange.board();
    assert_eq!(
        board.task(task).expect("the task reads").state,
        Some(TicketState::Done)
    );
    assert_eq!(board.standing(task), Ok(Standing::Done));
    let open = settled(
        arrange,
        || board.open_tickets().expect("the open tasks read"),
        |open| open.iter().all(|open| open.ticket.id != task),
    );
    assert!(open.iter().all(|open| open.ticket.id != task), "{open:?}");
    let read = settled(
        arrange,
        || arrange.board().epic(epic),
        |read| {
            read.as_ref()
                .is_ok_and(|read| read.tasks.iter().any(|listed| listed.number == task))
        },
    )
    .expect("the epic reads");
    assert_eq!(read.tally(), (1, 1), "it counts as done in its epic");
}

fn a_closed_task_still_counts_in_its_epic(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic with a closed done task");
    let open = arrange.task(epic, "open", BODY, TicketState::Ready);
    let done = arrange.task(epic, "done", BODY, TicketState::Claimed);
    arrange
        .board()
        .set_state(done, TicketState::Done)
        .expect("done is set");
    let expected = [(open, Standing::Open), (done, Standing::Done)];
    let standings = |epic: &Epic| -> Vec<(TicketId, Standing)> {
        epic.tasks
            .iter()
            .map(|task| (task.number, task.standing))
            .collect()
    };
    let read = settled(
        arrange,
        || arrange.board().epic(epic),
        |read| read.as_ref().is_ok_and(|read| standings(read) == expected),
    )
    .expect("the epic reads");
    assert_eq!(standings(&read), expected);
    assert_eq!(read.tally(), (1, 2), "one of two done");
}

fn a_ruling_closes_its_question_and_frees_the_task(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let task = arrange.task(epic, "waiting", BODY, TicketState::Question);
    let board = arrange.board();
    let asked = NewQuestion {
        on: task,
        text: "Which way does the contract go?".to_owned(),
        door: false,
    };
    let question = board.open_question(&asked).expect("the question opens");
    let open: Vec<Ticket> = settled(
        arrange,
        || board.questions().expect("questions read"),
        |open| open.iter().any(|ticket| ticket.id == question),
    );
    let listed = open
        .iter()
        .find(|ticket| ticket.id == question)
        .expect("the question is listed");
    assert!(
        !listed.url.as_str().is_empty(),
        "a question carries its link"
    );
    assert_eq!(NewQuestion::raised_on(listed.body.as_str()), Some(task));

    assert_eq!(
        board.record_ruling(question, &RulingRecord::engineer("this way")),
        Ok(Some(task))
    );
    let ticket = board.task(task).expect("the task reads");
    assert_eq!(ticket.state, Some(TicketState::Ready));
    let open = settled(
        arrange,
        || board.questions().expect("questions read"),
        |open| open.iter().all(|ticket| ticket.id != question),
    );
    assert!(open.iter().all(|ticket| ticket.id != question));
    assert!(
        board
            .record_ruling(question, &RulingRecord::engineer("this way"))
            .is_ok()
    );
    let changed = board.record_ruling(question, &RulingRecord::engineer("the other way"));
    assert!(
        matches!(changed, Err(PortError::Conflict(_))),
        "got {changed:?}"
    );
    let rulings = || -> Vec<(TicketId, Option<String>)> {
        let raised = board
            .questions_on(task)
            .expect("questions on the task read");
        raised
            .into_iter()
            .map(|(ticket, ruling)| (ticket.id, ruling))
            .collect()
    };
    let expected = [(question, Some("this way".to_owned()))];
    let ruled = settled(arrange, rulings, |ruled| ruled == &expected);
    assert_eq!(ruled, expected);
}

fn standing_follows_how_a_ticket_closed(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let open = arrange.task(epic, "open", BODY, TicketState::Ready);
    let completed = arrange.task(epic, "completed", BODY, TicketState::Ready);
    let dropped = arrange.task(epic, "dropped", BODY, TicketState::Ready);
    arrange.close(completed, true);
    arrange.close(dropped, false);
    let board = arrange.board();
    assert_eq!(board.standing(open), Ok(Standing::Open));
    assert_eq!(board.standing(completed), Ok(Standing::Done));
    assert_eq!(board.standing(dropped), Ok(Standing::ClosedNotPlanned));
    assert_eq!(board.standing(arrange.missing()), Ok(Standing::Missing));
}

fn an_open_epic_lists_its_tasks_closed_ones_too(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic with tasks");
    let open = arrange.task(epic, "open", BODY, TicketState::Ready);
    let completed = arrange.task(epic, "completed", BODY, TicketState::Ready);
    let dropped = arrange.task(epic, "dropped", BODY, TicketState::Ready);
    arrange.close(completed, true);
    arrange.close(dropped, false);
    let expected = [
        (open, Standing::Open),
        (completed, Standing::Done),
        (dropped, Standing::ClosedNotPlanned),
    ];
    let standings = |epic: &Epic| -> Vec<(TicketId, Standing)> {
        epic.tasks
            .iter()
            .map(|task| (task.number, task.standing))
            .collect()
    };
    let read = settled(
        arrange,
        || arrange.board().epic(epic),
        |read| read.as_ref().is_ok_and(|read| standings(read) == expected),
    )
    .expect("the epic reads");
    assert_eq!(read.title.as_str(), "contract epic with tasks");
    assert_eq!(standings(&read), expected);
    assert_eq!(read.tally(), (1, 2), "a dropped task counts for nothing");
    let listed = arrange.board().epics().expect("epics read");
    assert!(listed.iter().any(|listed| listed.id == epic));
}

fn a_signature_holds_until_the_body_changes(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic to sign");
    let board = arrange.board();
    let read = || board.epic(epic);
    let before = settled(arrange, read, Result::is_ok).expect("the epic reads");
    assert_eq!(before.signature, None);
    assert_eq!(before.stage(), EpicStage::Unsigned);

    let signature = Signature::of(&before.body, SystemTime::now());
    board.sign(epic, &signature).expect("the epic is signed");
    let signed = settled(arrange, read, |read| read.as_ref().is_ok_and(Epic::signed))
        .expect("the epic reads");
    assert_eq!(
        signed.signature.as_ref().map(|signature| &signature.hash),
        Some(&BodyHash::of(&before.body))
    );
    assert!(signed.signed());
    assert_eq!(signed.stage(), EpicStage::Signed);

    arrange.edit_body(
        epic,
        "An epic of the contract checks, edited after signing.",
    );
    let edited = settled(arrange, read, |read| {
        read.as_ref().is_ok_and(Epic::signature_void)
    })
    .expect("the epic reads");
    assert!(edited.signature_void(), "an edit voids the signature");
    assert_eq!(edited.stage(), EpicStage::Unsigned);
}

fn a_challengers_report_challenges_its_epic(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic to challenge");
    arrange.task(epic, "planned", BODY, TicketState::Ready);
    let board = arrange.board();
    board
        .report(
            epic,
            &instance(904, epic),
            "A team's report is no challenge.",
        )
        .expect("the team reports");
    let listed = settled(arrange, || board.epic(epic), Result::is_ok);
    assert!(!listed.expect("the epic reads").challenged());
    let challenger = role_instance("challenger", 905, epic);
    board
        .report(epic, &challenger, "Every task is exact.")
        .expect("the challenger reports");
    let read = settled(
        arrange,
        || board.epic(epic),
        |read| read.as_ref().is_ok_and(|read| read.challenged()),
    );
    assert!(read.expect("the epic reads").challenged());
}

/// Posts plan record `k` on `epic` and its filing mark, as `plan file` does, and returns the hash
/// of the epic's graph as it then reads.
fn file_plan(arrange: &dyn Arrange, epic: TicketId, k: u64, tasks: usize) -> GraphHash {
    let board = arrange.board();
    let read = || board.epic(epic);
    let before = settled(arrange, read, |read| {
        read.as_ref().is_ok_and(|read| read.tasks.len() == tasks)
    })
    .expect("the epic reads");
    let record = PlanRecord {
        k,
        design: BodyHash::of(&before.body),
        dropped: Vec::new(),
        plan: format!("plan {k}\n"),
    };
    board
        .comment(epic, &record.to_string())
        .expect("the record");
    let filed = |read: &Result<Epic, PortError>| {
        read.as_ref()
            .is_ok_and(|read| read.records.last().is_some_and(|last| last.record.k == k))
    };
    let recorded = settled(arrange, read, filed).expect("the epic reads");
    let graph = PlanGraph::read(&recorded, &[]).hash();
    let mark = FilingMark {
        k,
        graph: graph.clone(),
    }
    .to_string();
    board.comment(epic, &mark).expect("the mark");
    settled(arrange, read, |read| {
        read.as_ref().is_ok_and(Epic::plan_filed)
    })
    .expect("the epic reads");
    graph
}

/// A plan record posted after a challenger's report voids that challenge, though the report
/// carries the graph's hash: the epic reads as planned again and its signature holds (D18).
fn a_plan_record_voids_an_earlier_challenge(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic to re-plan");
    let board = arrange.board();
    let read = || board.epic(epic);
    let body = settled(arrange, read, Result::is_ok)
        .expect("the epic reads")
        .body;
    board
        .sign(epic, &Signature::of(&body, SystemTime::now()))
        .expect("the epic is signed");
    arrange.task(epic, "planned", BODY, TicketState::Ready);
    let graph = file_plan(arrange, epic, 1, 1);
    let challenger = role_instance("challenger", 906, epic);
    let report = format!("Every task is exact.\ngraph sha256:{graph}");
    board
        .report(epic, &challenger, &report)
        .expect("the challenger reports");
    let challenged = settled(arrange, read, |read| {
        read.as_ref().is_ok_and(|read| read.challenged())
    })
    .expect("the epic reads");
    assert_eq!(challenged.stage(), EpicStage::Challenged);

    // The re-plan files no new task, so the graph hashes as the report says: only its time
    // against the plan voids the challenge.
    file_plan(arrange, epic, 2, 1);
    let replanned = settled(arrange, read, |read| {
        read.as_ref()
            .is_ok_and(|read| read.records.len() == 2 && !read.challenged())
    })
    .expect("the epic reads");
    assert!(replanned.signed(), "the re-plan leaves the body as signed");
    assert!(!replanned.challenged());
    assert!(replanned.voided(), "its tasks in their phases go on");
    assert_eq!(replanned.stage(), EpicStage::Planned);

    let again = role_instance("challenger", 907, epic);
    let graph = PlanGraph::read(&replanned, &[]).hash();
    let report = format!("Still exact.\ngraph sha256:{graph}");
    board
        .report(epic, &again, &report)
        .expect("it reports again");
    let read = settled(arrange, read, |read| {
        read.as_ref().is_ok_and(|read| read.challenged())
    })
    .expect("the epic reads");
    assert_eq!(read.stage(), EpicStage::Challenged);
}

fn a_ticket_that_is_no_open_epic_is_not_one(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic");
    let task = arrange.task(epic, "a task", BODY, TicketState::Ready);
    // Wait until the epic lists, so a task missing from it is not only lagging.
    let listed = settled(
        arrange,
        || arrange.board().epic(epic),
        |read| read.as_ref().is_ok_and(|read| !read.tasks.is_empty()),
    );
    assert!(listed.is_ok(), "got {listed:?}");
    let read = arrange.board().epic(task);
    assert!(matches!(read, Err(PortError::NotFound(_))), "got {read:?}");
}

fn a_filed_task_reads_back_under_its_epic(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic to file under");
    let board = arrange.board();
    let filed = board
        .file_task(&NewTask {
            epic,
            title: "filed".into(),
            body: BODY.into(),
            state: TicketState::Blocked,
            group: Some("contract".into()),
            kind: TicketType::task(),
        })
        .expect("the task is filed");
    arrange.adopt(filed);
    let ticket = board.task(filed).expect("the task reads");
    assert_eq!(ticket.epic, Some(epic));
    assert_eq!(ticket.title.as_str(), "filed");
    assert_eq!(ticket.body.as_str().trim(), BODY);
    assert_eq!(ticket.state, Some(TicketState::Blocked));
    let read = settled(
        arrange,
        || board.epic(epic),
        |read| read.as_ref().is_ok_and(|read| !read.tasks.is_empty()),
    )
    .expect("the epic reads");
    let listed: Vec<_> = read
        .tasks
        .iter()
        .map(|task| {
            (
                task.number,
                task.title.as_str(),
                task.group.as_ref().map(|g| g.as_str()),
            )
        })
        .collect();
    assert_eq!(listed, [(filed, "filed", Some("contract"))]);
}

/// Files a task of `kind` under a new epic and reads it back.
fn filed_as(arrange: &dyn Arrange, kind: TicketType) -> Ticket {
    let epic = arrange.epic("contract epic to file under");
    let board = arrange.board();
    let filed = board
        .file_task(&NewTask {
            epic,
            title: "filed".into(),
            body: BODY.into(),
            state: TicketState::Ready,
            group: None,
            kind,
        })
        .expect("the task is filed");
    arrange.adopt(filed);
    board.task(filed).expect("the task reads")
}

fn a_filed_task_is_a_task_by_default(arrange: &dyn Arrange) {
    let ticket = filed_as(arrange, TicketType::task());
    assert_eq!(ticket.kind, Some(TicketType::from("Task")));
}

fn a_filed_task_takes_the_named_type(arrange: &dyn Arrange) {
    let ticket = filed_as(arrange, TicketType::from("Bug"));
    assert_eq!(ticket.kind, Some(TicketType::from("Bug")));
}

// The backends.

/// The in-memory board, numbering tickets from 1.
struct FakeArrange {
    board: FakeBoard,
    next: Cell<u64>,
}

impl FakeArrange {
    fn new() -> Self {
        Self {
            board: FakeBoard::default(),
            next: Cell::new(1),
        }
    }

    fn take(&self) -> TicketId {
        let id = self.next.get();
        self.next.set(id + 1);
        TicketId::from(id)
    }
}

impl Arrange for FakeArrange {
    fn board(&self) -> &dyn Board {
        &self.board
    }

    fn epic(&self, title: &str) -> TicketId {
        let id = self.take();
        self.board.add_epic(id, title);
        id
    }

    fn task(&self, epic: TicketId, title: &str, body: &str, state: TicketState) -> TicketId {
        let id = self.take();
        self.board.add_ticket(Ticket {
            id,
            epic: Some(epic),
            title: title.into(),
            body: body.into(),
            state: Some(state),
            url: zaf::fakes::board_link(id).into(),
            kind: None,
        });
        id
    }

    fn set_type(&self, id: TicketId, kind: &str) {
        self.board.set_type(id, kind);
    }

    fn close(&self, id: TicketId, completed: bool) {
        if completed {
            self.board.close(id);
        } else {
            self.board.close_not_planned(id);
        }
    }

    fn closed(&self, id: TicketId) -> Option<bool> {
        self.board.closed_as(id)
    }

    fn reopen(&self, id: TicketId) {
        self.board.reopen(id);
    }

    fn edit_body(&self, id: TicketId, body: &str) {
        self.board.set_body(id, body);
    }

    fn put_label(&self, id: TicketId, name: &str) {
        self.board.add_label(id, name);
    }

    /// The board numbered it itself, so the arranger numbers past it.
    fn adopt(&self, id: TicketId) {
        self.next.set(self.next.get().max(id.get() + 1));
    }

    fn escalation_comments(&self, id: TicketId) -> usize {
        self.board.escalation_comments(id)
    }

    fn missing(&self) -> TicketId {
        TicketId::from(999_999)
    }

    fn patience(&self) -> Duration {
        Duration::ZERO
    }

    fn let_time_pass(&self) {
        self.board.advance_clock(Duration::from_secs(1));
    }

    fn edit_ruling(&self, question: TicketId, _: &str) {
        self.board.edit_ruling(question);
    }

    fn half_rule(&self, question: TicketId, text: &str) {
        self.board
            .ruling_left_open(question, &RulingRecord::engineer(text));
    }

    fn mark_again(&self, question: TicketId, text: &str) {
        self.board
            .comment_as(question, "mallory", &format!("{RULING_MARKER}\n{text}"));
    }
}

/// The board on disk in a new folder, arranged as a person editing its folder would: each
/// arrangement one change file added through the store.
struct LocalArrange {
    _dir: tempfile::TempDir,
    board: LocalBoard,
    store: TicketStore,
}

impl LocalArrange {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let board = LocalBoard::open(dir.path(), Login::from("zaf")).expect("the board opens");
        let store = TicketStore::open(dir.path()).expect("the store opens");
        Self {
            _dir: dir,
            board,
            store,
        }
    }

    /// A change of `kind` with `body`, by the person arranging.
    fn change(kind: ChangeKind, body: &str) -> Change {
        Change {
            authored: Authored {
                login: Login::from("arranger"),
                instance: None,
            },
            at: SystemTime::now(),
            kind,
            body: body.to_owned(),
        }
    }

    /// Adds a change of `kind` to `id`.
    fn add(&self, id: TicketId, kind: ChangeKind, body: &str) {
        self.store
            .add(TicketNumber::from(id.get()), &Self::change(kind, body))
            .expect("the change is added");
    }

    /// Adds the label `name` to `id`.
    fn label(&self, id: TicketId, name: Label) {
        let add = ChangeKind::Label {
            add: vec![name],
            remove: Vec::new(),
        };
        self.add(id, add, "");
    }
}

impl Arrange for LocalArrange {
    fn board(&self) -> &dyn Board {
        &self.board
    }

    fn epic(&self, title: &str) -> TicketId {
        self.board
            .file_epic(&NewEpic {
                title: title.into(),
                body: "An epic of the contract checks.".into(),
            })
            .expect("the epic is filed")
    }

    /// Opens an untyped ticket labelled `task` and its state, under `epic`.
    fn task(&self, epic: TicketId, title: &str, body: &str, state: TicketState) -> TicketId {
        let open = ChangeKind::Open {
            kind: None,
            title: title.into(),
            epic: Some(TicketNumber::from(epic.get())),
            labels: vec![Label::from("task"), Label::from(state.to_string())],
        };
        let opened = self
            .store
            .open_ticket(&Self::change(open, body))
            .expect("the task opens");
        TicketId::from(opened.get())
    }

    fn close(&self, id: TicketId, completed: bool) {
        let reason = if completed {
            CloseReason::Done
        } else {
            CloseReason::NotPlanned
        };
        self.add(id, ChangeKind::Close { reason }, "");
    }

    fn closed(&self, id: TicketId) -> Option<bool> {
        self.store
            .replay(TicketNumber::from(id.get()))
            .expect("the ticket replays")
            .into_iter()
            .find_map(|change| match change.kind {
                ChangeKind::Close { reason } => Some(reason == CloseReason::Done),
                _ => None,
            })
    }

    /// A ticket on disk is never opened again, so only an open one may be asked to.
    fn reopen(&self, id: TicketId) {
        assert_eq!(
            self.closed(id),
            None,
            "the board on disk opens nothing again"
        );
    }

    fn set_type(&self, id: TicketId, kind: &str) {
        self.label(id, local_board::type_label(&TicketType::from(kind)));
    }

    fn edit_body(&self, id: TicketId, body: &str) {
        self.add(id, ChangeKind::Edit { title: None }, body);
    }

    fn put_label(&self, id: TicketId, name: &str) {
        self.label(id, Label::from(name));
    }

    fn adopt(&self, _: TicketId) {}

    /// The `comment` changes that open with the marker: on disk an escalation is no new kind.
    fn escalation_comments(&self, id: TicketId) -> usize {
        let changes = self
            .store
            .replay(TicketNumber::from(id.get()))
            .expect("the ticket replays");
        count_escalations(
            changes
                .iter()
                .filter(|change| change.kind == ChangeKind::Comment)
                .map(|change| change.body.as_str()),
        )
    }

    fn missing(&self) -> TicketId {
        TicketId::from(999_999)
    }

    fn patience(&self) -> Duration {
        Duration::ZERO
    }

    /// A change file's time is kept to the second.
    fn let_time_pass(&self) {
        std::thread::sleep(Duration::from_millis(1100));
    }

    /// A second `ruling` change file: the first still stands as the ruling, the newest one's time
    /// is when it last changed.
    fn edit_ruling(&self, question: TicketId, text: &str) {
        self.add(question, ChangeKind::Ruling, &format!("{text}\n"));
    }

    /// A `ruling` change file and no `close` one.
    fn half_rule(&self, question: TicketId, text: &str) {
        self.add(question, ChangeKind::Ruling, text);
    }

    /// A second `ruling` change file, saying something else.
    fn mark_again(&self, question: TicketId, text: &str) {
        self.add(question, ChangeKind::Ruling, text);
    }
}

/// A GitHub board on the scratch repository, closing what it opened when dropped: states in
/// labels, or in a field of the scratch Project.
struct GithubArrange {
    repo: String,
    board: Box<dyn Board>,
    /// Whether states live in labels; otherwise the arranger sets them through the board.
    labels: bool,
    opened: RefCell<Vec<TicketId>>,
}

/// Every label the GitHub board reads or writes.
const LABELS: &[&str] = &[
    "task", "epic", "ready", "claimed", "blocked", "question", "done", "door",
];

impl GithubArrange {
    /// The repository `ZAF_CONTRACT_REPO` names, its labels made; none when it is unset.
    fn repo_from_env() -> Option<String> {
        let repo = std::env::var(REPO_VAR)
            .ok()
            .filter(|repo| !repo.is_empty())?;
        for label in LABELS {
            gh(&["label", "create", label, "--force", "--repo", &repo]);
        }
        Some(repo)
    }

    /// The issues board on the repository `ZAF_CONTRACT_REPO` names; none when it is unset.
    fn from_env() -> Option<Self> {
        let repo = Self::repo_from_env()?;
        let board = GithubBoard::from(GhCommand::from(RepoName::from(repo.as_str())));
        Some(Self {
            repo,
            board: Box::new(board),
            labels: true,
            opened: RefCell::new(Vec::new()),
        })
    }

    /// The Projects board on the Project `ZAF_CONTRACT_PROJECT` names, over the repository
    /// `ZAF_CONTRACT_REPO` names; none unless both are set.
    fn projects_from_env() -> Option<Self> {
        let project = std::env::var(PROJECT_VAR)
            .ok()
            .filter(|project| !project.is_empty())?;
        let (owner, number) = project
            .split_once('/')
            .and_then(|(owner, number)| Some((owner, number.parse().ok()?)))
            .unwrap_or_else(|| panic!("{PROJECT_VAR} is `owner/number`, got `{project}`"));
        let repo = Self::repo_from_env()?;
        let board = GithubProjectBoard::on_project(
            GhCommand::from(RepoName::from(repo.as_str())),
            ProjectRef {
                owner: owner.to_owned(),
                number,
                field: DEFAULT_STATE_FIELD.to_owned(),
            },
        );
        Some(Self {
            repo,
            board: Box::new(board),
            labels: false,
            opened: RefCell::new(Vec::new()),
        })
    }

    fn open(&self, title: &str, body: &str, labels: &[&str]) -> TicketId {
        let url = gh(&[
            "issue",
            "create",
            "--repo",
            &self.repo,
            "--title",
            title,
            "--body",
            body,
            "--label",
            &labels.join(","),
        ]);
        let number: u64 = url
            .trim()
            .rsplit('/')
            .next()
            .and_then(|tail| tail.parse().ok())
            .unwrap_or_else(|| panic!("gh issue create printed no issue link: {url}"));
        let id = TicketId::from(number);
        self.opened.borrow_mut().push(id);
        id
    }
}

impl Arrange for GithubArrange {
    fn board(&self) -> &dyn Board {
        self.board.as_ref()
    }

    fn epic(&self, title: &str) -> TicketId {
        self.open(title, "An epic of the contract checks.", &["epic"])
    }

    fn task(&self, epic: TicketId, title: &str, body: &str, state: TicketState) -> TicketId {
        let labels: &[&str] = if self.labels {
            &["task", state.into()]
        } else {
            &["task"]
        };
        let task = self.open(title, body, labels);
        let issue = format!("repos/{}/issues/{}", self.repo, task.get());
        let database_id = gh(&["api", &issue, "--jq", ".id"]);
        let sub_issues = format!("repos/{}/issues/{}/sub_issues", self.repo, epic.get());
        gh(&[
            "api",
            "-X",
            "POST",
            &sub_issues,
            "-F",
            &format!("sub_issue_id={}", database_id.trim()),
        ]);
        if !self.labels {
            // Only a ready or claimed task can wait on a question, so a waiting one is ready first.
            if state == TicketState::Question {
                self.board
                    .set_state(task, TicketState::Ready)
                    .expect("the task is made ready on the Project");
            }
            self.board
                .set_state(task, state)
                .expect("the task's state is set on the Project");
        }
        task
    }

    fn close(&self, id: TicketId, completed: bool) {
        let reason = if completed {
            "completed"
        } else {
            "not planned"
        };
        let number = id.get().to_string();
        gh(&[
            "issue", "close", &number, "--repo", &self.repo, "--reason", reason,
        ]);
    }

    fn closed(&self, id: TicketId) -> Option<bool> {
        let number = id.get().to_string();
        let read = gh(&[
            "issue",
            "view",
            &number,
            "--repo",
            &self.repo,
            "--json",
            "state,stateReason",
        ]);
        let read: serde_json::Value = serde_json::from_str(&read).expect("gh prints JSON");
        (read["state"] != "OPEN").then(|| read["stateReason"] == "COMPLETED")
    }

    fn reopen(&self, id: TicketId) {
        if self.closed(id).is_some() {
            let number = id.get().to_string();
            gh(&["issue", "reopen", &number, "--repo", &self.repo]);
        }
    }

    fn set_type(&self, id: TicketId, kind: &str) {
        let issue = format!("repos/{}/issues/{}", self.repo, id.get());
        gh(&["api", "-X", "PATCH", &issue, "-f", &format!("type={kind}")]);
    }

    fn edit_body(&self, id: TicketId, body: &str) {
        let number = id.get().to_string();
        gh(&[
            "issue", "edit", &number, "--repo", &self.repo, "--body", body,
        ]);
    }

    fn put_label(&self, id: TicketId, name: &str) {
        gh(&["label", "create", name, "--force", "--repo", &self.repo]);
        let number = id.get().to_string();
        gh(&[
            "issue",
            "edit",
            &number,
            "--add-label",
            name,
            "--repo",
            &self.repo,
        ]);
    }

    fn adopt(&self, id: TicketId) {
        self.opened.borrow_mut().push(id);
    }

    fn escalation_comments(&self, id: TicketId) -> usize {
        let number = id.get().to_string();
        let read = gh(&[
            "issue", "view", &number, "--repo", &self.repo, "--json", "comments",
        ]);
        let read: serde_json::Value = serde_json::from_str(&read).expect("gh prints JSON");
        let comments = read["comments"].as_array().cloned().unwrap_or_default();
        count_escalations(
            comments
                .iter()
                .filter_map(|comment| comment["body"].as_str()),
        )
    }

    fn missing(&self) -> TicketId {
        TicketId::from(999_999_999)
    }

    fn patience(&self) -> Duration {
        Duration::from_secs(60)
    }

    /// GitHub keeps a comment's time to the second.
    fn let_time_pass(&self) {
        std::thread::sleep(Duration::from_millis(2100));
    }

    fn edit_ruling(&self, question: TicketId, text: &str) {
        let comments = gh(&[
            "api",
            &format!("repos/{}/issues/{}/comments", self.repo, question.get()),
            "--jq",
            r#"[.[] | select(.body | startswith("<!-- zaf:ruling -->"))][0].id"#,
        ]);
        let body = format!("<!-- zaf:ruling -->\n{text}\n");
        gh(&[
            "api",
            "-X",
            "PATCH",
            &format!("repos/{}/issues/comments/{}", self.repo, comments.trim()),
            "-f",
            &format!("body={body}"),
        ]);
    }

    /// The ruling's comment, and no close.
    fn half_rule(&self, question: TicketId, text: &str) {
        self.mark_again(question, text);
    }

    fn mark_again(&self, question: TicketId, text: &str) {
        gh(&[
            "api",
            "-X",
            "POST",
            &format!("repos/{}/issues/{}/comments", self.repo, question.get()),
            "-f",
            &format!("body={RULING_MARKER}\n{text}"),
        ]);
    }
}

impl Drop for GithubArrange {
    fn drop(&mut self) {
        for id in self.opened.borrow().iter() {
            let number = id.get().to_string();
            let _ = Command::new("gh")
                .args(["issue", "close", &number, "--repo", &self.repo])
                .args(["--reason", "not planned"])
                .output();
        }
    }
}

/// Runs gh and returns what it printed; a failure fails the check with gh's own words.
fn gh(args: &[&str]) -> String {
    let output = Command::new("gh")
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("gh does not run: {error}"));
    assert!(
        output.status.success(),
        "gh {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A Forgejo board on the scratch repository, closing what it opened when dropped.
struct ForgejoArrange {
    api: ForgejoApi,
    board: ForgejoBoard,
    opened: RefCell<Vec<TicketId>>,
}

/// A label on the scratch repository, by name and id.
#[derive(Debug, serde::Deserialize)]
struct LabelRow {
    id: u64,
    name: String,
}

/// An issue on the scratch repository, read only for its number.
#[derive(Debug, serde::Deserialize)]
struct NumberRow {
    number: u64,
}

/// The labels the arranger itself puts on issues, made once per test run before any check
/// arranges: the kinds and the states, so no two checks create one at the same moment.
static FORGEJO_LABELS: OnceLock<()> = OnceLock::new();

/// Held while the arranger looks a label up or creates one.
static FORGEJO_LABEL_LOCK: Mutex<()> = Mutex::new(());

impl ForgejoArrange {
    /// The board on the repository `ZAF_CONTRACT_FORGEJO_REPO` names, on the instance
    /// `ZAF_CONTRACT_FORGEJO_URL` names, with the token in the variable
    /// `ZAF_CONTRACT_FORGEJO_TOKEN_ENV` names; none unless all three are set.
    fn from_env() -> Option<Self> {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let url = var(FORGEJO_URL_VAR)?;
        let repo = var(FORGEJO_REPO_VAR)?;
        let token_env = var(FORGEJO_TOKEN_ENV_VAR)?;
        let api = ForgejoApi::from_env(
            ForgeUrl::from(url.as_str()),
            RepoName::from(repo.as_str()),
            EnvVarName::from(token_env.as_str()),
        );
        assert!(
            api.has_token(),
            "{FORGEJO_TOKEN_ENV_VAR} names `{token_env}`, which holds no token"
        );
        let arrange = Self {
            board: ForgejoBoard::from(api.clone()),
            api,
            opened: RefCell::new(Vec::new()),
        };
        FORGEJO_LABELS.get_or_init(|| {
            let mut names = vec!["task", "epic", "question", "door", NOT_PLANNED_LABEL];
            let states: Vec<String> = [
                TicketState::Ready,
                TicketState::Claimed,
                TicketState::Blocked,
                TicketState::Question,
                TicketState::Done,
            ]
            .into_iter()
            .map(state_label)
            .collect();
            names.extend(states.iter().map(String::as_str));
            for name in names {
                arrange.label(name);
            }
        });
        Some(arrange)
    }

    /// The id of the label `name`, created when the repository lacks it: exclusive when it
    /// is scoped (`scope/name`), as the board makes its own.
    fn label(&self, name: &str) -> u64 {
        let _held = FORGEJO_LABEL_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let listed: Vec<LabelRow> = self.api.list("labels").expect("the labels read");
        if let Some(id) = listed
            .iter()
            .filter(|label| label.name == name)
            .map(|label| label.id)
            .min()
        {
            return id;
        }
        let body = json!({ "name": name, "color": "ededed", "exclusive": name.contains('/') });
        let created: LabelRow = self
            .api
            .send(Method::Post, "labels", Some(&body))
            .expect("the label is created");
        created.id
    }

    fn open(&self, title: &str, body: &str, labels: &[&str]) -> TicketId {
        let ids: Vec<u64> = labels.iter().map(|name| self.label(name)).collect();
        let issue = json!({ "title": title, "body": body, "labels": ids });
        let opened: NumberRow = self
            .api
            .send(Method::Post, "issues", Some(&issue))
            .expect("the issue opens");
        let id = TicketId::from(opened.number);
        self.opened.borrow_mut().push(id);
        id
    }

    fn add_label(&self, id: TicketId, name: &str) {
        let label = self.label(name);
        self.api
            .send::<serde_json::Value>(
                Method::Post,
                &format!("issues/{}/labels", id.get()),
                Some(&json!({ "labels": [label] })),
            )
            .expect("the label goes on");
    }

    fn close_issue(&self, id: TicketId) -> Result<(), zaf::ports::PortError> {
        self.api
            .send::<serde_json::Value>(
                Method::Patch,
                &format!("issues/{}", id.get()),
                Some(&json!({ "state": "closed" })),
            )
            .map(drop)
    }
}

impl Arrange for ForgejoArrange {
    fn board(&self) -> &dyn Board {
        &self.board
    }

    fn epic(&self, title: &str) -> TicketId {
        self.open(title, "An epic of the contract checks.", &["epic"])
    }

    /// Opens the task labelled `task` and its state, and makes the epic depend on it.
    fn task(&self, epic: TicketId, title: &str, body: &str, state: TicketState) -> TicketId {
        let task = self.open(title, body, &["task", &state_label(state)]);
        let (owner, name) = self.api.owner_and_name().expect("owner/name");
        let dependency = json!({ "owner": owner, "repo": name, "index": task.get() });
        self.api
            .send::<serde_json::Value>(
                Method::Post,
                &format!("issues/{}/dependencies", epic.get()),
                Some(&dependency),
            )
            .expect("the epic depends on its task");
        task
    }

    /// Closes the issue; one closed as not planned is labelled so first.
    fn close(&self, id: TicketId, completed: bool) {
        if !completed {
            self.add_label(id, NOT_PLANNED_LABEL);
        }
        self.close_issue(id).expect("the issue closes");
    }

    /// Closed as completed unless it carries the `not planned` label.
    fn closed(&self, id: TicketId) -> Option<bool> {
        let read: serde_json::Value = self
            .api
            .get(&format!("issues/{}", id.get()))
            .expect("the issue reads");
        let not_planned = read["labels"].as_array().is_some_and(|labels| {
            labels
                .iter()
                .any(|label| label["name"] == NOT_PLANNED_LABEL)
        });
        (read["state"] != "open").then_some(!not_planned)
    }

    fn reopen(&self, id: TicketId) {
        if self.closed(id).is_some() {
            self.api
                .send::<serde_json::Value>(
                    Method::Patch,
                    &format!("issues/{}", id.get()),
                    Some(&json!({ "state": "open" })),
                )
                .expect("the issue opens again");
        }
    }

    fn set_type(&self, id: TicketId, kind: &str) {
        self.add_label(id, &type_label(&TicketType::from(kind)));
    }

    fn edit_body(&self, id: TicketId, body: &str) {
        self.api
            .send::<serde_json::Value>(
                Method::Patch,
                &format!("issues/{}", id.get()),
                Some(&json!({ "body": body })),
            )
            .expect("the body is edited");
    }

    fn put_label(&self, id: TicketId, name: &str) {
        self.add_label(id, name);
    }

    fn adopt(&self, id: TicketId) {
        self.opened.borrow_mut().push(id);
    }

    fn escalation_comments(&self, id: TicketId) -> usize {
        let comments: Vec<serde_json::Value> = self
            .api
            .get(&format!("issues/{}/comments", id.get()))
            .expect("the comments read");
        count_escalations(
            comments
                .iter()
                .filter_map(|comment| comment["body"].as_str()),
        )
    }

    fn missing(&self) -> TicketId {
        TicketId::from(999_999_999)
    }

    fn patience(&self) -> Duration {
        Duration::from_secs(10)
    }

    /// Forgejo keeps a comment's time to the second.
    fn let_time_pass(&self) {
        std::thread::sleep(Duration::from_millis(2100));
    }

    fn edit_ruling(&self, question: TicketId, text: &str) {
        let comments: Vec<serde_json::Value> = self
            .api
            .get(&format!("issues/{}/comments", question.get()))
            .expect("the comments read");
        let ruling = comments
            .iter()
            .find(|comment| {
                comment["body"]
                    .as_str()
                    .is_some_and(|body| body.starts_with("<!-- zaf:ruling -->"))
            })
            .expect("the question holds a ruling comment");
        let body = format!("<!-- zaf:ruling -->\n{text}\n");
        self.api
            .send::<serde_json::Value>(
                Method::Patch,
                &format!("issues/comments/{}", ruling["id"]),
                Some(&json!({ "body": body })),
            )
            .expect("the ruling is edited");
    }

    /// The ruling's comment, and no close.
    fn half_rule(&self, question: TicketId, text: &str) {
        self.mark_again(question, text);
    }

    fn mark_again(&self, question: TicketId, text: &str) {
        self.api
            .send::<serde_json::Value>(
                Method::Post,
                &format!("issues/{}/comments", question.get()),
                Some(&json!({ "body": format!("{RULING_MARKER}\n{text}") })),
            )
            .expect("the comment is posted");
    }
}

impl Drop for ForgejoArrange {
    /// Closes what the check opened, newest first: an epic cannot close while a task it
    /// depends on is open.
    fn drop(&mut self) {
        for id in self.opened.borrow().iter().rev() {
            // By name: the label was made before any check ran, and a drop must not panic.
            let _ = self.api.send::<serde_json::Value>(
                Method::Post,
                &format!("issues/{}/labels", id.get()),
                Some(&json!({ "labels": [NOT_PLANNED_LABEL] })),
            );
            let _ = self.close_issue(*id);
        }
    }
}

/// The Engineer's `priority/<n>` label is read with each open task; one that names no level is
/// ignored and says why; and a state the board writes leaves it alone.
fn open_tickets_carries_the_priority_label(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic with prioritised tasks");
    let urgent = arrange.task(epic, "priority one", BODY, TicketState::Ready);
    let plain = arrange.task(epic, "no priority", BODY, TicketState::Ready);
    let unknown = arrange.task(epic, "an unknown priority", BODY, TicketState::Ready);
    arrange.put_label(urgent, "priority/1");
    arrange.put_label(unknown, "priority/9");
    let board = arrange.board();
    let these = [urgent, plain, unknown];
    let read = || -> Vec<(TicketId, Result<Option<u8>, String>)> {
        board
            .open_tickets()
            .expect("open tickets read")
            .into_iter()
            .filter(|open| these.contains(&open.ticket.id))
            .map(|open| {
                (
                    open.ticket.id,
                    open.priority
                        .map(|priority| priority.map(Priority::level))
                        .map_err(|ignored| ignored.to_string()),
                )
            })
            .collect()
    };
    let expected = vec![
        (urgent, Ok(Some(1))),
        (plain, Ok(None)),
        (
            unknown,
            Err("the label `priority/9` is not priority/1, priority/2 or priority/3".to_owned()),
        ),
    ];
    let listed = settled(arrange, read, |listed| *listed == expected);
    assert_eq!(listed, expected);
    // A state written leaves the priority alone.
    board
        .set_state(urgent, TicketState::Blocked)
        .expect("the state is written");
    board
        .set_state(urgent, TicketState::Ready)
        .expect("the state is written again");
    let listed = settled(arrange, read, |listed| *listed == expected);
    assert_eq!(listed, expected, "the priority label stays");
}

/// An escalation by the Bookkeeper, resting on `rests_on`.
fn bookkeeper_escalation(rests_on: &[TicketId]) -> Escalation {
    Escalation {
        by: Escalator::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #1850")),
        reason: EscalationReason::from("It changes the signed design's D9 (one launcher)."),
        recommended: RulingText::from(
            "Keep D9: implement starts its programmer through zaf launch.",
        ),
        rests_on: rests_on.to_vec(),
    }
}

/// An escalation zaf makes itself, resting on nothing.
fn zaf_escalation() -> Escalation {
    Escalation {
        by: Escalator::Zaf,
        reason: EscalationReason::from("A gate question: No check: 3e94591b."),
        recommended: RulingText::from(
            "Look at the runner and the workflow's path filter first; rule it only if this change \
             truly needs no check.",
        ),
        rests_on: Vec::new(),
    }
}

/// A task waiting on a question, and the question, opened by the board and adopted.
fn waiting_question(arrange: &dyn Arrange, text: &str) -> (TicketId, TicketId) {
    let epic = arrange.epic("contract epic with an escalation");
    let task = arrange.task(epic, "waiting", BODY, TicketState::Question);
    let question = arrange
        .board()
        .open_question(&NewQuestion {
            on: task,
            text: text.to_owned(),
            door: false,
        })
        .expect("the question opens");
    arrange.adopt(question);
    (task, question)
}

/// The escalations the board lists among `questions`, in id order.
fn escalations_of(arrange: &dyn Arrange, questions: &[TicketId]) -> Vec<Escalated> {
    arrange
        .board()
        .escalations()
        .expect("the escalations read")
        .into_iter()
        .filter(|listed| questions.contains(&listed.question))
        .collect()
}

/// Each escalation reads back as it was written: who, why, the recommended answer and what it
/// rests on, by the Bookkeeper or by zaf, with its question open.
fn board_contract_escalation_reads_back(arrange: &dyn Arrange) {
    let (_, rested) = waiting_question(arrange, "Which launcher does implement use?");
    let (_, gate) = waiting_question(arrange, "Does this change need a check?");
    let board = arrange.board();
    let by_the_bookkeeper = bookkeeper_escalation(&[rested, TicketId::from(1849)]);
    board
        .escalate(rested, &by_the_bookkeeper)
        .expect("the question is escalated");
    board
        .escalate(gate, &zaf_escalation())
        .expect("the gate question is escalated");
    let expected = vec![
        Escalated {
            question: rested.min(gate),
            escalation: if rested < gate {
                by_the_bookkeeper.clone()
            } else {
                zaf_escalation()
            },
            open: true,
        },
        Escalated {
            question: rested.max(gate),
            escalation: if rested < gate {
                zaf_escalation()
            } else {
                by_the_bookkeeper.clone()
            },
            open: true,
        },
    ];
    let listed = settled(
        arrange,
        || escalations_of(arrange, &[rested, gate]),
        |listed| *listed == expected,
    );
    assert_eq!(listed, expected);

    // An escalation whose text breaks a line is refused, and nothing is written.
    let (_, broken) = waiting_question(arrange, "Which way?");
    let refused = board.escalate(
        broken,
        &Escalation {
            reason: EscalationReason::from("one line\n<!-- zaf:ruling -->"),
            ..zaf_escalation()
        },
    );
    assert!(
        matches!(refused, Err(PortError::Rejected(_))),
        "got {refused:?}"
    );
    assert_eq!(arrange.escalation_comments(broken), 0);
}

/// An escalated question stays open and its ticket stays held: the Engineer rules it.
fn board_contract_escalated_question_stays_open(arrange: &dyn Arrange) {
    let (task, question) = waiting_question(arrange, "Which launcher does implement use?");
    let board = arrange.board();
    board
        .escalate(question, &bookkeeper_escalation(&[]))
        .expect("the question is escalated");
    assert_eq!(arrange.closed(question), None, "the question stays open");
    let open = settled(
        arrange,
        || board.questions().expect("questions read"),
        |open| open.iter().any(|ticket| ticket.id == question),
    );
    assert!(open.iter().any(|ticket| ticket.id == question));
    assert_eq!(
        board.task(task).expect("the task reads").state,
        Some(TicketState::Question),
        "its ticket stays held"
    );
}

/// The same escalation again writes nothing; a different one is a conflict.
fn board_contract_escalating_twice_writes_once(arrange: &dyn Arrange) {
    let (_, question) = waiting_question(arrange, "Which launcher does implement use?");
    let board = arrange.board();
    let escalation = bookkeeper_escalation(&[]);
    board
        .escalate(question, &escalation)
        .expect("the question is escalated");
    board
        .escalate(question, &escalation)
        .expect("the same escalation again");
    assert_eq!(arrange.escalation_comments(question), 1);
    let changed = board.escalate(question, &zaf_escalation());
    assert!(
        matches!(changed, Err(PortError::Conflict(_))),
        "got {changed:?}"
    );
    assert_eq!(arrange.escalation_comments(question), 1);
    let expected = vec![Escalated {
        question,
        escalation,
        open: true,
    }];
    let listed = settled(
        arrange,
        || escalations_of(arrange, &[question]),
        |listed| *listed == expected,
    );
    assert_eq!(listed, expected, "listed once");
}

/// A question the Engineer ruled after its escalation is still listed, as answered.
fn board_contract_answered_escalation_is_still_listed(arrange: &dyn Arrange) {
    let (task, question) = waiting_question(arrange, "Which launcher does implement use?");
    let board = arrange.board();
    let escalation = bookkeeper_escalation(&[]);
    board
        .escalate(question, &escalation)
        .expect("the question is escalated");
    assert_eq!(
        board.record_ruling(question, &RulingRecord::engineer("Keep D9.")),
        Ok(Some(task))
    );
    let expected = vec![Escalated {
        question,
        escalation,
        open: false,
    }];
    let listed = settled(
        arrange,
        || escalations_of(arrange, &[question]),
        |listed| *listed == expected,
    );
    assert_eq!(listed, expected);
}

/// A ruling filed again with a different mark is the same ruling: it changes nothing, and it
/// reads back as its text alone, with no machine line (design 0.6.2, D12).
fn board_contract_same_ruling_again_ignores_the_mark(arrange: &dyn Arrange) {
    let (task, question) = waiting_question(arrange, "Which launcher does implement use?");
    let board = arrange.board();
    let text = "Keep D9.\nRe-plan scope: One launcher.";
    let by_the_bookkeeper = RulingRecord {
        text: RulingText::from(text),
        by: RulingBy::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #1850")),
        replan: Some(Replan {
            epic: TicketId::from(1850),
            scope: ScopeLine::from("One launcher."),
        }),
    };
    assert_eq!(
        board.record_ruling(question, &by_the_bookkeeper),
        Ok(Some(task))
    );
    assert!(
        board
            .record_ruling(question, &RulingRecord::engineer(text))
            .is_ok(),
        "the same text with another mark is the same ruling"
    );
    let changed = board.record_ruling(question, &RulingRecord::engineer("Drop D9."));
    assert!(
        matches!(changed, Err(PortError::Conflict(_))),
        "got {changed:?}"
    );
    let read = || -> Vec<Option<String>> {
        let raised = board.questions_on(task).expect("questions on the task");
        raised.into_iter().map(|(_, ruling)| ruling).collect()
    };
    let expected = [Some(text.to_owned())];
    assert_eq!(settled(arrange, read, |read| read == &expected), expected);
}

/// The Bookkeeper the ruling checks name as the ruler.
const RULER: &str = "bookkeeper instance 1 on #1850";

/// The ruled questions the board lists since `since` among `questions`, in the order it lists them.
fn rulings_among(
    arrange: &dyn Arrange,
    since: Option<SystemTime>,
    questions: &[TicketId],
) -> Vec<RuledQuestion> {
    arrange
        .board()
        .rulings(since)
        .expect("the rulings read")
        .into_iter()
        .filter(|ruled| questions.contains(&ruled.question))
        .collect()
}

/// A question on a waiting task, ruled with `record`: the task, the question and what the board
/// lists for it once it shows.
fn ruled_with(arrange: &dyn Arrange, record: &RulingRecord) -> (TicketId, TicketId, RuledQuestion) {
    let (task, question) = waiting_question(arrange, "Which launcher does implement use?");
    assert_eq!(
        arrange.board().record_ruling(question, record),
        Ok(Some(task))
    );
    let listed = settled(
        arrange,
        || rulings_among(arrange, None, &[question]),
        |listed| !listed.is_empty(),
    );
    let [ruled] = <[RuledQuestion; 1]>::try_from(listed)
        .unwrap_or_else(|listed| panic!("one ruled question expected, got {listed:?}"));
    (task, question, ruled)
}

/// A ruling by the Bookkeeper reads back with its ruler, and with the question, what it was
/// asked on and a time; the board lists the ruler it was recorded with.
fn board_contract_ruling_keeps_its_ruler(arrange: &dyn Arrange) {
    let record = RulingRecord {
        text: RulingText::from("Keep D9."),
        by: RulingBy::Bookkeeper(InstanceName::from(RULER)),
        replan: None,
    };
    let (task, question, ruled) = ruled_with(arrange, &record);
    assert_eq!(ruled.question, question);
    assert_eq!(ruled.raised_on, Some(task));
    assert_eq!(
        ruled.asked.as_str(),
        "Which launcher does implement use?",
        "the question as it was asked"
    );
    assert_eq!(ruled.ruling, record);
    assert!(ruled.at.is_some(), "the board tells when it ruled");
}

/// A re-plan a Bookkeeper's ruling asks for reads back with it: the epic and what it is for.
fn board_contract_ruling_keeps_its_replan(arrange: &dyn Arrange) {
    let record = RulingRecord {
        text: RulingText::from("Keep D9.\nRe-plan scope: One launcher."),
        by: RulingBy::Bookkeeper(InstanceName::from(RULER)),
        replan: Some(Replan {
            epic: TicketId::from(1850),
            scope: ScopeLine::from("One launcher."),
        }),
    };
    let (_, _, ruled) = ruled_with(arrange, &record);
    assert_eq!(ruled.ruling, record);
}

/// A ruling with no mark, as every ruling was before the Bookkeeper, reads as the Engineer's, with
/// no re-plan.
fn board_contract_old_ruling_reads_as_the_engineers(arrange: &dyn Arrange) {
    let record = RulingRecord::engineer("Keep D9.");
    let (_, _, ruled) = ruled_with(arrange, &record);
    assert_eq!(ruled.ruling.by, RulingBy::Engineer);
    assert_eq!(ruled.ruling.replan, None);
    assert_eq!(ruled.ruling, record);
}

/// Every question that was ruled is listed, in question order, and one still open is not.
fn board_contract_rulings_lists_every_ruled_question(arrange: &dyn Arrange) {
    let (_, first) = waiting_question(arrange, "Which launcher does implement use?");
    let (_, open) = waiting_question(arrange, "Which gate does the merge go through?");
    let (_, second) = waiting_question(arrange, "Does this change need a check?");
    let board = arrange.board();
    board
        .record_ruling(second, &RulingRecord::engineer("No."))
        .expect("the second is ruled");
    board
        .record_ruling(first, &RulingRecord::engineer("One launcher."))
        .expect("the first is ruled");
    let all = [first, open, second];
    let expected = vec![
        (first, RulingText::from("One launcher.")),
        (second, RulingText::from("No.")),
    ];
    let read = || -> Vec<(TicketId, RulingText)> {
        rulings_among(arrange, None, &all)
            .into_iter()
            .map(|ruled| (ruled.question, ruled.ruling.text))
            .collect()
    };
    assert_eq!(settled(arrange, read, |read| *read == expected), expected);
}

/// `since` lists the rulings newer than it and no other, an edited ruling comes back with the
/// time it was changed at, and none lists them all.
fn board_contract_rulings_since_lists_only_newer(arrange: &dyn Arrange) {
    let (_, older) = waiting_question(arrange, "Which launcher does implement use?");
    let (_, newer) = waiting_question(arrange, "Does this change need a check?");
    let both = [older, newer];
    let board = arrange.board();
    board
        .record_ruling(older, &RulingRecord::engineer("One launcher."))
        .expect("the older is ruled");
    arrange.let_time_pass();
    board
        .record_ruling(newer, &RulingRecord::engineer("No."))
        .expect("the newer is ruled");
    let all = settled(
        arrange,
        || rulings_among(arrange, None, &both),
        |listed| listed.len() == 2,
    );
    assert_eq!(
        all.iter().map(|ruled| ruled.question).collect::<Vec<_>>(),
        [older, newer],
        "none lists every ruling"
    );
    let times: Vec<SystemTime> = all
        .iter()
        .map(|ruled| ruled.at.expect("the board tells when it ruled"))
        .collect();
    assert!(times[0] < times[1], "the newer ruling is later: {times:?}");

    // Newer than the older one's time: the newer alone, the older one's own time not counted.
    let newer_than_older = settled(
        arrange,
        || rulings_among(arrange, Some(times[0]), &both),
        |listed| !listed.is_empty(),
    );
    assert_eq!(
        newer_than_older
            .iter()
            .map(|ruled| ruled.question)
            .collect::<Vec<_>>(),
        [newer]
    );
    // Newer than the newer one's time: none.
    assert_eq!(rulings_among(arrange, Some(times[1]), &both), []);

    // An edited ruling comes back from `since` with the time it was changed, and says the same.
    arrange.let_time_pass();
    arrange.edit_ruling(older, "One launcher.");
    let edited = settled(
        arrange,
        || rulings_among(arrange, Some(times[1]), &both),
        |listed| !listed.is_empty(),
    );
    assert_eq!(
        edited
            .iter()
            .map(|ruled| ruled.question)
            .collect::<Vec<_>>(),
        [older],
        "the edited ruling is newer than the newer one"
    );
    assert!(edited[0].at > Some(times[1]));
    assert_eq!(edited[0].ruling, all[0].ruling, "it says the same");
}

/// A question's ruling is its first ruling note: a later note opening with the ruling marker, by
/// anyone, changes nothing the board lists for it, whatever `since` is (design 0.6.2, D12, D14).
fn board_contract_a_later_marked_comment_is_not_the_ruling(arrange: &dyn Arrange) {
    let record = RulingRecord {
        text: RulingText::from("Keep D9.\nRe-plan scope: One launcher."),
        by: RulingBy::Bookkeeper(InstanceName::from(RULER)),
        replan: Some(Replan {
            epic: TicketId::from(1850),
            scope: ScopeLine::from("One launcher."),
        }),
    };
    let (_, question, first) = ruled_with(arrange, &record);
    arrange.let_time_pass();
    arrange.mark_again(question, "Drop D9.");
    arrange.let_time_pass();
    for since in [None, first.at] {
        let listed = rulings_among(arrange, since, &[question]);
        assert!(
            listed.iter().all(|ruled| ruled.ruling == record),
            "since {since:?}: {listed:?}"
        );
    }
    assert_eq!(rulings_among(arrange, None, &[question]).len(), 1);
}

/// A ruling whose write died before the close is listed, its question still open; the same
/// ruling again closes the question and frees its task.
fn board_contract_a_half_written_ruling_is_finished_by_the_same_ruling(arrange: &dyn Arrange) {
    let (task, question) = waiting_question(arrange, "Which launcher does implement use?");
    arrange.half_rule(question, "Keep D9.");
    let listed = settled(
        arrange,
        || rulings_among(arrange, None, &[question]),
        |listed| !listed.is_empty(),
    );
    assert_eq!(
        listed
            .iter()
            .map(|ruled| ruled.ruling.clone())
            .collect::<Vec<_>>(),
        [RulingRecord::engineer("Keep D9.")]
    );
    assert_eq!(arrange.closed(question), None, "the question is still open");
    let board = arrange.board();
    assert_eq!(
        board.record_ruling(question, &RulingRecord::engineer("Keep D9.")),
        Ok(Some(task))
    );
    assert_eq!(
        arrange.closed(question),
        Some(true),
        "the question is closed"
    );
}

/// A re-plan mark with no `Re-plan scope:` line in the text, or an empty one, is no re-plan: the
/// ruling reads back with none.
fn board_contract_a_replan_without_its_scope_is_none(arrange: &dyn Arrange) {
    let record = RulingRecord {
        text: RulingText::from("Keep D9.\nRe-plan scope:"),
        by: RulingBy::Bookkeeper(InstanceName::from(RULER)),
        replan: Some(Replan {
            epic: TicketId::from(1850),
            scope: ScopeLine::from("One launcher."),
        }),
    };
    let (_, _, ruled) = ruled_with(arrange, &record);
    assert_eq!(ruled.ruling.by, record.by);
    assert_eq!(ruled.ruling.replan, None);
}

/// A door question reads as one by its own label, open or ruled and closed; another question,
/// and a task, do not; a missing ticket is not found.
fn board_contract_a_door_reads_as_one_closed_too(arrange: &dyn Arrange) {
    let (task, plain) = waiting_question(arrange, "Which launcher does implement use?");
    let board = arrange.board();
    let door = board
        .open_question(&NewQuestion {
            on: task,
            text: "Is this a stored format?".to_owned(),
            door: true,
        })
        .expect("the door opens");
    arrange.adopt(door);
    assert_eq!(board.is_door(door), Ok(true));
    board
        .record_ruling(
            door,
            &RulingRecord::engineer("A stored format is the Engineer's."),
        )
        .expect("the door is ruled");
    assert!(arrange.closed(door).is_some(), "the door is closed");
    assert_eq!(board.is_door(door), Ok(true), "closed, it is a door still");
    assert_eq!(board.is_door(plain), Ok(false));
    assert_eq!(board.is_door(task), Ok(false));
    assert!(matches!(
        board.is_door(arrange.missing()),
        Err(PortError::NotFound(_))
    ));
}

/// An open epic closes as completed and is listed no more; closing it again, or one closed as
/// not planned, changes nothing; a task is refused and a missing ticket is not found.
fn board_contract_close_epic(arrange: &dyn Arrange) {
    let epic = arrange.epic("contract epic to close");
    let task = arrange.task(epic, "unfinished", BODY, TicketState::Ready);
    let given_up = arrange.epic("contract epic given up");
    let board = arrange.board();

    let refused = board.close_epic(task);
    assert!(
        matches!(refused, Err(PortError::Rejected(_))),
        "got {refused:?}"
    );
    assert_eq!(arrange.closed(task), None, "the task stays open");
    let missing = board.close_epic(arrange.missing());
    assert!(
        matches!(missing, Err(PortError::NotFound(_))),
        "got {missing:?}"
    );

    // Forgejo closes no issue while one it depends on is open.
    board
        .set_state(task, TicketState::Done)
        .expect("done is set");
    board.close_epic(epic).expect("the epic closes");
    assert_eq!(arrange.closed(epic), Some(true), "closed as completed");
    let read = settled(
        arrange,
        || board.epic(epic),
        |read| matches!(read, Err(PortError::NotFound(_))),
    );
    assert!(matches!(read, Err(PortError::NotFound(_))), "got {read:?}");
    board.close_epic(epic).expect("closing it again");
    assert_eq!(arrange.closed(epic), Some(true));

    arrange.close(given_up, false);
    board.close_epic(given_up).expect("a closed epic is left");
    assert_eq!(arrange.closed(given_up), Some(false), "not planned still");
}

/// One test per check and backend:`fake::<check>` always, `github::<check>` when
/// `ZAF_CONTRACT_REPO` is set, `projects::<check>` when `ZAF_CONTRACT_PROJECT` is set too,
/// `forgejo::<check>` when the three `ZAF_CONTRACT_FORGEJO_*` variables are set.
macro_rules! contract {
    ($($check:ident),* $(,)?) => {
        mod fake {
            $(
                #[test]
                fn $check() {
                    super::$check(&super::FakeArrange::new());
                }
            )*
        }

        mod local_board_passes_the_board_contract {
            $(
                #[test]
                fn $check() {
                    super::$check(&super::LocalArrange::new());
                }
            )*
        }

        mod github {
            $(
                #[test]
                fn $check() {
                    let Some(arrange) = super::GithubArrange::from_env() else {
                        return;
                    };
                    super::$check(&arrange);
                }
            )*
        }

        mod projects {
            $(
                #[test]
                fn $check() {
                    let Some(arrange) = super::GithubArrange::projects_from_env() else {
                        return;
                    };
                    super::$check(&arrange);
                }
            )*
        }

        mod forgejo {
            $(
                #[test]
                fn $check() {
                    let Some(arrange) = super::ForgejoArrange::from_env() else {
                        return;
                    };
                    super::$check(&arrange);
                }
            )*
        }
    };
}

contract![
    a_task_reads_back_as_arranged,
    a_ticket_reads_its_issue_type,
    an_untyped_ticket_has_no_type,
    a_missing_ticket_is_not_found,
    ready_lists_ready_tasks_only_in_id_order,
    blocked_lists_open_blocked_tasks_only_in_id_order,
    open_tickets_lists_blocked_and_questioned_tasks_and_no_done_one,
    a_claim_is_held_by_one_instance,
    a_released_task_is_ready_again,
    a_new_state_replaces_the_old,
    done_closes_the_issue_as_completed,
    an_open_issue_labelled_done_still_reads_as_done,
    a_closed_task_still_counts_in_its_epic,
    a_ruling_closes_its_question_and_frees_the_task,
    standing_follows_how_a_ticket_closed,
    an_open_epic_lists_its_tasks_closed_ones_too,
    a_signature_holds_until_the_body_changes,
    a_challengers_report_challenges_its_epic,
    a_plan_record_voids_an_earlier_challenge,
    a_ticket_that_is_no_open_epic_is_not_one,
    a_filed_task_reads_back_under_its_epic,
    a_filed_task_is_a_task_by_default,
    a_filed_task_takes_the_named_type,
    open_tickets_carries_the_priority_label,
    board_contract_escalation_reads_back,
    board_contract_escalated_question_stays_open,
    board_contract_escalating_twice_writes_once,
    board_contract_answered_escalation_is_still_listed,
    board_contract_same_ruling_again_ignores_the_mark,
    board_contract_ruling_keeps_its_ruler,
    board_contract_ruling_keeps_its_replan,
    board_contract_old_ruling_reads_as_the_engineers,
    board_contract_rulings_lists_every_ruled_question,
    board_contract_rulings_since_lists_only_newer,
    board_contract_a_later_marked_comment_is_not_the_ruling,
    board_contract_a_half_written_ruling_is_finished_by_the_same_ruling,
    board_contract_a_replan_without_its_scope_is_none,
    board_contract_a_door_reads_as_one_closed_too,
    board_contract_close_epic,
];
