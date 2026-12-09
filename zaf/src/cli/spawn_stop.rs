//! `zaf spawn stop <task>`: ends the instance running the task and releases its claim.
//!
//! Exit `0` once the instance is gone and the claim released, `1` when no instance runs the
//! task (nothing is changed), `2` when a run folder or the board cannot be read, the claim cannot
//! be released, or the instance would not end.
//!
//! `zaf spawn stop` with no task stops the whole build ([`run_build`]; design 0.6.1, D14): exit
//! `0` once it is stopped, `2` when a signal or a record fails. With `[container]` set it ends the
//! build's container last, named by the build's version ([`build_version`]); a version it cannot
//! learn leaves the container running, says so, and exits `2`.

use std::path::Path;
use std::time::{Duration, SystemTime};

use super::Cli;
use super::exit::{self, BACKEND, OK, REFUSED};
use super::json::{or_say, print_json};
use crate::adapters::process::{self, Signal as Sent};
use crate::app::actions::VERSION_VAR;
use crate::app::container::{BuildContainer, container_name};
use crate::app::hub::controls::Failure;
use crate::app::schedule::lock;
use crate::app::spawn::stop::build::{self, Graces};
use crate::app::spawn::stop::{self, GRACE, Processes, Signal, StopError, mark};
use crate::composition::Composition;
use crate::domain::TicketId;
use crate::ports::Holder;

/// The process table and the signals of this machine.
pub struct Machine;

impl Processes for Machine {
    fn alive(&self, holder: &Holder) -> bool {
        process::alive(holder)
    }

    fn group_of(&self, holder: &Holder) -> Option<u32> {
        process::group_of(holder)
    }

    fn signal(&self, holder: &Holder, group: Option<u32>, signal: Signal) {
        process::signal(holder, group, sent(signal));
    }

    fn pause(&self, time: Duration) {
        std::thread::sleep(time);
    }

    fn group_alive(&self, group: u32) -> bool {
        process::group_alive(group)
    }

    fn signal_group(&self, group: u32, signal: Signal) {
        process::signal_group(group, sent(signal));
    }

    fn started(&self, pid: u32) -> Option<String> {
        process::holder_of(pid).map(|holder| holder.start)
    }
}

/// The process adapter's signal for the stop's.
fn sent(signal: Signal) -> Sent {
    match signal {
        Signal::Terminate => Sent::Terminate,
        Signal::Kill => Sent::Kill,
    }
}

/// What `POST /api/stop` runs: the stop of `zaf spawn stop`, from the project at `root`, over this
/// machine's processes. A project whose manifest or board cannot be composed is a failure of a
/// backend, as for the verb.
pub fn stop_in(root: &Path, home: Option<&Path>, task: TicketId) -> Result<stop::Stopped, Failure> {
    let composition = Composition::discover_with_home(root, home)
        .map_err(|error| Failure::Failed(error.to_string()))?;
    let board = composition
        .board()
        .map_err(|error| Failure::Failed(error.to_string()))?;
    let runtime = composition.container_runtime();
    stop::stop_on(
        task,
        &composition.state_dir(),
        board.as_ref(),
        &Machine,
        GRACE,
        runtime.as_deref(),
    )
    .map_err(Failure::from)
}

