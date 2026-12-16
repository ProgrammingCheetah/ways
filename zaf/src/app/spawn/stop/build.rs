//! `zaf spawn stop` with no task: stops the whole build (design 0.6.1, D14), in the design's
//! order:
//!
//! 1. writes the mark `<state>/build.stopped` ([`mark::mark_stopped`]), so nothing new starts;
//! 2. ends every live phase run: each group it records, and its holder's, get `SIGTERM`, a grace,
//!    then `SIGKILL`, with the steps the task stop ends one by ([`super::stop`]); then every live
//!    run under `<state>/runs/` the same way (below);
//! 3. sends the scheduler the lock names `SIGTERM`, waits up to [`SCHEDULER_GRACE`] for its lock to
//!    be free, then sends `SIGKILL`; a hub's watch, whose lock line says so, is never signalled,
//!    since the process it names is the hub: it ends on the mark after its tick, and the stop
//!    waits the same grace for its lock and says so when it is still held;
//! 4. reads the runs again and ends any that started in between, as in step 2;
//!    A phase run folder of a task with no holder recorded yet, no `exit` and no `stopped` is a
//!    phase the scheduler started at the first read: the stop has no process to end for it, so it
//!    marks the run `stopped` and releases its task's claim ([`Done::take_unheld`]);
//! 5. writes `stopped` in each run folder it ended ([`mark_run_stopped`]), and marks ended each
//!    launch it ended ([`end_launch`]): one under `<state>/runs/` it ended itself, and one made
//!    inside a phase run it ended (a group both folders record), whose `zaf launch` a signal
//!    ended before it could mark its launch, so its key names nothing from then on;
//! 6. releases the claim of each task whose run it ended;
//! 7. ends the build's container, when it is handed one ([`BuildContainer`]; epic #1416, ruling
//!    #1424).
//!
//! Questions, workspaces, pull requests and run records stay; the only file added to a run folder
//! is `stopped`.
//!
//! A live run is a phase run folder with no `exit` whose launcher (`pid`) or, for an inline run,
//! whose action body (`inline-body`) lives. The inline run's `inline` mark names the tick itself,
//! which step 3 ends as the scheduler: a run is never ended through it. Only groups zaf's own
//! records name are signalled: the run folder's `groups`, and the group of the process its own
//! record names.
//!
//! A run folder under `<state>/runs/` with no `exit` is a live run too, ended in the same steps
//! ([`LiveLaunch`]): a launch the tick started through `zaf launch` (a planning or challenger
//! instance) while its launcher (`pid`) lives, and a local CI run (`ci-<n>`), which has no `pid`,
//! while a group its `groups` records has a process. Each leads process groups of its own, which
//! the scheduler's end does not reach. Its launcher is signalled alone, and each of its recorded
//! groups as a whole; a `pid` that names the scheduler is a launch the tick has only reserved, which
//! step 3 ends with the scheduler. Such a run has no task, so no claim is released for it.
//!
//! `spawn.lock` is held over steps 1 and 2 and again over 4 to 6, so no tick starts a phase between
//! a read of the runs and their end. It is let go over step 3, since a tick the scheduler is in
//! may be waiting for it and could not end otherwise.
//!
//! What could not be done is said, not hidden, and does not stop the rest: a run or a scheduler
//! that outlived its kill, a `stopped` that could not be written, a claim that could not be
//! released ([`Failure`]). A run that outlived its kill is not marked `stopped` and keeps its claim.
//!
//! The run folder's `stopped` file is this module's alone (ruling #1457): [`mark_run_stopped`]
//! writes it and [`run_stopped`] reads it; no other module touches it.
//!
//! The interfaces (#1564): `spawn-stop.build`, the no-task form of `zaf spawn stop`
//! ([`stop_build`]), and `run.stopped`, the empty `stopped` file in a run folder the build stop
//! ended, with [`mark_run_stopped`] and [`run_stopped`] as its only door.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{
    KILL_WAIT, Live, Processes, Signal, StoppedRun, end, live_runs, mark, owned_groups, read_text,
    unreadable, wait_gone, wait_until,
};
use crate::app::actions::PHASES_DIR;
use crate::app::broker::end_launch;
use crate::app::container::BuildContainer;
use crate::app::schedule::lock;
use crate::app::schedule::record::{INLINE_BODY_FILE, PID_FILE, recorded_groups};
use crate::app::spawn::runs::{EXIT_FILE, HOLDER_FILE, LAUNCH_FILE, LaunchRecord};
use crate::app::spawn::{RUNS_DIR, Released, SpawnError, lock as spawn_lock};
use crate::domain::TicketId;
use crate::ports::{Board, Holder};

