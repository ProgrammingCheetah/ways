//! Who a question waits on, the Engineer or the Bookkeeper (design 0.6.2, D21). The vocabulary's
//! `question.waits-on`.
//!
//! Every view that sets the Bookkeeper's questions apart calls this one rule (ruling #1926): the
//! tick's waiting lines and `zaf epic wait` among them.

use crate::domain::TicketId;

/// Whom an open question waits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitsOn {
    /// The Engineer: the Bookkeeper is off, or the question was escalated, or it is not one of
    /// the version's questions.
    Engineer,
    /// The Bookkeeper: it is on, and the question is one of the version's, not escalated.
    Bookkeeper,
}

/// Whom `question` waits on, given whether the Bookkeeper is `enabled`, the version's questions
/// and the escalated ones (D21).
///
/// With the Bookkeeper off every question waits on the Engineer, as before 0.6.2. With it on, an
/// escalated question and a question of another version wait on the Engineer, and the rest of
/// the version's questions wait on the Bookkeeper. An escalation wins over the version: the
/// Bookkeeper handed that question to the Engineer.
#[must_use]
pub fn waits_on(
    question: TicketId,
    enabled: bool,
    version_questions: &[TicketId],
    escalated: &[TicketId],
) -> WaitsOn {
    if enabled && !escalated.contains(&question) && version_questions.contains(&question) {
        WaitsOn::Bookkeeper
    } else {
        WaitsOn::Engineer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(numbers: &[u64]) -> Vec<TicketId> {
        numbers.iter().copied().map(TicketId::from).collect()
    }

    #[test]
    fn waits_on_is_the_engineer_while_the_bookkeeper_is_off() {
        let version = ids(&[30, 31]);
        for question in [30, 31, 99] {
            assert_eq!(
                waits_on(TicketId::from(question), false, &version, &[]),
                WaitsOn::Engineer
            );
        }
    }

    #[test]
    fn waits_on_is_the_bookkeeper_for_a_version_question() {
        let version = ids(&[30, 31]);
        assert_eq!(
            waits_on(TicketId::from(30), true, &version, &[]),
            WaitsOn::Bookkeeper
        );
    }

    #[test]
    fn waits_on_is_the_engineer_for_an_escalated_question() {
        let version = ids(&[30, 31]);
        assert_eq!(
            waits_on(TicketId::from(31), true, &version, &ids(&[31])),
            WaitsOn::Engineer
        );
    }

    #[test]
    fn waits_on_is_the_engineer_for_another_versions_question() {
        let version = ids(&[30, 31]);
        assert_eq!(
            waits_on(TicketId::from(99), true, &version, &[]),
            WaitsOn::Engineer
        );
    }
}
