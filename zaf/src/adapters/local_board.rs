//! The board on disk, `[board] kind = "local"` (0.6.1 D4, M2, I5): the Board port over a
//! [`store::TicketStore`] under the state folder, each write carrying its [`author::Authored`];
//! a change's text is [`change`]'s, and what a ticket's changes leave it is [`replay`]'s.
//!
//! Every answer replays the tickets' files, and every write adds one change file: nothing is
//! stored that can be worked out. Its labels are the issue boards' (`task`, `epic`, `question`,
//! `door`, `escalated`, `group:<name>`, a state by its name), and its notes read as their comments
//! do, so an epic's signature, challenger reports and plan records, and a question's escalation,
//! count only when a trusted login wrote them.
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
    DOOR_LABEL, EPIC_LABEL, ESCALATED_LABEL, GROUP_PREFIX, QUESTION_LABEL, TASK_LABEL, can_wait,
    group, waits_on_ruling,
};
use super::notes::{
    EpicNotes, SIGNATURE_TEXT, escalation_of, escalation_to_write, held_by, marked,
    recorded_escalation, recorded_ruling_on_disk, release_line, ruling_body, ruling_text_on_disk,
    signature_marker,
};
use crate::domain::{
    Caller, ClosedEpic, DEFAULT_TASK_TYPE, Epic, EpicTask, Escalated, Escalation, Instance, Login,
    NewEpic, NewTask, OpenTicket, ReleaseVersion, RuledQuestion, RulingBy, RulingRecord, Signature,
    Standing, StandingAt, Ticket, TicketId, TicketState, TicketType, schedule::Priority,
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

    /// Adds the ruling `record` to `id` (design 0.6.2, I2): a Bookkeeper's ruling names its
    /// instance in the header, whoever made the call, and a re-plan's line opens the text.
    fn add_ruling(&self, id: TicketId, record: &RulingRecord) -> Result<(), PortError> {
        let mut change = self.change(ChangeKind::Ruling, ruling_body(record));
        if let RulingBy::Bookkeeper(name) = &record.by {
            change.authored.instance = Some(name.clone());
        }
        self.store.add(number(id), &change).map(drop)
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
            plan_again: notes.plan_again,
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

    fn opened_by(&self, number: TicketId) -> Result<Option<Login>, PortError> {
        match self.read(number) {
            Ok(ticket) => Ok(Some(ticket.opened_by)),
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

    /// The closed tickets labelled `epic` whose body names one of `versions`, in number order;
    /// their notes are not read.
    fn closed_epics(&self, versions: &[ReleaseVersion]) -> Result<Vec<ClosedEpic>, PortError> {
        Ok(self
            .all()?
            .iter()
            .filter(|ticket| !ticket.is_open() && ticket.labelled(EPIC_LABEL))
            .filter_map(|ticket| {
                ClosedEpic::of(ticket.id(), ticket.title.as_str(), &ticket.body, versions)
            })
            .collect())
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

    /// An `edit` change on the open epic: its body and its title become `new`'s.
    fn replace_epic(&self, epic: TicketId, new: &NewEpic) -> Result<(), PortError> {
        let ticket = self.read(epic)?;
        if !ticket.labelled(EPIC_LABEL) {
            return Err(PortError::Rejected(format!("{epic} is not an epic")));
        }
        if !ticket.is_open() {
            return Err(PortError::Rejected(format!("{epic} is closed")));
        }
        let edit = ChangeKind::Edit {
            title: Some(new.title.clone()),
        };
        self.add(epic, edit, new.body.as_str())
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

    /// A `close` change, as done, on the open epic.
    fn close_epic(&self, epic: TicketId) -> Result<(), PortError> {
        let ticket = self.read(epic)?;
        if !ticket.labelled(EPIC_LABEL) {
            return Err(PortError::Rejected(format!("{epic} is not an epic")));
        }
        if !ticket.is_open() {
            return Ok(());
        }
        let close = ChangeKind::Close {
            reason: CloseReason::Done,
        };
        self.add(epic, close, "")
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
        let trusted = self.trusted_logins()?;
        if self.read(task)?.report_of(instance, &trusted) == Some(body) {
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

    /// The ticket replayed: a question labelled `door`, open or closed.
    fn is_door(&self, question: TicketId) -> Result<bool, PortError> {
        let ticket = self.read(question)?;
        Ok(is_question(&ticket) && ticket.labelled(DOOR_LABEL))
    }

    fn questions_on(&self, task: TicketId) -> Result<Vec<(Ticket, Option<String>)>, PortError> {
        Ok(self
            .all()?
            .iter()
            .filter(|ticket| is_question(ticket))
            .filter(|ticket| NewQuestion::raised_on(&ticket.body) == Some(task))
            .map(|ticket| {
                let ruling = ticket
                    .ruling
                    .as_deref()
                    .map(|text| ruling_text_on_disk(text).to_owned());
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
        record: &RulingRecord,
    ) -> Result<Option<TicketId>, PortError> {
        let ruling = record.text.as_str();
        let asked = self.read(question)?;
        match asked.ruling.as_deref().map(ruling_text_on_disk) {
            Some(existing) if existing != ruling.trim() => {
                return Err(PortError::Conflict(format!(
                    "{question} already has a different ruling"
                )));
            }
            Some(_) => {}
            None => self.add_ruling(question, record)?,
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
        if !waits_on_ruling(
            waiting.labelled(EPIC_LABEL),
            waiting.is_open(),
            &waiting.states(),
        ) {
            return Ok(None);
        }
        self.relabel(
            &waiting,
            vec![state_label(TicketState::Ready)],
            vec![state_label(TicketState::Question)],
        )?;
        Ok(Some(task))
    }

    /// The tickets labelled `question` that hold a ruling change, in number order (design 0.6.2,
    /// D14). The first ruling change stands as the ruling; its time is the newest ruling
    /// change's. Its header's instance counts as the ruler, and a replan line in its text as the
    /// ask for one, only when a trusted login wrote the change; otherwise it reads as a plain
    /// ruling by the Engineer. Only those changed after `since` are listed.
    fn rulings(&self, since: Option<SystemTime>) -> Result<Vec<RuledQuestion>, PortError> {
        let mut ruled = Vec::new();
        for ticket in self.all()? {
            let (Some(stored), Some(written)) = (&ticket.ruling, &ticket.ruled_by) else {
                continue;
            };
            if !is_question(&ticket) {
                continue;
            }
            let at = ticket.ruled_at;
            if let (Some(since), Some(at)) = (since, at)
                && at <= since
            {
                continue;
            }
            let ruling =
                recorded_ruling_on_disk(stored, written.instance.as_ref(), &written.login, || {
                    self.trusted_logins()
                })?;
            let read = self.ticket(&ticket);
            ruled.push(RuledQuestion {
                question: ticket.id(),
                raised_on: NewQuestion::raised_on(&ticket.body),
                asked: NewQuestion::text_of(&read).into(),
                ruling,
                at,
            });
        }
        Ok(ruled)
    }

    /// A `comment` change with the escalation's marked text, unless a trusted login already
    /// wrote the same one, then a `label` change adding `escalated`, unless it is on (D13: a
    /// kind 0.6.1 already reads, never a new one).
    fn escalate(&self, question: TicketId, escalation: &Escalation) -> Result<(), PortError> {
        let asked = self.read(question)?;
        let recorded = recorded_escalation(notes_of(&asked), || self.trusted_logins())?;
        if let Some(comment) = escalation_to_write(question, escalation, recorded)? {
            self.add(question, ChangeKind::Comment, comment)?;
        }
        self.relabel(&asked, vec![Label::from(ESCALATED_LABEL)], Vec::new())
    }

    /// The tickets labelled `escalated`, open and closed, each escalation read from a trusted
    /// login alone.
    fn escalations(&self) -> Result<Vec<Escalated>, PortError> {
        self.all()?
            .iter()
            .filter(|ticket| ticket.labelled(ESCALATED_LABEL))
            .map(|ticket| {
                Ok(Escalated {
                    question: ticket.id(),
                    escalation: escalation_of(notes_of(ticket), || self.trusted_logins())?,
                    open: ticket.is_open(),
                })
            })
            .collect()
    }

    /// The open questions without the label `escalated` that carry an escalation mark from a
    /// trusted login.
    fn unlabelled_escalations(&self) -> Result<Vec<(TicketId, Escalation)>, PortError> {
        let mut found = Vec::new();
        for ticket in self.open_questions()? {
            if ticket.labelled(ESCALATED_LABEL) {
                continue;
            }
            if let Some(escalation) =
                recorded_escalation(notes_of(&ticket), || self.trusted_logins())?
            {
                found.push((ticket.id(), escalation));
            }
        }
        Ok(found)
    }
}

/// A ticket's notes as an issue board's comments read: each text with the login that wrote it.
fn notes_of(ticket: &Replayed) -> impl Iterator<Item = (&str, Option<&Login>)> {
    ticket
        .notes
        .iter()
        .map(|note| (note.text.as_str(), Some(&note.login)))
}

#[cfg(test)]
mod tests;
