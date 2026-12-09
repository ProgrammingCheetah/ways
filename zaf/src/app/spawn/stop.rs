//! `zaf spawn stop <task>`: ends the instance running a task and releases its claim, so a later
//! tick can start it again (docs/zaf-actions.md §5.1, claims).
//!
//! The instance is a phase run folder in `.zaf/phases/` whose `task` is the task, with no `exit`
//! recorded and a holder that is alive. [`stop`] asks it to end (`SIGTERM`, to the holder, to
//! every process of its group and to every group the run folder's `groups` records, the action
//! body's among them), waits up to a grace for it to go, then kills what is left (`SIGKILL`), and
//! only then releases the task's claim through the Board port, so the task reads ready again. The
//! holder's group is read before the first signal, since it is gone once the holder is.
//!
//! A recorded group is signalled only while it can still be the one zaf recorded: a group whose
//! leader was recorded with it ([`record_led_group`](crate::app::schedule::record::record_led_group))
//! is skipped once a process with another start leads by its id, since the OS hands an id on only
//! when no process of the group is left. A group recorded with no leader is signalled as before.
//!
//! A stopped run records no `exit`: the launcher shares the group and goes with the action, so
//! nobody is left to record one, and a dead holder with no exit reads as no exit code, never as 0.
//! An instance inside the build's container outlives the runtime's client on the host, so each
//! signal also goes, through [`ContainerRuntime::signal`], to every group the run folder records
//! inside one (0.6.3 D74), before the host's. A host run records none.
//!
//! Nothing is stored and no tick is asked for. The whole stop holds `spawn.lock`, so a tick never
//! starts a phase between the signals and the release.
//!
//! A task with no live instance is [`StopError::NoInstance`] and nothing changes.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Released, SpawnError, lock};
use crate::app::actions::PHASES_DIR;
use crate::app::broker::end_launch;
use crate::app::launch::signal_inside;
use crate::app::schedule::record::{RecordedGroup, recorded_groups};
use crate::domain::{StopSignal, TicketId};
use crate::ports::{Board, ContainerRuntime, Holder, PortError};

pub mod build;
pub mod mark;

pub use build::{mark_run_stopped, run_stopped};

/// How long an instance gets to end after `SIGTERM` before it is killed.
pub const GRACE: Duration = Duration::from_secs(5);

/// How long [`stop`] waits between two looks at the process table.
pub const POLL: Duration = Duration::from_millis(50);

/// How long a killed instance gets to be gone before [`stop`] gives up on it.
const KILL_WAIT: Duration = Duration::from_secs(2);

/// The process table and the signals, as [`stop`] uses them.
pub trait Processes {
    /// Whether the recorded process still runs.
    fn alive(&self, holder: &Holder) -> bool;
    /// The process group the holder belongs to, which [`Processes::signal`] reaches as a whole;
    /// none when it has none to signal alone (its own zaf's, or it is gone).
    fn group_of(&self, holder: &Holder) -> Option<u32>;
    /// Sends the signal to the holder and to every process of `group`.
    fn signal(&self, holder: &Holder, group: Option<u32>, signal: Signal);
    /// Waits `time` before the next look.
    fn pause(&self, time: Duration);
    /// Whether the process group `group` still has a process: how a run known by its recorded
    /// groups alone (a local CI run) is read as live. The default knows no group, so no such run
    /// reads as live.
    fn group_alive(&self, group: u32) -> bool {
        let _ = group;
        false
    }
    /// Sends the signal to every process of `group`, for a run known by its recorded groups
    /// alone. The default sends nothing, as it knows no group.
    fn signal_group(&self, group: u32, signal: Signal) {
        let _ = (group, signal);
    }
    /// The start the OS reports for the process that runs as `pid` now; none when none does or it
    /// cannot be read. The default reads none, so every recorded group is signalled.
    fn started(&self, pid: u32) -> Option<String> {
        let _ = pid;
        None
    }
}

/// The groups the run folder `run_dir` records that are still zaf's to signal: every one but a
/// group whose recorded leader's id is now another process's, which leads a group of the same id
/// that zaf never made. A leader that is gone leaves the group zaf's: the OS hands its id on only
/// once no process of the group is left.
pub(crate) fn owned_groups(run_dir: &Path, processes: &dyn Processes) -> Vec<u32> {
    recorded_groups(run_dir)
        .into_iter()
        .filter(|recorded| owned(recorded, processes))
        .map(|recorded| recorded.group.get())
        .collect()
}

fn owned(recorded: &RecordedGroup, processes: &dyn Processes) -> bool {
    let Some(leader) = &recorded.leader else {
        return true;
    };
    processes
        .started(leader.pid)
        .is_none_or(|start| start == leader.start)
}

/// A signal [`Processes::signal`] sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// Asks the process to end.
    Terminate,
    /// Ends it.
    Kill,
}

