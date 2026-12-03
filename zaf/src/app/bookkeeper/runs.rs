//! The Bookkeeper's runs as their run folders and the board tell them (design 0.6.2, D11): the one
//! reader of a run folder into a [`BookkeeperRun`], which the tick's "did not run" escalation, the
//! report and status all call (the ruling on #1967). Nothing is stored: each call reads afresh.
//!
//! A Bookkeeper run folder is a launch run folder (`<state>/runs/<slug>/`, [`runs::read_all`])
//! whose launch record names a `bookkeeper` instance. From it:
//!
//! - **its batch** is the `batch` file, one question number per line (I7);
//! - **its model started** when its `groups` file records a process group: `zaf launch` writes it
//!   as soon as the runner's process starts. The tick's `pid` file is not it;
//! - **it ended** when an exit is recorded (a code, `timeout`, `error`, `lost`) or it is lost: a
//!   launch record, no exit, and no live holder;
//! - **its output's last line** is the last non-empty line of `errors.log`, else of `report.md`,
//!   else `no output`.
//!
//! **It filed** when the board says so: a ruling by [`RulingBy::Bookkeeper`] of its name, or an
//! escalation by [`Escalator::Bookkeeper`] of its name. The run folder holds no record of it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::adapters::runner::{ERRORS_FILE, REPORT_FILE};
use crate::app::schedule::record;
use crate::app::spawn::runs::{self, LOST, Run};
use crate::domain::schedule::ExitCode;
use crate::domain::{BookkeeperRun, Escalator, InstanceName, RuledQuestion, RulingBy, TicketId};
use crate::ports::{Board, Holder, PortError};

/// The role a Bookkeeper run's instance has.
pub const BOOKKEEPER_ROLE: &str = "bookkeeper";

/// The file of a Bookkeeper run folder that holds its batch, one question number per line (I7).
pub const BATCH_FILE: &str = "batch";

/// What D11 quotes for a run that printed nothing.
pub const NO_OUTPUT: &str = "no output";

/// One Bookkeeper run as read, with what D11's reason quotes of it beside the rule's facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRead {
    /// The run, as the rule reads it.
    pub run: BookkeeperRun,
    /// Its run folder.
    pub dir: PathBuf,
    /// How it ended, in words: `exit <n>`, or the word recorded (`timeout`, `error`, `lost`);
    /// none while it runs.
    pub ended_as: Option<String>,
    /// The last non-empty line of its output: `errors.log`, else `report.md`, else
    /// [`NO_OUTPUT`].
    pub last_line: String,
}

/// Every Bookkeeper run of the run folders under `state_dir`, in instance-number order, each read
/// with `alive` and the board (D11). The board is asked only when there is a Bookkeeper run.
///
/// # Errors
///
/// A run folder that cannot be read, a `batch` line that is no question number, or a board that
/// cannot list its rulings or escalations: never a guess, so no run is taken for empty.
pub fn bookkeeper_runs(
    state_dir: &Path,
    board: &dyn Board,
    alive: &dyn Fn(&Holder) -> bool,
) -> Result<Vec<RunRead>, String> {
    bookkeeper_runs_ruled(state_dir, board, alive, &|| board.rulings(None))
}

/// [`bookkeeper_runs`], the board's rulings read by `rulings`: the tick's steps and the chair pass
/// the rulings cache ([`super::rulings::read_cached`]), so they never list every ruling on the
/// board. `rulings` is asked only when there is a Bookkeeper run.
///
/// # Errors
///
/// As [`bookkeeper_runs`].
pub fn bookkeeper_runs_ruled(
    state_dir: &Path,
    board: &dyn Board,
    alive: &dyn Fn(&Holder) -> bool,
    rulings: &dyn Fn() -> Result<Vec<RuledQuestion>, PortError>,
) -> Result<Vec<RunRead>, String> {
    let found = runs::read_all(state_dir).map_err(|error| error.to_string())?;
    let mine: Vec<(InstanceName, Run)> = found
        .into_iter()
        .filter_map(|run| {
            let instance = run.instance()?;
            (instance.role.as_str() == BOOKKEEPER_ROLE)
                .then(|| (InstanceName::from(instance.to_string()), run))
        })
        .collect();
    if mine.is_empty() {
        return Ok(Vec::new());
    }
    let filed = filers(board, rulings)?;
    mine.into_iter()
        .map(|(name, run)| read_run(name, &run, &filed, alive))
        .collect()
}

/// The Bookkeeper instances the board shows filing anything: a ruling, as `rulings` lists them, or
/// an escalation by one.
fn filers(
    board: &dyn Board,
    rulings: &dyn Fn() -> Result<Vec<RuledQuestion>, PortError>,
) -> Result<BTreeSet<InstanceName>, String> {
    let rulings =
        rulings().map_err(|error| format!("the board's rulings could not be read: {error}"))?;
    let escalations = board
        .escalations()
        .map_err(|error| format!("the board's escalations could not be read: {error}"))?;
    let ruled = rulings
        .into_iter()
        .filter_map(|ruled| match ruled.ruling.by {
            RulingBy::Bookkeeper(name) => Some(name),
            RulingBy::Engineer => None,
        });
    let escalated = escalations
        .into_iter()
        .filter_map(|escalated| match escalated.escalation.by {
            Escalator::Bookkeeper(name) => Some(name),
            Escalator::Zaf => None,
        });
    Ok(ruled.chain(escalated).collect())
}

