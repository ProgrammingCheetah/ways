//! The board: zaf's tickets over whichever backend holds them (GitHub issues, a GitHub
//! Project, Forgejo issues), with claims, states, comments, questions and rulings.
//!
//! Every method speaks the domain's [`Ticket`]; how a backend saves one (labels, fields,
//! comments) is the backend's choice and never crosses this port.

use std::time::SystemTime;

use super::PortError;
use crate::domain::{
    ClosedEpic, Epic, Escalated, Escalation, Instance, NewEpic, NewTask, OpenTicket,
    ReleaseVersion, RuledQuestion, RulingRecord, Signature, Standing, StandingAt, Ticket, TicketId,
    TicketState, TicketType,
};

/// A user's login on the board's forge (see [`Board::trusted_logins`]). It lives in the domain,
/// so the manifest can name it too; the port keeps its name here.
pub use crate::domain::Login;

/// What a claim did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimOutcome {
    /// The task was ready and is now held.
    Claimed,
    /// The same instance already held it; nothing changed.
    AlreadyHeld,
}

/// A live claim and the last time its holder touched it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimRecord {
    /// The claimed task.
    pub task: TicketId,
    /// Who holds it.
    pub instance: Instance,
    /// The last heartbeat; a claim silent for the lease window is reclaimed.
    pub heartbeat: SystemTime,
}

/// A question for the Engineer, raised on an issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewQuestion {
    /// The issue it is raised on; that issue waits.
    pub on: TicketId,
    /// The question.
    pub text: String,
    /// Whether it is a one-way decision.
    pub door: bool,
}

/// The issue types a repository defines (see [`Board::issue_types`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueTypes {
    /// The repository, as the board names it.
    pub repo: String,
    /// Its issue types, by name.
    pub names: Vec<TicketType>,
}

impl IssueTypes {
    /// Whether the repository defines the type `kind`, by its exact name.
    pub fn defines(&self, kind: &TicketType) -> bool {
        self.names.contains(kind)
    }
}

/// One thing a board's or a forge's backend was asked for `zaf doctor` (see [`Board::access`]
/// and [`super::Forge::access`]), and what it answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessCheck {
    /// What was asked: `instance` (whether the backend answers), `token` (whether its
    /// credential reads and writes the repository).
    pub what: String,
    /// Whether it passed.
    pub ok: bool,
    /// What the backend said, for a person: `Forgejo 15.0.11 at <url>`, or why it failed.
    pub detail: String,
}

/// The most characters a question's title holds; GitHub refuses a title over 256.
pub const QUESTION_TITLE_LIMIT: usize = 200;

impl NewQuestion {
    /// The title of the ticket that carries this question: the text itself when it fits in
    /// [`QUESTION_TITLE_LIMIT`] characters, else its first words, cut at a word.
    /// A text with no word break inside the limit is cut at the limit.
    pub fn title(&self) -> String {
        let Some((cut, _)) = self.text.char_indices().nth(QUESTION_TITLE_LIMIT) else {
            return self.text.clone();
        };
        let head = &self.text[..cut];
        if self.text[cut..].starts_with(char::is_whitespace) {
            return head.trim_end().to_owned();
        }
        match head.rfind(char::is_whitespace) {
            Some(space) if !head[..space].trim_end().is_empty() => {
                head[..space].trim_end().to_owned()
            }
            _ => head.to_owned(),
        }
    }

    /// The body of the ticket that carries this question: where it was raised, then the
    /// whole text, so a title cut short loses nothing.
    pub fn body(&self) -> String {
        let raised = format!("Raised on {}.", self.on);
        if self.text.trim().is_empty() {
            return raised;
        }
        format!("{raised}\n\n{}", self.text.trim())
    }

    /// The issue a question ticket was raised on, read back from its [`body`](Self::body):
    /// the first line says where, whatever follows.
    pub fn raised_on(body: &str) -> Option<TicketId> {
        let first = body.trim().lines().next()?;
        let rest = first.trim_end().strip_prefix("Raised on ")?;
        rest.strip_suffix('.')?.parse().ok()
    }

    /// The whole question a ticket carries: what follows the `Raised on` line of its body,
    /// or its title when the body holds nothing more (a question filed before bodies held it).
    pub fn text_of(ticket: &Ticket) -> &str {
        let body = ticket.body.as_str().trim();
        let rest = match body.split_once('\n') {
            Some((first, rest)) if Self::raised_on(first).is_some() => rest.trim(),
            _ => "",
        };
        if rest.is_empty() {
            ticket.title.as_str()
        } else {
            rest
        }
    }

