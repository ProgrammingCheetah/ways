//! One local CI run (0.6.1 D6, I10): a detached `zaf spawn ci-run <run-folder>` with its own run
//! folder, `<state>/runs/ci-<n>`.
//!
//! The tick makes the folder, writing the head it checks (`commit`), its checkout (`slot`) and the
//! build's version (`version`); starts the run in a process group of its own, handing it the
//! checkout's lock as its standard input, so the checkout stays taken from the tick to the run's
//! end with no gap; records that group in the folder's `groups`; and writes the head's pending
//! record. The run then makes its checkout the head, runs `[gate] full` there with its output in
//! the folder's `output`, and writes pass or fail. A run that dies first leaves its record pending
//! with no live group, which reads as none, so a later tick starts it again (QA C12).

use std::fs::{self, File};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

use super::checkout::{At, Taken, prepare, tree_in_store};
use super::gate_key::gate_key;
use super::passes::{passed, record_pass};
use super::{checkouts_dir, gate_command, gate_repository};
use crate::adapters::local_forge::check_record::{CheckRecord, Timestamp, read_check, write_check};
use crate::app::actions::VERSION_VAR;
use crate::app::environment::Env;
use crate::app::schedule::record::record_led_group;
use crate::composition::Composition;
use crate::domain::Pid;
use crate::ports::{CheckState, CommitId, PortError};

/// The folder under the state folder that holds the run folders.
const RUNS_DIR: &str = "runs";

/// What a CI run folder's name starts with, before its number.
const RUN_PREFIX: &str = "ci-";

/// The file in a run folder naming the commit it checks.
const COMMIT_FILE: &str = "commit";

/// The file in a run folder naming its checkout.
const SLOT_FILE: &str = "slot";

/// The file in a run folder naming the build's version.
const VERSION_FILE: &str = "version";

/// The file in a run folder the gate's output goes to.
pub(super) const OUTPUT_FILE: &str = "output";

/// The file in a run folder the run's own failures go to, beside the gate's output.
const LAUNCH_LOG: &str = "launch.log";

/// A new run folder under the state folder `state`, numbered one past the highest there; its path
/// relative to `state`, and absolute.
pub(super) fn new_run_dir(state: &Path) -> Result<(PathBuf, PathBuf), PortError> {
    let runs = state.join(RUNS_DIR);
    fs::create_dir_all(&runs).map_err(|error| failed(&runs, &error))?;
    let highest = fs::read_dir(&runs)
        .map_err(|error| failed(&runs, &error))?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            name.to_str()?.strip_prefix(RUN_PREFIX)?.parse::<u64>().ok()
        })
        .max()
        .unwrap_or(0);
    for number in highest + 1.. {
        let relative = Path::new(RUNS_DIR).join(format!("{RUN_PREFIX}{number:04}"));
        let absolute = state.join(&relative);
        match fs::create_dir(&absolute) {
            Ok(()) => return Ok((relative, absolute)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(failed(&absolute, &error)),
        }
    }
    unreachable!("the run numbers are unbounded")
}

/// Starts the run of `commit` in the checkout `taken` with `zaf`, the binary to start, for the
/// build toward `version`; its run folder, relative to the state folder, once its group and its
/// pending record are written.
pub(super) fn start(
    composition: &Composition,
    version: &str,
    zaf: &Path,
    commit: &CommitId,
    taken: Taken,
) -> Result<PathBuf, PortError> {
    let state = composition.state_dir();
    let (relative, run_dir) = new_run_dir(&state)?;
    for (file, text) in [
        (COMMIT_FILE, commit.as_str().to_owned()),
        (SLOT_FILE, taken.slot.to_string()),
        (VERSION_FILE, version.to_owned()),
    ] {
        let path = run_dir.join(file);
        fs::write(&path, text).map_err(|error| failed(&path, &error))?;
    }
    // Pending before the run starts, so a run that ends at once is never written over. Until its
    // group is recorded the record reads as none, and only this tick, which holds the CI's lock,
    // starts runs.
    let record = CheckRecord {
        state: CheckState::Pending,
        output: relative.join(OUTPUT_FILE),
        started: Timestamp::new(SystemTime::now()),
        ended: None,
        run: relative.clone(),
    };
    write_check(&composition.forge_records_dir(), commit, &record)
        .map_err(|error| failed(&run_dir, &error))?;
    let log = run_dir.join(LAUNCH_LOG);
    let log = File::create(&log).map_err(|error| failed(&log, &error))?;
    let mut command = Command::new(zaf);
    command
        .args(["spawn", "ci-run"])
        .arg(&run_dir)
        .current_dir(composition.root())
        .env(VERSION_VAR, version)
        // The checkout's lock rides in as the run's standard input: the run holds it to its end.
        .stdin(Stdio::from(taken.lock))
        .stdout(Stdio::null())
        .stderr(Stdio::from(log))
        .process_group(0);
    let mut child = command
        .spawn()
        .map_err(|error| PortError::Unavailable(format!("cannot start a CI run: {error}")))?;
    let group = Pid::from(child.id());
    // The run outlives this tick; a thread reaps it, so a run that ended leaves no process behind
    // in a scheduler that goes on, and a dead run reads as dead.
    std::thread::spawn(move || child.wait());
    let leader = crate::adapters::process::holder_of(group.get());
    record_led_group(&run_dir, group, leader.as_ref()).map_err(|error| failed(&run_dir, &error))?;
    Ok(relative)
}