/// How long the scheduler gets to let its lock go after `SIGTERM` before it is killed.
pub const SCHEDULER_GRACE: Duration = Duration::from_secs(30);

/// The file a run folder holds once the build stop has ended the run: empty.
const STOPPED_FILE: &str = "stopped";

/// The files of a run folder that name the process the build stop ends, in order: the launcher's,
/// then an inline run's body.
const BUILD_HOLDERS: &[&str] = &[PID_FILE, INLINE_BODY_FILE];

/// Writes `stopped`, empty, in the run folder `run_dir`: the build stop ended the run.
pub fn mark_run_stopped(run_dir: &Path) -> io::Result<()> {
    std::fs::write(run_dir.join(STOPPED_FILE), "")
}

/// Whether the build stop ended the run of the folder `run_dir`.
pub fn run_stopped(run_dir: &Path) -> bool {
    run_dir.join(STOPPED_FILE).exists()
}

/// How long each step waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Graces {
    /// A run's, after `SIGTERM` ([`super::GRACE`]).
    pub run: Duration,
    /// The scheduler's, after `SIGTERM` ([`SCHEDULER_GRACE`]).
    pub scheduler: Duration,
}

impl Default for Graces {
    fn default() -> Self {
        Self {
            run: super::GRACE,
            scheduler: SCHEDULER_GRACE,
        }
    }
}

/// The scheduler the stop ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoppedScheduler {
    /// Its process.
    pub pid: u32,
    /// Whether it held its lock past the grace and was killed.
    pub killed: bool,
    /// Whether it was a hub's watch, which the mark ends and no signal reaches: the hub goes on.
    pub hub: bool,
}

/// Something the stop could not do; the rest was done.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// A run's process outlived its kill: its folder is not marked and its claim is kept.
    #[error("{pid} ({instance}) did not end, even killed; {} is not marked stopped", run_dir.display())]
    Survived {
        /// Its run folder.
        run_dir: PathBuf,
        /// The instance.
        instance: String,
        /// Its process.
        pid: u32,
    },
    /// The scheduler still held its lock after the kill.
    #[error("the scheduler (pid {pid}) still holds its lock, even killed")]
    Scheduler {
        /// Its process.
        pid: u32,
    },
    /// A hub's watch still held its lock after the grace: it ends after its tick, and the hub was
    /// not signalled.
    #[error(
        "the hub's watch (pid {pid}) still holds the scheduler lock; it ends after its tick, and the hub is not signalled"
    )]
    HubWatch {
        /// The hub's process.
        pid: u32,
    },
    /// A launch the stop ended could not be marked ended: its key still names it.
    #[error("cannot mark the launch in {} ended, so its key still names it: {reason}", run_dir.display())]
    LaunchKey {
        /// The launch's run folder.
        run_dir: PathBuf,
        /// What the system said.
        reason: String,
    },
    /// `stopped` could not be written in a run folder.
    #[error("cannot write {}: {reason}", run_dir.join(STOPPED_FILE).display())]
    Record {
        /// The run folder.
        run_dir: PathBuf,
        /// Why.
        reason: String,
    },
    /// A claim could not be read or released.
    #[error("cannot release {task}: {reason}")]
    Release {
        /// The task.
        task: TicketId,
        /// Why.
        reason: String,
    },
    /// The build's container could not be ended.
    #[error("cannot end the build's container {name}: {reason}")]
    Container {
        /// Its name.
        name: String,
        /// Why.
        reason: String,
    },
}