    /// Whether `ticket` is this question already open: the same text raised on the same issue.
    /// Whether it was raised as a door does not matter; the question is the same.
    pub fn is_asked_by(&self, ticket: &Ticket) -> bool {
        Self::raised_on(ticket.body.as_str()) == Some(self.on)
            && Self::text_of(ticket).trim() == self.text.trim()
    }
}

/// A question ticket and its ruling text when one was recorded, as [`Board::questions_on`] lists it.
pub type RaisedQuestion = (Ticket, Option<String>);

/// The board the spawner and every instance read and write.
pub trait Board {
    /// Where one issue stands as a blocker (see [`Standing`]).
    ///
    /// Interface: `Board::standing(number) -> Result<Standing, PortError>`.
    ///
    /// An issue with no such number is [`Standing::Missing`], not an error. A closed issue
    /// is done unless it was closed as not planned or as a duplicate. A board that does not
    /// override this answers from [`Board::task`]: `done` when the ticket is labelled so,
    /// `missing` when there is no such ticket, else `open`; it cannot see a closed issue.
    fn standing(&self, number: TicketId) -> Result<Standing, PortError> {
        match self.task(number) {
            Ok(ticket) if ticket.state == Some(TicketState::Done) => Ok(Standing::Done),
            Ok(_) => Ok(Standing::Open),
            Err(PortError::NotFound(_)) => Ok(Standing::Missing),
            Err(error) => Err(error),
        }
    }

    /// Where one issue stands as a blocker and when it closed, from the one read
    /// [`Board::standing`] makes (see [`StandingAt`]): the time the scheduler counts a ticket
    /// ready from once its last dependency is done.
    ///
    /// Interface: `Board::standing_at(number) -> Result<StandingAt, PortError>`.
    ///
    /// A board that does not override this answers [`Board::standing`] with no time.
    fn standing_at(&self, number: TicketId) -> Result<StandingAt, PortError> {
        Ok(StandingAt {
            standing: self.standing(number)?,
            closed_at: None,
        })
    }

    /// When one issue was opened, open or closed: the time a question's interval starts from.
    ///
    /// Interface: `Board::opened_at(number: TicketId) -> Result<Option<SystemTime>, PortError>`.
    ///
    /// `None` is "the board does not say": a board that does not override this, an issue the
    /// backend gave no created time, an issue that is not there, or a pull request.
    fn opened_at(&self, number: TicketId) -> Result<Option<SystemTime>, PortError> {
        let _ = number;
        Ok(None)
    }

    /// The login that opened one issue, open or closed: whose word a mark in a question's own
    /// text is.
    ///
    /// Interface: `Board::opened_by(number: TicketId) -> Result<Option<Login>, PortError>`.
    ///
    /// `None` is "the board does not say": a board that does not override this, an issue the
    /// backend gave no author, or an issue that is not there. A caller trusts no mark then.
    fn opened_by(&self, number: TicketId) -> Result<Option<Login>, PortError> {
        let _ = number;
        Ok(None)
    }

    /// Every open epic, in id order, with its tasks (open and closed, in id order), its body,
    /// its latest signature and whether the challenger's report is on it: everything its
    /// [`stage`](Epic::stage) is derived from.
    ///
    /// A board that cannot list them answers [`PortError::Rejected`] unless it overrides this.
    fn epics(&self) -> Result<Vec<Epic>, PortError> {
        Err(PortError::Rejected(
            "this board cannot list its epics".to_owned(),
        ))
    }

    /// One open epic, as [`Board::epics`] lists it; [`PortError::NotFound`] when no open epic
    /// has that id.
    fn epic(&self, id: TicketId) -> Result<Epic, PortError> {
        self.epics()?
            .into_iter()
            .find(|epic| epic.id == id)
            .ok_or_else(|| PortError::NotFound(format!("{id} is not an open epic")))
    }

    /// One closed epic, read as [`Board::epic`] reads an open one, with its tasks: what another
    /// epic's wait on its name is checked against.
    ///
    /// Interface: `Board::closed_epic(id) -> Result<Epic, PortError>`.
    ///
    /// [`PortError::NotFound`] when no closed epic has that id; a board that cannot read one
    /// answers [`PortError::Rejected`] unless it overrides this.
    fn closed_epic(&self, id: TicketId) -> Result<Epic, PortError> {
        Err(PortError::Rejected(format!(
            "this board cannot read the closed epic {id}"
        )))
    }

