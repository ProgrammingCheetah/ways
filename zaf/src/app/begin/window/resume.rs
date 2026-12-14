//! What `zaf begin --version <v>` does first with the window sessions that ended (0.6.4 D21).
//!
//! The chair is gone when a window's session ends, so nobody asked for the signature. The next
//! `zaf begin` reads the version's records and, for each ended one, asks `Sign <path>? [Y/n]`
//! about its document, then removes the record. The app acts; the CLI only supplies the asking.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{WindowState, records, remove};
use crate::app::begin::{CompleteError, Completion, complete_phase_checked};
use crate::app::release::ReleaseFolder;
use crate::ports::Board;

/// What became of one ended record.
#[derive(Debug)]
pub struct Resumed {
    /// The record's path.
    pub record: PathBuf,
    /// What checking and signing its document came to.
    pub completion: Result<Completion, CompleteError>,
    /// Whether the record was removed: it is once the question was answered or needed none.
    pub removed: bool,
}

/// Asks about the document of each ended record of `version` under `state_dir`, in the order of
/// the records' paths, through `ask` (the prompt in, the line answered out). A record is removed
/// once its question is answered, signed or not, or when its document was signed already; one
/// whose output is missing, or whose document changed during the prompt, stays for the next run.
/// Records not ended are left alone.
pub fn resume_ended(
    board: &dyn Board,
    folder: &ReleaseFolder,
    state_dir: &Path,
    version: &str,
    at: SystemTime,
    refusal: &dyn Fn() -> Option<String>,
    ask: &dyn Fn(&str) -> io::Result<String>,
) -> Vec<Resumed> {
    records(state_dir, version)
        .into_iter()
        .filter(|(_, record)| matches!(record.state, WindowState::Ended { .. }))
        .map(|(path, record)| {
            let completion =
                complete_phase_checked(board, folder, version, record.phase, at, refusal, ask);
            let answered = matches!(
                completion,
                Ok(Completion::Signed(_) | Completion::NotSigned(_))
            );
            let removed = answered && remove(&path).is_ok();
            Resumed {
                record: path,
                completion,
                removed,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
