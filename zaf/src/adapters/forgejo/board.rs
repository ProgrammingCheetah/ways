//! The board on Forgejo: board kind `forgejo-issues`.
//!
//! Tickets are the issues of one repository, read and written over the REST API through
//! [`ForgejoApi`]. Forgejo has no sub-issues and no issue types, so an epic holds its tasks
//! as issue dependencies (the epic depends on each task, the Engineer's ruling of
//! 2026-11-12), and a ticket's type and a task's state are exclusive scoped labels (see
//! [`super::labels`]). Comments, claims, questions, rulings, signatures and the kind labels
//! are the GitHub issues board's, read and written by the same shared code.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use serde_json::json;

use super::access::{self, Write};
use super::api::{ForgejoApi, Method};
use super::labels::{self, LabelSpec, RepoLabels};
use super::rows::{CommentRow, IssueRow, LabelRow};
use crate::adapters::issues::{
    DOOR_LABEL, EPIC_LABEL, ESCALATED_LABEL, QUESTION_LABEL, TASK_LABEL, TrustedLogins, can_wait,
    group, keeps_state_on_release, waits_on_ruling,
};
use crate::adapters::notes::{
    EpicNotes, LeaseNote, RULING_MARKER, SIGNATURE_TEXT, escalation_of, escalation_to_write,
    existing_report, held_by, live_claim, marked, recorded_escalation, recorded_ruling,
    recorded_ruling_record, release_line, report_marker, ruling_comment, signature_marker,
    trusted_ruling, unmarked,
};
use crate::domain::schedule::Priority;
use crate::domain::{
    ClosedEpic, Epic, EpicTask, Escalated, Escalation, Instance, NewEpic, NewTask, OpenTicket,
    ReleaseVersion, RuledQuestion, RulingRecord, Signature, Standing, StandingAt, Ticket, TicketId,
    TicketState,
};
use crate::ports::{
    AccessCheck, Board, ClaimOutcome, ClaimRecord, IssueTypes, Login, NewQuestion, PortError,
    RaisedQuestion,
};

/// A board kept as the issues of one Forgejo repository.
///
/// A task is an issue labelled `task`, its epic the issue labelled `epic` that depends on it;
/// its state is one `state/<state>` label. A claim is the `claimed` state plus a
/// `claimed by …` comment; a heartbeat is a new `heartbeat …` comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgejoBoard {
    api: ForgejoApi,
    trusted: TrustedLogins,
}

impl From<ForgejoApi> for ForgejoBoard {
    fn from(api: ForgejoApi) -> Self {
        Self {
            api,
            trusted: TrustedLogins::default(),
        }
    }
}

impl ForgejoBoard {
    /// The board trusting the zaf comments of `logins` (the manifest's list); with none, only
    /// the login the token posts as.
    pub fn trusting(mut self, logins: Vec<Login>) -> Self {
        self.trusted = TrustedLogins::listed(logins);
        self
    }

    fn issue(&self, number: TicketId) -> Result<IssueRow, PortError> {
        self.api.get(&format!("issues/{}", number.get()))
    }

    /// An issue's comments, oldest first.
    pub(super) fn comments(&self, number: TicketId) -> Result<Vec<CommentRow>, PortError> {
        let mut comments: Vec<CommentRow> =
            self.api.get(&format!("issues/{}/comments", number.get()))?;
        comments.sort_by_key(|comment| comment.id);
        Ok(comments)
    }

    /// The issues, open (`state = "open"`) or all (`"all"`), carrying every label in `labels`,
    /// in number order. Forgejo filters by label name and drops a name the repository lacks,
    /// so each row is checked for the labels again here.
    fn issues(&self, labels: &[&str], state: &str) -> Result<Vec<IssueRow>, PortError> {
        let names = labels
            .iter()
            .map(|label| super::api::query_value(label))
            .collect::<Vec<_>>()
            .join(",");
        let mut rows: Vec<IssueRow> = self
            .api
            .list(&format!("issues?state={state}&type=issues&labels={names}"))?;
        rows.retain(|row| !row.is_pull() && labels.iter().all(|label| row.has_label(label)));
        rows.sort_by_key(|row| row.number);
        Ok(rows)
    }

    /// The comments of each of `issues`, each oldest first, read together, in the order asked.
    fn comments_of(&self, issues: &[TicketId]) -> Result<Vec<Vec<CommentRow>>, PortError> {
        let endpoints: Vec<String> = issues
            .iter()
            .map(|issue| format!("issues/{}/comments", issue.get()))
            .collect();
        let mut all: Vec<Vec<CommentRow>> = self.api.get_all(&endpoints)?;
        for comments in &mut all {
            comments.sort_by_key(|comment| comment.id);
        }
        Ok(all)
    }

    /// The epic a task is filed under: the oldest issue labelled `epic` that depends on it.
    fn epic_of(&self, number: u64) -> Result<Option<TicketId>, PortError> {
        let blocked: Vec<IssueRow> = self.api.list(&format!("issues/{number}/blocks"))?;
        Ok(oldest_epic(&blocked))
    }

