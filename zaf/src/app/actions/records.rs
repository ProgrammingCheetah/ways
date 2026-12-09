//! The slice records: what zaf keeps of what `slice-open` and `slice-pr` hand back
//! (docs/zaf-actions.md §3, "Handing a value back" and "The records").
//!
//! The phase guard reads these records, and a handed-back value is whatever a body wrote last, so
//! nothing is kept until it holds: a value that does not is `FAIL`, exit 2, naming the log, with
//! the record left as it was. The task comes from the caller's arguments and only ever reaches a
//! file name as a number, so no argument can point a record outside its folder.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::run::{RunOutcome, RunRequest, RunResult};
use crate::app::brief::RUNS_DIR;
use crate::app::check::{CheckRecord, Target};
use crate::domain::TicketId;
use crate::ports::PrNumber;

/// The action whose hand-back is the task's workspace.
const SLICE_OPEN: &str = "slice-open";

/// The action whose hand-back is the task's pull request.
const SLICE_PR: &str = "slice-pr";

/// The action that ends a slice by merging it: on exit 0 the records move to the ended folder.
const SLICE_MERGE: &str = "slice-merge";

/// The action that ends a slice by dropping it: before its body starts the records move to the
/// ended folder with the time, so the `zaf clean` its body calls finds the task dropped.
const SLICE_DROP: &str = "slice-drop";

/// The folder of `.zaf/` that holds the records.
const SLICES_DIR: &str = "slices";

/// The folder, inside the records' folder, of the records of slices that ended. Only `clean` and
/// the epic sweep read it, so every reader of an open slice's record sees none there.
const ENDED_DIR: &str = "ended";

/// The exit code of a body that exited 0 and handed back nothing zaf can keep.
const BAD_HAND_BACK_EXIT: u8 = 2;

/// How much of a refused value a refusal shows.
const SHOWN_CHARS: usize = 200;

/// The value a body hands back: the last non-empty line of its log, without its line ending. A
/// line of blanks alone is empty; `None` when the log has no other. Bytes that are no text are
/// replaced, so they can never name a real directory or a number.
pub fn hand_back(log: &Path) -> io::Result<Option<String>> {
    let mut reader = BufReader::new(File::open(log)?);
    let mut line = Vec::new();
    let mut last = None;
    while reader.read_until(b'\n', &mut line)? > 0 {
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end_matches(['\r', '\n']);
        if !text.trim().is_empty() {
            last = Some(text.to_owned());
        }
        line.clear();
    }
    Ok(last)
}

/// A slice record that is there but cannot be read, or holds no value zaf would have written:
/// `<path>: <why>`. It is never read as no record.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}: {reason}", path.display())]
pub struct RecordUnreadable {
    /// The record.
    pub path: PathBuf,
    /// Why it does not read.
    pub reason: String,
}

/// How a slice ended. A merge keeps no time, since the forge says when it merged; a drop keeps
/// the time it was dropped (rulings #1459, #1461).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// The slice's pull request merged.
    Merged,
    /// The slice was dropped, at this time.
    Dropped(SystemTime),
}

/// A project's records: `.zaf/slices/<task>` and `.zaf/slices/<task>.pr`, plain files, for an
/// open slice; once the slice ends, both under `.zaf/slices/ended/`, beside `<task>.dropped`, the
/// time it was dropped, for a slice that was (I10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SliceRecords {
    dir: PathBuf,
    /// Where the check records are: `.zaf/runs`.
    runs: PathBuf,
}

impl SliceRecords {
    /// The records of a test's project at `root`, whose state folder is the default one.
    #[cfg(test)]
    pub fn new(root: &Path) -> Self {
        Self::in_state_dir(&crate::composition::default_state_dir(root))
    }

    /// The records kept in `state_dir`, the project's state folder
    /// ([`Composition::state_dir`](crate::composition::Composition::state_dir)).
    pub fn in_state_dir(state_dir: &Path) -> Self {
        Self {
            dir: state_dir.join(SLICES_DIR),
            runs: state_dir.join(RUNS_DIR),
        }
    }

