//! The in-memory board.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use super::calls::Calls;
use crate::domain::plan::record::GraphHash;
use crate::domain::schedule::Priority;
use crate::domain::{
    CHALLENGER_ROLE, Epic, EpicRecord, EpicTask, Escalated, Escalation, GroupName, Instance,
    NewEpic, NewTask, OpenTicket, PlanAgain, RecordComment, Replan, RuledQuestion, RulingBy,
    RulingRecord, RulingText, ScopeLine, Signature, Standing, StandingAt, Ticket, TicketId,
    TicketState, TicketType, report_graph, stale_challenges,
};
use crate::ports::{
    AccessCheck, Board, ClaimOutcome, ClaimRecord, IssueTypes, Login, NewQuestion, PortError,
    RaisedQuestion,
};

/// A comment on an in-memory issue, with the login that posted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeComment {
    /// Who posted it.
    pub author: Login,
    /// What it says.
    pub body: String,
}

/// The login the in-memory board posts as until told otherwise ([`FakeBoard::set_own_login`]).
pub const OWN_LOGIN: &str = "zaf-bot";

/// The label an escalated question carries, as the issue boards name it.
pub const ESCALATED_LABEL: &str = "escalated";

/// One issue and everything written on it.
#[derive(Debug, Clone)]
struct Issue {
    ticket: Ticket,
    comments: Vec<FakeComment>,
    /// Each status report: who posted it, for which instance, its text, and how many comments
    /// were on the issue when it was first posted (its place among them, which an edit keeps).
    reports: Vec<(Login, Instance, String, usize)>,
    claim: Option<ClaimRecord>,
    door: bool,
    question: bool,
    ruling: Option<String>,
    /// Who ruled it, as the ruling's record said.
    ruled_by: Option<RulingBy>,
    /// The re-plan the ruling's record asked for.
    replan: Option<Replan>,
    /// The login that posted the ruling; its marks count only when it is trusted.
    ruled_author: Option<Login>,
    /// When the ruling last changed, as the board's clock then read.
    ruled_at: Option<SystemTime>,
    closed: bool,
    /// Closed as not planned (or as a duplicate), not as completed.
    not_planned: bool,
    epic: bool,
    group: Option<GroupName>,
    /// Each signature and who posted it, oldest first.
    signatures: Vec<(Login, Signature)>,
    /// The labels a person put on it that the board's own fields do not hold (`priority/1`).
    labels: Vec<String>,
    /// When it was opened; none unless told.
    opened_at: Option<SystemTime>,
    /// Who opened it, for a question; none for any other issue unless told.
    opened_by: Option<Login>,
    /// When it was closed; none unless told, and none while it is open.
    closed_at: Option<SystemTime>,
    /// Each escalation's comment and who posted it, oldest first; the label `escalated` is kept
    /// in `labels`, as the forge keeps it apart from the comment.
    escalations: Vec<(Login, Escalation)>,
    /// Each plan-again mark and who posted it, stamped by the board's clock, oldest first.
    plan_again: Vec<(Login, PlanAgain)>,
    /// The issues it was made to depend on ([`FakeBoard::add_dependency`]).
    dependencies: std::collections::BTreeSet<TicketId>,
}

impl Issue {
    /// An issue holding `ticket`, with nothing written on it.
    fn of(ticket: Ticket) -> Self {
        Self {
            ticket,
            comments: Vec::new(),
            reports: Vec::new(),
            claim: None,
            door: false,
            question: false,
            ruling: None,
            ruled_by: None,
            replan: None,
            ruled_author: None,
            ruled_at: None,
            closed: false,
            not_planned: false,
            epic: false,
            group: None,
            signatures: Vec::new(),
            labels: Vec::new(),
            opened_at: None,
            opened_by: None,
            closed_at: None,
            escalations: Vec::new(),
            plan_again: Vec::new(),
            dependencies: std::collections::BTreeSet::new(),
        }
    }

    /// Adds a comment by `author` at `now`, keeping the time of a plan-again mark.
    fn post(&mut self, author: Login, body: &str, now: SystemTime) {
        if let Some(mark) = PlanAgain::read(body, now) {
            self.plan_again.push((author.clone(), mark));
        }
        self.comments.push(FakeComment {
            author,
            body: body.to_owned(),
        });
    }

    /// Where it stands: `done` by its label, else open, else closed as not planned, else
    /// closed as completed and so done.
    fn standing(&self) -> Standing {
        if self.ticket.state == Some(TicketState::Done) {
            Standing::Done
        } else if !self.closed {
            Standing::Open
        } else if self.not_planned {
            Standing::ClosedNotPlanned
        } else {
            Standing::Done
        }
    }
}

#[derive(Debug, Default)]
struct State {
    issues: BTreeMap<TicketId, Issue>,
    /// The issue types the repository defines; none until [`FakeBoard::set_issue_types`],
    /// when it defines [`DEFAULT_ISSUE_TYPES`].
    types: Option<Vec<TicketType>>,
    /// Whether a read of the questions raised on a ticket fails ([`FakeBoard::fail_question_reads`]).
    question_reads_fail: bool,
    /// How many reads of the questions raised on a ticket were made.
    question_reads: usize,
    /// How many more rulings are recorded before [`Board::record_ruling`] fails; none while it
    /// never does ([`FakeBoard::fail_rulings_after`]).
    rulings_before_failure: Option<usize>,
    /// The login the board posts as; [`OWN_LOGIN`] when none is set.
    own_login: Option<Login>,
    /// The logins the manifest lists for the board; none lists none.
    trusted: Vec<Login>,
    /// The board's clock, which stamps each ruling it records; [`CLOCK_START`] seconds after the
    /// epoch until [`FakeBoard::set_clock`] or [`FakeBoard::advance_clock`].
    clock: Option<SystemTime>,
}

/// Seconds after the epoch the in-memory board's clock starts at.
const CLOCK_START: u64 = 1_700_000_000;

