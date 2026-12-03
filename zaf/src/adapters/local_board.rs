//! The board on disk, `[board] kind = "local"` (0.6.1 D4, M2, I5): the Board port over a
//! [`store::TicketStore`] under the state folder, each write carrying its [`author::Authored`];
//! a change's text is [`change`]'s, and what a ticket's changes leave it is [`replay`]'s.
//!
//! Every answer replays the tickets' files, and every write adds one change file: nothing is
//! stored that can be worked out. Its labels are the issue boards' (`task`, `epic`, `question`,
//! `door`, `group:<name>`, a state by its name), and its notes read as their comments do, so an
//! epic's signature, challenger reports and plan records count only when a trusted login wrote
//! them.
//!
//! In 0.6.1's plan this module is `local-board.working`: the working board the local board kind
//! waits for (ruling #1524).

pub mod author;
pub mod change;
mod replay;
pub mod store;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use self::author::Authored;
use self::change::{Change, ChangeKind, CloseReason, Label};
use self::replay::{Replayed, TYPE_PREFIX, state_label};
use self::store::{TicketNumber, TicketStore};
use super::issues::{
    DOOR_LABEL, EPIC_LABEL, GROUP_PREFIX, QUESTION_LABEL, TASK_LABEL, can_wait, group,
    waits_on_ruling,
};
use super::notes::{EpicNotes, SIGNATURE_TEXT, held_by, marked, release_line, signature_marker};
use crate::domain::{
    Caller, DEFAULT_TASK_TYPE, Epic, EpicTask, Instance, Login, NewEpic, NewTask, OpenTicket,
    Signature, Standing, StandingAt, Ticket, TicketId, TicketState, TicketType, schedule::Priority,
};
use crate::ports::{Board, ClaimOutcome, ClaimRecord, IssueTypes, NewQuestion, PortError};

/// The types the board on disk offers beside those its tickets carry: a new GitHub
/// repository's.
const OFFERED_TYPES: [&str; 3] = [DEFAULT_TASK_TYPE, "Bug", "Feature"];

/// The board on disk.
#[derive(Debug)]
pub struct LocalBoard {
    /// The folder it lives in.
    dir: PathBuf,
    /// Its tickets.
    store: TicketStore,
    /// The login zaf writes with, `[board] login`.
    login: Login,
    /// Who makes its writes.
    caller: Caller,
    /// The logins `[board] trusted_logins` lists.
    trusted: Vec<Login>,
}

/// The label that gives a ticket the type `kind` after it opened, as a person retyping it would
/// put on: `type:<kind>`.
pub fn type_label(kind: &TicketType) -> Label {
    Label::from(format!("{TYPE_PREFIX}{kind}"))
}

impl LocalBoard {
    /// The board under `dir`, writing as `login`.
    pub fn open(dir: &Path, login: Login) -> Result<Self, PortError> {
        Ok(Self {
            dir: dir.to_owned(),
            store: TicketStore::open(dir)?,
            login,
            caller: Caller::Engineer,
            trusted: Vec::new(),
        })
    }

    /// The board trusting the logins `[board] trusted_logins` lists, in place of its own.
    pub fn trusting(mut self, listed: Vec<Login>) -> Self {
        self.trusted = listed;
        self
    }

    /// The board writing for `caller`: a brokered instance is named on every change it writes.
    pub fn for_caller(mut self, caller: Caller) -> Self {
        self.caller = caller;
        self
    }

    /// A change of `kind` written now, by this board's author.
    fn change(&self, kind: ChangeKind, body: impl Into<String>) -> Change {
        Change {
            authored: Authored::by(self.login.clone(), &self.caller),
            at: SystemTime::now(),
            kind,
            body: body.into(),
        }
    }

    /// Adds a change of `kind` to `id`.
    fn add(
        &self,
        id: TicketId,
        kind: ChangeKind,
        body: impl Into<String>,
    ) -> Result<(), PortError> {
        self.store
            .add(number(id), &self.change(kind, body))
            .map(drop)
    }

    /// Opens a ticket with `kind`, its title, epic and labels, and `body`.
    fn open_ticket(&self, kind: ChangeKind, body: &str) -> Result<TicketId, PortError> {
        let opened = self.store.open_ticket(&self.change(kind, body))?;
        Ok(TicketId::from(opened.get()))
    }

    /// Adds a label change, when it changes something.
    fn relabel(
        &self,
        ticket: &Replayed,
        add: Vec<Label>,
        remove: Vec<Label>,
    ) -> Result<(), PortError> {
        let add: Vec<Label> = add
            .into_iter()
            .filter(|label| !ticket.labelled(label.as_str()))
            .collect();
        let remove: Vec<Label> = remove
            .into_iter()
            .filter(|label| ticket.labelled(label.as_str()))
            .collect();
        if add.is_empty() && remove.is_empty() {
            return Ok(());
        }
        self.add(ticket.id(), ChangeKind::Label { add, remove }, "")
    }

