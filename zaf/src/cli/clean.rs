//! `zaf clean <task>`: ends the processes a merged or dropped task's workspace left, then drops it.
//!
//! Exit `0` once the workspace is dropped, each process with a terminal named on stderr as a
//! warning; `1` for a task that is not merged or dropped, has no workspace record, or whose record
//! names a folder outside the workspaces folder; `2` when a backend failed, `workspace-drop`
//! included.

use serde_json::json;

use super::Cli;
use super::exit::{self, BACKEND, OK, REFUSED};
use crate::app::clean::{self, CleanError};
use crate::composition::Composition;
use crate::domain::TicketId;

/// Cleans `task`'s recorded workspace.
pub fn run(cli: &Cli, task: TicketId) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    match clean::clean(&composition, task) {
        Ok(cleaned) => {
            for pid in &cleaned.left {
                crate::eprintln_zaf!(
                    "zaf {path}: warning: process {pid} holds a terminal in {task}'s workspace; left running"
                );
            }
            for pid in &cleaned.unowned {
                crate::eprintln_zaf!(
                    "zaf {path}: warning: process {pid} in {task}'s workspace was started by no run of {task}; left running"
                );
            }
            let pids =
                |pids: &[crate::domain::Pid]| pids.iter().map(|pid| pid.get()).collect::<Vec<_>>();
            if cli.json {
                println!(
                    "{}",
                    json!({
                        "task": task.get(),
                        "ended": pids(&cleaned.ended),
                        "left": pids(&cleaned.left),
                        "unowned": pids(&cleaned.unowned),
                        "dropped": cleaned.dropped,
                    })
                );
            } else if cli.more {
                for pid in &cleaned.ended {
                    println!("ended {pid}");
                }
                println!("dropped {task}'s workspace");
            }
            OK
        }
        Err(CleanError::Port(error)) => exit::fail(&path, &error),
        Err(error @ CleanError::Drop(_)) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
        Err(
            error @ (CleanError::Open(_) | CleanError::NoRecord(_) | CleanError::Outside { .. }),
        ) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            REFUSED
        }
    }
}
