//! A getting-nowhere question after a Bookkeeper ruling, escalated on sight (design 0.6.2, D10).
//!
//! A ruling on a `Last run: <n>.` question starts the count again, so three more runs that get
//! nowhere ask again. The Bookkeeper may rule it once per ticket: when a getting-nowhere question
//! opens on a ticket whose last getting-nowhere question the Bookkeeper ruled, zaf escalates it.
//! A first one, or one the Engineer last ruled, waits for the Bookkeeper as any other question.
//!
//! The rulings are read through the cache by the caller's closure, and only when a question
//! could be escalated. Nothing is stored; a question already escalated is passed over.

use std::collections::BTreeSet;

use super::OnSight;
use crate::domain::answer_check::nowhere_again;
use crate::domain::{
    CauseMarker, Escalation, EscalationReason, Escalator, QuestionText, RuledQuestion, RulingText,
    Ticket, TicketId,
};
use crate::ports::{Board, NewQuestion, PortError};

/// Why a getting-nowhere question is escalated after a Bookkeeper ruling (D10).
pub const NOWHERE_AGAIN_REASON: &str = "the Bookkeeper ruled this once; it got nowhere again";

/// The recommended answer to such a question.
pub const NOWHERE_AGAIN_RECOMMENDED: &str = "Look at why the runs get nowhere first; \
     rule it only with a change that stops them.";

/// Whether `text` ends with the getting-nowhere marker.
fn is_nowhere(text: &str) -> bool {
    CauseMarker::of(&QuestionText::from(text)) == Some(CauseMarker::Nowhere)
}

/// The ticket the question `open` was raised on, as its body names it.
fn raised_on(open: &Ticket) -> Option<TicketId> {
    NewQuestion::raised_on(open.body.as_str())
}

/// Escalates, at a gather, each getting-nowhere question of `questions` (the open questions)
/// whose ticket's last getting-nowhere question, among the ruled ones `rulings` reads, the
/// Bookkeeper ruled (D10). A question already escalated is passed over.
pub fn escalate_nowhere_again(
    board: &dyn Board,
    questions: &[Ticket],
    rulings: &dyn Fn() -> Result<Vec<RuledQuestion>, PortError>,
) -> OnSight {
    let mut done = OnSight::default();
    let candidates: Vec<(&Ticket, TicketId)> = questions
        .iter()
        .filter(|ticket| is_nowhere(NewQuestion::text_of(ticket)))
        .filter_map(|ticket| Some((ticket, raised_on(ticket)?)))
        .collect();
    if candidates.is_empty() {
        return done;
    }
    let escalated: BTreeSet<TicketId> = match board.escalations() {
        Ok(escalated) => escalated.iter().map(|entry| entry.question).collect(),
        Err(error) => {
            done.failed.push(format!(
                "the escalations could not be read, so no getting-nowhere question was \
                 escalated: {error}"
            ));
            return done;
        }
    };
    let candidates: Vec<_> = candidates
        .into_iter()
        .filter(|(ticket, _)| !escalated.contains(&ticket.id))
        .collect();
    if candidates.is_empty() {
        return done;
    }
    let ruled = match rulings() {
        Ok(ruled) => ruled,
        Err(error) => {
            done.failed.push(format!(
                "the rulings could not be read, so no getting-nowhere question was escalated: \
                 {error}"
            ));
            return done;
        }
    };
    for (ticket, on) in candidates {
        // The answer set's check reads the same rule, so a question raised after this gather is
        // never ruled a second time either.
        let Some(last) = nowhere_again(ticket.id, on, &ruled) else {
            continue;
        };
        let escalation = Escalation {
            by: Escalator::Zaf,
            reason: EscalationReason::from(NOWHERE_AGAIN_REASON),
            recommended: RulingText::from(NOWHERE_AGAIN_RECOMMENDED),
            rests_on: vec![last.question],
        };
        match board.escalate(ticket.id, &escalation) {
            Ok(()) => done.escalated.push(format!(
                "escalated {}: the Bookkeeper ruled {} once and it got nowhere again",
                ticket.id, last.question
            )),
            Err(error) => done.failed.push(format!(
                "{} could not be escalated (it got nowhere again): {error}",
                ticket.id
            )),
        }
    }
    done
}

#[cfg(test)]
mod tests;
