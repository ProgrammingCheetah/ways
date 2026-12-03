//! The internal `zaf spawn ci-run <run-folder>` (0.6.1 D6): a local CI run, which the tick starts
//! detached, in a process group of its own, with its CI checkout's lock as its standard input.
//! Not in the help. It runs `[gate] full` on the run folder's commit in its checkout and writes
//! the commit's check record ([`crate::app::local_ci::run::run`]): exit `0` when the gate passed,
//! `1` when it failed, `2` when no record could be written.

use std::path::Path;

use super::Cli;
use super::exit::{self, BACKEND, OK, REFUSED};
use crate::app::local_ci::run;
use crate::composition::Composition;
use crate::ports::CheckState;

/// Runs the CI run of `run_dir` and records how it ended.
pub fn ci_run(cli: &Cli, run_dir: &Path) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let run_dir = match std::path::absolute(run_dir) {
        Ok(run_dir) => run_dir,
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {}: {error}", run_dir.display());
            return BACKEND;
        }
    };
    match run::run(&composition, &run_dir) {
        Ok(CheckState::Passed) => OK,
        Ok(_) => REFUSED,
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
    }
}