/// One instance that was running the task and was ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoppedRun {
    /// Its phase run folder.
    pub run_dir: PathBuf,
    /// The instance, `<action> instance <n> on #<epic>`; empty when the folder does not say.
    pub instance: String,
    /// Its process.
    pub pid: u32,
    /// Whether it did not end within the grace and was killed.
    pub killed: bool,
}

/// What a stop did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    /// The task.
    pub task: TicketId,
    /// The instances ended; one in practice, since a task's phases never overlap.
    pub runs: Vec<StoppedRun>,
    /// The claims released: the task's, when it was claimed.
    pub released: Vec<Released>,
}

/// Why a task was not stopped.
#[derive(Debug, thiserror::Error)]
pub enum StopError {
    /// No instance runs the task: nothing was changed.
    #[error("no instance is running {0}")]
    NoInstance(TicketId),
    /// An instance would not end, even killed; its claim is kept.
    #[error("{pid} ({instance}) did not end, even killed; {task}'s claim is kept")]
    Survived {
        /// The task.
        task: TicketId,
        /// The instance.
        instance: String,
        /// Its process.
        pid: u32,
    },
    /// A run folder could not be read, or the lock taken.
    #[error(transparent)]
    Spawn(#[from] SpawnError),
    /// The board failed.
    #[error(transparent)]
    Port(#[from] PortError),
    /// A launch's key could not be ended; the instances are ended and the claim is released.
    #[error("the key of the launch in {run_dir} could not be ended: {reason}")]
    LaunchKey {
        /// The launch's run folder.
        run_dir: PathBuf,
        /// Why.
        reason: String,
    },
}

/// A live run, as read from its folder.
struct Live {
    run_dir: PathBuf,
    task: TicketId,
    instance: String,
    holder: Holder,
}

/// The files of a run folder that name the process a task stop ends: the launcher's `pid` alone.
/// An inline run has none, so the tick it is a step of is never ended by a task stop.
const TASK_HOLDERS: &[&str] = &[super::phase::PID_FILE];

/// Ends every instance running `task` and releases its claim.
///
/// Each instance gets `SIGTERM` and `grace` to be gone, then `SIGKILL`; every process of its group
/// gets the same signals. The claim is released after they are gone, and only when it is held: a
/// task nobody claimed is left as it is. An instance that is still there after the kill is
/// [`StopError::Survived`], and the claim stays.
pub fn stop(
    task: TicketId,
    state_dir: &Path,
    board: &dyn Board,
    processes: &dyn Processes,
    grace: Duration,
) -> Result<Stopped, StopError> {
    stop_on(task, state_dir, board, processes, grace, None)
}

/// [`stop`] with `runtime` as the container runtime, through which a containerised instance is
/// signalled inside.
pub fn stop_on(
    task: TicketId,
    state_dir: &Path,
    board: &dyn Board,
    processes: &dyn Processes,
    grace: Duration,
    runtime: Option<&dyn ContainerRuntime>,
) -> Result<Stopped, StopError> {
    let _held = lock(state_dir)?;
    let live = live_runs(
        &state_dir.join(PHASES_DIR),
        Some(task),
        TASK_HOLDERS,
        processes,
    )?;
    if live.is_empty() {
        return Err(StopError::NoInstance(task));
    }
    let ending: Vec<(&Path, &Holder)> = live
        .iter()
        .map(|run| (run.run_dir.as_path(), &run.holder))
        .collect();
    let killed = end(&ending, processes, grace, runtime);
    let mut runs = Vec::new();
    for (run, killed) in live.into_iter().zip(killed) {
        if processes.alive(&run.holder) {
            return Err(StopError::Survived {
                task,
                instance: run.instance,
                pid: run.holder.pid,
            });
        }
        runs.push(StoppedRun {
            run_dir: run.run_dir,
            instance: run.instance,
            pid: run.holder.pid,
            killed,
        });
    }
    // The launches the instances made go with them: their keys name nothing from now on.
    let ended: Vec<(StoppedRun, Option<TicketId>)> =
        runs.iter().cloned().map(|run| (run, Some(task))).collect();
    let mut key_failure = None;
    for run_dir in build::ended_launches(state_dir, &ended) {
        if let Err(error) = end_launch(&run_dir) {
            key_failure.get_or_insert(StopError::LaunchKey {
                run_dir,
                reason: error.to_string(),
            });
        }
    }
    let mut released = Vec::new();
    for claim in board.claims()?.iter().filter(|claim| claim.task == task) {
        board.release(task, &claim.instance)?;
        released.push(Released {
            task,
            instance: claim.instance.clone(),
        });
    }
    if let Some(failure) = key_failure {
        return Err(failure);
    }
    Ok(Stopped {
        task,
        runs,
        released,
    })
}

/// Ends the runs together, each named by its folder and its holder: each one's process, its
/// process's group and every group its folder records ([`groups`]), the action body's among them
/// (D14), get `SIGTERM`; then one wait of up to `grace` for every holder to be gone; then
/// `SIGKILL`. Returns, for each run, whether the kill was needed. Once a holder is gone its groups'
/// stragglers are killed too, since nothing of a stopped instance may go on.
fn end(
    runs: &[(&Path, &Holder)],
    processes: &dyn Processes,
    grace: Duration,
    runtime: Option<&dyn ContainerRuntime>,
) -> Vec<bool> {
    let targets: Vec<Vec<Option<u32>>> = runs
        .iter()
        .map(|(run_dir, holder)| targets(run_dir, holder, processes))
        .collect();
    let send = |signal: Signal| {
        for ((run_dir, holder), groups) in runs.iter().zip(&targets) {
            if let Some(runtime) = runtime {
                let sig = match signal {
                    Signal::Terminate => StopSignal::Term,
                    Signal::Kill => StopSignal::Kill,
                };
                signal_inside(runtime, run_dir, sig);
            }
            for group in groups {
                processes.signal(holder, *group, signal);
            }
        }
    };
    let all_gone = || runs.iter().all(|(_, holder)| !processes.alive(holder));
    send(Signal::Terminate);
    wait_until(processes, grace, all_gone);
    let killed: Vec<bool> = runs
        .iter()
        .map(|(_, holder)| processes.alive(holder))
        .collect();
    send(Signal::Kill);
    if killed.contains(&true) {
        wait_until(processes, KILL_WAIT, all_gone);
    }
    killed
}

/// The groups a stop of the run signals, each once: the holder's own first, read before any
/// signal since it is gone once the holder is, then each the run folder records that is still
/// zaf's ([`owned_groups`]). A holder with no group to signal and none recorded is signalled
/// alone.
fn targets(run_dir: &Path, holder: &Holder, processes: &dyn Processes) -> Vec<Option<u32>> {
    let own = processes.group_of(holder);
    let mut targets = vec![own];
    for group in owned_groups(run_dir, processes) {
        if own != Some(group) {
            targets.push(Some(group));
        }
    }
    targets
}

/// Looks every [`POLL`] until the holder is gone or `limit` has passed; whether it is gone.
fn wait_gone(holder: &Holder, processes: &dyn Processes, limit: Duration) -> bool {
    wait_until(processes, limit, || !processes.alive(holder))
}

/// Looks every [`POLL`] until `done` holds or `limit` has passed; whether it holds.
fn wait_until(processes: &dyn Processes, limit: Duration, done: impl Fn() -> bool) -> bool {
    let mut waited = Duration::ZERO;
    while !done() {
        if waited >= limit {
            return false;
        }
        processes.pause(POLL);
        waited += POLL;
    }
    true
}

/// The run folders under `dir` that run now, of `task` when one is named and of every task when
/// none is: no `exit` recorded and a holder that is alive, read from the first of `holders` the
/// folder holds that names a live process. An absent folder is none; a folder with no `task` file
/// is not a run folder.
fn live_runs(
    dir: &Path,
    task: Option<TicketId>,
    holders: &[&str],
    processes: &dyn Processes,
) -> Result<Vec<Live>, SpawnError> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(source) if source.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(unreadable(dir, &source)),
    };
    let mut paths = BTreeSet::new();
    for entry in entries {
        let path = entry.map_err(|source| unreadable(dir, &source))?.path();
        if path.is_dir() {
            paths.insert(path);
        }
    }
    let mut live = Vec::new();
    for path in paths {
        let Some(text) = read_text(&path.join("task"))? else {
            continue;
        };
        let Some(of) = text.trim().parse::<u64>().ok().map(TicketId::from) else {
            continue;
        };
        if task.is_some_and(|task| task != of) {
            continue;
        }
        if path.join(super::phase::EXIT_FILE).exists() {
            continue;
        }
        let mut holder = None;
        for file in holders {
            if let Some(read) = read_text(&path.join(file))?.and_then(|text| Holder::parse(&text))
                && processes.alive(&read)
            {
                holder = Some(read);
                break;
            }
        }
        let Some(holder) = holder else {
            continue;
        };
        let instance = read_text(&path.join(super::phase::INSTANCE_FILE))?
            .map(|text| text.trim().to_owned())
            .unwrap_or_default();
        live.push(Live {
            run_dir: path,
            task: of,
            instance,
            holder,
        });
    }
    Ok(live)
}

fn unreadable(path: &Path, source: &std::io::Error) -> SpawnError {
    SpawnError::Read {
        path: path.to_owned(),
        reason: source.to_string(),
    }
}

/// A file's text; none when it is absent.
fn read_text(path: &Path) -> Result<Option<String>, SpawnError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(source) if source.kind() == ErrorKind::NotFound => Ok(None),
        Err(source) => Err(unreadable(path, &source)),
    }
}

#[cfg(test)]
mod tests;
