//! What `zaf begin --version <v>` does first with the window sessions that ended (0.6.4 D21).
//!
//! The chair is gone when a window's session ends, so nobody asked for the signature. The next
//! `zaf begin` reads the version's records and, for each ended one, asks `Sign <path>? [Y/n]`
//! about its document, then removes the record. The app acts; the CLI only supplies the asking.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{WindowEnd, WindowRecord, WindowState, records, remove};
use crate::app::begin::{CompleteError, Completion, EndSteps, complete_phase_checked, is_ready};
use crate::app::release::ReleaseFolder;
use crate::ports::{Board, Holder};

/// The first record of `version` under `state_dir` whose session still runs: its state is
/// `Running` and `alive` says its process does (a reused process number is no session). `begin`
/// opens no second session while this finds one.
pub fn running_session(
    state_dir: &Path,
    version: &str,
    alive: &dyn Fn(&Holder) -> bool,
) -> Option<(PathBuf, WindowRecord)> {
    records(state_dir, version).into_iter().find(
        |(_, record)| matches!(&record.state, WindowState::Running { process } if alive(process)),
    )
}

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

/// Asks about the document of each ended record that said it was ready of `version` under `state_dir`, in the order of
/// the records' paths, through `ask` (the prompt in, the line answered out), with the end's
/// `steps` (`complete_phase_checked`). A record is removed
/// once its question is answered, signed or not, or when its document was signed already; one
/// whose output is missing, or whose document changed during the prompt, stays for the next run.
/// Records not ended are left alone.
pub fn resume_ended(
    board: &dyn Board,
    folder: &ReleaseFolder,
    state_dir: &Path,
    version: &str,
    at: SystemTime,
    steps: &EndSteps<'_>,
    ask: &dyn Fn(&str) -> io::Result<String>,
) -> Vec<Resumed> {
    records(state_dir, version)
        .into_iter()
        .filter(|(_, record)| said_ready(record))
        .map(|(path, record)| {
            let completion =
                complete_phase_checked(board, folder, version, record.phase, at, steps, ask);
            let answered = matches!(
                completion,
                Ok(Completion::Signed(..) | Completion::NotSigned(_))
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

/// Whether `record` is an ended session that said it was ready (D20): it wrote its ready file, or
/// its action exited 0. One closed half-way (hung up, or a failed code, with no ready file) is
/// never asked about, the chair's own rule for the same question.
fn said_ready(record: &WindowRecord) -> bool {
    let WindowState::Ended { end } = &record.state else {
        return false;
    };
    let ready = record.env.ready.as_deref().is_some_and(is_ready);
    ready || *end == WindowEnd::Code(0)
}

#[cfg(test)]
mod tests;
