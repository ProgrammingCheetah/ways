//! Who each open question waits on, read once for a view (design 0.6.2, D21): the facts
//! [`waits_on`] takes, so the tick's waiting lines and `zaf epic wait` ask the one rule
//! (ruling #1926).

use crate::app::chair::ReleaseVersion;
use crate::domain::{TicketId, WaitsOn, waits_on};
use crate::ports::{Board, PortError};

/// What [`waits_on`] needs beside the question: whether the Bookkeeper is on, the version's
/// questions and the escalated ones.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Waits {
    enabled: bool,
    version_questions: Vec<TicketId>,
    escalated: Vec<TicketId>,
}

/// Open questions set apart by whom they wait on, each list in the order it was given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Split {
    /// The questions that wait on the Engineer.
    pub engineer: Vec<TicketId>,
    /// The questions that wait on the Bookkeeper.
    pub bookkeeper: Vec<TicketId>,
}

impl Waits {
    /// The Bookkeeper off: every question waits on the Engineer.
    #[must_use]
    pub fn off() -> Self {
        Self::default()
    }

    /// The facts as given.
    #[must_use]
    pub const fn new(
        enabled: bool,
        version_questions: Vec<TicketId>,
        escalated: Vec<TicketId>,
    ) -> Self {
        Self {
            enabled,
            version_questions,
            escalated,
        }
    }

    /// The facts as `board` holds them for `version`. With the Bookkeeper off nothing is read,
    /// so a view reads the board as it did before 0.6.2.
    ///
    /// Escalated is the label, or a trusted escalation comment a dying write left without it (D13):
    /// such a question waits on the Engineer, never in a batch, even while its heal has not run or
    /// failed, so zaf fails closed.
    ///
    /// # Errors
    ///
    /// A board that cannot list the version's questions or its escalations, labelled or not.
    pub fn read(
        board: &dyn Board,
        enabled: bool,
        version: &ReleaseVersion,
    ) -> Result<Self, PortError> {
        if !enabled {
            return Ok(Self::off());
        }
        let version_questions = super::rulings::version_questions(board, version)?;
        let mut escalated: Vec<TicketId> = board
            .escalations()?
            .into_iter()
            .map(|escalated| escalated.question)
            .collect();
        escalated.extend(
            board
                .unlabelled_escalations()?
                .into_iter()
                .map(|(question, _)| question),
        );
        Ok(Self::new(true, version_questions, escalated))
    }

    /// The escalated questions, open or answered.
    #[must_use]
    pub fn escalated(&self) -> &[TicketId] {
        &self.escalated
    }

    /// Whom `question` waits on.
    #[must_use]
    pub fn of(&self, question: TicketId) -> WaitsOn {
        waits_on(
            question,
            self.enabled,
            &self.version_questions,
            &self.escalated,
        )
    }

    /// `questions` set apart by whom each waits on.
    #[must_use]
    pub fn split(&self, questions: &[TicketId]) -> Split {
        let mut split = Split::default();
        for &question in questions {
            match self.of(question) {
                WaitsOn::Engineer => split.engineer.push(question),
                WaitsOn::Bookkeeper => split.bookkeeper.push(question),
            }
        }
        split
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeBoard;

    fn ids(numbers: &[u64]) -> Vec<TicketId> {
        numbers.iter().copied().map(TicketId::from).collect()
    }

    #[test]
    fn off_reads_nothing_and_leaves_every_question_with_the_engineer() {
        let board = FakeBoard::default();
        let waits =
            Waits::read(&board, false, &ReleaseVersion::from("0.6.2")).expect("off reads nothing");
        assert_eq!(waits, Waits::off());
        let split = waits.split(&ids(&[29, 30]));
        assert_eq!(split.engineer, ids(&[29, 30]));
        assert!(split.bookkeeper.is_empty());
    }

    #[test]
    fn split_keeps_escalated_and_other_versions_questions_with_the_engineer() {
        let waits = Waits::new(true, ids(&[30, 31, 32]), ids(&[31]));
        let split = waits.split(&ids(&[29, 30, 31, 32]));
        assert_eq!(split.engineer, ids(&[29, 31]));
        assert_eq!(split.bookkeeper, ids(&[30, 32]));
    }
}