/// The issue types the in-memory repository defines until told otherwise: GitHub's own.
pub const DEFAULT_ISSUE_TYPES: [&str; 3] = ["Task", "Bug", "Feature"];

/// What the in-memory board calls its repository.
pub const REPO: &str = "board.invalid/repo";

/// Where the in-memory board says a ticket it opened can be seen: an address that leads
/// nowhere, so nothing mistakes it for a real link.
pub fn link(number: TicketId) -> String {
    format!("https://board.invalid/tickets/{}", number.get())
}

/// A board held in memory. Seed it with [`FakeBoard::add_ticket`].
#[derive(Debug, Default)]
pub struct FakeBoard {
    state: Mutex<State>,
    calls: Calls,
}

impl FakeBoard {
    /// Puts a ticket on the board, replacing one with the same number.
    pub fn add_ticket(&self, ticket: Ticket) {
        let id = ticket.id;
        self.state().issues.insert(id, Issue::of(ticket));
    }

    /// Puts a label on an issue, as a person would on the forge: one the board's own fields do not
    /// hold, such as `priority/1`. A label already there is not put twice.
    pub fn add_label(&self, id: TicketId, label: &str) {
        if let Some(issue) = self.state().issues.get_mut(&id)
            && !issue.labels.iter().any(|present| present == label)
        {
            issue.labels.push(label.to_owned());
        }
    }

    /// The labels a person put on an issue ([`FakeBoard::add_label`]), in the order put.
    pub fn labels(&self, id: TicketId) -> Vec<String> {
        self.state()
            .issues
            .get(&id)
            .map(|issue| issue.labels.clone())
            .unwrap_or_default()
    }

    /// Posts an escalation's comment on an issue as `author`, without the label, as that user
    /// would on the forge, or as a write that died before its label would leave it. An escalation
    /// the board writes itself ([`Board::escalate`]) is by its own login.
    pub fn escalation_as(&self, issue: TicketId, author: &str, escalation: &Escalation) {
        if let Some(issue) = self.state().issues.get_mut(&issue) {
            let posted = (Login::from(author), trimmed(escalation));
            issue.escalations.push(posted);
        }
    }

    /// How many escalation comments an issue holds, from any login.
    pub fn escalation_comments(&self, issue: TicketId) -> usize {
        self.state()
            .issues
            .get(&issue)
            .map_or(0, |issue| issue.escalations.len())
    }

    /// Records when an issue was opened, as the forge would.
    pub fn set_opened_at(&self, id: TicketId, at: SystemTime) {
        if let Some(issue) = self.state().issues.get_mut(&id) {
            issue.opened_at = Some(at);
        }
    }

    /// Closes an issue as completed at `at`, as closing it on the forge then would.
    pub fn close_at(&self, id: TicketId, at: SystemTime) {
        if let Some(issue) = self.state().issues.get_mut(&id) {
            issue.closed = true;
            issue.closed_at = Some(at);
        }
    }

    /// Makes `issue` depend on `on`, as adding a dependency on the forge would: while `on` is
    /// open, [`Board::close_epic`] refuses the epic `issue`.
    pub fn add_dependency(&self, issue: TicketId, on: TicketId) {
        if let Some(issue) = self.state().issues.get_mut(&issue) {
            issue.dependencies.insert(on);
        }
    }

    /// The open issues `epic` depends on, without counting a call.
    fn open_dependencies_of(&self, epic: TicketId) -> Vec<TicketId> {
        let state = self.state();
        let open = |on: &TicketId| state.issues.get(on).is_some_and(|issue| !issue.closed);
        state.issues.get(&epic).map_or_else(Vec::new, |issue| {
            issue.dependencies.iter().copied().filter(open).collect()
        })
    }

    /// Puts an open epic on the board, as [`Board::epics`] lists it.
    pub fn add_epic(&self, number: TicketId, title: &str) {
        self.add_ticket(Ticket {
            id: number,
            epic: None,
            title: title.into(),
            body: "".into(),
            state: None,
            url: "".into(),
            kind: None,
        });
        if let Some(issue) = self.state().issues.get_mut(&number) {
            issue.epic = true;
        }
    }

    /// Puts an open epic on the board that is signed on its body but not challenged yet.
    pub fn add_signed_epic(&self, number: TicketId, title: &str) {
        self.add_epic(number, title);
        let mut state = self.state();
        let own = state.own();
        if let Some(issue) = state.issues.get_mut(&number) {
            let signature = Signature::of(&issue.ticket.body, SystemTime::UNIX_EPOCH);
            issue.signatures.push((own, signature));
        }
    }

    /// Puts an open epic on the board that the teams may build: signed on its body and
    /// challenged (a challenger's report is on it).
    pub fn add_challenged_epic(&self, number: TicketId, title: &str) {
        self.add_epic(number, title);
        let mut state = self.state();
        let own = state.own();
        if let Some(issue) = state.issues.get_mut(&number) {
            let signature = Signature::of(&issue.ticket.body, SystemTime::UNIX_EPOCH);
            issue.signatures.push((own.clone(), signature));
            let challenger = Instance {
                role: CHALLENGER_ROLE.into(),
                epic: number,
                number: 1.into(),
            };
            let place = issue.comments.len();
            issue
                .reports
                .push((own, challenger, "pass".to_owned(), place));
        }
    }

    /// Replaces a ticket's body, as editing it on the forge would.
    pub fn set_body(&self, id: TicketId, body: &str) {
        if let Some(issue) = self.state().issues.get_mut(&id) {
            issue.ticket.body = body.into();
        }
    }

    /// Gives an issue a type, as setting its issue type on the forge would.
    pub fn set_type(&self, id: TicketId, kind: &str) {
        if let Some(issue) = self.state().issues.get_mut(&id) {
            issue.ticket.kind = Some(kind.into());
        }
    }

    /// Sets the issue types the repository defines, replacing [`DEFAULT_ISSUE_TYPES`].
    pub fn set_issue_types(&self, names: &[&str]) {
        self.state().types = Some(names.iter().map(|name| TicketType::from(*name)).collect());
    }