    /// The closed epics of `versions`, by number, title and version.
    ///
    /// Interface: `Board::closed_epics(versions) -> Result<Vec<ClosedEpic>, PortError>`.
    ///
    /// A board that cannot list them answers [`PortError::Rejected`] unless it overrides this:
    /// never none, which would read as no epic closed.
    fn closed_epics(&self, _versions: &[ReleaseVersion]) -> Result<Vec<ClosedEpic>, PortError> {
        Err(PortError::Rejected(
            "this board cannot list its closed epics".to_owned(),
        ))
    }

    /// Records the Engineer's signature on an epic. A later signature replaces an earlier one
    /// as the one [`Board::epics`] reads.
    ///
    /// A board that cannot hold one answers [`PortError::Rejected`] unless it overrides this.
    fn sign(&self, epic: TicketId, signature: &Signature) -> Result<(), PortError> {
        let _ = signature;
        Err(PortError::Rejected(format!(
            "this board cannot sign {epic}"
        )))
    }

    /// The issue types the board's repository defines, with the repository's name.
    ///
    /// A board that cannot list them answers [`PortError::Rejected`] unless it overrides this.
    fn issue_types(&self) -> Result<IssueTypes, PortError> {
        Err(PortError::Rejected(
            "this board cannot list its issue types".to_owned(),
        ))
    }

    /// Files a task under its epic, in its state, group and type, and returns its id.
    /// The issue opens with the task's type; a board that does not define it fails the call
    /// before anything is opened.
    ///
    /// A board that cannot file one answers [`PortError::Rejected`] unless it overrides this.
    fn file_task(&self, task: &NewTask) -> Result<TicketId, PortError> {
        Err(PortError::Rejected(format!(
            "this board cannot file a task under {}",
            task.epic
        )))
    }

    /// Files an epic, open and unsigned with no tasks, and returns its id.
    ///
    /// Interface: `Board::file_epic(epic) -> Result<TicketId, PortError>`.
    ///
    /// A board that cannot file one answers [`PortError::Rejected`] unless it overrides this.
    fn file_epic(&self, epic: &NewEpic) -> Result<TicketId, PortError> {
        let _ = epic;
        Err(PortError::Rejected(
            "this board cannot file an epic".to_owned(),
        ))
    }

    /// Replaces the title and body of the unsigned epic `epic` with `new`'s (0.6.5 I12).
    ///
    /// Interface: `Board::replace_epic(epic, new) -> Result<(), PortError>`.
    ///
    /// A board that cannot replace one answers [`PortError::Rejected`] unless it overrides this.
    fn replace_epic(&self, epic: TicketId, new: &NewEpic) -> Result<(), PortError> {
        let _ = new;
        Err(PortError::Rejected(format!(
            "this board cannot replace the text of {epic}"
        )))
    }

    /// Whether the backend answers and the board's credential can read and write its
    /// repository, for `zaf doctor`: one check per question, each passed or failed with what the
    /// backend said; a call that fails is a failed check, never an error.
    ///
    /// A board reached through a tool `[requires]` already names (gh, with its own login)
    /// answers no checks unless it overrides this.
    fn access(&self) -> Vec<AccessCheck> {
        Vec::new()
    }

    /// Tasks labelled `ready`, in issue order.
    fn ready(&self) -> Result<Vec<Ticket>, PortError>;

    /// The open tasks in the state `blocked`, in issue order, each with its body. A closed task is
    /// not listed, whatever its state. The tick no longer reads it: its label sync reads every
    /// open task ([`Board::open_tickets`]).
    ///
    /// Interface: `Board::blocked() -> Result<Vec<Ticket>, PortError>`.
    ///
    /// A board that cannot list them answers [`PortError::Rejected`] unless it overrides this.
    fn blocked(&self) -> Result<Vec<Ticket>, PortError> {
        Err(PortError::Rejected(
            "this board cannot list its blocked tasks".to_owned(),
        ))
    }