    /// The epic of each of `rows`, read together, in the order asked.
    fn epics_of(&self, rows: &[IssueRow]) -> Result<Vec<Option<TicketId>>, PortError> {
        let endpoints: Vec<String> = rows
            .iter()
            .map(|row| format!("issues/{}/blocks", row.number))
            .collect();
        let blocked: Vec<Vec<IssueRow>> = self.api.list_all(&endpoints)?;
        Ok(blocked.iter().map(|rows| oldest_epic(rows)).collect())
    }

    /// The ticket `row` reads as, in `state`, with its epic.
    fn ticket(&self, row: &IssueRow, state: Option<TicketState>) -> Result<Ticket, PortError> {
        Ok(ticket_of(row, state, self.epic_of(row.number)?))
    }

    /// The tickets of `rows`, each in the state `state` gives it, their epics read together.
    fn tickets_with(
        &self,
        rows: &[IssueRow],
        state: impl Fn(&IssueRow) -> Option<TicketState>,
    ) -> Result<Vec<Ticket>, PortError> {
        let epics = self.epics_of(rows)?;
        Ok(rows
            .iter()
            .zip(epics)
            .map(|(row, epic)| ticket_of(row, state(row), epic))
            .collect())
    }

    /// The open issues labelled `task` and `state/<state>`, in number order, each read in that
    /// state with its epic.
    fn open_tasks_in(&self, state: TicketState) -> Result<Vec<Ticket>, PortError> {
        let label = labels::state_label(state);
        let rows = self.issues(&[TASK_LABEL, &label], "open")?;
        self.tickets_with(&rows, |_| Some(state))
    }

    /// The tickets of `rows`, each in the first state its labels hold.
    fn tickets(&self, rows: &[IssueRow]) -> Result<Vec<Ticket>, PortError> {
        self.tickets_with(rows, |row| states(row).first().copied())
    }

    fn post_comment(&self, number: TicketId, body: &str) -> Result<(), PortError> {
        let endpoint = format!("issues/{}/comments", number.get());
        self.api
            .send::<serde_json::Value>(Method::Post, &endpoint, Some(&json!({ "body": body })))
            .map(drop)
    }

    /// Adds the state `add` and drops every state in `remove` on the issue read as `row`; a
    /// change that would leave it as it is makes no call. Forgejo drops the old state itself
    /// when the new one goes on, being exclusive; whatever state is still on it then (a label
    /// made by hand, not exclusive) is dropped one by one.
    fn change(
        &self,
        row: &IssueRow,
        add: Option<TicketState>,
        remove: &[TicketState],
    ) -> Result<(), PortError> {
        let present = states(row);
        let mut on: Vec<LabelRow> = row.labels.clone();
        if let Some(state) = add.filter(|state| !present.contains(state)) {
            let mut repo = RepoLabels::read(&self.api)?;
            let id = repo.ensure(&self.api, &LabelSpec::state(state))?;
            let endpoint = format!("issues/{}/labels", row.number);
            on = self
                .api
                .send(Method::Post, &endpoint, Some(&json!({ "labels": [id] })))?;
        }
        for label in &on {
            let Some(state) = labels::states([label.name.as_str()]).first().copied() else {
                continue;
            };
            if remove.contains(&state) && Some(state) != add {
                let endpoint = format!("issues/{}/labels/{}", row.number, label.id);
                self.api.send::<()>(Method::Delete, &endpoint, None)?;
            }
        }
        Ok(())
    }

    /// Returns the task a ruled question was raised on to `ready`, when it still waits:
    /// carries `question` and is not `done`. Returns the task it changed.
    fn return_waiting_task(&self, question: &IssueRow) -> Result<Option<TicketId>, PortError> {
        let Some(task) = NewQuestion::raised_on(&question.body) else {
            return Ok(None);
        };
        let row = self.issue(task)?;
        if !waits_on_ruling(row.has_label(EPIC_LABEL), row.is_open(), &states(&row)) {
            return Ok(None);
        }
        self.change(&row, Some(TicketState::Ready), &[TicketState::Question])?;
        Ok(Some(task))
    }

    /// The epic `row` reads as, with its comments and the tasks it depends on.
    fn epic_from(&self, row: &IssueRow) -> Result<Epic, PortError> {
        let mut epics = self.epics_from(std::slice::from_ref(row))?;
        epics
            .pop()
            .ok_or_else(|| PortError::Backend(format!("#{} was read as no epic", row.number)))
    }

