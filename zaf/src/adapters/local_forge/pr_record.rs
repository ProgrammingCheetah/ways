//! The local forge's pull request records (0.6.1 D5, I3): `<state>/forge/prs/<n>.toml`, one per
//! pull request.
//!
//! This module alone knows the record's layout. The encoding is ruling #1547:
//!
//! ```toml
//! head = "feature/0.6.1-1414-1614"   # the branch it carries
//! base = "feature/0.6.1"             # the branch it merges into
//! title = "The local forge"
//! body = "What it does."
//! opened = 2026-11-26T10:00:00Z      # a TOML offset datetime, in UTC
//! merged = "4b5028d4…"               # the squash commit; absent until merged
//! handoff = "The hand-off."          # absent until one is set
//! ```
//!
//! A key the record does not know, or a time not in UTC, is refused on read. `<n>` is taken by
//! exclusive create: a writer that finds the number taken tries the next. A record is written
//! whole to a temporary file first, so a reader never sees half of one, and a change to one is
//! made under an OS lock on `<n>.toml.lock`, released when the writer ends, even by a crash.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use toml::value::Datetime;

use super::check_record::{Timestamp, datetime_of, timestamp_of};
use crate::ports::{BranchName, CommitId, PortError, PrBody, PrNumber, PrTitle};

/// The folder under the forge's records that holds the pull request records.
const PRS_DIR: &str = "prs";

/// The lock a new pull request is opened under, so two opens for one head make one.
const OPEN_LOCK: &str = "open.lock";

/// One pull request, as its record holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PrRecord {
    /// The branch it carries.
    pub head: BranchName,
    /// The branch it merges into.
    pub base: BranchName,
    /// Its title.
    pub title: PrTitle,
    /// Its body.
    pub body: PrBody,
    /// When it opened.
    pub opened: Timestamp,
    /// The squash commit it merged as; none while it is open.
    pub merged: Option<CommitId>,
    /// Its hand-off; none until one is set.
    pub handoff: Option<String>,
}

/// The record file of `pr` under the forge's records folder `records`.
pub(super) fn path(records: &Path, pr: PrNumber) -> PathBuf {
    records.join(PRS_DIR).join(format!("{}.toml", pr.get()))
}

/// The record of `pr`: [`PortError::NotFound`] when it has none, [`PortError::Backend`] when
/// the file cannot be read as a record.
pub(super) fn read(records: &Path, pr: PrNumber) -> Result<PrRecord, PortError> {
    let file = path(records, pr);
    let text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(PortError::NotFound(format!("pull request {pr}")));
        }
        Err(error) => return Err(backend(&file, &error)),
    };
    decode(&text).map_err(|error| backend(&file, &error))
}

/// Every pull request with a record, lowest number first.
pub(super) fn numbers(records: &Path) -> Result<Vec<PrNumber>, PortError> {
    let dir = records.join(PRS_DIR);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(backend(&dir, &error)),
    };
    let mut numbers: Vec<PrNumber> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let stem = name.to_str()?.strip_suffix(".toml")?;
            let plain = !stem.is_empty() && stem.bytes().all(|byte| byte.is_ascii_digit());
            plain.then(|| stem.parse::<u64>().ok()).flatten()
        })
        .map(PrNumber::from)
        .collect();
    numbers.sort();
    Ok(numbers)
}

/// Opens a pull request: under the open lock, `found` reads the records and answers the one
/// already open for the record's head, if any; with none, `record` is written under the next
/// free number, taken by exclusive create. Answers the number and whether it is new.
pub(super) fn open(
    records: &Path,
    record: &PrRecord,
    found: impl FnOnce() -> Result<Option<PrNumber>, PortError>,
) -> Result<(PrNumber, bool), PortError> {
    let dir = records.join(PRS_DIR);
    fs::create_dir_all(&dir).map_err(|error| backend(&dir, &error))?;
    let _lock = lock(&dir.join(OPEN_LOCK))?;
    if let Some(pr) = found()? {
        return Ok((pr, false));
    }
    let text = encode(record).map_err(|error| backend(&dir, &error))?;
    let temporary = dir.join(format!("open.{}.tmp", std::process::id()));
    write_synced(&temporary, &text).map_err(|error| backend(&temporary, &error))?;
    let next = numbers(records)?.last().map_or(1, |pr| pr.get() + 1);
    let taken = (next..).map(PrNumber::from).find_map(|pr| {
        // A hard link fails when the name is taken: an exclusive create of a whole file.
        match fs::hard_link(&temporary, path(records, pr)) {
            Ok(()) => Some(Ok(pr)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => None,
            Err(error) => Some(Err(backend(&path(records, pr), &error))),
        }
    });
    let _ = fs::remove_file(&temporary);
    taken
        .unwrap_or_else(|| {
            Err(PortError::Backend(
                "no pull request number is free".to_owned(),
            ))
        })
        .map(|pr| (pr, true))
}

/// Changes the record of `pr` with `change`, under the record's lock, and writes it back when
/// `change` succeeds; a failed change writes nothing. Answers what `change` answered.
pub(super) fn update<T>(
    records: &Path,
    pr: PrNumber,
    change: impl FnOnce(&mut PrRecord) -> Result<T, PortError>,
) -> Result<T, PortError> {
    let file = path(records, pr);
    let mut lock_name = file.clone().into_os_string();
    lock_name.push(".lock");
    let _lock = lock(Path::new(&lock_name))?;
    let mut record = read(records, pr)?;
    let answer = change(&mut record)?;
    let text = encode(&record).map_err(|error| backend(&file, &error))?;
    let mut temporary = file.clone().into_os_string();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = PathBuf::from(temporary);
    let written = write_synced(&temporary, &text).and_then(|()| fs::rename(&temporary, &file));
    if let Err(error) = written {
        let _ = fs::remove_file(&temporary);
        return Err(backend(&file, &error));
    }
    Ok(answer)
}

/// Takes the OS lock on the file `at`, made when missing; held until the file it answers drops.
fn lock(at: &Path) -> Result<File, PortError> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(at)
        .map_err(|error| backend(at, &error))?;
    file.lock().map_err(|error| backend(at, &error))?;
    Ok(file)
}

/// Writes `text` to a new file at `path` and syncs it.
fn write_synced(path: &Path, text: &str) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// The record as the file holds it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    head: String,
    base: String,
    title: String,
    body: String,
    opened: Datetime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    merged: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    handoff: Option<String>,
}

/// The record's file text.
fn encode(record: &PrRecord) -> io::Result<String> {
    let stored = Stored {
        head: record.head.as_str().to_owned(),
        base: record.base.as_str().to_owned(),
        title: record.title.as_str().to_owned(),
        body: record.body.as_str().to_owned(),
        opened: datetime_of(record.opened)?,
        merged: record.merged.as_ref().map(|id| id.as_str().to_owned()),
        handoff: record.handoff.clone(),
    };
    toml::to_string(&stored).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// The record a file's text holds.
fn decode(text: &str) -> io::Result<PrRecord> {
    let stored: Stored =
        toml::from_str(text).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(PrRecord {
        head: BranchName::from(stored.head),
        base: BranchName::from(stored.base),
        title: PrTitle::from(stored.title),
        body: PrBody::from(stored.body),
        opened: timestamp_of(&stored.opened)?,
        merged: stored.merged.map(CommitId::from),
        handoff: stored.handoff,
    })
}

/// A record that could not be read or written, naming its file.
fn backend(file: &Path, error: &io::Error) -> PortError {
    PortError::Backend(format!(
        "the local forge's record {}: {error}",
        file.display()
    ))
}

#[cfg(test)]
mod tests;
