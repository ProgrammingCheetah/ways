//! Archiving a version: what the chair previews and what `version.archive` does (0.6.5 design
//! D34, D35, D29, M12).
//!
//! `archive` is a function, not a verb or a tool: archiving is the chair's alone (D35). It writes
//! the version's table in the versions file first, and only then stops that version's running
//! tasks (D34); the entry is what ends the scheduler that builds the version, on its next tick.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use toml_edit::{DocumentMut, Item, Table, value};

use crate::app::chair::{ChairState, EpicView, SquareState};
use crate::app::spawn::Released;
use crate::app::spawn::stop::build::{Failure, stop_tasks};
use crate::app::spawn::stop::{Processes, StoppedRun};
use crate::app::versions::Versions;
use crate::domain::{EpicStage, ReleaseVersion, TicketId, VersionState};
use crate::ports::Board;

#[cfg(test)]
mod tests;

/// What archiving a version would end, for the chair to show before it asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivePreview {
    /// The version.
    pub version: ReleaseVersion,
    /// What the Engineer reads for it (0.6.6 D9).
    pub name: String,
    /// Its epics.
    pub epics: usize,
    /// Those that are done.
    pub done: usize,
    /// The tickets with an instance running.
    pub running: Vec<TicketId>,
    /// Its open pull requests.
    pub pull_requests: usize,
    /// Its open questions.
    pub questions: usize,
}

/// What archiving `version` would end, read from `state` (D35): its epics and how many are
/// done, the tasks with a phase running, its open pull requests and the questions raised on its
/// epics or their tasks, which leave Waiting on You. It stops nothing and writes nothing.
pub fn preview(state: &ChairState, version: &ReleaseVersion) -> ArchivePreview {
    let epics: Vec<&EpicView> = state
        .epics
        .iter()
        .filter(|epic| epic.release.as_ref() == Some(version))
        .collect();
    let mut tickets: BTreeSet<TicketId> = BTreeSet::new();
    let mut running = Vec::new();
    let mut pull_requests = 0;
    for epic in &epics {
        tickets.insert(epic.number);
        for square in &epic.squares {
            tickets.insert(square.ticket);
            if square.state == SquareState::Running {
                running.push(square.ticket);
            }
            if square.state != SquareState::Done && square.pull_request.is_some() {
                pull_requests += 1;
            }
        }
    }
    running.sort();
    running.dedup();
    let questions = state
        .inbox
        .iter()
        .filter_map(|item| item.question.as_ref())
        .filter(|question| question.raised_on.is_some_and(|on| tickets.contains(&on)))
        .count();
    ArchivePreview {
        version: version.clone(),
        name: state.release_name(version),
        epics: epics.len(),
        done: epics
            .iter()
            .filter(|epic| epic.stage == EpicStage::Done)
            .count(),
        running,
        pull_requests,
        questions,
    }
}

/// What an archive did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Archived {
    /// The instances that were running and were ended.
    pub stopped: Vec<StoppedRun>,
    /// The tasks freed from them.
    pub released: Vec<Released>,
    /// What could not be done; the rest was.
    pub failures: Vec<Failure>,
}

/// Why a version was not archived.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ArchiveRefusal {
    /// The version is archived already (D34).
    #[error("{0} is already archived")]
    AlreadyArchived(ReleaseVersion),
    /// The version's state cannot be read (D35).
    #[error("the state of {version} cannot be read: {reason}")]
    StateUnreadable {
        /// The version.
        version: ReleaseVersion,
        /// Why, in plain words.
        reason: String,
    },
    /// The archive entry could not be written (D29).
    #[error("the archive entry of {version} could not be written: {reason}")]
    EntryNotWritten {
        /// The version.
        version: ReleaseVersion,
        /// Why, in plain words.
        reason: String,
    },
}

/// Stops what a version has running: its instances, phases and local CI runs, freeing their
/// claims.
pub trait StopVersion {
    /// Stops all of `version`'s runs and frees their claims.
    fn stop_version(&self, version: &ReleaseVersion) -> Archived;
}