    /// The epic each of `rows` reads as. Every epic's comments and dependencies are independent
    /// reads, so all of them run together.
    fn epics_from(&self, rows: &[IssueRow]) -> Result<Vec<Epic>, PortError> {
        let ids: Vec<TicketId> = rows.iter().map(|row| TicketId::from(row.number)).collect();
        let endpoints: Vec<String> = rows
            .iter()
            .map(|row| format!("issues/{}/dependencies", row.number))
            .collect();
        let (comments, dependencies) = std::thread::scope(|scope| {
            let dependencies = scope.spawn(|| self.api.list_all::<IssueRow, _>(&endpoints));
            let comments = self.comments_of(&ids);
            let dependencies = dependencies
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            (comments, dependencies)
        });
        let (comments, dependencies) = (comments?, dependencies?);
        rows.iter()
            .zip(comments)
            .zip(dependencies)
            .map(|((row, comments), mut tasks)| {
                let notes = EpicNotes::read(
                    comments.iter().map(|comment| {
                        (
                            comment.body.as_str(),
                            comment.posted(),
                            comment.author.as_ref(),
                        )
                    }),
                    || self.trusted_logins(),
                )?;
                tasks.retain(|task| !task.is_pull() && task.has_label(TASK_LABEL));
                tasks.sort_by_key(|task| task.number);
                tasks.dedup_by_key(|task| task.number);
                Ok(Epic {
                    id: TicketId::from(row.number),
                    title: row.title.clone().into(),
                    body: row.body.clone().into(),
                    tasks: tasks.iter().map(epic_task).collect(),
                    signature: notes.signature,
                    planned_at: notes.planned_at,
                    challengers: notes.challengers,
                    records: notes.records,
                    plan_again: notes.plan_again,
                })
            })
            .collect()
    }
}

/// The oldest of `blocked` labelled `epic`.
fn oldest_epic(blocked: &[IssueRow]) -> Option<TicketId> {
    blocked
        .iter()
        .filter(|row| row.has_label(EPIC_LABEL))
        .map(|row| row.number)
        .min()
        .map(TicketId::from)
}

/// The ticket `row` reads as, in `state`, filed under `epic`.
fn ticket_of(row: &IssueRow, state: Option<TicketState>, epic: Option<TicketId>) -> Ticket {
    Ticket {
        id: TicketId::from(row.number),
        epic,
        title: row.title.clone().into(),
        body: row.body.clone().into(),
        state,
        url: row.html_url.clone().into(),
        kind: labels::kind(row.label_names()),
    }
}

/// The states `row`'s labels hold.
fn states(row: &IssueRow) -> Vec<TicketState> {
    labels::states(row.label_names())
}

/// Where an issue stands from its labels and whether it is open (see [`Standing::of_issue`]).
fn standing(row: &IssueRow, states: &[TicketState]) -> Standing {
    Standing::of_issue(
        row.is_open(),
        labels::dropped(row.label_names()),
        states.contains(&TicketState::Done),
    )
}

/// A task as its epic lists it.
fn epic_task(row: &IssueRow) -> EpicTask {
    let states = states(row);
    EpicTask {
        number: TicketId::from(row.number),
        title: row.title.clone().into(),
        body: row.body.clone().into(),
        url: row.html_url.clone().into(),
        state: states.first().copied(),
        standing: standing(row, &states),
        group: group(row.label_names()).map(Into::into),
        kind: labels::kind(row.label_names()),
        closed_at: row.closed(),
    }
}

impl Board for ForgejoBoard {
    /// The open issues labelled `epic`, each read with its comments and its dependencies: the
    /// tasks, open and closed, in number order.
    fn epics(&self) -> Result<Vec<Epic>, PortError> {
        let rows = self.issues(&[EPIC_LABEL], "open")?;
        self.epics_from(&rows)
    }

    /// One issue read: not there, a pull request, closed or not labelled `epic` is no open epic.
    fn epic(&self, id: TicketId) -> Result<Epic, PortError> {
        let not_open_epic = || PortError::NotFound(format!("{id} is not an open epic"));
        let row = match self.issue(id) {
            Ok(row) => row,
            Err(PortError::NotFound(_)) => return Err(not_open_epic()),
            Err(error) => return Err(error),
        };
        if row.is_pull() || !row.is_open() || !row.has_label(EPIC_LABEL) {
            return Err(not_open_epic());
        }
        self.epic_from(&row)
    }

    /// One issue read: not there, a pull request, open or not labelled `epic` is no closed epic.
    fn closed_epic(&self, id: TicketId) -> Result<Epic, PortError> {
        let not_closed_epic = || PortError::NotFound(format!("{id} is not a closed epic"));
        let row = match self.issue(id) {
            Ok(row) => row,
            Err(PortError::NotFound(_)) => return Err(not_closed_epic()),
            Err(error) => return Err(error),
        };
        if row.is_pull() || row.is_open() || !row.has_label(EPIC_LABEL) {
            return Err(not_closed_epic());
        }
        self.epic_from(&row)
    }

    /// The closed issues labelled `epic` whose body names one of `versions`: one list read, no
    /// comment and no dependency.
    fn closed_epics(&self, versions: &[ReleaseVersion]) -> Result<Vec<ClosedEpic>, PortError> {
        let rows = self.issues(&[EPIC_LABEL], "closed")?;
        Ok(rows
            .iter()
            .filter(|row| !row.is_open())
            .filter_map(|row| {
                ClosedEpic::of(TicketId::from(row.number), &row.title, &row.body, versions)
            })
            .collect())
    }

