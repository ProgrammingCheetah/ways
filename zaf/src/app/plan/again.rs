//! `zaf plan again`: a comment on the epic that asks for planning once more (0.6.3 design D7,
//! the plan-again mark I2).
//!
//! The verb only writes the mark; the tick alone acts on it (command and reaction kept apart).
//! The boards read the mark, from a trusted login ([`Board::trusted_logins`]) alone.

pub use crate::domain::{PLAN_AGAIN_MARK, PlanAgain};
use crate::domain::{RulingText, TicketId};
use crate::ports::{Board, PortError};

/// Post the mark on `epic`, with `note` after it.
///
/// The comment is the mark on its own line, then the note when it holds more than blanks.
pub fn plan_again(
    board: &dyn Board,
    epic: TicketId,
    note: Option<&RulingText>,
) -> Result<(), PortError> {
    board.comment(epic, &comment_text(note))
}

/// The comment's text: the mark, then the note on the line after it.
fn comment_text(note: Option<&RulingText>) -> String {
    match note
        .map(|note| note.as_str().trim())
        .filter(|note| !note.is_empty())
    {
        Some(note) => format!("{PLAN_AGAIN_MARK}\n{note}"),
        None => PLAN_AGAIN_MARK.to_owned(),
    }
}

/// The newest mark on the open epic `epic` from a trusted login, or none.
pub fn read_plan_again(board: &dyn Board, epic: TicketId) -> Result<Option<PlanAgain>, PortError> {
    Ok(board.epic(epic)?.plan_again)
}

#[cfg(test)]
mod tests;