/// What the build stop did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildStopped {
    /// The runs ended, in the order they were.
    pub runs: Vec<StoppedRun>,
    /// The scheduler ended; none when none ran.
    pub scheduler: Option<StoppedScheduler>,
    /// The claims released.
    pub released: Vec<Released>,
    /// What could not be done.
    pub failures: Vec<Failure>,
}

/// Why the build was not stopped at all.
#[derive(Debug, thiserror::Error)]
pub enum BuildStopError {
    /// The mark could not be written: nothing else was done.
    #[error("cannot write the stop mark: {0}")]
    Mark(io::Error),
    /// The runs could not be read, or the lock taken.
    #[error(transparent)]
    Spawn(#[from] SpawnError),
}

/// Stops the build of the state folder `state_dir` in the order the module above sets, writing
/// `at` as the mark and ending `container` last; none for a project without `[container]`.
pub fn stop_build(
    state_dir: &Path,
    at: &mark::Stopped,
    board: &dyn Board,
    processes: &dyn Processes,
    graces: Graces,
    container: Option<&BuildContainer<'_>>,
) -> Result<BuildStopped, BuildStopError> {
    let mut done = Done::default();
    {
        let _held = spawn_lock(state_dir)?;
        mark::mark_stopped(state_dir, at).map_err(BuildStopError::Mark)?;
        done.end_live(state_dir, processes, graces.run)?;
    }
    let scheduler = stop_scheduler(state_dir, processes, graces.scheduler, &mut done.failures);
    let _held = spawn_lock(state_dir)?;
    done.end_live(state_dir, processes, graces.run)?;
    done.take_unheld(state_dir)?;
    for (run, _) in &done.ended {
        if let Err(error) = mark_run_stopped(&run.run_dir) {
            done.failures.push(Failure::Record {
                run_dir: run.run_dir.clone(),
                reason: error.to_string(),
            });
        }
    }
    for run_dir in ended_launches(state_dir, &done.ended) {
        if let Err(error) = end_launch(&run_dir) {
            done.failures.push(Failure::LaunchKey {
                run_dir,
                reason: error.to_string(),
            });
        }
    }
    let released = release(board, &done.ended, &mut done.failures);
    if let Some(container) = container
        && let Err(error) = container.end()
    {
        done.failures.push(Failure::Container {
            name: container.name.to_string(),
            reason: error.to_string(),
        });
    }
    Ok(BuildStopped {
        runs: done.ended.into_iter().map(|(run, _)| run).collect(),
        scheduler,
        released,
        failures: done.failures,
    })
}

/// Stops the runs of `tasks` alone, which are one version's: each live phase run of those tasks
/// is ended in the steps [`stop_build`] ends one by, marked `stopped`, and its claim released.
///
/// The build is not marked stopped, the scheduler and every other task's run are left as they
/// are, and no launch under `<state>/runs/` is ended on its own: the stop of a version leaves the
/// other versions running. What could not be done is in `failures`, and the rest was done.
pub fn stop_tasks(
    state_dir: &Path,
    tasks: &BTreeSet<TicketId>,
    board: &dyn Board,
    processes: &dyn Processes,
    grace: Duration,
) -> Result<BuildStopped, BuildStopError> {
    let mut done = Done {
        only: Some(tasks.clone()),
        ..Done::default()
    };
    let _held = spawn_lock(state_dir)?;
    done.end_live(state_dir, processes, grace)?;
    done.take_unheld(state_dir)?;
    for (run, _) in &done.ended {
        if let Err(error) = mark_run_stopped(&run.run_dir) {
            done.failures.push(Failure::Record {
                run_dir: run.run_dir.clone(),
                reason: error.to_string(),
            });
        }
    }
    for run_dir in ended_launches(state_dir, &done.ended) {
        if let Err(error) = end_launch(&run_dir) {
            done.failures.push(Failure::LaunchKey {
                run_dir,
                reason: error.to_string(),
            });
        }
    }
    let released = release(board, &done.ended, &mut done.failures);
    Ok(BuildStopped {
        runs: done.ended.into_iter().map(|(run, _)| run).collect(),
        scheduler: None,
        released,
        failures: done.failures,
    })
}

/// What the steps have done so far.
#[derive(Default)]
struct Done {
    /// The tasks whose runs alone are ended; none when every run is.
    only: Option<BTreeSet<TicketId>>,
    /// The runs ended, each with its task; none for a run under `<state>/runs/`.
    ended: Vec<(StoppedRun, Option<TicketId>)>,
    /// The run folders already dealt with, ended or survived.
    seen: BTreeSet<PathBuf>,
    failures: Vec<Failure>,
}

impl Done {
    /// Ends every live run not yet dealt with.
    fn end_live(
        &mut self,
        state_dir: &Path,
        processes: &dyn Processes,
        grace: Duration,
    ) -> Result<(), SpawnError> {
        let live = live_runs(&state_dir.join(PHASES_DIR), None, BUILD_HOLDERS, processes)?;
        let live: Vec<Live> = live
            .into_iter()
            .filter(|run| {
                self.only
                    .as_ref()
                    .is_none_or(|only| only.contains(&run.task))
                    && self.seen.insert(run.run_dir.clone())
            })
            .collect();
        let ending: Vec<(&Path, &Holder)> = live
            .iter()
            .map(|run| (run.run_dir.as_path(), &run.holder))
            .collect();
        // No signal inside a container: the build's stop ends the container itself.
        let killed = end(&ending, processes, grace, None);
        for (
            Live {
                run_dir,
                task,
                instance,
                holder,
            },
            killed,
        ) in live.into_iter().zip(killed)
        {
            if processes.alive(&holder) {
                self.failures.push(Failure::Survived {
                    run_dir,
                    instance,
                    pid: holder.pid,
                });
                continue;
            }
            self.ended.push((
                StoppedRun {
                    run_dir,
                    instance,
                    pid: holder.pid,
                    killed,
                },
                Some(task),
            ));
        }
        if self.only.is_some() {
            // A launch under `<state>/runs/` has no task, so it is no version's.
            return Ok(());
        }
        self.end_launches(state_dir, processes, grace)
    }