    /// One comment on the epic: the signature's marker over a line a person reads.
    fn sign(&self, epic: TicketId, signature: &Signature) -> Result<(), PortError> {
        let body = marked(&signature_marker(signature), SIGNATURE_TEXT);
        self.comment(epic, &body)
    }

    /// The `type/<Type>` labels of the repository, and `Task`.
    fn issue_types(&self) -> Result<IssueTypes, PortError> {
        Ok(IssueTypes {
            repo: self.api.repo().to_string(),
            names: RepoLabels::read(&self.api)?.types(),
        })
    }

    /// Opens the issue with the labels `task`, `state/<state>`, `type/<Type>` and
    /// `group:<name>` (each created when the repository lacks it), then makes the epic depend
    /// on it. When the epic cannot be made to depend on it the issue is closed and the call
    /// fails, so filing again opens no second task beside an orphan.
    fn file_task(&self, task: &NewTask) -> Result<TicketId, PortError> {
        let mut repo = RepoLabels::read(&self.api)?;
        let mut specs = vec![
            LabelSpec::task(),
            LabelSpec::state(task.state),
            LabelSpec::of_type(&task.kind),
        ];
        specs.extend(task.group.as_ref().map(LabelSpec::group));
        let ids = specs
            .iter()
            .map(|spec| repo.ensure(&self.api, spec))
            .collect::<Result<Vec<u64>, PortError>>()?;
        let body = json!({
            "title": task.title.as_str(),
            "body": task.body.as_str(),
            "labels": ids,
        });
        let opened: IssueRow = self.api.send(Method::Post, "issues", Some(&body))?;
        let (owner, name) = self.api.owner_and_name()?;
        let dependency = json!({ "owner": owner, "repo": name, "index": opened.number });
        let endpoint = format!("issues/{}/dependencies", task.epic.get());
        let linked = self
            .api
            .send::<serde_json::Value>(Method::Post, &endpoint, Some(&dependency));
        if let Err(error) = linked {
            // No epic depends on the issue, so a retry would not find it and would file it
            // again: it is closed, and named when even that fails.
            let closed = self.api.send::<serde_json::Value>(
                Method::Patch,
                &format!("issues/{}", opened.number),
                Some(&json!({ "state": "closed" })),
            );
            return Err(match closed {
                Ok(_) => error,
                Err(_) => PortError::Backend(format!(
                    "{error}; #{} is left open under no epic: close it before filing again",
                    opened.number
                )),
            });
        }
        Ok(TicketId::from(opened.number))
    }

    /// Opens the issue with the label `epic` (created when the repository lacks it), the title
    /// and the body as given: open, with no state and no tasks.
    fn file_epic(&self, epic: &NewEpic) -> Result<TicketId, PortError> {
        let mut repo = RepoLabels::read(&self.api)?;
        let id = repo.ensure(&self.api, &LabelSpec::epic())?;
        let body = json!({
            "title": epic.title.as_str(),
            "body": epic.body.as_str(),
            "labels": [id],
        });
        let opened: IssueRow = self.api.send(Method::Post, "issues", Some(&body))?;
        Ok(TicketId::from(opened.number))
    }

    /// One `PATCH` of the issue with the new title and body.
    fn replace_epic(&self, epic: TicketId, new: &NewEpic) -> Result<(), PortError> {
        let body = json!({
            "title": new.title.as_str(),
            "body": new.body.as_str(),
        });
        self.api
            .send::<serde_json::Value>(
                Method::Patch,
                &format!("issues/{}", epic.get()),
                Some(&body),
            )
            .map(|_| ())
    }

    /// One issue read: one that is not there, or is a pull request, is missing; else `done` by
    /// its label, closed as not planned by its `not planned` or `duplicate` label, closed, or
    /// open.
    fn standing(&self, number: TicketId) -> Result<Standing, PortError> {
        self.standing_at(number).map(|at| at.standing)
    }

    /// One issue read: [`Board::standing`]'s answer, and its `closed_at` once it is closed.
    fn standing_at(&self, number: TicketId) -> Result<StandingAt, PortError> {
        let missing = StandingAt {
            standing: Standing::Missing,
            closed_at: None,
        };
        let row = match self.issue(number) {
            Ok(row) => row,
            Err(PortError::NotFound(_)) => return Ok(missing),
            Err(error) => return Err(error),
        };
        if row.is_pull() {
            return Ok(missing);
        }
        Ok(StandingAt {
            standing: standing(&row, &states(&row)),
            closed_at: row.closed(),
        })
    }