/// The run `run` of the instance `name`, `filed` the instances the board shows filing.
fn read_run(
    name: InstanceName,
    run: &Run,
    filed: &BTreeSet<InstanceName>,
    alive: &dyn Fn(&Holder) -> bool,
) -> Result<RunRead, String> {
    let batch = read_batch(&run.dir)?;
    let lost = run.lost(alive);
    let ended_as = match run.exit.as_deref() {
        Some(exit) => Some(match exit.parse::<i32>() {
            Ok(code) => format!("exit {code}"),
            Err(_) => exit.to_owned(),
        }),
        None => lost.then(|| LOST.to_owned()),
    };
    let exit = run
        .exit
        .as_deref()
        .and_then(|exit| exit.parse::<i32>().ok())
        .map(ExitCode::from);
    Ok(RunRead {
        run: BookkeeperRun {
            filed: filed.contains(&name),
            name,
            batch,
            model_started: !record::groups(&run.dir).is_empty(),
            ended: ended_as.is_some(),
            exit,
        },
        dir: run.dir.clone(),
        ended_as,
        last_line: last_line(&run.dir),
    })
}

/// The questions of the run folder `dir`'s `batch`, in its order; none when it has no `batch`.
fn read_batch(dir: &Path) -> Result<Vec<TicketId>, String> {
    let path = dir.join(BATCH_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            line.parse::<TicketId>().map_err(|_| {
                format!(
                    "{} holds `{line}`, which is no question number",
                    path.display()
                )
            })
        })
        .collect()
}

/// The last non-empty line of `errors.log` in `dir`, else of `report.md`, else [`NO_OUTPUT`].
fn last_line(dir: &Path) -> String {
    [ERRORS_FILE, REPORT_FILE]
        .iter()
        .find_map(|file| {
            let text = std::fs::read_to_string(dir.join(file)).ok()?;
            text.lines()
                .map(str::trim)
                .rfind(|line| !line.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| NO_OUTPUT.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::FakeBoard;

    /// A Bookkeeper run folder under `state` for instance `n`, with `batch`, and the files given.
    fn folder(state: &Path, n: u32, batch: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = state
            .join("runs")
            .join(format!("bookkeeper-instance-{n}-on-1"));
        std::fs::create_dir_all(&dir).expect("dir");
        let record = format!(
            r#"{{"instance":"bookkeeper instance {n} on #1","tasks":[],"reserved_at":"2026-11-29T00:00:00Z"}}"#
        );
        std::fs::write(dir.join(runs::LAUNCH_FILE), record).expect("record");
        std::fs::write(dir.join(BATCH_FILE), batch).expect("batch");
        for (name, text) in files {
            std::fs::write(dir.join(name), text).expect("file");
        }
        dir
    }

    #[test]
    fn a_run_folder_reads_into_a_bookkeeper_run() {
        let state = tempfile::tempdir().expect("tempdir");
        folder(
            state.path(),
            1,
            "5\n6\n",
            &[
                ("groups", "4242\n"),
                ("exit", "1\n"),
                (ERRORS_FILE, "first\nInvalid API key\n\n"),
            ],
        );
        folder(state.path(), 2, "7\n", &[("report.md", "done\n")]);
        let board = FakeBoard::default();
        let read = bookkeeper_runs(state.path(), &board, &|_| false).expect("read");
        assert_eq!(read.len(), 2);
        let first = &read[0];
        assert_eq!(first.run.name.as_str(), "bookkeeper instance 1 on #1");
        assert_eq!(first.run.batch, [TicketId::from(5), TicketId::from(6)]);
        assert!(first.run.model_started && first.run.ended && !first.run.filed);
        assert_eq!(first.run.exit, Some(ExitCode::from(1)));
        assert_eq!(first.ended_as.as_deref(), Some("exit 1"));
        assert_eq!(first.last_line, "Invalid API key");
        let second = &read[1];
        assert!(!second.run.model_started, "no groups, no model");
        assert_eq!(second.ended_as.as_deref(), Some(LOST), "no exit, no holder");
        assert_eq!(second.last_line, "done");
    }

    #[test]
    fn no_bookkeeper_run_asks_no_board() {
        let state = tempfile::tempdir().expect("tempdir");
        let board = FakeBoard::default();
        assert!(
            bookkeeper_runs(state.path(), &board, &|_| false)
                .expect("read")
                .is_empty()
        );
        assert_eq!(board.calls("escalations"), 0);
    }
}
