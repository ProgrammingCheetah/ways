//! A ticket of the board on disk as its changes, replayed in number order, leave it: what is
//! never stored but always worked out (0.6.1 D4).
//!
//! The state is the labels. A `claim` takes a `ready` ticket that no one holds, making it
//! `claimed`; a later claim while it is held is no claim, so of two claims written at once the
//! first in number order wins. A `release` by the holder gives it back to `ready` (or leaves a
//! `question` or `done` as it is), and a `label` change that takes `claimed` away ends the claim.
//! The type is the open's, unless a `type:<name>` label names another.

use std::time::SystemTime;

use super::author::Authored;
use super::change::{Change, ChangeKind, CloseReason, Label};
use super::store::TicketNumber;
use crate::adapters::issues::keeps_state_on_release;
use crate::adapters::notes::{marked, report_marker, unmarked};
use crate::domain::{Instance, Login, Standing, TicketId, TicketState, TicketTitle, TicketType};
use crate::ports::{ClaimRecord, PortError};

/// The prefix of the label that gives a ticket its type after it opened.
pub(super) const TYPE_PREFIX: &str = "type:";

/// A ticket as its changes leave it.
#[derive(Debug, Clone)]
pub(super) struct Replayed {
    /// Its number.
    pub number: TicketNumber,
    /// The type its open gave it.
    opened_as: Option<TicketType>,
    /// Its title.
    pub title: TicketTitle,
    /// The epic it was opened under.
    pub epic: Option<TicketNumber>,
    /// Its labels, in the order they were added.
    pub labels: Vec<Label>,
    /// Its body, as the latest `edit` left it.
    pub body: String,
    /// When it opened.
    pub opened_at: SystemTime,
    /// Who opened it.
    pub opened_by: Login,
    /// How and when it closed; the first `close` stands.
    closed: Option<(CloseReason, SystemTime)>,
    /// Who holds its claim and when they last touched it.
    holder: Option<(Instance, SystemTime)>,
    /// The ruling on it; the first stands.
    pub ruling: Option<String>,
    /// Who wrote the ruling that stands.
    pub ruled_by: Option<Authored>,
    /// When the newest ruling change was written: when the ruling last changed.
    pub ruled_at: Option<SystemTime>,
    /// Its comments, its signatures and the latest report of each reporter, in the order they
    /// were written: what an epic's notes read.
    pub notes: Vec<Note>,
}

/// One note on a ticket, as the issue boards' comments read.
#[derive(Debug, Clone)]
pub(super) struct Note {
    /// Its text, with the marker an issue board's comment of its kind opens with.
    pub text: String,
    /// When it was written.
    pub at: SystemTime,
    /// Who wrote it.
    pub login: Login,
    /// The reporter, for a report.
    reporter: Option<Instance>,
}

impl Replayed {
    /// `number`'s changes replayed; none while it has none (its number is taken, its `open` not
    /// yet written).
    pub fn of(number: TicketNumber, changes: Vec<Change>) -> Result<Option<Self>, PortError> {
        let mut changes = changes.into_iter();
        let Some(first) = changes.next() else {
            return Ok(None);
        };
        let ChangeKind::Open {
            kind,
            title,
            epic,
            labels,
        } = first.kind
        else {
            return Err(PortError::Backend(format!(
                "ticket {number} on the board on disk opens with a `{}`, not an `open`",
                first.kind.name()
            )));
        };
        let mut ticket = Self {
            number,
            opened_as: kind,
            title,
            epic,
            labels: Vec::new(),
            body: first.body,
            opened_at: first.at,
            opened_by: first.authored.login,
            closed: None,
            holder: None,
            ruling: None,
            ruled_by: None,
            ruled_at: None,
            notes: Vec::new(),
        };
        ticket.relabel(&labels, &[]);
        for change in changes {
            ticket.apply(change);
        }
        Ok(Some(ticket))
    }