    /// Gives a task the `group:<name>` label.
    pub fn set_group(&self, task: TicketId, group: &str) {
        if let Some(issue) = self.state().issues.get_mut(&task) {
            issue.group = Some(group.into());
        }
    }

    /// Closes an issue as completed, without any ruling, as closing it on the forge would.
    pub fn close(&self, issue: TicketId) {
        if let Some(issue) = self.state().issues.get_mut(&issue) {
            issue.closed = true;
        }
    }

    /// Opens a closed issue again, as a person reopening it would.
    pub fn reopen(&self, issue: TicketId) {
        if let Some(issue) = self.state().issues.get_mut(&issue) {
            issue.closed = false;
            issue.not_planned = false;
            issue.closed_at = None;
        }
    }

    /// How an issue is closed: none while it is open, `Some(true)` closed as completed,
    /// `Some(false)` closed as not planned. An issue the board does not hold is none.
    pub fn closed_as(&self, issue: TicketId) -> Option<bool> {
        let state = self.state();
        let issue = state.issues.get(&issue)?;
        issue.closed.then_some(!issue.not_planned)
    }

    /// Closes an issue as not planned, as folding a task into a unit or dropping it would.
    pub fn close_not_planned(&self, issue: TicketId) {
        if let Some(issue) = self.state().issues.get_mut(&issue) {
            issue.closed = true;
            issue.not_planned = true;
        }
    }

    /// Makes every read of the questions raised on tickets ([`Board::questions_on_each`]) fail.
    pub fn fail_question_reads(&self) {
        self.state().question_reads_fail = true;
    }

    /// How many times the questions raised on tickets were read, one ticket or many at once
    /// ([`Board::questions_on_each`]).
    pub fn question_reads(&self) -> usize {
        self.state().question_reads
    }

    /// Puts an open question ticket on the board, labelled `question`, as `open_question` would.
    pub fn add_question(&self, ticket: Ticket) {
        let number = ticket.id;
        self.add_ticket(Ticket {
            state: Some(TicketState::Question),
            ..ticket
        });
        let mut state = self.state();
        let own = state.own();
        if let Some(issue) = state.issues.get_mut(&number) {
            issue.question = true;
            issue.opened_by = Some(own);
        }
    }

    /// Makes `login` the one that opened an issue, as that user would on the forge.
    pub fn set_opened_by(&self, id: TicketId, login: &str) {
        if let Some(issue) = self.state().issues.get_mut(&id) {
            issue.opened_by = Some(Login::from(login));
        }
    }

    /// Lets `count` more rulings be recorded, then makes [`Board::record_ruling`] fail as an
    /// unreachable board does, until [`FakeBoard::heal_rulings`].
    pub fn fail_rulings_after(&self, count: usize) {
        self.state().rulings_before_failure = Some(count);
    }

    /// Makes [`Board::record_ruling`] work again.
    pub fn heal_rulings(&self) {
        self.state().rulings_before_failure = None;
    }

    /// Sets the board's clock, which stamps each ruling recorded from then on.
    pub fn set_clock(&self, at: SystemTime) {
        self.state().clock = Some(at);
    }

    /// Moves the board's clock on by `by`.
    pub fn advance_clock(&self, by: std::time::Duration) {
        let mut state = self.state();
        state.clock = Some(state.now() + by);
    }

    /// Sets the time a question's ruling last changed, as the forge's `updated_at` would say.
    pub fn set_ruled_at(&self, question: TicketId, at: SystemTime) {
        if let Some(issue) = self.state().issues.get_mut(&question) {
            issue.ruled_at = Some(at);
        }
    }

    /// Edits a question's ruling without changing what it says, as a person editing its comment
    /// would: its time becomes the clock's now.
    pub fn edit_ruling(&self, question: TicketId) {
        let mut state = self.state();
        let now = state.now();
        if let Some(issue) = state.issues.get_mut(&question)
            && issue.ruling.is_some()
        {
            issue.ruled_at = Some(now);
        }
    }

    /// Posts a ruling on a question as `author`, as that user would on the forge, in place of the
    /// board's own login: a ruling's marks count only from a trusted login. A question that is
    /// ruled already keeps its ruling.
    pub fn ruling_as(&self, question: TicketId, author: &str, record: &RulingRecord) {
        let mut state = self.state();
        let now = state.now();
        if let Some(issue) = state.issues.get_mut(&question)
            && issue.ruling.is_none()
        {
            issue.ruling = Some(record.text.as_str().to_owned());
            issue.ruled_by = Some(record.by.clone());
            issue.replan = record.replan.clone();
            issue.ruled_author = Some(Login::from(author));
            issue.ruled_at = Some(now);
            issue.closed = true;
        }
    }

    /// Records `record` on a question as the board's own login and leaves the question open, as a
    /// [`Board::record_ruling`] that died between its comment and its close leaves it: the ruling
    /// is listed, the question is still open and its ticket still waits. A question that is ruled
    /// already keeps its ruling.
    pub fn ruling_left_open(&self, question: TicketId, record: &RulingRecord) {
        let mut state = self.state();
        let (own, now) = (state.own(), state.now());
        if let Some(issue) = state.issues.get_mut(&question)
            && issue.ruling.is_none()
        {
            issue.ruling = Some(record.text.as_str().to_owned());
            issue.ruled_by = Some(record.by.clone());
            issue.replan = record.replan.clone();
            issue.ruled_author = Some(own);
            issue.ruled_at = Some(now);
        }
    }

    /// The comments on an issue, oldest first.
    pub fn comments(&self, issue: TicketId) -> Vec<String> {
        self.state()
            .issues
            .get(&issue)
            .map(|issue| issue.comments.iter().map(|c| c.body.clone()).collect())
            .unwrap_or_default()
    }