    /// Every open task that is not done, whatever its state (`ready`, `claimed`, `blocked`,
    /// `question`, or none), in issue order, each with what [`Board::ready`] gives of it and its
    /// state: what the scheduler places. A task labelled `done` is not listed though its issue
    /// stays open, and a closed task is not listed, whatever its state; an epic and a question
    /// ticket are no tasks. Each comes with what its `priority/<n>` labels say (an unknown or
    /// doubled one is ignored and says why, never an error) and when its issue opened, as
    /// [`OpenTicket`].
    ///
    /// Interface: `Board::open_tickets() -> Result<Vec<OpenTicket>, PortError>`.
    ///
    /// A board that cannot list them answers [`PortError::Rejected`] unless it overrides this.
    fn open_tickets(&self) -> Result<Vec<OpenTicket>, PortError> {
        Err(PortError::Rejected(
            "this board cannot list its open tasks".to_owned(),
        ))
    }

    /// One ticket by number.
    fn task(&self, number: TicketId) -> Result<Ticket, PortError>;

    /// Claims a ready task for an instance and labels it `claimed`.
    /// Claiming one's own claim again succeeds with [`ClaimOutcome::AlreadyHeld`];
    /// a claim held by another instance is a [`PortError::Conflict`].
    fn claim(&self, task: TicketId, instance: &Instance) -> Result<ClaimOutcome, PortError>;

    /// Touches the instance's claim so its lease stays live.
    fn heartbeat(&self, task: TicketId, instance: &Instance) -> Result<(), PortError>;

    /// Every live claim with its last heartbeat, for the spawner's lease check.
    fn claims(&self) -> Result<Vec<ClaimRecord>, PortError>;

    /// Drops `instance`'s claim on a task and comments `released from <instance> at <time>`.
    /// The task returns to `ready` unless it carries `question` or `done`, which it keeps.
    /// A task the instance does not hold is left as it is and the call succeeds.
    fn release(&self, task: TicketId, instance: &Instance) -> Result<(), PortError>;

    /// Sets a task's state label, replacing the one it had. `done` also closes the issue, as
    /// completed, when it is open: a done task then reads as done whichever is read, its label or
    /// how its issue closed, and an open issue labelled `done` still reads as done.
    fn set_state(&self, task: TicketId, label: TicketState) -> Result<(), PortError>;

    /// Closes a task with the board's "not planned" reason, so zaf never counts it as done: a
    /// blocker reading it finds it [`Standing::ClosedNotPlanned`]. A task already closed, however
    /// it was closed, is left as it is and the call succeeds.
    ///
    /// Interface: `Board::drop_task(task: TicketId) -> Result<(), PortError>`.
    ///
    /// A board that cannot close one answers [`PortError::Rejected`] unless it overrides this.
    fn drop_task(&self, task: TicketId) -> Result<(), PortError> {
        Err(PortError::Rejected(format!(
            "this board cannot drop {task}"
        )))
    }

    /// The logins whose zaf comments (signatures, challenger reports, plan records, filing
    /// marks, and a forge board's rulings) are trusted: the board's own login, the one its token posts as, and beside it the
    /// ones the manifest lists for the board (`[board] trusted_logins`). A comment of those
    /// kinds by any other login, or by none the board knows, is not read.
    ///
    /// The own login is asked of the forge once per board, however often this is called. With
    /// none listed, a forge that cannot tell it is an error, never an empty set. With some
    /// listed, the listed ones alone are then trusted: the set the manifest states.
    ///
    /// Interface: `Board::trusted_logins() -> Result<Vec<Login>, PortError>`.
    ///
    /// A board that cannot tell answers [`PortError::Rejected`] unless it overrides this.
    fn trusted_logins(&self) -> Result<Vec<Login>, PortError> {
        Err(PortError::Rejected(
            "this board cannot tell whose comments are trusted".to_owned(),
        ))
    }

    /// The issues `epic` depends on that are still open, in number order: while there is one, a
    /// forge refuses to close the epic (0.6.5 design D7).
    ///
    /// Interface: `Board::open_dependencies(epic: TicketId) -> Result<Vec<TicketId>, PortError>`.
    ///
    /// A board whose close no dependency holds back answers none, as does a board that does not
    /// override this.
    fn open_dependencies(&self, epic: TicketId) -> Result<Vec<TicketId>, PortError> {
        let _ = epic;
        Ok(Vec::new())
    }