    /// Whether the run of `task` is one this stop ends.
    fn wants(&self, task: TicketId) -> bool {
        self.only.as_ref().is_none_or(|only| only.contains(&task))
    }

    /// Takes every phase run folder whose holder was not yet recorded when the scheduler ended: a
    /// task, no `exit`, none of the [`BUILD_HOLDERS`] files and no `stopped`. It is counted ended
    /// with pid 0, so it is marked `stopped` and its task's claim released.
    fn take_unheld(&mut self, state_dir: &Path) -> Result<(), SpawnError> {
        let dir = state_dir.join(PHASES_DIR);
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(source) => return Err(unreadable(&dir, &source)),
        };
        let mut paths = BTreeSet::new();
        for entry in entries {
            let path = entry.map_err(|source| unreadable(&dir, &source))?.path();
            if path.is_dir() {
                paths.insert(path);
            }
        }
        for path in paths {
            let Some(task) = read_text(&path.join("task"))?
                .and_then(|text| text.trim().parse::<u64>().ok())
                .map(TicketId::from)
            else {
                continue;
            };
            if !self.wants(task) {
                continue;
            }
            if path.join(EXIT_FILE).exists()
                || run_stopped(&path)
                || BUILD_HOLDERS.iter().any(|file| path.join(file).exists())
                || !self.seen.insert(path.clone())
            {
                continue;
            }
            let instance = read_text(&path.join("instance"))?
                .map(|text| text.trim().to_owned())
                .unwrap_or_default();
            self.ended.push((
                StoppedRun {
                    run_dir: path,
                    instance,
                    pid: 0,
                    killed: false,
                },
                Some(task),
            ));
        }
        Ok(())
    }