    /// Every task with a pull request record, `<task>.pr`, whether or not it reads by the rule of
    /// [`Self::pr`]: a record that cannot be read still names its task, so nothing that reads
    /// this as "held by its pull request" lets go of a task on a read that failed. An absent
    /// folder, or a file named otherwise, names none.
    pub fn tasks_with_pr(&self) -> BTreeSet<TicketId> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return BTreeSet::new();
        };
        entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let digits = name.strip_suffix(".pr")?;
                let task = digits.parse::<TicketId>().ok()?;
                // Gone since the listing: no record.
                (!matches!(self.pr(task), Ok(None))).then_some(task)
            })
            .collect()
    }

    /// Ends the task's slice: both slice records move to the ended folder, beside a `dropped`
    /// record holding the time when `ending` is a drop, and the check records of the task and of
    /// its recorded pull request (`.zaf/runs/check-task-<task>.json`, `check-pr-<n>.json`) go, so
    /// a dropped task is back in `claim` and a reopened slice starts clean. An ended record of an
    /// earlier slice of the task is replaced, and one this slice does not have goes (a merge's
    /// `dropped` among them), so the ended folder speaks of this slice alone. Every step is tried,
    /// and the first error is returned.
    pub fn end(&self, task: TicketId, ending: Ending) -> io::Result<()> {
        // Read before the record moves: it names the pull request whose check record goes. A
        // record that cannot be read names none, and moves all the same.
        let mut doomed = vec![self.runs.join(check_file(Target::Task(task)))];
        if let Ok(Some(pr)) = self.pr(task) {
            doomed.push(self.runs.join(check_file(Target::Pr { pr, task: None })));
        }
        let ended = self.ended();
        let mut first = fs::create_dir_all(&ended);
        if first.is_ok() {
            for name in [workspace_file(task), pr_file(task)] {
                let moved = match fs::rename(self.dir.join(&name), ended.join(&name)) {
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        remove_if_there(&ended.join(&name))
                    }
                    moved => moved,
                };
                keep_first(&mut first, moved);
            }
            let stamped = match ending {
                Ending::Dropped(at) => {
                    let stamp = humantime::format_rfc3339_seconds(at).to_string();
                    write_whole(&ended, &dropped_file(task), &stamp)
                }
                Ending::Merged => remove_if_there(&ended.join(dropped_file(task))),
            };
            keep_first(&mut first, stamped);
        }
        for file in doomed {
            keep_first(&mut first, remove_if_there(&file));
        }
        first
    }

    /// When the task's slice was dropped, from its ended record; none when it has not ended, it
    /// merged, or the record does not hold the time [`Self::end`] writes.
    pub fn dropped(&self, task: TicketId) -> Option<SystemTime> {
        let text = fs::read_to_string(self.ended().join(dropped_file(task))).ok()?;
        humantime::parse_rfc3339(&text).ok()
    }

    /// The workspace the task's ended slice had, as its record names it: an absolute path,
    /// whether or not the directory is still there. None when no ended record holds one.
    pub fn ended_workspace(&self, task: TicketId) -> Option<PathBuf> {
        let text = fs::read_to_string(self.ended().join(workspace_file(task))).ok()?;
        let path = Path::new(&text);
        path.is_absolute().then(|| path.to_owned())
    }

    fn ended(&self) -> PathBuf {
        self.dir.join(ENDED_DIR)
    }

    /// Every workspace a slice record names, open or ended (ruling #1570): an absolute path each,
    /// whether or not the directory is still there. A file that is not a task's workspace record,
    /// or whose text is no absolute path, names none; an absent folder names none.
    pub fn named_workspaces(&self) -> BTreeSet<PathBuf> {
        [self.dir.clone(), self.ended()]
            .iter()
            .filter_map(|dir| fs::read_dir(dir).ok())
            .flat_map(|entries| entries.filter_map(Result::ok))
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.parse::<TicketId>().is_ok())
            })
            .filter_map(|entry| fs::read_to_string(entry.path()).ok())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .collect()
    }

    /// The task's workspace. Read by the same rule that wrote it: a record that does not hold, or
    /// whose directory has gone, is no record, so the guard falls to the earlier phase.
    pub fn workspace(&self, task: TicketId) -> Option<PathBuf> {
        let text = fs::read_to_string(self.dir.join(workspace_file(task))).ok()?;
        workspace_value(&text).map(Path::to_owned)
    }

    /// The task's pull request: none when no record is there. A record that is there but cannot
    /// be read, or that does not hold by the rule that wrote it (ASCII digits alone), is the
    /// error, never "no pull request": that would be a guess, and a reader that guessed none
    /// would start over a task whose pull request is open.
    pub fn pr(&self, task: TicketId) -> Result<Option<PrNumber>, RecordUnreadable> {
        let path = self.dir.join(pr_file(task));
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(RecordUnreadable {
                    path,
                    reason: format!("cannot be read: {error}"),
                });
            }
        };
        match pr_value(&text) {
            Some(pr) => Ok(Some(pr)),
            None => Err(RecordUnreadable {
                reason: format!("holds {}, not a pull request number", shown(&text)),
                path,
            }),
        }
    }

    /// When the task's pull request record was written; none when that cannot be read.
    pub fn pr_recorded_at(&self, task: TicketId) -> Option<SystemTime> {
        let metadata = fs::metadata(self.dir.join(pr_file(task))).ok()?;
        metadata.modified().ok()
    }

    /// The last `zaf check <task>` record; one that cannot be read is no record.
    pub fn task_check(&self, task: TicketId) -> Option<CheckRecord> {
        self.check_record(Target::Task(task))
    }

    /// The last `zaf check pr` record of a pull request; one that cannot be read is no record.
    pub fn pr_check(&self, pr: PrNumber) -> Option<CheckRecord> {
        self.check_record(Target::Pr { pr, task: None })
    }

    fn check_record(&self, target: Target) -> Option<CheckRecord> {
        let text = fs::read_to_string(self.runs.join(check_file(target))).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Writes one record whole, or not at all.
    fn write(&self, name: &str, value: &str) -> io::Result<()> {
        write_whole(&self.dir, name, value)
    }
}