    /// The comments on an issue with the login that posted each, oldest first.
    pub fn comment_rows(&self, issue: TicketId) -> Vec<FakeComment> {
        self.state()
            .issues
            .get(&issue)
            .map(|issue| issue.comments.clone())
            .unwrap_or_default()
    }

    /// Posts a comment on an issue as `author`, as that user would on the forge. A comment the
    /// board posts itself ([`Board::comment`]) is by its own login.
    pub fn comment_as(&self, issue: TicketId, author: &str, body: &str) {
        let mut state = self.state();
        let now = state.now();
        if let Some(issue) = state.issues.get_mut(&issue) {
            issue.post(Login::from(author), body, now);
        }
    }

    /// Posts a signature comment on an epic as `author`, as that user would on the forge. A
    /// signature the board posts itself ([`Board::sign`]) is by its own login.
    pub fn sign_as(&self, epic: TicketId, author: &str, signature: &Signature) {
        if let Some(issue) = self.state().issues.get_mut(&epic) {
            let signed = (Login::from(author), signature.clone());
            issue.signatures.push(signed);
        }
    }

    /// Posts `instance`'s status report on an issue as `author`, as that user would on the
    /// forge by writing a comment under the instance's report marker. A report the board posts
    /// itself ([`Board::report`]) is by its own login.
    pub fn report_as(&self, issue: TicketId, author: &str, instance: &Instance, body: &str) {
        if let Some(issue) = self.state().issues.get_mut(&issue) {
            let place = issue.comments.len();
            let report = (
                Login::from(author),
                instance.clone(),
                body.to_owned(),
                place,
            );
            issue.reports.push(report);
        }
    }

    /// Sets the login the board posts as, [`OWN_LOGIN`] until then.
    pub fn set_own_login(&self, login: &str) {
        self.state().own_login = Some(Login::from(login));
    }

    /// Sets the logins the manifest lists for the board, as `[board] trusted_logins` does.
    pub fn set_trusted_logins(&self, logins: &[&str]) {
        self.state().trusted = logins.iter().copied().map(Login::from).collect();
    }