/// The stop of one version's running tasks, through the build stop ([`stop_tasks`]): every other
/// version's runs, the scheduler and the build's mark are left alone.
pub struct StopVersionTasks<'a> {
    /// The state folder of the build.
    pub state_dir: &'a Path,
    /// The board, whose claims are freed.
    pub board: &'a dyn Board,
    /// The process table.
    pub processes: &'a dyn Processes,
    /// How long a run gets after `SIGTERM`.
    pub grace: Duration,
    /// The tasks of a version, as the board's epics place them.
    pub tasks_of: &'a dyn Fn(&ReleaseVersion) -> BTreeSet<TicketId>,
}

impl StopVersion for StopVersionTasks<'_> {
    fn stop_version(&self, version: &ReleaseVersion) -> Archived {
        let tasks = (self.tasks_of)(version);
        match stop_tasks(
            self.state_dir,
            &tasks,
            self.board,
            self.processes,
            self.grace,
        ) {
            Ok(stopped) => Archived {
                stopped: stopped.runs,
                released: stopped.released,
                failures: stopped.failures,
            },
            Err(error) => Archived {
                stopped: Vec::new(),
                released: Vec::new(),
                failures: vec![Failure::Record {
                    run_dir: self.state_dir.to_path_buf(),
                    reason: error.to_string(),
                }],
            },
        }
    }
}

/// Archives `version`: writes its entry in `entries` (the versions file) at `at`, and only then
/// stops what runs under it with `stop` (D34).
///
/// A version that is archived already, or whose state cannot be read, is refused and nothing is
/// written or stopped. An entry that cannot be written is refused too, and nothing is stopped.
/// What `stop` could not stop is in the result's `failures`; the entry stays.
pub fn archive(
    versions: &Versions,
    version: &ReleaseVersion,
    stop: &dyn StopVersion,
    entries: &Path,
    at: SystemTime,
) -> Result<Archived, ArchiveRefusal> {
    match versions.state(version) {
        VersionState::Active => {}
        VersionState::Archived(_) => return Err(ArchiveRefusal::AlreadyArchived(version.clone())),
        VersionState::Unknown(reason) => {
            return Err(ArchiveRefusal::StateUnreadable {
                version: version.clone(),
                reason,
            });
        }
    }
    write_entry(entries, version, at).map_err(|reason| ArchiveRefusal::EntryNotWritten {
        version: version.clone(),
        reason,
    })?;
    Ok(stop.stop_version(version))
}

/// Writes the table of `version` in `entries`, keeping every other table: `state = "archived"` and
/// `at`, the time as RFC 3339 text in UTC (the text form is #2839's to rule).
fn write_entry(entries: &Path, version: &ReleaseVersion, at: SystemTime) -> Result<(), String> {
    let mut document = read_document(entries)?;
    let mut table = Table::new();
    table["state"] = value("archived");
    table["at"] = value(humantime::format_rfc3339_seconds(at).to_string());
    document[version.as_str()] = Item::Table(table);
    write_document(entries, &document)
}

/// Moves the table of `from` in `entries` (the versions file) to `to`, leaving every other table
/// as it is. No file, or no table of `from`, is left alone.
pub fn rename_entry(
    entries: &Path,
    from: &ReleaseVersion,
    to: &ReleaseVersion,
) -> Result<(), String> {
    let mut document = read_document(entries)?;
    let Some(entry) = document.remove(from.as_str()) else {
        return Ok(());
    };
    document.insert(to.as_str(), entry);
    write_document(entries, &document)
}

/// The versions file at `entries`; a missing one is empty.
fn read_document(entries: &Path) -> Result<DocumentMut, String> {
    let text = match std::fs::read_to_string(entries) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("{} cannot be read: {error}", entries.display())),
    };
    text.parse()
        .map_err(|error| format!("{} is not TOML: {error}", entries.display()))
}

/// Writes `document` as the versions file at `entries`, whole.
fn write_document(entries: &Path, document: &DocumentMut) -> Result<(), String> {
    if let Some(parent) = entries.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{} cannot be made: {error}", parent.display()))?;
    }
    let mut partial = entries.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    std::fs::write(&partial, document.to_string())
        .and_then(|()| std::fs::rename(&partial, entries))
        .map_err(|error| format!("{} cannot be written: {error}", entries.display()))
}
