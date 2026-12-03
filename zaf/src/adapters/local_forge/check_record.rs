//! The local forge's check records (0.6.1 D5, D6, I3): `<state>/forge/checks/<commit>.toml`, one
//! per commit, holding the run's state, its output, its times and its run folder, so a pending
//! record whose run is no longer alive reads as no record (QA C12).
//!
//! This module alone knows the record's layout: the local CI writes through [`write_check`] and
//! the local forge reads through [`read_check`]. Both take the forge's records folder,
//! `<state>/forge`, whose parent is the state folder the record's `run` is relative to.
//!
//! The encoding is ruling #1546:
//!
//! ```toml
//! state = "pass"                       # "pending", "pass" or "fail"
//! output = "/abs/or/relative/output"   # the file the gate's output goes to
//! started = 2026-11-26T10:00:00Z       # TOML offset datetimes, in UTC
//! ended = 2026-11-26T10:04:31.5Z       # absent while the run is pending
//! run = "runs/ci-0001"                 # the run folder, relative to <state>
//! ```
//!
//! A key the record does not know, a time not in UTC, or a `run` that is absolute or climbs out
//! with `..` is refused on read, and the record then reads as none.
//!
//! A run is alive while any process group its run folder records (I10, `groups`, one id per line)
//! still has a process. The CI records its group before it writes the pending record, so a
//! pending record whose folder records no group, or only gone ones, is a run that stopped or
//! crashed: it reads as none and the tick starts it again.
//!
//! Writing is exclusive per commit: a writer holds an OS lock on `<commit>.toml.lock` (released
//! when the writer ends, even by a crash), writes a temporary file beside the record and renames
//! it over the record, so a reader never sees half a record.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use toml::value::{Date, Datetime, Offset, Time};

use crate::domain::Pid;
use crate::ports::{CheckState, CommitId};

/// The folder under the forge's records that holds the check records.
const CHECKS_DIR: &str = "checks";

/// The file in a run folder that records the run's process groups, one id per line (I10).
const GROUPS_FILE: &str = "groups";

/// A moment a check run started or ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(SystemTime);

impl Timestamp {
    /// The moment `at`.
    pub fn new(at: SystemTime) -> Self {
        Self(at)
    }

    /// The moment.
    pub fn at(self) -> SystemTime {
        self.0
    }
}

/// One commit's check run, as its record holds it: its `state`, pending while the run is going,
/// then passed or failed; the file its gate's `output` goes to; when it `started`, and when it
/// `ended` (`None` while it runs); and its `run` folder, relative to the state folder, which holds
/// its process groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckRecord {
    pub state: CheckState,
    pub output: PathBuf,
    pub started: Timestamp,
    pub ended: Option<Timestamp>,
    pub run: PathBuf,
}

/// The record of `commit` under the forge's records folder `records` (`<state>/forge`); `None`
/// when it has none, when it cannot be read as a record, or when its run is pending and no
/// longer alive.
pub fn read_check(records: &Path, commit: &CommitId) -> Option<CheckRecord> {
    let path = record_path(records, commit).ok()?;
    let text = fs::read_to_string(path).ok()?;
    let record = decode(&text).ok()?;
    if record.state == CheckState::Pending && !run_alive(&state_dir(records).join(&record.run)) {
        return None;
    }
    Some(record)
}

/// Every commit that has a record file under the forge's records folder `records`, in no set
/// order; a file whose name is not a commit id is passed over. [`read_check`] reads each.
pub fn recorded(records: &Path) -> Vec<CommitId> {
    let Ok(entries) = fs::read_dir(records.join(CHECKS_DIR)) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let commit = CommitId::from(name.to_str()?.strip_suffix(".toml")?);
            record_path(records, &commit).is_ok().then_some(commit)
        })
        .collect()
}

/// The file `record`'s gate output goes to: its `output` when absolute, else that path under the
/// state folder the forge's records folder `records` lies in.
pub fn output_path(records: &Path, record: &CheckRecord) -> PathBuf {
    state_dir(records).join(&record.output)
}