/// Writes `dir/name` whole, or not at all. The rename replaces whatever sits at the name, so a
/// link planted there is replaced rather than written through.
pub(crate) fn write_whole(dir: &Path, name: &str, value: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut file| file.write_all(value.as_bytes()))
        .and_then(|()| fs::rename(&temp, dir.join(name)));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

/// Removes `file`; one that is not there is already gone. A link is removed, never followed.
fn remove_if_there(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Keeps the first error of steps that are each tried.
fn keep_first(first: &mut io::Result<()>, step: io::Result<()>) {
    if first.is_ok() {
        *first = step;
    }
}

fn workspace_file(task: TicketId) -> String {
    task.get().to_string()
}

fn pr_file(task: TicketId) -> String {
    format!("{}.pr", task.get())
}

fn dropped_file(task: TicketId) -> String {
    format!("{}.dropped", task.get())
}

/// The file name of a check target's record, as `zaf check` stores it.
fn check_file(target: Target) -> String {
    format!("check-{}.json", target.slug())
}

/// `text` as a workspace: an absolute path of an existing directory. Absolute because the record
/// is read later from elsewhere, where a relative path would name some other directory.
fn workspace_value(text: &str) -> Option<&Path> {
    let path = Path::new(text);
    (path.is_absolute() && path.is_dir()).then_some(path)
}

/// `text` as a pull request: ASCII digits alone, naming a number a forge can give out.
fn pr_value(text: &str) -> Option<PrNumber> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number = text.parse::<u64>().ok().filter(|number| *number > 0)?;
    Some(PrNumber::from(number))
}