    /// Closes an open epic as completed (0.6.3 design D25), so [`Board::epics`] no longer lists
    /// it. An epic already closed, however it was closed, is left as it is and the call
    /// succeeds. A ticket that is no epic is [`PortError::Rejected`] and is left as it is; one
    /// that is not there is [`PortError::NotFound`]. Whether the epic is done is the caller's to
    /// decide.
    ///
    /// Interface: `Board::close_epic(&self, epic: TicketId) -> Result<(), PortError>`.
    ///
    /// A board that cannot close one answers [`PortError::Rejected`], not supported, unless it
    /// overrides this.
    fn close_epic(&self, epic: TicketId) -> Result<(), PortError> {
        Err(PortError::Rejected(format!(
            "closing {epic} is not supported on this board"
        )))
    }

    /// Adds a comment to an issue.
    fn comment(&self, issue: TicketId, body: &str) -> Result<(), PortError>;

    /// Writes the instance's status comment on a task; a second report replaces the first.
    /// Only a trusted login's comment ([`Board::trusted_logins`]) is read as the first (D27):
    /// another login's comment under the same marker is left as it is.
    fn report(&self, task: TicketId, instance: &Instance, body: &str) -> Result<(), PortError>;

    /// The open question tickets, in issue order: issues labelled `question` that are not tasks.
    /// A task waiting on a question carries the label too, and is not one.
    fn questions(&self) -> Result<Vec<Ticket>, PortError>;

    /// The open questions raised as doors, the one-way decisions (`zaf board question --door`), in
    /// issue order; a subset of [`Board::questions`].
    ///
    /// A board that cannot tell answers none, which shows every question as a two-way one.
    fn open_doors(&self) -> Result<Vec<TicketId>, PortError> {
        Ok(Vec::new())
    }

    /// Whether the question ticket `question` was raised as a door, open or closed: its own
    /// `door` label. A ruled door is closed, so [`Board::open_doors`] no longer lists it; this is
    /// how a ruling's precedent is read as a door (design 0.6.2, D7 check 5). A ticket that is no
    /// question is no door; one that is not there is [`PortError::NotFound`].
    ///
    /// Interface: `Board::is_door(question: TicketId) -> Result<bool, PortError>`.
    ///
    /// A board that cannot tell answers [`PortError::Rejected`] unless it overrides this: never
    /// no, which would read a door as a two-way question.
    fn is_door(&self, question: TicketId) -> Result<bool, PortError> {
        Err(PortError::Rejected(format!(
            "this board cannot tell whether {question} is a door"
        )))
    }

    /// Every question ticket raised on `task` (see [`NewQuestion::raised_on`]), open or ruled,
    /// oldest first, each with its ruling text when one was recorded.
    /// A ticket is raised on `task` when its body says `Raised on #<task>`.
    /// A ruled question stays listed: that is how a later reader learns it was settled.
    ///
    /// A board that cannot list them answers [`PortError::Rejected`] unless it overrides this.
    fn questions_on(&self, task: TicketId) -> Result<Vec<RaisedQuestion>, PortError> {
        Err(PortError::Rejected(format!(
            "this board cannot list the questions raised on {task}"
        )))
    }

    /// What [`Self::questions_on`] answers for each of `tasks`, in the order asked. A board whose
    /// list of questions is one read for any number of tickets overrides this to read it once;
    /// the default asks for each ticket apart.
    fn questions_on_each(&self, tasks: &[TicketId]) -> Result<Vec<Vec<RaisedQuestion>>, PortError> {
        tasks.iter().map(|task| self.questions_on(*task)).collect()
    }

    /// Opens a question ticket for the Engineer and returns its number.
    fn open_question(&self, question: &NewQuestion) -> Result<TicketId, PortError>;

    /// Records a ruling on a question and closes it: its text, who ruled and any re-plan, the
    /// latter two as the ruling's mark (design 0.6.2, D12 and I2).
    /// The same ruling again succeeds quietly; a different one is a [`PortError::Conflict`].
    ///
    /// The task the question was raised on (see [`NewQuestion::raised_on`]) returns to
    /// `ready` when it carries `question`: the label is dropped and `ready` added.
    /// A task that is `done`, or no longer waits, is left alone.
    /// Returns the task that was returned to `ready`, if any.
    ///
    /// Interface: `Board::record_ruling(question: TicketId, ruling: &RulingRecord) ->
    /// Result<Option<TicketId>, PortError>`.
    fn record_ruling(
        &self,
        question: TicketId,
        ruling: &RulingRecord,
    ) -> Result<Option<TicketId>, PortError>;