    /// One issue read: its `created_at`, whether it is open or closed; none for an issue that is
    /// not there, a pull request, or a row with no readable time.
    fn opened_at(&self, number: TicketId) -> Result<Option<SystemTime>, PortError> {
        match self.issue(number) {
            Ok(row) if row.is_pull() => Ok(None),
            Ok(row) => Ok(row.opened()),
            Err(PortError::NotFound(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// One issue read: its `user`; none for an issue that is not there or whose account was
    /// deleted.
    fn opened_by(&self, number: TicketId) -> Result<Option<Login>, PortError> {
        match self.issue(number) {
            Ok(row) => Ok(row.author),
            Err(PortError::NotFound(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn ready(&self) -> Result<Vec<Ticket>, PortError> {
        self.open_tasks_in(TicketState::Ready)
    }

    /// One list, as `ready` reads it: the open tasks labelled `state/blocked`, with their bodies.
    fn blocked(&self) -> Result<Vec<Ticket>, PortError> {
        self.open_tasks_in(TicketState::Blocked)
    }

    /// One list, as `ready` reads it: every open issue labelled `task`, less those labelled
    /// `state/done`, each in the first state its labels hold, with its body and its epic.
    /// One list of the open issues labelled `task`, then each one's epic, as `ready` reads it;
    /// each with its `priority/<n>` label and the time it opened, from the same list.
    fn open_tickets(&self) -> Result<Vec<OpenTicket>, PortError> {
        let mut rows = self.issues(&[TASK_LABEL], "open")?;
        rows.retain(|row| !states(row).contains(&TicketState::Done));
        let tickets = self.tickets(&rows)?;
        Ok(rows
            .iter()
            .zip(tickets)
            .map(|(row, ticket)| OpenTicket {
                ticket,
                priority: Priority::from_labels(row.label_names()),
                opened_at: row.opened(),
            })
            .collect())
    }

    fn task(&self, number: TicketId) -> Result<Ticket, PortError> {
        let row = self.issue(number)?;
        self.ticket(&row, states(&row).first().copied())
    }

    fn claim(&self, task: TicketId, instance: &Instance) -> Result<ClaimOutcome, PortError> {
        let row = self.issue(task)?;
        let states = states(&row);
        if states.contains(&TicketState::Claimed) {
            let comments = self.comments(task)?;
            let claim = live_claim(task, true, comments.iter().map(|c| c.body.as_str()));
            return held_by(task, claim, instance).map(|_| ClaimOutcome::AlreadyHeld);
        }
        if !states.contains(&TicketState::Ready) {
            return Err(PortError::Rejected(format!("{task} is not ready")));
        }
        let note = LeaseNote::Claim {
            instance: instance.clone(),
            at: SystemTime::now(),
        };
        self.post_comment(task, &note.to_string())?;
        self.change(&row, Some(TicketState::Claimed), &[TicketState::Ready])?;
        Ok(ClaimOutcome::Claimed)
    }

    fn heartbeat(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        let row = self.issue(task)?;
        let claimed = states(&row).contains(&TicketState::Claimed);
        let comments = self.comments(task)?;
        let claim = live_claim(task, claimed, comments.iter().map(|c| c.body.as_str()));
        held_by(task, claim, instance)?;
        let note = LeaseNote::Heartbeat {
            instance: instance.clone(),
            at: SystemTime::now(),
        };
        self.post_comment(task, &note.to_string())
    }

    fn claims(&self) -> Result<Vec<ClaimRecord>, PortError> {
        let claimed = labels::state_label(TicketState::Claimed);
        let rows = self.issues(&[&claimed], "open")?;
        let ids: Vec<TicketId> = rows.iter().map(|row| TicketId::from(row.number)).collect();
        let all_comments = self.comments_of(&ids)?;
        let mut claims = Vec::new();
        for ((row, task), comments) in rows.iter().zip(ids).zip(all_comments) {
            let held = states(row).contains(&TicketState::Claimed);
            claims.extend(live_claim(
                task,
                held,
                comments.iter().map(|c| c.body.as_str()),
            ));
        }
        Ok(claims)
    }

    fn release(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        let row = self.issue(task)?;
        let states = states(&row);
        let comments = self.comments(task)?;
        let claimed = states.contains(&TicketState::Claimed);
        let holder = live_claim(task, claimed, comments.iter().map(|c| c.body.as_str()))
            .map(|claim| claim.instance);
        if holder.as_ref() != Some(instance) {
            return Ok(());
        }
        let add = (!keeps_state_on_release(&states)).then_some(TicketState::Ready);
        self.change(&row, add, &[TicketState::Claimed])?;
        self.post_comment(task, &release_line(instance, SystemTime::now()))
    }

    fn set_state(&self, task: TicketId, label: TicketState) -> Result<(), PortError> {
        let row = self.issue(task)?;
        let states = states(&row);
        if label == TicketState::Question && !can_wait(row.has_label(EPIC_LABEL), &states) {
            return Ok(());
        }
        let others: Vec<TicketState> = states
            .into_iter()
            .filter(|present| *present != label)
            .collect();
        self.change(&row, Some(label), &others)?;
        // Done closes the issue too; a closed issue carries no `not planned` label, so it reads as
        // completed.
        if label == TicketState::Done && row.is_open() {
            let endpoint = format!("issues/{}", task.get());
            self.api.send::<serde_json::Value>(
                Method::Patch,
                &endpoint,
                Some(&json!({ "state": "closed" })),
            )?;
        }
        Ok(())
    }

    /// Labels the open issue `not planned`, the mark Forgejo's close reason is kept as, then
    /// closes it. The label goes on first: a call that fails between the two leaves an open
    /// issue, which a second call finishes. A closed issue is left as it is.
    fn drop_task(&self, task: TicketId) -> Result<(), PortError> {
        let row = self.issue(task)?;
        if !row.is_open() {
            return Ok(());
        }
        if !row.has_label(labels::NOT_PLANNED_LABEL) {
            let mut repo = RepoLabels::read(&self.api)?;
            let id = repo.ensure(&self.api, &LabelSpec::not_planned())?;
            let endpoint = format!("issues/{}/labels", task.get());
            self.api.send::<serde_json::Value>(
                Method::Post,
                &endpoint,
                Some(&json!({ "labels": [id] })),
            )?;
        }
        let endpoint = format!("issues/{}", task.get());
        self.api
            .send::<serde_json::Value>(
                Method::Patch,
                &endpoint,
                Some(&json!({ "state": "closed" })),
            )
            .map(drop)
    }

    /// One read of the epic's dependencies: each open one, a task or not, a pull request
    /// included, since Forgejo refuses the close for any of them.
    fn open_dependencies(&self, epic: TicketId) -> Result<Vec<TicketId>, PortError> {
        let endpoint = format!("issues/{}/dependencies", epic.get());
        let rows: Vec<IssueRow> = self.api.list(&endpoint)?;
        let mut open: Vec<TicketId> = rows
            .iter()
            .filter(|row| row.is_open())
            .map(|row| TicketId::from(row.number))
            .collect();
        open.sort();
        open.dedup();
        Ok(open)
    }

    /// Closes the open epic; it carries no `not planned` label, so it reads as completed. A
    /// closed one is left as it is.
    fn close_epic(&self, epic: TicketId) -> Result<(), PortError> {
        let row = self.issue(epic)?;
        if row.is_pull() || !row.has_label(EPIC_LABEL) {
            return Err(PortError::Rejected(format!("{epic} is not an epic")));
        }
        if !row.is_open() {
            return Ok(());
        }
        let endpoint = format!("issues/{}", epic.get());
        self.api
            .send::<serde_json::Value>(
                Method::Patch,
                &endpoint,
                Some(&json!({ "state": "closed" })),
            )
            .map(drop)
    }

    fn trusted_logins(&self) -> Result<Vec<Login>, PortError> {
        self.trusted.get(|| self.api.own_login().map(Login::from))
    }

    fn comment(&self, issue: TicketId, body: &str) -> Result<(), PortError> {
        self.post_comment(issue, body)
    }

    fn report(&self, task: TicketId, instance: &Instance, body: &str) -> Result<(), PortError> {
        let marker = report_marker(instance);
        let report = marked(&marker, body);
        let comments = self.comments(task)?;
        let existing = existing_report(
            &marker,
            comments
                .iter()
                .map(|comment| (comment, comment.body.as_str(), comment.author.as_ref())),
            || self.trusted_logins(),
        )?;
        match existing {
            Some(comment) if comment.body == report => Ok(()),
            Some(comment) => self
                .api
                .send::<serde_json::Value>(
                    Method::Patch,
                    &format!("issues/comments/{}", comment.id),
                    Some(&json!({ "body": report })),
                )
                .map(drop),
            None => self.post_comment(task, &report),
        }
    }

    fn questions(&self) -> Result<Vec<Ticket>, PortError> {
        let mut rows = self.issues(&[QUESTION_LABEL], "open")?;
        rows.retain(|row| !row.has_label(TASK_LABEL));
        self.tickets(&rows)
    }

    fn open_doors(&self) -> Result<Vec<TicketId>, PortError> {
        let mut rows = self.issues(&[QUESTION_LABEL, DOOR_LABEL], "open")?;
        rows.retain(|row| !row.has_label(TASK_LABEL));
        Ok(rows.iter().map(|row| TicketId::from(row.number)).collect())
    }

    /// One read of the issue: a question, no task and no pull request, labelled `door`.
    fn is_door(&self, question: TicketId) -> Result<bool, PortError> {
        let row = self.issue(question)?;
        Ok(!row.is_pull()
            && row.has_label(QUESTION_LABEL)
            && row.has_label(DOOR_LABEL)
            && !row.has_label(TASK_LABEL))
    }

    /// Lists the `question` issues, open and closed, whose body says `Raised on #<task>`,
    /// oldest first, each with the text of its trusted ruling comment when it has one.
    fn questions_on(&self, task: TicketId) -> Result<Vec<RaisedQuestion>, PortError> {
        Ok(self.questions_on_each(&[task])?.pop().unwrap_or_default())
    }

    /// Lists every `question` issue once, whatever the number of `tasks`: the list holds every
    /// question ever raised, so it is many pages. Only the questions raised on one of `tasks`
    /// have their epic and their comments read.
    fn questions_on_each(&self, tasks: &[TicketId]) -> Result<Vec<Vec<RaisedQuestion>>, PortError> {
        if tasks.is_empty() {
            return Ok(Vec::new());
        }
        let asked: BTreeSet<TicketId> = tasks.iter().copied().collect();
        let mut rows = self.issues(&[QUESTION_LABEL], "all")?;
        rows.retain(|row| {
            !row.has_label(TASK_LABEL)
                && NewQuestion::raised_on(&row.body).is_some_and(|on| asked.contains(&on))
        });
        let tickets = self.tickets(&rows)?;
        let ids: Vec<TicketId> = rows.iter().map(|row| TicketId::from(row.number)).collect();
        let all_comments = self.comments_of(&ids)?;
        let mut raised: BTreeMap<TicketId, Vec<RaisedQuestion>> = BTreeMap::new();
        for ((row, ticket), comments) in rows.iter().zip(tickets).zip(all_comments) {
            let comments = comments
                .iter()
                .map(|c| (c.body.as_str(), c.author.as_ref()));
            let ruling = recorded_ruling(comments, || self.trusted_logins())?;
            if let Some(on) = NewQuestion::raised_on(&row.body) {
                raised.entry(on).or_default().push((ticket, ruling));
            }
        }
        Ok(tasks
            .iter()
            .map(|task| raised.get(task).cloned().unwrap_or_default())
            .collect())
    }

    /// Opens the issue with `question`, `state/question` and, for a door, `door`.
    fn open_question(&self, question: &NewQuestion) -> Result<TicketId, PortError> {
        let mut repo = RepoLabels::read(&self.api)?;
        let mut specs = vec![
            LabelSpec::question(),
            LabelSpec::state(TicketState::Question),
        ];
        if question.door {
            specs.push(LabelSpec::door());
        }
        let ids = specs
            .iter()
            .map(|spec| repo.ensure(&self.api, spec))
            .collect::<Result<Vec<u64>, PortError>>()?;
        let body = json!({
            "title": question.title(),
            "body": question.body(),
            "labels": ids,
        });
        let opened: IssueRow = self.api.send(Method::Post, "issues", Some(&body))?;
        Ok(TicketId::from(opened.number))
    }

    fn record_ruling(
        &self,
        question: TicketId,
        record: &RulingRecord,
    ) -> Result<Option<TicketId>, PortError> {
        let ruling = record.text.as_str();
        let row = self.issue(question)?;
        let comments = self.comments(question)?;
        let authored = comments
            .iter()
            .map(|c| (c.body.as_str(), c.author.as_ref()));
        match recorded_ruling(authored, || self.trusted_logins())? {
            Some(existing) if existing.trim() != ruling.trim() => {
                let different_ruling_error =
                    PortError::Conflict(format!("{question} already has a different ruling"));
                return Err(different_ruling_error);
            }
            Some(_) => {}
            None => self.post_comment(question, &ruling_comment(record))?,
        }
        if row.is_open() {
            let endpoint = format!("issues/{}", question.get());
            self.api.send::<serde_json::Value>(
                Method::Patch,
                &endpoint,
                Some(&json!({ "state": "closed" })),
            )?;
        }
        self.return_waiting_task(&row)
    }

    /// One paged list of the repository's comments updated since `since` (all of them when
    /// none is given), keeping the issues where one that opens with the ruling marker changed;
    /// then one read of each such issue, for its text and the ticket it held, and of each
    /// question's comments (design 0.6.2, D14). The first ruling comment of an issue by a
    /// trusted login is its ruling, as [`Board::record_ruling`] reads it, whichever marked comment the list found, and
    /// its time is that comment's `updated_at`: a later marked comment on a ruled question
    /// changes nothing, and lists nothing when the ruling itself did not change since `since`.
    /// Any other login's marked comment is a plain comment, and a question with none but those
    /// is not ruled. A pull request, and an issue that is no question, is no ruled
    /// question. In question order.
    fn rulings(&self, since: Option<SystemTime>) -> Result<Vec<RuledQuestion>, PortError> {
        let endpoint = match since {
            Some(since) => format!(
                "issues/comments?since={}",
                super::api::query_value(&humantime::format_rfc3339_seconds(since).to_string())
            ),
            None => "issues/comments".to_owned(),
        };
        let listed: Vec<CommentRow> = self.api.list(&endpoint)?;
        // The forge's `since` keeps a comment changed at that very time; a ruling counts only
        // when it changed after it.
        let changed_after = |comment: &CommentRow| match (since, comment.changed()) {
            (Some(since), Some(at)) => at > since,
            _ => true,
        };
        let found: BTreeSet<u64> = listed
            .iter()
            .filter(|comment| changed_after(comment))
            .filter(|comment| unmarked(RULING_MARKER, &comment.body).is_some())
            .filter_map(CommentRow::issue_number)
            .collect();
        let endpoints: Vec<String> = found
            .iter()
            .map(|issue| format!("issues/{issue}"))
            .collect();
        let mut rows: Vec<IssueRow> = self.api.get_all(&endpoints)?;
        rows.retain(|row| {
            !row.is_pull() && row.has_label(QUESTION_LABEL) && !row.has_label(TASK_LABEL)
        });
        let ids: Vec<TicketId> = rows.iter().map(|row| TicketId::from(row.number)).collect();
        let all_comments = self.comments_of(&ids)?;
        let mut ruled = Vec::new();
        for (row, comments) in rows.iter().zip(all_comments) {
            let authored = comments
                .iter()
                .map(|comment| (comment, comment.body.as_str(), comment.author.as_ref()));
            let first = trusted_ruling(authored, || self.trusted_logins())?;
            let Some(comment) = first.filter(|comment| changed_after(comment)) else {
                continue;
            };
            let Some(ruling) =
                recorded_ruling_record([(comment.body.as_str(), comment.author.as_ref())], || {
                    self.trusted_logins()
                })?
            else {
                continue;
            };
            let ticket = ticket_of(row, None, None);
            ruled.push(RuledQuestion {
                question: ticket.id,
                raised_on: NewQuestion::raised_on(&row.body),
                asked: NewQuestion::text_of(&ticket).into(),
                ruling,
                at: comment.changed(),
            });
        }
        Ok(ruled)
    }

    /// Posts the escalation's comment, unless a trusted login already posted the same one, then
    /// puts on the label `escalated` (created when the repository lacks it), unless it is on.
    /// The comment goes first: a call that dies between the two leaves a comment the next one
    /// labels.
    fn escalate(&self, question: TicketId, escalation: &Escalation) -> Result<(), PortError> {
        let row = self.issue(question)?;
        let comments = self.comments(question)?;
        let recorded = recorded_escalation(
            comments
                .iter()
                .map(|comment| (comment.body.as_str(), comment.author.as_ref())),
            || self.trusted_logins(),
        )?;
        if let Some(comment) = escalation_to_write(question, escalation, recorded)? {
            self.post_comment(question, &comment)?;
        }
        if row.has_label(ESCALATED_LABEL) {
            return Ok(());
        }
        let mut repo = RepoLabels::read(&self.api)?;
        let id = repo.ensure(&self.api, &LabelSpec::escalated())?;
        let endpoint = format!("issues/{}/labels", question.get());
        self.api
            .send::<serde_json::Value>(Method::Post, &endpoint, Some(&json!({ "labels": [id] })))
            .map(drop)
    }

    /// One list of the issues labelled `escalated`, open and closed, then their comments read
    /// together; each escalation read from a trusted login alone.
    fn escalations(&self) -> Result<Vec<Escalated>, PortError> {
        let rows = self.issues(&[ESCALATED_LABEL], "all")?;
        let ids: Vec<TicketId> = rows.iter().map(|row| TicketId::from(row.number)).collect();
        let all_comments = self.comments_of(&ids)?;
        rows.iter()
            .zip(all_comments)
            .map(|(row, comments)| {
                let escalation = escalation_of(
                    comments
                        .iter()
                        .map(|comment| (comment.body.as_str(), comment.author.as_ref())),
                    || self.trusted_logins(),
                )?;
                Ok(Escalated {
                    question: TicketId::from(row.number),
                    escalation,
                    open: row.is_open(),
                })
            })
            .collect()
    }

    /// One list of the open `question` issues, then the comments of those without the label
    /// `escalated`; each escalation read from a trusted login alone.
    fn unlabelled_escalations(&self) -> Result<Vec<(TicketId, Escalation)>, PortError> {
        let mut rows = self.issues(&[QUESTION_LABEL], "open")?;
        rows.retain(|row| !row.has_label(TASK_LABEL) && !row.has_label(ESCALATED_LABEL));
        let ids: Vec<TicketId> = rows.iter().map(|row| TicketId::from(row.number)).collect();
        let all_comments = self.comments_of(&ids)?;
        let mut found = Vec::new();
        for (id, comments) in ids.into_iter().zip(all_comments) {
            let recorded = recorded_escalation(
                comments
                    .iter()
                    .map(|comment| (comment.body.as_str(), comment.author.as_ref())),
                || self.trusted_logins(),
            )?;
            if let Some(escalation) = recorded {
                found.push((id, escalation));
            }
        }
        Ok(found)
    }

    /// The instance's version, then the token: whether it reads the repository and may write
    /// its issues.
    fn access(&self) -> Vec<AccessCheck> {
        let granted = format!("reads and writes {}", self.api.repo());
        access::checks(&self.api, &[Write::Issues], &granted)
    }
}