/// Stops the whole build ([`build::stop_build`]): exit `0` once it is stopped, `2` when the mark,
/// the runs or the lock could not be read or written, or any step could not be done (a process
/// that outlived its kill, a `stopped` not written, a claim not released), each said on stderr.
pub fn run_build(cli: &Cli) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let board = match composition.board() {
        Ok(board) => board,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let at = mark::Stopped {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        at: SystemTime::now(),
    };
    let state_dir = composition.state_dir();
    let runtime = composition.container_runtime();
    // The build's version names its container: read before the stop ends the scheduler.
    let container = match (runtime.as_deref(), build_version(&state_dir)) {
        (Some(runtime), Some(version)) => Some(BuildContainer {
            runtime,
            name: container_name(&composition, &version),
        }),
        (Some(_), None) => {
            crate::eprintln_zaf!(
                "zaf {path}: the build's version is not known (no scheduler runs and {VERSION_VAR} is not set), so its container is not ended"
            );
            None
        }
        (None, _) => None,
    };
    let unended = runtime.is_some() && container.is_none();
    let stopped = match build::stop_build(
        &state_dir,
        &at,
        board.as_ref(),
        &Machine,
        Graces::default(),
        container.as_ref(),
    ) {
        Ok(stopped) => stopped,
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return BACKEND;
        }
    };
    if cli.json {
        or_say(print_json(&serde_json::json!({
            "stopped": stopped.runs.iter().map(|run| serde_json::json!({
                "instance": run.instance,
                "pid": run.pid,
                "run": run.run_dir,
                "killed": run.killed,
            })).collect::<Vec<_>>(),
            "scheduler": stopped.scheduler.as_ref().map(|scheduler| serde_json::json!({
                "pid": scheduler.pid,
                "killed": scheduler.killed,
                "hub": scheduler.hub,
            })),
            "released": stopped.released.iter().map(|released| serde_json::json!({
                "task": released.task.get(),
                "instance": released.instance.to_string(),
            })).collect::<Vec<_>>(),
            "failures": stopped.failures.iter().map(ToString::to_string).collect::<Vec<_>>(),
        })));
    } else {
        for run in &stopped.runs {
            let how = if run.killed { ", killed" } else { "" };
            println!("stopped {} (pid {}{how})", run.instance, run.pid);
        }
        match &stopped.scheduler {
            Some(scheduler) if scheduler.hub => {
                println!(
                    "stopped the hub's watch (pid {}); the hub goes on",
                    scheduler.pid
                );
            }
            Some(scheduler) => {
                let how = if scheduler.killed { ", killed" } else { "" };
                println!("stopped the scheduler (pid {}{how})", scheduler.pid);
            }
            None => println!("no scheduler ran"),
        }
        for released in &stopped.released {
            println!("released {}", released.task);
        }
        println!("the build is stopped; zaf spawn start starts it again");
    }
    for failure in &stopped.failures {
        crate::eprintln_zaf!("zaf {path}: {failure}");
    }
    if stopped.failures.is_empty() && !unended {
        OK
    } else {
        BACKEND
    }
}

/// The version the build toward which is stopped: `ZAF_VERSION` when set, else the running
/// scheduler's `--version`, as the tick reads it; none when neither says.
fn build_version(state_dir: &Path) -> Option<String> {
    std::env::var(VERSION_VAR)
        .ok()
        .filter(|version| !version.is_empty())
        .or_else(|| lock::running(state_dir, &process::alive).map(|holding| holding.version))
}

/// Stops `task`'s instance and releases its claim.
pub fn run(cli: &Cli, task: TicketId) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let board = match composition.board() {
        Ok(board) => board,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let runtime = composition.container_runtime();
    match stop::stop_on(
        task,
        &composition.state_dir(),
        board.as_ref(),
        &Machine,
        GRACE,
        runtime.as_deref(),
    ) {
        Ok(stopped) => {
            if cli.json {
                or_say(print_json(&serde_json::json!({
                    "task": task.get(),
                    "stopped": stopped.runs.iter().map(|run| serde_json::json!({
                        "instance": run.instance,
                        "pid": run.pid,
                        "run": run.run_dir,
                        "killed": run.killed,
                    })).collect::<Vec<_>>(),
                    "released": stopped.released.iter().map(|released| {
                        released.instance.to_string()
                    }).collect::<Vec<_>>(),
                })));
            } else {
                for run in &stopped.runs {
                    let how = if run.killed { ", killed" } else { "" };
                    println!("stopped {} (pid {}{how})", run.instance, run.pid);
                }
                if stopped.released.is_empty() {
                    println!("{task} held no claim");
                } else {
                    println!("released {task}");
                }
            }
            OK
        }
        Err(error @ StopError::NoInstance(_)) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            REFUSED
        }
        Err(StopError::Port(error)) => exit::fail(&path, &error),
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
    }
}