/// Writes `record` as the record of `commit` under the forge's records folder `records`
/// (`<state>/forge`), replacing the one it has, one writer per commit at a time. A commit id that
/// is not a plain file name, or a record whose `run` is not a path inside the state folder, is
/// refused and nothing is written.
pub fn write_check(records: &Path, commit: &CommitId, record: &CheckRecord) -> io::Result<()> {
    let path = record_path(records, commit)?;
    let text = encode(record)?;
    let dir = records.join(CHECKS_DIR);
    fs::create_dir_all(&dir)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(format!("{commit}.toml.lock")))?;
    lock.lock()?;
    let temporary = dir.join(format!("{commit}.toml.{}.tmp", std::process::id()));
    let written = write_synced(&temporary, &text).and_then(|()| fs::rename(&temporary, &path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// The record file of `commit`; refused when the id is not one plain file name.
fn record_path(records: &Path, commit: &CommitId) -> io::Result<PathBuf> {
    let name = commit.to_string();
    let plain = !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
    if !plain {
        return Err(invalid(format!(
            "{name:?} is not a commit id a record can be named by"
        )));
    }
    Ok(records.join(CHECKS_DIR).join(format!("{name}.toml")))
}

/// The state folder the forge's records folder lies in.
fn state_dir(records: &Path) -> &Path {
    records.parent().unwrap_or(records)
}

/// Writes `text` to a new file at `path` and syncs it.
fn write_synced(path: &Path, text: &str) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// Whether the run folder `run` records a process group that still has a process.
fn run_alive(run: &Path) -> bool {
    let Ok(text) = fs::read_to_string(run.join(GROUPS_FILE)) else {
        return false;
    };
    text.lines().filter_map(Pid::parse).any(group_alive)
}

/// Whether the process group `group` still has a process: signal 0 reaches it, or it exists but
/// is another user's.
fn group_alive(group: Pid) -> bool {
    let Ok(group) = libc::pid_t::try_from(group.get()) else {
        return false;
    };
    // SAFETY: `killpg` with signal 0 takes plain values, sends nothing and touches no memory.
    let answer = unsafe { libc::killpg(group, 0) };
    answer == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// The record as the file holds it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    state: StoredState,
    output: PathBuf,
    started: Datetime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended: Option<Datetime>,
    run: PathBuf,
}

/// A record's `state`, as the file spells it.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum StoredState {
    Pending,
    Pass,
    Fail,
}

impl From<CheckState> for StoredState {
    fn from(state: CheckState) -> Self {
        match state {
            CheckState::Pending => Self::Pending,
            CheckState::Passed => Self::Pass,
            CheckState::Failed => Self::Fail,
        }
    }
}

impl From<StoredState> for CheckState {
    fn from(state: StoredState) -> Self {
        match state {
            StoredState::Pending => Self::Pending,
            StoredState::Pass => Self::Passed,
            StoredState::Fail => Self::Failed,
        }
    }
}

/// The record's file text.
fn encode(record: &CheckRecord) -> io::Result<String> {
    inside_state(&record.run)?;
    let stored = Stored {
        state: record.state.into(),
        output: record.output.clone(),
        started: datetime_of(record.started)?,
        ended: record.ended.map(datetime_of).transpose()?,
        run: record.run.clone(),
    };
    toml::to_string(&stored).map_err(|source| invalid(source.to_string()))
}

/// The record a file's text holds.
fn decode(text: &str) -> io::Result<CheckRecord> {
    let stored: Stored = toml::from_str(text).map_err(|source| invalid(source.to_string()))?;
    inside_state(&stored.run)?;
    Ok(CheckRecord {
        state: stored.state.into(),
        output: stored.output,
        started: timestamp_of(&stored.started)?,
        ended: stored.ended.as_ref().map(timestamp_of).transpose()?,
        run: stored.run,
    })
}

/// Refuses a run folder that is not a relative path staying inside the state folder.
fn inside_state(run: &Path) -> io::Result<()> {
    let inside = run.components().next().is_some()
        && run
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    if inside {
        Ok(())
    } else {
        Err(invalid(format!(
            "the run folder {} is not a path inside the state folder",
            run.display()
        )))
    }
}

/// The TOML offset datetime, in UTC, of `at`.
pub(super) fn datetime_of(at: Timestamp) -> io::Result<Datetime> {
    let since = at
        .at()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| invalid("a check time before 1970 cannot be recorded".to_owned()))?;
    let seconds = i64::try_from(since.as_secs())
        .map_err(|_| invalid("a check time too far ahead to record".to_owned()))?;
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    let of_day = seconds.rem_euclid(86_400);
    let year = u16::try_from(year)
        .ok()
        .filter(|year| *year <= 9999)
        .ok_or_else(|| invalid("a check time past the year 9999 cannot be recorded".to_owned()))?;
    Ok(Datetime {
        date: Some(Date { year, month, day }),
        time: Some(Time {
            hour: (of_day / 3600) as u8,
            minute: (of_day / 60 % 60) as u8,
            second: Some((of_day % 60) as u8),
            // A whole second is written plainly, with no `.0`.
            nanosecond: Some(since.subsec_nanos()).filter(|nanos| *nanos != 0),
        }),
        offset: Some(Offset::Z),
    })
}

/// The moment a TOML datetime names; refused unless it is an offset datetime in UTC.
pub(super) fn timestamp_of(at: &Datetime) -> io::Result<Timestamp> {
    let (Some(date), Some(time), Some(offset)) = (at.date, at.time, at.offset) else {
        return Err(invalid(format!("{at} is not an offset datetime")));
    };
    if !matches!(offset, Offset::Z | Offset::Custom { minutes: 0 }) {
        return Err(invalid(format!("{at} is not in UTC")));
    }
    let days = days_from_civil(i64::from(date.year), date.month, date.day);
    let seconds = days * 86_400
        + i64::from(time.hour) * 3600
        + i64::from(time.minute) * 60
        + i64::from(time.second.unwrap_or(0));
    let seconds = u64::try_from(seconds).map_err(|_| invalid(format!("{at} is before 1970")))?;
    let since = Duration::new(seconds, time.nanosecond.unwrap_or(0));
    UNIX_EPOCH
        .checked_add(since)
        .map(Timestamp::new)
        .ok_or_else(|| invalid(format!("{at} is out of range")))
}

/// The days since 1970-01-01 of a date in the proleptic Gregorian calendar (Howard Hinnant's
/// `days_from_civil`).
fn days_from_civil(year: i64, month: u8, day: u8) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year =
        (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The date of a count of days since 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u8, u8) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u8;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    } as u8;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// An input refused as malformed.
fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests;