    /// One ticket replayed; [`PortError::NotFound`] when it is not there.
    fn read(&self, id: TicketId) -> Result<Replayed, PortError> {
        let changes = self.store.replay(number(id))?;
        Replayed::of(number(id), changes)?
            .ok_or_else(|| PortError::NotFound(format!("ticket {id}")))
    }

    /// Every ticket replayed, in number order.
    fn all(&self) -> Result<Vec<Replayed>, PortError> {
        let mut tickets = Vec::new();
        for number in self.store.tickets()? {
            let changes = match self.store.replay(number) {
                Ok(changes) => changes,
                // Gone between the listing and the read: not there.
                Err(PortError::NotFound(_)) => continue,
                Err(error) => return Err(error),
            };
            tickets.extend(Replayed::of(number, changes)?);
        }
        Ok(tickets)
    }

    /// The open tasks `keep` keeps, as tickets.
    fn open_tasks(&self, keep: impl Fn(&Replayed) -> bool) -> Result<Vec<Ticket>, PortError> {
        Ok(self
            .all()?
            .iter()
            .filter(|ticket| ticket.is_open() && ticket.labelled(TASK_LABEL) && keep(ticket))
            .map(|ticket| self.ticket(ticket))
            .collect())
    }

    /// The open question tickets, which are no tasks.
    fn open_questions(&self) -> Result<Vec<Replayed>, PortError> {
        Ok(self
            .all()?
            .into_iter()
            .filter(|ticket| ticket.is_open() && is_question(ticket))
            .collect())
    }

    /// Where a person opens ticket `number`: its folder.
    fn url(&self, number: TicketNumber) -> String {
        let folder = self.dir.join("tickets").join(number.to_string());
        format!("file://{}", folder.display())
    }

    /// `ticket` as the port's ticket.
    fn ticket(&self, ticket: &Replayed) -> Ticket {
        Ticket {
            id: ticket.id(),
            epic: ticket.epic.map(|epic| TicketId::from(epic.get())),
            title: ticket.title.clone(),
            body: ticket.body.clone().into(),
            state: ticket.state(),
            url: self.url(ticket.number).into(),
            kind: ticket.kind(),
        }
    }

    /// `ticket` as its epic lists it.
    fn epic_task(&self, ticket: &Replayed) -> EpicTask {
        EpicTask {
            number: ticket.id(),
            title: ticket.title.clone(),
            body: ticket.body.clone().into(),
            url: self.url(ticket.number).into(),
            state: ticket.state(),
            standing: ticket.standing(),
            group: group(ticket.labels.iter().map(Label::as_str)).map(Into::into),
            kind: ticket.kind(),
            closed_at: ticket.closed_at(),
        }
    }

    /// `epic` with its tasks among `all` and what its notes say.
    fn epic_of(&self, epic: &Replayed, all: &[Replayed]) -> Result<Epic, PortError> {
        let notes = EpicNotes::read(
            epic.notes
                .iter()
                .map(|note| (note.text.as_str(), Some(note.at), Some(&note.login))),
            || self.trusted_logins(),
        )?;
        let tasks = all
            .iter()
            .filter(|task| task.epic == Some(epic.number) && task.labelled(TASK_LABEL))
            .map(|task| self.epic_task(task))
            .collect();
        Ok(Epic {
            id: epic.id(),
            title: epic.title.clone(),
            body: epic.body.clone().into(),
            tasks,
            signature: notes.signature,
            planned_at: notes.planned_at,
            challengers: notes.challengers,
            records: notes.records,
        })
    }
}

/// Whether `ticket` is a question ticket: labelled `question` and no task.
fn is_question(ticket: &Replayed) -> bool {
    ticket.labelled(QUESTION_LABEL) && !ticket.labelled(TASK_LABEL)
}

/// The store's number for `id`.
fn number(id: TicketId) -> TicketNumber {
    TicketNumber::from(id.get())
}

impl Board for LocalBoard {
    fn standing(&self, number: TicketId) -> Result<Standing, PortError> {
        self.standing_at(number).map(|at| at.standing)
    }

    fn standing_at(&self, number: TicketId) -> Result<StandingAt, PortError> {
        match self.read(number) {
            Ok(ticket) => Ok(StandingAt {
                standing: ticket.standing(),
                closed_at: ticket.closed_at(),
            }),
            Err(PortError::NotFound(_)) => Ok(Standing::Missing.into()),
            Err(error) => Err(error),
        }
    }