    /// Ends every live run under `<state>/runs/` not yet dealt with ([`LiveLaunch`]): `SIGTERM` to
    /// its launcher alone and to each of its live groups, up to `grace` for all to be gone, then
    /// `SIGKILL` to what is left.
    fn end_launches(
        &mut self,
        state_dir: &Path,
        processes: &dyn Processes,
        grace: Duration,
    ) -> Result<(), SpawnError> {
        let alive = |holder: &Holder| processes.alive(holder);
        let scheduler = lock::running(state_dir, &alive).map(|holding| holding.holder());
        let live: Vec<LiveLaunch> =
            live_launches(&state_dir.join(RUNS_DIR), scheduler.as_ref(), processes)?
                .into_iter()
                .filter(|run| self.seen.insert(run.run_dir.clone()))
                .collect();
        if live.is_empty() {
            return Ok(());
        }
        let send = |signal: Signal| {
            for run in &live {
                if let Some(holder) = &run.holder {
                    processes.signal(holder, None, signal);
                }
                for group in &run.groups {
                    processes.signal_group(*group, signal);
                }
            }
        };
        let all_gone = || live.iter().all(|run| !run.lives(processes));
        send(Signal::Terminate);
        wait_until(processes, grace, all_gone);
        let killed: Vec<bool> = live.iter().map(|run| run.lives(processes)).collect();
        if killed.contains(&true) {
            send(Signal::Kill);
            wait_until(processes, KILL_WAIT, all_gone);
        }
        for (run, killed) in live.into_iter().zip(killed) {
            let pid = run.pid();
            if run.lives(processes) {
                self.failures.push(Failure::Survived {
                    run_dir: run.run_dir,
                    instance: run.instance,
                    pid,
                });
                continue;
            }
            self.ended.push((
                StoppedRun {
                    run_dir: run.run_dir,
                    instance: run.instance,
                    pid,
                    killed,
                },
                None,
            ));
        }
        Ok(())
    }
}

/// A live run folder under `<state>/runs/`: a launch the tick started through `zaf launch`, or a
/// local CI run.
struct LiveLaunch {
    run_dir: PathBuf,
    /// The instance its launch record names; the folder's name when it has none (a CI run).
    instance: String,
    /// The launcher its `pid` names, alive; none for a run known by its groups alone, and for a
    /// `pid` that names the scheduler, whose reservation step 3 ends.
    holder: Option<Holder>,
    /// The groups its `groups` records that had a process when it was read.
    groups: Vec<u32>,
}

impl LiveLaunch {
    /// Whether anything of it still runs: its launcher, or a process of one of its groups.
    fn lives(&self, processes: &dyn Processes) -> bool {
        self.holder
            .as_ref()
            .is_some_and(|holder| processes.alive(holder))
            || self
                .groups
                .iter()
                .any(|group| processes.group_alive(*group))
    }

    /// The process it is named by: its launcher's, else its first group's leader.
    fn pid(&self) -> u32 {
        self.holder
            .as_ref()
            .map(|holder| holder.pid)
            .or_else(|| self.groups.first().copied())
            .unwrap_or_default()
    }
}