    /// Every ruled question with its ruling, its ruler and its time, ruled since `since`; every
    /// one when none is given (design 0.6.2, D14). A question's ruling is its first ruling
    /// comment, as [`Board::record_ruling`] reads it: a marked comment posted after it is never
    /// the ruling, whoever posted it. A ruler and a re-plan are read from a trusted
    /// login ([`Board::trusted_logins`]) alone, and a ruling with no mark reads as the
    /// Engineer's.
    ///
    /// On a forge board only a trusted login's comment is a ruling at all (D27), here, in
    /// [`Board::record_ruling`] and in [`Board::questions_on`]: any other login's is a plain
    /// comment, and its question stays open. On disk another login's ruling change reads as a
    /// plain ruling by the Engineer.
    ///
    /// A ruled question's time, [`RuledQuestion::at`], is the time the board last changed its
    /// ruling (ruling #1912): the ruling comment's `updated_at` on a forge, the newest ruling
    /// change file's time on disk. `since` keeps only those whose time is after it, so an edited
    /// ruling comes back with the newer time; a ruling whose time the board cannot tell is kept.
    /// In question order.
    ///
    /// Interface: `Board::rulings(since: Option<SystemTime>) -> Result<Vec<RuledQuestion>,
    /// PortError>`.
    ///
    /// A board that cannot list them answers [`PortError::Rejected`] unless it overrides this;
    /// every board zaf ships does, and the board contract holds each to the rules above.
    fn rulings(&self, since: Option<SystemTime>) -> Result<Vec<RuledQuestion>, PortError> {
        let _ = since;
        Err(PortError::Rejected(
            "this board cannot list the rulings".to_owned(),
        ))
    }

    /// Escalates `question` to the Engineer: a comment with the escalation's mark (on disk, a
    /// `comment` change with the same text, never a new kind), then the label `escalated`
    /// (design 0.6.2, D13 and I3). The comment goes first, so a write that dies between the two
    /// leaves a comment a second call labels. The question stays open, and its ticket held.
    ///
    /// The same escalation again writes nothing; a different one, where a trusted login already
    /// recorded one, is a [`PortError::Conflict`]. An escalation one of whose texts (who, why,
    /// the recommended answer) holds a line break is [`PortError::Rejected`], and nothing is
    /// written: its mark gives each one line.
    ///
    /// Interface: `Board::escalate(question: TicketId, escalation: &Escalation) -> Result<(),
    /// PortError>`.
    ///
    /// A board that cannot escalate answers [`PortError::Rejected`] unless it overrides this.
    fn escalate(&self, question: TicketId, escalation: &Escalation) -> Result<(), PortError> {
        let _ = escalation;
        Err(PortError::Rejected(format!(
            "this board cannot escalate {question}"
        )))
    }

    /// Every escalated question, open or answered, in id order, with its escalation and whether
    /// it is still open: a question with the label `escalated`, its mark read from a trusted
    /// login alone. A label with no readable trusted comment still counts, as
    /// [`Escalation::not_recorded`], so zaf fails closed (D13).
    ///
    /// Interface: `Board::escalations() -> Result<Vec<Escalated>, PortError>`.
    ///
    /// A board that cannot list them answers [`PortError::Rejected`] unless it overrides this:
    /// never none, which would read as nothing escalated.
    fn escalations(&self) -> Result<Vec<Escalated>, PortError> {
        Err(PortError::Rejected(
            "this board cannot list its escalations".to_owned(),
        ))
    }

    /// The open questions without the label `escalated` whose comments hold an escalation mark
    /// from a trusted login, in id order, each with that escalation: what a write that died
    /// between its comment and its label leaves. A mark from any other login is not one. The
    /// heal is `escalate(question, &escalation)` (design 0.6.2, D13).
    ///
    /// Interface: `Board::unlabelled_escalations() -> Result<Vec<(TicketId, Escalation)>,
    /// PortError>`.
    ///
    /// A board that cannot list them answers [`PortError::Rejected`] unless it overrides this:
    /// never none, which would read as nothing to heal.
    fn unlabelled_escalations(&self) -> Result<Vec<(TicketId, Escalation)>, PortError> {
        Err(PortError::Rejected(
            "this board cannot list its unlabelled escalations".to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests;