    /// The status comments on a task, one per instance.
    pub fn reports(&self, task: TicketId) -> Vec<(Instance, String)> {
        self.state()
            .issues
            .get(&task)
            .map(|issue| {
                let reports = issue.reports.iter();
                reports
                    .map(|(_, instance, body, _)| (instance.clone(), body.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Whether a question was raised as a door, and its ruling if there is one.
    pub fn question(&self, question: TicketId) -> Option<(bool, Option<String>)> {
        self.state()
            .issues
            .get(&question)
            .map(|issue| (issue.door, issue.ruling.clone()))
    }

    /// Who ruled a question, as its recorded ruling says; none while it is not ruled.
    pub fn ruled_by(&self, question: TicketId) -> Option<RulingBy> {
        self.state()
            .issues
            .get(&question)
            .and_then(|issue| issue.ruled_by.clone())
    }

    /// The re-plan a question's ruling asked for; none while it is not ruled or asked for none.
    pub fn replan_of(&self, question: TicketId) -> Option<Replan> {
        self.state()
            .issues
            .get(&question)
            .and_then(|issue| issue.replan.clone())
    }

    /// Whether an issue is closed, as recording a ruling closes a question.
    pub fn is_closed(&self, issue: TicketId) -> bool {
        self.state()
            .issues
            .get(&issue)
            .is_some_and(|issue| issue.closed)
    }

    /// How many times the port's method `method` was called (`epics`, `task`, ...); 0 for one never
    /// called. Only calls through [`Board`] count, not the methods that arrange a scene.
    pub fn calls(&self, method: &str) -> usize {
        self.calls.of(method)
    }

    /// Sets every count [`FakeBoard::calls`] reads to 0.
    pub fn reset_calls(&self) {
        self.calls.reset();
    }

    /// Every open epic, as [`Board::epics`] lists it, without counting a call.
    fn open_epics(&self) -> Vec<Epic> {
        self.epics_where(|issue| issue.epic && !issue.closed)
    }

    /// The epics whose issue `keep` accepts, with their tasks, without counting a call.
    fn epics_where(&self, keep: impl Fn(&Issue) -> bool) -> Vec<Epic> {
        let state = self.state();
        state
            .issues
            .values()
            .filter(|issue| keep(issue))
            .map(|epic| (epic, state.trusted()))
            .map(|(epic, trusted)| Epic {
                id: epic.ticket.id,
                title: epic.ticket.title.clone(),
                body: epic.ticket.body.clone(),
                tasks: state
                    .issues
                    .values()
                    .filter(|task| task.ticket.epic == Some(epic.ticket.id))
                    .map(|task| EpicTask {
                        number: task.ticket.id,
                        title: task.ticket.title.clone(),
                        body: task.ticket.body.clone(),
                        url: task.ticket.url.clone(),
                        state: task.ticket.state,
                        standing: task.standing(),
                        group: task.group.clone(),
                        kind: task.ticket.kind.clone(),
                        closed_at: task.closed.then_some(task.closed_at).flatten(),
                    })
                    .collect(),
                signature: epic
                    .signatures
                    .iter()
                    .rfind(|(author, _)| trusted.contains(author))
                    .map(|(_, signature)| signature.clone()),
                // The fake keeps no time on a comment.
                planned_at: None,
                challengers: epic_challengers(epic, &trusted),
                records: epic_records(epic, &trusted),
                plan_again: epic
                    .plan_again
                    .iter()
                    .rfind(|(author, _)| trusted.contains(author))
                    .map(|(_, mark)| mark.clone()),
            })
            .collect()
    }

    /// The issue types the repository defines, without counting a call.
    fn defined_types(&self) -> IssueTypes {
        let names = self.state().types.clone().unwrap_or_else(|| {
            DEFAULT_ISSUE_TYPES
                .iter()
                .map(|name| TicketType::from(*name))
                .collect()
        });
        IssueTypes {
            repo: REPO.to_owned(),
            names,
        }
    }

    /// Where an issue stands and when it closed, without counting a call.
    fn standing_of(&self, number: TicketId) -> StandingAt {
        let state = self.state();
        state.issues.get(&number).map_or(
            StandingAt {
                standing: Standing::Missing,
                closed_at: None,
            },
            |issue| StandingAt {
                standing: issue.standing(),
                closed_at: issue.closed.then_some(issue.closed_at).flatten(),
            },
        )
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The plan records on `epic` that one of `trusted` posted, in posting order, as a real board
/// reads them. The fake keeps no time on a comment.
fn epic_records(epic: &Issue, trusted: &[Login]) -> Vec<EpicRecord> {
    let mut records = Vec::new();
    for comment in &epic.comments {
        if trusted.contains(&comment.author)
            && let Some(read) = RecordComment::read(&comment.body)
        {
            read.file_into(&mut records, None);
        }
    }
    records
}

/// `escalation` as its mark reads back: each text trimmed, as an issue board writes it.
fn trimmed(escalation: &Escalation) -> Escalation {
    Escalation {
        reason: escalation.reason.as_str().trim().into(),
        recommended: escalation.recommended.as_str().trim().into(),
        ..escalation.clone()
    }
}

/// The escalation `issue` records: the first comment a trusted login posted, else none.
fn recorded_escalation(issue: &Issue, trusted: &[Login]) -> Option<Escalation> {
    issue
        .escalations
        .iter()
        .find(|(author, _)| trusted.contains(author))
        .map(|(_, escalation)| escalation.clone())
}

/// The challenger reports on `epic` that one of `trusted` posted, oldest first, as a real board
/// reads them among its comments: a plan record posted after a report voids it
/// ([`stale_challenges`]).
fn epic_challengers(epic: &Issue, trusted: &[Login]) -> Vec<Option<GraphHash>> {
    let mut challengers = Vec::new();
    let mut reports = epic
        .reports
        .iter()
        .filter(|(author, instance, _, _)| {
            instance.role.as_str() == CHALLENGER_ROLE && trusted.contains(author)
        })
        .peekable();
    for place in 0..=epic.comments.len() {
        while let Some((_, _, body, _)) = reports.next_if(|report| report.3 <= place) {
            challengers.push(report_graph(body));
        }
        let record = epic.comments.get(place).is_some_and(|comment| {
            trusted.contains(&comment.author)
                && matches!(
                    RecordComment::read(&comment.body),
                    Some(RecordComment::Record(_))
                )
        });
        if record {
            stale_challenges(&mut challengers);
        }
    }
    challengers
}

/// The line of a ruling's text that says what a re-plan is for, as the other boards read it.
const REPLAN_SCOPE_LABEL: &str = "Re-plan scope:";

/// What a ruling's text says a re-plan is for: its first `Re-plan scope:` line's words, trimmed;
/// none when it has no such line or the line says nothing.
fn scope_of(text: &str) -> Option<&str> {
    let scope = text
        .lines()
        .find_map(|line| line.trim().strip_prefix(REPLAN_SCOPE_LABEL))?
        .trim();
    (!scope.is_empty()).then_some(scope)
}

fn not_found(issue: TicketId) -> PortError {
    PortError::NotFound(format!("issue {issue}"))
}

impl State {
    /// The number after the highest one on the board.
    fn next_id(&self) -> TicketId {
        let highest = self.issues.keys().next_back().map_or(0, |id| id.get());
        TicketId::from(highest + 1)
    }

    /// What the board's clock reads.
    fn now(&self) -> SystemTime {
        self.clock
            .unwrap_or_else(|| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(CLOCK_START))
    }

    /// The login the board posts as.
    fn own(&self) -> Login {
        self.own_login
            .clone()
            .unwrap_or_else(|| Login::from(OWN_LOGIN))
    }

    /// The trusted logins: the board's own login, then each listed one that is not it.
    fn trusted(&self) -> Vec<Login> {
        let own = self.own();
        let listed: Vec<Login> = self
            .trusted
            .iter()
            .filter(|login| **login != own)
            .cloned()
            .collect();
        std::iter::once(own).chain(listed).collect()
    }

    fn issue_mut(&mut self, number: TicketId) -> Result<&mut Issue, PortError> {
        self.issues
            .get_mut(&number)
            .ok_or_else(|| not_found(number))
    }
}

impl Board for FakeBoard {
    fn epics(&self) -> Result<Vec<Epic>, PortError> {
        self.calls.record("epics");
        Ok(self.open_epics())
    }

    fn epic(&self, id: TicketId) -> Result<Epic, PortError> {
        self.calls.record("epic");
        self.open_epics()
            .into_iter()
            .find(|epic| epic.id == id)
            .ok_or_else(|| PortError::NotFound(format!("{id} is not an open epic")))
    }

    fn closed_epic(&self, id: TicketId) -> Result<Epic, PortError> {
        self.calls.record("closed_epic");
        self.epics_where(|issue| issue.epic && issue.closed)
            .into_iter()
            .find(|epic| epic.id == id)
            .ok_or_else(|| PortError::NotFound(format!("{id} is not a closed epic")))
    }

    fn issue_types(&self) -> Result<IssueTypes, PortError> {
        self.calls.record("issue_types");
        Ok(self.defined_types())
    }

    fn access(&self) -> Vec<AccessCheck> {
        self.calls.record("access");
        Vec::new()
    }

    fn file_task(&self, task: &NewTask) -> Result<TicketId, PortError> {
        self.calls.record("file_task");
        let types = self.defined_types();
        if !types.defines(&task.kind) {
            return Err(PortError::Rejected(format!(
                "{} has no issue type {}",
                types.repo, task.kind
            )));
        }
        // The id, the ticket and its group are set under one lock, so two calls at once
        // never share an id.
        let mut state = self.state();
        state.issue_mut(task.epic)?;
        let id = state.next_id();
        let mut issue = Issue::of(Ticket {
            id,
            epic: Some(task.epic),
            title: task.title.clone(),
            body: task.body.clone(),
            state: Some(task.state),
            url: link(id).into(),
            kind: Some(task.kind.clone()),
        });
        issue.group = task.group.clone();
        state.issues.insert(id, issue);
        Ok(id)
    }

    fn file_epic(&self, epic: &NewEpic) -> Result<TicketId, PortError> {
        self.calls.record("file_epic");
        // The id, the ticket and its epic mark are set under one lock: no other call takes
        // the id, and no reader sees the epic as a task.
        let mut state = self.state();
        let id = state.next_id();
        let mut issue = Issue::of(Ticket {
            id,
            epic: None,
            title: epic.title.clone(),
            body: epic.body.clone(),
            state: None,
            url: link(id).into(),
            kind: None,
        });
        issue.epic = true;
        state.issues.insert(id, issue);
        Ok(id)
    }

    fn replace_epic(&self, epic: TicketId, new: &NewEpic) -> Result<(), PortError> {
        self.calls.record("replace_epic");
        let mut state = self.state();
        let issue = state.issue_mut(epic)?;
        issue.ticket.title = new.title.clone();
        issue.ticket.body = new.body.clone();
        Ok(())
    }

    fn sign(&self, epic: TicketId, signature: &Signature) -> Result<(), PortError> {
        self.calls.record("sign");
        let mut state = self.state();
        let own = state.own();
        let signed = (own, signature.clone());
        state.issue_mut(epic)?.signatures.push(signed);
        Ok(())
    }

    fn drop_task(&self, task: TicketId) -> Result<(), PortError> {
        self.calls.record("drop_task");
        let mut state = self.state();
        let issue = state.issue_mut(task)?;
        if !issue.closed {
            issue.closed = true;
            issue.not_planned = true;
        }
        Ok(())
    }

    fn open_dependencies(&self, epic: TicketId) -> Result<Vec<TicketId>, PortError> {
        self.calls.record("open_dependencies");
        Ok(self.open_dependencies_of(epic))
    }

    fn close_epic(&self, epic: TicketId) -> Result<(), PortError> {
        self.calls.record("close_epic");
        let open = self.open_dependencies_of(epic);
        let mut state = self.state();
        let issue = state.issue_mut(epic)?;
        if !issue.epic {
            return Err(PortError::Rejected(format!("{epic} is not an epic")));
        }
        if !issue.closed && !open.is_empty() {
            return Err(PortError::Rejected(format!(
                "{epic} still has open dependencies"
            )));
        }
        // A closed one keeps how it was closed: `not_planned` is not touched.
        issue.closed = true;
        Ok(())
    }

    fn standing(&self, number: TicketId) -> Result<Standing, PortError> {
        self.calls.record("standing");
        Ok(self.standing_of(number).standing)
    }

    fn standing_at(&self, number: TicketId) -> Result<StandingAt, PortError> {
        self.calls.record("standing_at");
        Ok(self.standing_of(number))
    }

    /// The time a test set with [`FakeBoard::set_opened_at`]; none when it set none or the
    /// issue is not there.
    fn opened_at(&self, number: TicketId) -> Result<Option<SystemTime>, PortError> {
        self.calls.record("opened_at");
        Ok(self
            .state()
            .issues
            .get(&number)
            .and_then(|issue| issue.opened_at))
    }

    fn ready(&self) -> Result<Vec<Ticket>, PortError> {
        self.calls.record("ready");
        let ready = self
            .state()
            .issues
            .values()
            .filter(|issue| issue.ticket.state == Some(TicketState::Ready))
            .map(|issue| issue.ticket.clone())
            .collect();
        Ok(ready)
    }

    /// The open issues in the state `blocked`, in number order.
    fn blocked(&self) -> Result<Vec<Ticket>, PortError> {
        self.calls.record("blocked");
        let blocked = self
            .state()
            .issues
            .values()
            .filter(|issue| !issue.closed && issue.ticket.state == Some(TicketState::Blocked))
            .map(|issue| issue.ticket.clone())
            .collect();
        Ok(blocked)
    }

    /// The open tasks not in `done`, in number order: every ticket added that is no epic and no
    /// question, whatever its state, each with its `priority/<n>` label and the time it opened.
    fn open_tickets(&self) -> Result<Vec<OpenTicket>, PortError> {
        self.calls.record("open_tickets");
        let open = self
            .state()
            .issues
            .values()
            .filter(|issue| !issue.epic && !issue.question && !issue.closed)
            .filter(|issue| issue.ticket.state != Some(TicketState::Done))
            .map(|issue| OpenTicket {
                ticket: issue.ticket.clone(),
                priority: Priority::from_labels(issue.labels.iter().map(String::as_str)),
                opened_at: issue.opened_at,
            })
            .collect();
        Ok(open)
    }

    fn task(&self, number: TicketId) -> Result<Ticket, PortError> {
        self.calls.record("task");
        self.state()
            .issues
            .get(&number)
            .map(|issue| issue.ticket.clone())
            .ok_or_else(|| not_found(number))
    }

    fn claim(&self, task: TicketId, instance: &Instance) -> Result<ClaimOutcome, PortError> {
        self.calls.record("claim");
        let mut state = self.state();
        let issue = state.issue_mut(task)?;
        if let Some(claim) = &issue.claim {
            if claim.instance == *instance {
                return Ok(ClaimOutcome::AlreadyHeld);
            }
            return Err(PortError::Conflict(format!(
                "{task} is held by {}",
                claim.instance
            )));
        }
        if issue.ticket.state != Some(TicketState::Ready) {
            return Err(PortError::Rejected(format!("{task} is not ready")));
        }
        let claim = ClaimRecord {
            task,
            instance: instance.clone(),
            heartbeat: SystemTime::now(),
        };
        issue.claim = Some(claim);
        issue.ticket.state = Some(TicketState::Claimed);
        Ok(ClaimOutcome::Claimed)
    }

    fn heartbeat(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        self.calls.record("heartbeat");
        let mut state = self.state();
        let issue = state.issue_mut(task)?;
        let claim = issue
            .claim
            .as_mut()
            .filter(|claim| claim.instance == *instance)
            .ok_or_else(|| PortError::Conflict(format!("{instance} holds no claim on {task}")))?;
        claim.heartbeat = SystemTime::now();
        Ok(())
    }

    fn claims(&self) -> Result<Vec<ClaimRecord>, PortError> {
        self.calls.record("claims");
        let claims = self
            .state()
            .issues
            .values()
            .filter_map(|issue| issue.claim.clone())
            .collect();
        Ok(claims)
    }

    fn release(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        self.calls.record("release");
        let mut state = self.state();
        let own = state.own();
        let issue = state.issue_mut(task)?;
        if !issue
            .claim
            .as_ref()
            .is_some_and(|claim| claim.instance == *instance)
        {
            return Ok(());
        }
        issue.claim = None;
        if !matches!(
            issue.ticket.state,
            Some(TicketState::Question | TicketState::Done)
        ) {
            issue.ticket.state = Some(TicketState::Ready);
        }
        let at = humantime::format_rfc3339_seconds(SystemTime::now());
        issue.comments.push(FakeComment {
            author: own,
            body: format!("released from {instance} at {at}"),
        });
        Ok(())
    }

    fn set_state(&self, task: TicketId, label: TicketState) -> Result<(), PortError> {
        self.calls.record("set_state");
        let mut state = self.state();
        let issue = state.issue_mut(task)?;
        issue.ticket.state = Some(label);
        // Done closes the issue too, as completed.
        if label == TicketState::Done && !issue.closed {
            issue.closed = true;
            issue.not_planned = false;
        }
        Ok(())
    }

    fn comment(&self, issue: TicketId, body: &str) -> Result<(), PortError> {
        self.calls.record("comment");
        let mut state = self.state();
        let (author, now) = (state.own(), state.now());
        state.issue_mut(issue)?.post(author, body, now);
        Ok(())
    }

    fn opened_by(&self, number: TicketId) -> Result<Option<Login>, PortError> {
        self.calls.record("opened_by");
        Ok(self
            .state()
            .issues
            .get(&number)
            .and_then(|issue| issue.opened_by.clone()))
    }

    fn trusted_logins(&self) -> Result<Vec<Login>, PortError> {
        self.calls.record("trusted_logins");
        Ok(self.state().trusted())
    }

    fn report(&self, task: TicketId, instance: &Instance, body: &str) -> Result<(), PortError> {
        self.calls.record("report");
        let mut state = self.state();
        let (own, trusted) = (state.own(), state.trusted());
        let issue = state.issue_mut(task)?;
        let existing = issue
            .reports
            .iter_mut()
            .find(|(author, reporter, _, _)| reporter == instance && trusted.contains(author));
        match existing {
            Some((_, _, report, _)) => *report = body.to_owned(),
            None => {
                let place = issue.comments.len();
                issue
                    .reports
                    .push((own, instance.clone(), body.to_owned(), place));
            }
        }
        Ok(())
    }

    fn questions(&self) -> Result<Vec<Ticket>, PortError> {
        self.calls.record("questions");
        let questions = self
            .state()
            .issues
            .values()
            .filter(|issue| issue.question && !issue.closed)
            .map(|issue| issue.ticket.clone())
            .collect();
        Ok(questions)
    }

    fn open_doors(&self) -> Result<Vec<TicketId>, PortError> {
        self.calls.record("open_doors");
        let mut doors: Vec<TicketId> = self
            .state()
            .issues
            .iter()
            .filter(|(_, issue)| issue.question && issue.door && !issue.closed)
            .map(|(id, _)| *id)
            .collect();
        doors.sort();
        Ok(doors)
    }

    fn is_door(&self, question: TicketId) -> Result<bool, PortError> {
        self.calls.record("is_door");
        let state = self.state();
        let issue = state
            .issues
            .get(&question)
            .ok_or_else(|| not_found(question))?;
        Ok(issue.question && issue.door)
    }

    fn questions_on(&self, task: TicketId) -> Result<Vec<RaisedQuestion>, PortError> {
        Ok(self.questions_on_each(&[task])?.pop().unwrap_or_default())
    }

    /// One read, whatever the number of `tasks`, as the boards that list every question make it.
    fn questions_on_each(&self, tasks: &[TicketId]) -> Result<Vec<Vec<RaisedQuestion>>, PortError> {
        self.calls.record("questions_on");
        let mut state = self.state();
        state.question_reads += 1;
        if state.question_reads_fail {
            return Err(PortError::Unavailable("the board is down".to_owned()));
        }
        let on = |task: TicketId| {
            state
                .issues
                .values()
                .filter(|issue| issue.question)
                .filter(|issue| NewQuestion::raised_on(issue.ticket.body.as_str()) == Some(task))
                .map(|issue| (issue.ticket.clone(), issue.ruling.clone()))
                .collect()
        };
        Ok(tasks.iter().copied().map(on).collect())
    }

    fn open_question(&self, question: &NewQuestion) -> Result<TicketId, PortError> {
        self.calls.record("open_question");
        let mut state = self.state();
        state.issue_mut(question.on)?;
        let highest = state
            .issues
            .keys()
            .next_back()
            .map_or(0, |number| number.get());
        let number = TicketId::from(highest + 1);
        let ticket = Ticket {
            id: number,
            epic: None,
            title: question.title().into(),
            body: question.body().into(),
            state: Some(TicketState::Question),
            url: link(number).into(),
            kind: None,
        };
        let issue = Issue {
            door: question.door,
            question: true,
            opened_by: Some(state.own()),
            ..Issue::of(ticket)
        };
        state.issues.insert(number, issue);
        Ok(number)
    }

    fn record_ruling(
        &self,
        question: TicketId,
        record: &RulingRecord,
    ) -> Result<Option<TicketId>, PortError> {
        let ruling = record.text.as_str();
        self.calls.record("record_ruling");
        let mut state = self.state();
        match state.rulings_before_failure {
            Some(0) => return Err(PortError::Unavailable("the board is down".to_owned())),
            Some(left) => state.rulings_before_failure = Some(left - 1),
            None => {}
        }
        let (own, now) = (state.own(), state.now());
        let issue = state.issue_mut(question)?;
        match &issue.ruling {
            Some(existing) if existing != ruling => {
                let different_ruling_error =
                    PortError::Conflict(format!("{question} already has a different ruling"));
                return Err(different_ruling_error);
            }
            Some(_) => {}
            None => {
                issue.ruling = Some(ruling.to_owned());
                issue.ruled_by = Some(record.by.clone());
                issue.replan = record.replan.clone();
                issue.ruled_author = Some(own);
                issue.ruled_at = Some(now);
            }
        }
        // A question whose ruling is there but which is still open, as a write that died
        // between its comment and its close leaves it, is closed now, as the forge boards do.
        issue.closed = true;
        let Some(task) = NewQuestion::raised_on(issue.ticket.body.as_str()) else {
            return Ok(None);
        };
        let waiting = state.issue_mut(task)?;
        if waiting.ticket.state != Some(TicketState::Question) {
            return Ok(None);
        }
        waiting.ticket.state = Some(TicketState::Ready);
        waiting.claim = None;
        Ok(Some(task))
    }

    /// The ruled questions in number order, each ruling kept as recorded, its time the clock's
    /// when it was recorded or edited (or what a test set). A ruling's `by` and re-plan count only
    /// when a trusted login posted it; any other's reads as the Engineer's. A re-plan is read back
    /// as the other boards read it: a Bookkeeper's, its epic from the record and its scope from
    /// the text's `Re-plan scope:` line, and none when that line is missing or empty. A ruling the
    /// fake holds with no time stays listed whatever `since` is.
    fn rulings(&self, since: Option<SystemTime>) -> Result<Vec<RuledQuestion>, PortError> {
        self.calls.record("rulings");
        let state = self.state();
        let trusted = state.trusted();
        let ruled = state
            .issues
            .values()
            .filter(|issue| issue.question)
            .filter(|issue| match (since, issue.ruled_at) {
                (Some(since), Some(at)) => at > since,
                _ => true,
            })
            .filter_map(|issue| {
                let text = issue.ruling.as_ref()?;
                let counts = issue
                    .ruled_author
                    .as_ref()
                    .is_some_and(|author| trusted.contains(author));
                let (by, replan) = match &issue.ruled_by {
                    Some(by @ RulingBy::Bookkeeper(_)) if counts => {
                        let replan = issue.replan.as_ref().and_then(|replan| {
                            let scope = scope_of(text)?;
                            Some(Replan {
                                epic: replan.epic,
                                scope: ScopeLine::from(scope),
                            })
                        });
                        (by.clone(), replan)
                    }
                    _ => (RulingBy::Engineer, None),
                };
                Some(RuledQuestion {
                    question: issue.ticket.id,
                    raised_on: NewQuestion::raised_on(issue.ticket.body.as_str()),
                    asked: NewQuestion::text_of(&issue.ticket).into(),
                    ruling: RulingRecord {
                        text: RulingText::from(text.as_str()),
                        by,
                        replan,
                    },
                    at: issue.ruled_at,
                })
            })
            .collect();
        Ok(ruled)
    }

    /// The escalation's comment by the board's own login, unless a trusted login already posted
    /// the same one, then the label `escalated`, unless it is on.
    fn escalate(&self, question: TicketId, escalation: &Escalation) -> Result<(), PortError> {
        self.calls.record("escalate");
        let mut state = self.state();
        let (own, trusted) = (state.own(), state.trusted());
        let issue = state.issue_mut(question)?;
        if escalation.breaks_a_line() {
            let broken_line_error = PortError::Rejected(format!(
                "the escalation of {question} has a line break in who escalated it, why or the \
                 recommended answer; each is one line"
            ));
            return Err(broken_line_error);
        }
        let escalation = trimmed(escalation);
        match recorded_escalation(issue, &trusted) {
            None => issue.escalations.push((own, escalation)),
            Some(existing) if existing == escalation => {}
            Some(_) => {
                return Err(PortError::Conflict(format!(
                    "{question} is already escalated with a different escalation"
                )));
            }
        }
        if !issue.labels.iter().any(|label| label == ESCALATED_LABEL) {
            issue.labels.push(ESCALATED_LABEL.to_owned());
        }
        Ok(())
    }

    /// The issues labelled `escalated`, open and closed, in number order, each escalation read
    /// from a trusted login alone.
    fn escalations(&self) -> Result<Vec<Escalated>, PortError> {
        self.calls.record("escalations");
        let state = self.state();
        let trusted = state.trusted();
        let escalated = state
            .issues
            .values()
            .filter(|issue| issue.labels.iter().any(|label| label == ESCALATED_LABEL))
            .map(|issue| Escalated {
                question: issue.ticket.id,
                escalation: recorded_escalation(issue, &trusted)
                    .unwrap_or_else(Escalation::not_recorded),
                open: !issue.closed,
            })
            .collect();
        Ok(escalated)
    }

    /// The open questions without the label `escalated` that record an escalation from a
    /// trusted login, in number order.
    fn unlabelled_escalations(&self) -> Result<Vec<(TicketId, Escalation)>, PortError> {
        self.calls.record("unlabelled_escalations");
        let state = self.state();
        let trusted = state.trusted();
        let found = state
            .issues
            .values()
            .filter(|issue| {
                issue.question
                    && !issue.closed
                    && !issue.labels.iter().any(|label| label == ESCALATED_LABEL)
            })
            .filter_map(|issue| Some((issue.ticket.id, recorded_escalation(issue, &trusted)?)))
            .collect();
        Ok(found)
    }
}

#[cfg(test)]
mod tests;