/// The body of `zaf spawn ci-run <run_dir>`: runs the gate on the run folder's commit in its
/// checkout and writes pass or fail; the checkout's lock is this process's standard input. A
/// failure before the gate runs is written to the output and recorded as a fail.
pub fn run(composition: &Composition, run_dir: &Path) -> Result<CheckState, PortError> {
    let read = |file: &str| {
        let path = run_dir.join(file);
        fs::read_to_string(&path)
            .map(|text| text.trim().to_owned())
            .map_err(|error| failed(&path, &error))
    };
    let commit = CommitId::from(read(COMMIT_FILE)?.as_str());
    let slot = read(SLOT_FILE)?;
    let version = read(VERSION_FILE)?;
    let records = composition.forge_records_dir();
    let state = composition.state_dir();
    let relative = run_dir
        .strip_prefix(&state)
        .map_err(|_| {
            PortError::Rejected(format!(
                "the run folder {} is not under the state folder {}",
                run_dir.display(),
                state.display()
            ))
        })?
        .to_path_buf();
    let started = read_check(&records, &commit)
        .filter(|record| record.run == relative)
        .map_or_else(
            || Timestamp::new(SystemTime::now()),
            |record| record.started,
        );
    let output = run_dir.join(OUTPUT_FILE);
    let checkout = checkouts_dir(composition).join(&slot);
    let verdict = gate_at(
        composition,
        &version,
        &checkout,
        &At::Commit(&commit),
        &output,
    )
    .unwrap_or_else(|error| {
        let _ = fs::write(
            &output,
            format!("the local CI could not run the gate: {error}\n"),
        );
        CheckState::Failed
    });
    let record = CheckRecord {
        state: verdict,
        output: relative.join(OUTPUT_FILE),
        started,
        ended: Some(Timestamp::new(SystemTime::now())),
        run: relative,
    };
    write_check(&records, &commit, &record).map_err(|error| failed(run_dir, &error))?;
    Ok(verdict)
}

/// Answers `Passed` at once when the gate's key at the tree `at` names, for the build toward
/// `version`, is already recorded as passed (D77), writing `passed at <tree>` to `output`; `None`
/// for a commit or a tree with no pass, so the gate runs. Touches no checkout.
pub(super) fn passed_at(
    composition: &Composition,
    version: &str,
    at: &At<'_>,
    output: &Path,
) -> Result<Option<CheckState>, PortError> {
    let At::Tree(tree) = at else {
        return Ok(None);
    };
    let key = gate_key(composition, version, tree)?;
    if !passed(&composition.state_dir(), &key) {
        return Ok(None);
    }
    fs::write(output, format!("passed at {}\n", tree.as_str()))
        .map_err(|error| failed(output, &error))?;
    Ok(Some(CheckState::Passed))
}

/// Makes `checkout` hold `at` and runs `[gate] full` there in the foreground for the build toward
/// `version`, its output to `output`, with no `token_env` name in its environment; passed or
/// failed. A tree whose key already passed answers `Passed` at once ([`passed_at`]), preparing
/// nothing; a run that passes is recorded under the tree it ran on, a commit's included (D77), and
/// a failed tree is never recorded, so it runs again.
pub(super) fn gate_at(
    composition: &Composition,
    version: &str,
    checkout: &Path,
    at: &At<'_>,
    output: &Path,
) -> Result<CheckState, PortError> {
    if let Some(verdict) = passed_at(composition, version, at, output)? {
        return Ok(verdict);
    }
    let keep = composition
        .manifest()
        .forge
        .as_ref()
        .map(|forge| forge.keep.as_slice())
        .unwrap_or_default();
    prepare(&gate_repository(composition), checkout, *at, keep)?;
    let inherited = Env::from(
        std::env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect::<std::collections::BTreeMap<_, _>>(),
    );
    let runtime = composition.container_runtime();
    let mut command = gate_command(
        composition,
        version,
        checkout,
        &inherited,
        runtime.as_deref(),
    )?;
    let file = File::create(output).map_err(|error| failed(output, &error))?;
    let errors = file.try_clone().map_err(|error| failed(output, &error))?;
    let status = command
        .stdin(Stdio::null())
        .stdout(Stdio::from(file))
        .stderr(Stdio::from(errors))
        .status()
        .map_err(|error| PortError::Unavailable(format!("cannot start the gate: {error}")))?;
    if !status.success() {
        return Ok(CheckState::Failed);
    }
    // A pass that cannot be recorded, a commit whose tree cannot be read or a key that cannot be
    // made included, costs a run again, never a false answer.
    let tree = match at {
        At::Tree(tree) => Some((*tree).clone()),
        At::Commit(commit) => tree_in_store(&gate_repository(composition), commit),
    };
    if let Some(tree) = tree
        && let Ok(key) = gate_key(composition, version, &tree)
    {
        let _ = record_pass(&composition.state_dir(), &key);
    }
    Ok(CheckState::Passed)
}

/// A file system failure at `path`.
fn failed(path: &Path, error: &io::Error) -> PortError {
    PortError::Backend(format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests;