    fn opened_at(&self, number: TicketId) -> Result<Option<SystemTime>, PortError> {
        match self.read(number) {
            Ok(ticket) => Ok(Some(ticket.opened_at)),
            Err(PortError::NotFound(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The open tickets labelled `epic`, in number order, each with its tasks, open and
    /// closed, in number order.
    fn epics(&self) -> Result<Vec<Epic>, PortError> {
        let all = self.all()?;
        all.iter()
            .filter(|ticket| ticket.is_open() && ticket.labelled(EPIC_LABEL))
            .map(|epic| self.epic_of(epic, &all))
            .collect()
    }

    /// A `sign` change on the epic, its body the signature as an issue board's comment holds
    /// it.
    fn sign(&self, epic: TicketId, signature: &Signature) -> Result<(), PortError> {
        let body = marked(&signature_marker(signature), SIGNATURE_TEXT);
        self.add(epic, ChangeKind::Sign, body)
    }

    /// A new GitHub repository's types, and every other type a ticket on the board carries.
    fn issue_types(&self) -> Result<IssueTypes, PortError> {
        let mut names: BTreeSet<TicketType> =
            OFFERED_TYPES.into_iter().map(TicketType::from).collect();
        names.extend(self.all()?.iter().filter_map(Replayed::kind));
        Ok(IssueTypes {
            repo: format!("the board on disk at {}", self.dir.display()),
            names: names.into_iter().collect(),
        })
    }

    /// Opens a ticket under the epic, of the task's type, labelled `task`, its state and its
    /// `group:<name>`.
    fn file_task(&self, task: &NewTask) -> Result<TicketId, PortError> {
        self.read(task.epic)?;
        let mut labels = vec![Label::from(TASK_LABEL), state_label(task.state)];
        labels.extend(
            task.group
                .as_ref()
                .map(|group| Label::from(format!("{GROUP_PREFIX}{group}"))),
        );
        let open = ChangeKind::Open {
            kind: Some(task.kind.clone()),
            title: task.title.clone(),
            epic: Some(number(task.epic)),
            labels,
        };
        self.open_ticket(open, task.body.as_str())
    }

    /// Opens an untyped ticket labelled `epic`.
    fn file_epic(&self, epic: &NewEpic) -> Result<TicketId, PortError> {
        let open = ChangeKind::Open {
            kind: None,
            title: epic.title.clone(),
            epic: None,
            labels: vec![Label::from(EPIC_LABEL)],
        };
        self.open_ticket(open, epic.body.as_str())
    }

    fn ready(&self) -> Result<Vec<Ticket>, PortError> {
        self.open_tasks(|ticket| ticket.state() == Some(TicketState::Ready))
    }

    fn blocked(&self) -> Result<Vec<Ticket>, PortError> {
        self.open_tasks(|ticket| ticket.state() == Some(TicketState::Blocked))
    }

    fn open_tickets(&self) -> Result<Vec<OpenTicket>, PortError> {
        Ok(self
            .all()?
            .iter()
            .filter(|ticket| ticket.is_open() && ticket.labelled(TASK_LABEL))
            .filter(|ticket| !ticket.has(TicketState::Done))
            .map(|ticket| OpenTicket {
                ticket: self.ticket(ticket),
                priority: Priority::from_labels(ticket.labels.iter().map(Label::as_str)),
                opened_at: Some(ticket.opened_at),
            })
            .collect())
    }

    fn task(&self, number: TicketId) -> Result<Ticket, PortError> {
        self.read(number).map(|ticket| self.ticket(&ticket))
    }

    /// A `claim` change, read back: of two claims written at once, the first in number order
    /// holds it, and the other is told who does.
    fn claim(&self, task: TicketId, instance: &Instance) -> Result<ClaimOutcome, PortError> {
        let ticket = self.read(task)?;
        if ticket.has(TicketState::Claimed) {
            return held_by(task, ticket.claim(), instance).map(|_| ClaimOutcome::AlreadyHeld);
        }
        if !ticket.has(TicketState::Ready) {
            return Err(PortError::Rejected(format!("{task} is not ready")));
        }
        let claim = ChangeKind::Claim {
            holder: instance.clone(),
        };
        self.add(task, claim, "")?;
        match self.read(task)?.claim() {
            Some(held) if held.instance == *instance => Ok(ClaimOutcome::Claimed),
            Some(held) => Err(PortError::Conflict(format!(
                "{task} is held by {}",
                held.instance
            ))),
            None => Err(PortError::Rejected(format!("{task} is not ready"))),
        }
    }

    fn heartbeat(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        let ticket = self.read(task)?;
        held_by(task, ticket.claim(), instance)?;
        let beat = ChangeKind::Heartbeat {
            holder: instance.clone(),
        };
        self.add(task, beat, "")
    }

    fn claims(&self) -> Result<Vec<ClaimRecord>, PortError> {
        Ok(self
            .all()?
            .iter()
            .filter(|ticket| ticket.is_open())
            .filter_map(Replayed::claim)
            .collect())
    }

    /// A `release` change whose body says who released it and when.
    fn release(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        let ticket = self.read(task)?;
        if ticket.claim().is_none_or(|held| held.instance != *instance) {
            return Ok(());
        }
        let release = ChangeKind::Release {
            holder: instance.clone(),
        };
        self.add(task, release, release_line(instance, SystemTime::now()))
    }

    fn set_state(&self, task: TicketId, label: TicketState) -> Result<(), PortError> {
        let ticket = self.read(task)?;
        let states = ticket.states();
        if label == TicketState::Question && !can_wait(ticket.labelled(EPIC_LABEL), &states) {
            return Ok(());
        }
        let others = states
            .into_iter()
            .filter(|present| *present != label)
            .map(state_label)
            .collect();
        self.relabel(&ticket, vec![state_label(label)], others)?;
        if label == TicketState::Done && ticket.is_open() {
            let close = ChangeKind::Close {
                reason: CloseReason::Done,
            };
            self.add(task, close, "")?;
        }
        Ok(())
    }

    fn drop_task(&self, task: TicketId) -> Result<(), PortError> {
        if !self.read(task)?.is_open() {
            return Ok(());
        }
        let close = ChangeKind::Close {
            reason: CloseReason::NotPlanned,
        };
        self.add(task, close, "")
    }

    /// The listed `[board] trusted_logins` when there are any, else `[board] login`.
    fn trusted_logins(&self) -> Result<Vec<Login>, PortError> {
        if self.trusted.is_empty() {
            return Ok(vec![self.login.clone()]);
        }
        Ok(self.trusted.clone())
    }

    fn comment(&self, issue: TicketId, body: &str) -> Result<(), PortError> {
        self.read(issue)?;
        self.add(issue, ChangeKind::Comment, body)
    }

    /// A `report` change, unless the instance's latest report says the same.
    fn report(&self, task: TicketId, instance: &Instance, body: &str) -> Result<(), PortError> {
        if self.read(task)?.report_of(instance) == Some(body) {
            return Ok(());
        }
        let report = ChangeKind::Report {
            reporter: instance.clone(),
        };
        self.add(task, report, body)
    }

    fn questions(&self) -> Result<Vec<Ticket>, PortError> {
        Ok(self
            .open_questions()?
            .iter()
            .map(|ticket| self.ticket(ticket))
            .collect())
    }

    fn open_doors(&self) -> Result<Vec<TicketId>, PortError> {
        Ok(self
            .open_questions()?
            .iter()
            .filter(|ticket| ticket.labelled(DOOR_LABEL))
            .map(Replayed::id)
            .collect())
    }

    fn questions_on(&self, task: TicketId) -> Result<Vec<(Ticket, Option<String>)>, PortError> {
        Ok(self
            .all()?
            .iter()
            .filter(|ticket| is_question(ticket))
            .filter(|ticket| NewQuestion::raised_on(&ticket.body) == Some(task))
            .map(|ticket| {
                let ruling = ticket.ruling.as_deref().map(|text| text.trim().to_owned());
                (self.ticket(ticket), ruling)
            })
            .collect())
    }

    /// Opens an untyped ticket labelled `question` and, for a door, `door`.
    fn open_question(&self, question: &NewQuestion) -> Result<TicketId, PortError> {
        self.read(question.on)?;
        let mut labels = vec![Label::from(QUESTION_LABEL)];
        if question.door {
            labels.push(Label::from(DOOR_LABEL));
        }
        let open = ChangeKind::Open {
            kind: None,
            title: question.title().into(),
            epic: None,
            labels,
        };
        self.open_ticket(open, &question.body())
    }

    fn record_ruling(
        &self,
        question: TicketId,
        ruling: &str,
    ) -> Result<Option<TicketId>, PortError> {
        let asked = self.read(question)?;
        match &asked.ruling {
            Some(existing) if existing.trim() != ruling.trim() => {
                return Err(PortError::Conflict(format!(
                    "{question} already has a different ruling"
                )));
            }
            Some(_) => {}
            None => self.add(question, ChangeKind::Ruling, ruling)?,
        }
        if asked.is_open() {
            let close = ChangeKind::Close {
                reason: CloseReason::Done,
            };
            self.add(question, close, "")?;
        }
        let Some(task) = NewQuestion::raised_on(&asked.body) else {
            return Ok(None);
        };
        let waiting = self.read(task)?;
        if !waits_on_ruling(waiting.labelled(EPIC_LABEL), &waiting.states()) {
            return Ok(None);
        }
        self.relabel(
            &waiting,
            vec![state_label(TicketState::Ready)],
            vec![state_label(TicketState::Question)],
        )?;
        Ok(Some(task))
    }
}

#[cfg(test)]
mod tests;