    /// `change` applied.
    fn apply(&mut self, change: Change) {
        let (at, login) = (change.at, change.authored.login);
        match change.kind {
            // `Replayed::of` takes the first; a second is no change.
            ChangeKind::Open { .. } => {}
            ChangeKind::Label { add, remove } => self.relabel(&add, &remove),
            ChangeKind::Edit { title } => {
                self.body = change.body;
                if let Some(title) = title {
                    self.title = title;
                }
            }
            ChangeKind::Comment | ChangeKind::Sign => self.note(change.body, at, login, None),
            ChangeKind::Report { reporter } => {
                // The latest of a reporter stands, as an issue board edits its one comment.
                // Another login's report under the same name replaces nothing (D27).
                self.notes.retain(|note| {
                    note.reporter.as_ref() != Some(&reporter) || note.login != login
                });
                let text = marked(&report_marker(&reporter), &change.body);
                self.note(text, at, login, Some(reporter));
            }
            ChangeKind::Claim { holder } => {
                if self.holder.is_none() && self.has(TicketState::Ready) {
                    self.holder = Some((holder, at));
                    self.relabel(
                        &[state_label(TicketState::Claimed)],
                        &[state_label(TicketState::Ready)],
                    );
                }
            }
            ChangeKind::Heartbeat { holder } => {
                if let Some((held, touched)) = &mut self.holder
                    && *held == holder
                {
                    *touched = (*touched).max(at);
                }
            }
            ChangeKind::Release { holder } => {
                if self
                    .holder
                    .as_ref()
                    .is_some_and(|(held, _)| *held == holder)
                {
                    let ready = (!keeps_state_on_release(&self.states()))
                        .then(|| state_label(TicketState::Ready));
                    self.relabel(ready.as_slice(), &[state_label(TicketState::Claimed)]);
                }
            }
            ChangeKind::Close { reason } => {
                self.closed.get_or_insert((reason, at));
            }
            ChangeKind::Ruling => {
                if self.ruling.is_none() {
                    self.ruling = Some(change.body);
                    self.ruled_by = Some(Authored {
                        login,
                        instance: change.authored.instance,
                    });
                }
                self.ruled_at = self.ruled_at.max(Some(at));
            }
        }
    }

    /// The labels with `remove` taken away and then `add` put on, each once; a claim ends
    /// with its `claimed`.
    fn relabel(&mut self, add: &[Label], remove: &[Label]) {
        self.labels.retain(|label| !remove.contains(label));
        for label in add {
            if !self.labels.contains(label) {
                self.labels.push(label.clone());
            }
        }
        if !self.has(TicketState::Claimed) {
            self.holder = None;
        }
    }

    /// Adds a note.
    fn note(&mut self, text: String, at: SystemTime, login: Login, reporter: Option<Instance>) {
        self.notes.push(Note {
            text,
            at,
            login,
            reporter,
        });
    }

    /// Its id on the port.
    pub fn id(&self) -> TicketId {
        TicketId::from(self.number.get())
    }

    /// Whether it carries the label `label`.
    pub fn labelled(&self, label: &str) -> bool {
        self.labels.iter().any(|present| present.as_str() == label)
    }

    /// Whether it is in `state`.
    pub fn has(&self, state: TicketState) -> bool {
        self.labelled(state_label(state).as_str())
    }

    /// The states its labels hold, in label order.
    pub fn states(&self) -> Vec<TicketState> {
        self.labels
            .iter()
            .filter_map(|label| label.as_str().parse().ok())
            .collect()
    }

    /// Its state: the first its labels hold.
    pub fn state(&self) -> Option<TicketState> {
        self.states().first().copied()
    }

    /// Its type: the latest `type:<name>` label's, else its open's.
    pub fn kind(&self) -> Option<TicketType> {
        self.labels
            .iter()
            .rev()
            .find_map(|label| label.as_str().strip_prefix(TYPE_PREFIX))
            .filter(|name| !name.is_empty())
            .map(TicketType::from)
            .or_else(|| self.opened_as.clone())
    }

    /// Whether it is open.
    pub fn is_open(&self) -> bool {
        self.closed.is_none()
    }

    /// Where it stands as a blocker.
    pub fn standing(&self) -> Standing {
        let dropped = matches!(self.closed, Some((CloseReason::NotPlanned, _)));
        Standing::of_issue(self.is_open(), dropped, self.has(TicketState::Done))
    }

    /// When it closed, if it did.
    pub fn closed_at(&self) -> Option<SystemTime> {
        self.closed.map(|(_, at)| at)
    }

    /// Its live claim: who holds it and their last touch, while it is `claimed`.
    pub fn claim(&self) -> Option<ClaimRecord> {
        self.holder
            .as_ref()
            .map(|(instance, heartbeat)| ClaimRecord {
                task: self.id(),
                instance: instance.clone(),
                heartbeat: *heartbeat,
            })
    }

    /// The body of `reporter`'s latest report on it by one of the `trusted` logins.
    pub fn report_of(&self, reporter: &Instance, trusted: &[Login]) -> Option<&str> {
        let marker = report_marker(reporter);
        self.notes
            .iter()
            .rev()
            .filter(|note| {
                note.reporter.as_ref() == Some(reporter) && trusted.contains(&note.login)
            })
            .find_map(|note| unmarked(&marker, &note.text))
    }
}

/// The label that holds `state`: its name, `ready`, `claimed`, ….
pub(super) fn state_label(state: TicketState) -> Label {
    Label::from(state.to_string())
}

#[cfg(test)]
mod tests;
