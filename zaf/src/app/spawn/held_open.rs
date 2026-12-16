//! Which held epics the Engineer was already told of, so that an epic the board will not close is
//! one problem, shown once, and not a line at every tick (0.6.5 design D7).
//!
//! The file is a cache of the lines the last tick found. Losing it, or failing to read or write
//! it, only says a line again.

use std::path::Path;

use super::tick::{Closing, Unclosed};

/// The file of the lines last found, in the state folder.
const HELD_OPEN_FILE: &str = "epics-held-open";

/// `closed` without each held epic whose line the last tick already found, keeping the lines found
/// now for the next one. An epic whose open dependencies changed has a new line, so it is said
/// again; one no longer held is forgotten.
pub(super) fn unsaid(state_dir: &Path, closed: Vec<Closing>) -> Vec<Closing> {
    let path = state_dir.join(HELD_OPEN_FILE);
    let said = std::fs::read_to_string(&path).unwrap_or_default();
    let held = |closing: &Closing| matches!(closing.outcome, Err(Unclosed::HeldOpen(_)));
    let found: String = closed
        .iter()
        .filter(|closing| held(closing))
        .map(|closing| format!("{}\n", closing.line()))
        .collect();
    if found != said {
        // A write that fails leaves the old lines, so the next tick says the line again.
        let _ = std::fs::write(&path, found);
    }
    closed
        .into_iter()
        .filter(|closing| !held(closing) || !said.lines().any(|line| line == closing.line()))
        .collect()
}