/// Keeps what a finished run handed back, when it is a slice name that exited 0. A hand-back that
/// cannot be kept turns the run into `FAIL`, exit 2, naming the log; any other run passes through.
pub(super) fn keep_hand_back(request: &RunRequest<'_>, outcome: RunOutcome) -> RunOutcome {
    if outcome.result != RunResult::Ok || !matches!(request.name, SLICE_OPEN | SLICE_PR) {
        return outcome;
    }
    let kept = outcome
        .log
        .as_deref()
        .ok_or_else(|| "no log to read a value from".to_owned())
        .and_then(|log| keep(request, log));
    refuse_if(kept, outcome)
}

/// Ends the task's records before a `slice-drop` body starts: they move to the ended folder with
/// the time it was dropped, so the body's `zaf clean` finds the task dropped. A body that then
/// fails leaves them so, and the epic sweep takes the workspace later. The error, records that
/// cannot be ended, is a body that must not start, in the words of its `NOT_RUN` line; any other
/// name ends nothing.
pub(super) fn end_records_before(request: &RunRequest<'_>) -> Result<(), String> {
    if request.name != SLICE_DROP {
        return Ok(());
    }
    end_task(request, Ending::Dropped(SystemTime::now()))
}

/// Ends the task's records when `slice-merge` exited 0: they move to the ended folder, with no
/// time, since the forge says when it merged. Records that cannot be moved turn the run into
/// `FAIL`, exit 2, rather than leave the guard reading a slice that has ended; a run that did not
/// exit 0 moves nothing, and any other name passes through.
pub(super) fn end_records_after(request: &RunRequest<'_>, outcome: RunOutcome) -> RunOutcome {
    if outcome.result != RunResult::Ok || request.name != SLICE_MERGE {
        return outcome;
    }
    refuse_if(end_task(request, Ending::Merged), outcome)
}

/// Ends the records of the task the caller named.
fn end_task(request: &RunRequest<'_>, ending: Ending) -> Result<(), String> {
    let (task, records) = task_and_records(request)?;
    records
        .end(task, ending)
        .map_err(|error| format!("cannot end the records: {error}"))
}

/// `outcome`, or `FAIL` with exit 2 and `reason` when the records could not be dealt with.
fn refuse_if(done: Result<(), String>, outcome: RunOutcome) -> RunOutcome {
    match done {
        Ok(()) => outcome,
        Err(reason) => RunOutcome {
            result: RunResult::Fail,
            exit: BAD_HAND_BACK_EXIT,
            meaning: Some(reason),
            ..outcome
        },
    }
}

/// The task the caller named first, and the records of the project it is in.
fn task_and_records(request: &RunRequest<'_>) -> Result<(TicketId, SliceRecords), String> {
    let task = request
        .args
        .first()
        .and_then(|task| task.to_str())
        .and_then(|task| task.parse::<TicketId>().ok())
        .ok_or("no task number as its first argument")?;
    let state = request
        .state_dir()
        .ok_or("no project to keep the records in")?;
    Ok((task, SliceRecords::in_state_dir(&state)))
}

/// Reads the task, the place and the value, and writes the record once all of them hold.
fn keep(request: &RunRequest<'_>, log: &Path) -> Result<(), String> {
    let (task, records) = task_and_records(request)?;
    let value = hand_back(log)
        .map_err(|error| format!("cannot read the value: {error}"))?
        .ok_or("handed back no value")?;
    let written = if request.name == SLICE_OPEN {
        workspace_value(&value).ok_or_else(|| {
            let shown = shown(&value);
            format!("handed back {shown}, not an absolute path of an existing directory")
        })?;
        records.write(&workspace_file(task), &value)
    } else {
        let number = pr_value(&value).ok_or_else(|| {
            let shown = shown(&value);
            format!("handed back {shown}, not a pull request number")
        })?;
        records.write(&pr_file(task), &number.get().to_string())
    };
    written.map_err(|error| format!("cannot write the record: {error}"))
}

/// A refused value as a refusal prints it: quoted, so a control character in it reaches no
/// terminal, and cut short, so a body cannot fill the line.
fn shown(value: &str) -> String {
    let start: String = value.chars().take(SHOWN_CHARS).collect();
    format!("{start:?}")
}

#[cfg(test)]
mod tests;
