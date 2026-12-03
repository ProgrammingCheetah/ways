//! The escalation document (design 0.6.2, D19): the open escalations, worked out from the board on
//! each call and never stored. The vocabulary's `escalation-document`.
//!
//! The board port is the only source. The document holds what the Engineer needs to answer each
//! open question (its text, the ticket it holds, why it was escalated, the recommended answer, the
//! questions that rest on it), and `zaf bookkeeper escalations` only prints it.

use std::collections::BTreeMap;

use crate::domain::{Escalated, QuestionText, TicketId};
use crate::ports::{Board, NewQuestion, PortError};

/// The open escalations, as `zaf bookkeeper escalations` prints them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EscalationDocument {
    /// Each open escalated question, in question order.
    pub entries: Vec<Escalated>,
    /// What each entry's question says and holds, by question number: one for every entry.
    pub asked: BTreeMap<TicketId, Asked>,
}

/// An escalated question as it was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The question's text.
    pub text: QuestionText,
    /// The ticket it holds, with its title, when its body names one.
    pub held: Option<(TicketId, String)>,
}

impl EscalationDocument {
    /// The open escalated questions that rest on `question`, in question order.
    pub fn resting_on(&self, question: TicketId) -> Vec<TicketId> {
        self.entries
            .iter()
            .filter(|entry| entry.escalation.rests_on.contains(&question))
            .map(|entry| entry.question)
            .collect()
    }
}

/// How the Engineer answers `question`: the ruling verb in their own terminal, or zaf's chair.
pub fn how_to_answer(question: TicketId) -> String {
    format!(
        "`zaf board ruling {} '<answer>'` in your own terminal, or in zaf's chair",
        question.get()
    )
}

/// The escalation document of `board`: its open escalations (D19).
///
/// # Errors
///
/// The board's own: a board that cannot list its escalations is never taken for one with none,
/// and a question or the ticket it holds that cannot be read fails the document whole.
pub fn escalation_document(board: &dyn Board) -> Result<EscalationDocument, PortError> {
    let mut entries: Vec<Escalated> = board
        .escalations()?
        .into_iter()
        .filter(|escalated| escalated.open)
        .collect();
    entries.sort_by_key(|entry| entry.question);
    entries.dedup_by_key(|entry| entry.question);
    let mut asked = BTreeMap::new();
    for entry in &entries {
        asked.insert(entry.question, read_question(board, entry.question)?);
    }
    Ok(EscalationDocument { entries, asked })
}

/// `question` as its ticket says it, and the ticket it holds.
fn read_question(board: &dyn Board, question: TicketId) -> Result<Asked, PortError> {
    let ticket = board.task(question)?;
    let text = QuestionText::from(NewQuestion::text_of(&ticket));
    let held = match NewQuestion::raised_on(ticket.body.as_str()) {
        Some(held) => {
            let held = board.task(held)?;
            Some((held.id, held.title.as_str().to_owned()))
        }
        None => None,
    };
    Ok(Asked { text, held })
}

#[cfg(test)]
mod tests;
