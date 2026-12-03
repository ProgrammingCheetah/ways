//! An escalation comment left without its label, labelled at the next gather (design 0.6.2, D13).
//!
//! [`Board::escalate`] writes the comment first, then the label, so a write that dies between the
//! two leaves a question that records an escalation and is not yet held as escalated. Every
//! gather finds those ([`Board::unlabelled_escalations`], a trusted login's comments alone) and
//! escalates each again with the escalation it records: no second comment is written, only the
//! label put on. It runs before the other escalations of the gather, so the question is read as
//! escalated by them and by the Bookkeeper's batch, and is passed over.

use super::OnSight;
use crate::ports::Board;

/// Labels, at a gather, each open question whose escalation comment from a trusted login has no
/// `escalated` label. A question already labelled writes nothing.
pub fn heal_unlabelled_escalations(board: &dyn Board) -> OnSight {
    let mut done = OnSight::default();
    let unlabelled = match board.unlabelled_escalations() {
        Ok(unlabelled) => unlabelled,
        Err(error) => {
            done.failed.push(format!(
                "the escalation comments without their label could not be read, so none was \
                 labelled: {error}"
            ));
            return done;
        }
    };
    for (question, escalation) in unlabelled {
        match board.escalate(question, &escalation) {
            Ok(()) => done.escalated.push(format!(
                "labelled {question}: its escalation comment had no label"
            )),
            Err(error) => done.failed.push(format!(
                "{question} could not be labelled (its escalation comment had none): {error}"
            )),
        }
    }
    done
}

#[cfg(test)]
mod tests;