/// The live run folders under `runs_dir`, by name: no `exit`, and a launcher its `pid` names that
/// lives and is not `scheduler`, or a recorded group with a process. An absent folder is none.
fn live_launches(
    runs_dir: &Path,
    scheduler: Option<&Holder>,
    processes: &dyn Processes,
) -> Result<Vec<LiveLaunch>, SpawnError> {
    let entries = match std::fs::read_dir(runs_dir) {
        Ok(entries) => entries,
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(unreadable(runs_dir, &source)),
    };
    let mut paths = BTreeSet::new();
    for entry in entries {
        let path = entry
            .map_err(|source| unreadable(runs_dir, &source))?
            .path();
        if path.is_dir() {
            paths.insert(path);
        }
    }
    let mut live = Vec::new();
    for path in paths {
        if path.join(EXIT_FILE).exists() {
            continue;
        }
        let holder = read_text(&path.join(HOLDER_FILE))?
            .and_then(|text| Holder::parse(&text))
            .filter(|holder| Some(holder) != scheduler && processes.alive(holder));
        let groups: Vec<u32> = owned_groups(&path, processes)
            .into_iter()
            .filter(|group| processes.group_alive(*group))
            .collect();
        if holder.is_none() && groups.is_empty() {
            continue;
        }
        let instance = read_text(&path.join(LAUNCH_FILE))?
            .and_then(|text| serde_json::from_str::<LaunchRecord>(&text).ok())
            .map(|record| record.instance)
            .unwrap_or_else(|| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
        live.push(LiveLaunch {
            run_dir: path,
            instance,
            holder,
            groups,
        });
    }
    Ok(live)
}

/// Ends the scheduler whose lock is held under `state_dir`: `SIGTERM`, up to `grace` for the lock
/// to be free, then `SIGKILL` and a short wait. A hub's watch gets no signal: up to `grace` for the
/// lock, which the mark lets go. None when no scheduler holds it.
fn stop_scheduler(
    state_dir: &Path,
    processes: &dyn Processes,
    grace: Duration,
    failures: &mut Vec<Failure>,
) -> Option<StoppedScheduler> {
    let alive = |holder: &Holder| processes.alive(holder);
    let holding = lock::running(state_dir, &alive)?;
    let holder = holding.holder();
    let free = || lock::running(state_dir, &alive).is_none();
    if holding.hub {
        if !wait_until(processes, grace, free) {
            failures.push(Failure::HubWatch { pid: holder.pid });
        }
        return Some(StoppedScheduler {
            pid: holder.pid,
            killed: false,
            hub: true,
        });
    }
    processes.signal(&holder, None, Signal::Terminate);
    let let_go = wait_until(processes, grace, free);
    if !let_go {
        processes.signal(&holder, None, Signal::Kill);
        if !wait_until(processes, KILL_WAIT, free) {
            failures.push(Failure::Scheduler { pid: holder.pid });
        }
    }
    // A scheduler that let its lock go may still be ending: give it the kill's wait to be gone.
    wait_gone(&holder, processes, KILL_WAIT);
    Some(StoppedScheduler {
        pid: holder.pid,
        killed: !let_go,
        hub: false,
    })
}

/// The launch folders under `<state>/runs/` of the runs the stop `ended`: each of them that is one,
/// and each that records a group a phase run of them records, which `zaf launch` made inside it.
/// A folder that cannot be read is none.
pub(super) fn ended_launches(
    state_dir: &Path,
    ended: &[(StoppedRun, Option<TicketId>)],
) -> BTreeSet<PathBuf> {
    let runs_dir = state_dir.join(RUNS_DIR);
    let mut launches: BTreeSet<PathBuf> = ended
        .iter()
        .map(|(run, _)| run.run_dir.clone())
        .filter(|run_dir| run_dir.starts_with(&runs_dir))
        .collect();
    let made: BTreeSet<u32> = ended
        .iter()
        .filter(|(run, _)| !run.run_dir.starts_with(&runs_dir))
        .flat_map(|(run, _)| recorded_groups(&run.run_dir))
        .map(|recorded| recorded.group.get())
        .collect();
    if made.is_empty() {
        return launches;
    }
    let folders = std::fs::read_dir(&runs_dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir());
    for folder in folders {
        if recorded_groups(&folder)
            .iter()
            .any(|recorded| made.contains(&recorded.group.get()))
        {
            launches.insert(folder);
        }
    }
    launches
}

/// Releases the claim of each task whose run was ended.
fn release(
    board: &dyn Board,
    ended: &[(StoppedRun, Option<TicketId>)],
    failures: &mut Vec<Failure>,
) -> Vec<Released> {
    let tasks: BTreeSet<TicketId> = ended.iter().filter_map(|(_, task)| *task).collect();
    if tasks.is_empty() {
        return Vec::new();
    }
    let claims = match board.claims() {
        Ok(claims) => claims,
        Err(error) => {
            failures.extend(tasks.iter().map(|task| Failure::Release {
                task: *task,
                reason: error.to_string(),
            }));
            return Vec::new();
        }
    };
    let mut released = Vec::new();
    for claim in claims.iter().filter(|claim| tasks.contains(&claim.task)) {
        match board.release(claim.task, &claim.instance) {
            Ok(()) => released.push(Released {
                task: claim.task,
                instance: claim.instance.clone(),
            }),
            Err(error) => failures.push(Failure::Release {
                task: claim.task,
                reason: error.to_string(),
            }),
        }
    }
    released
}

#[cfg(test)]
mod tests;
