//! The internal `zaf spawn launch-run <run-folder>` (D52): the supervisor of a planning or
//! challenger launch, which the tick starts detached ([`crate::app::spawn::detach`]) and does not
//! wait for. Not in the help. The tick has reserved the run folder, written its brief and made this
//! process its holder; this runs the launch there through `zaf launch`, the one launcher
//! ([`Composition::launcher_for_role`]), and waits for it up to `[runners.claude]`'s time bound.
//! Once it has ended it records how it did in the run folder and on the epic
//! ([`spawn::run_begun`]), which frees the slot the launch held, and asks the running scheduler for
//! a tick ([`request::planner_ended`]). The version the instance builds is
//! the one in `ZAF_VERSION`, which the tick sets. Exit `0` when the launch ran and ended on its own
//! with its recorded exit, `2` when it could not run, timed out or could not be recorded, `1` when
//! the run folder is not a launch's or no version is given.

use std::path::Path;
use std::time::SystemTime;

use super::Cli;
use super::exit::{self, BACKEND, OK, REFUSED};
use super::slice::VERSION_VAR;
use crate::adapters::process;
use crate::app::schedule::{binary, request};
use crate::app::spawn::{self, PlannedLaunch};
use crate::composition::Composition;
use crate::domain::{Instance, InstanceName};

/// Runs the launch of `run_folder` to its end and records how it ended.
pub fn run(cli: &Cli, run_folder: &Path) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let board = match composition.board() {
        Ok(board) => board,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let run_dir = std::path::absolute(run_folder).unwrap_or_else(|_| run_folder.to_owned());
    let found = match spawn::runs::read_one(&run_dir) {
        Ok(found) => found,
        Err(error) => return super::spawn::failed(&path, &error),
    };
    let Some(instance) = found.instance() else {
        crate::eprintln_zaf!(
            "zaf {path}: {} is no launch's run folder",
            run_dir.display()
        );
        return REFUSED;
    };
    let Ok(version) = std::env::var(VERSION_VAR) else {
        crate::eprintln_zaf!("zaf {path}: {VERSION_VAR} names the release the instance builds");
        return REFUSED;
    };
    let project_env =
        match spawn::manifest_env(composition.manifest(), composition.root(), &version) {
            Ok(env) => env,
            Err(error) => {
                crate::eprintln_zaf!("zaf {path}: {error}");
                return BACKEND;
            }
        };
    // The brief holds the re-plans and the plan-again note the tick read: written before this
    // process started.
    let context = super::spawn::launch_context(
        &composition,
        &instance,
        &version,
        &project_env,
        Vec::new(),
        &std::collections::BTreeMap::new(),
    );
    let planned = PlannedLaunch { instance };
    let runner = binary::path_to_start()
        .map_err(|why| format!("{why}, to start the launcher"))
        .and_then(|zaf| {
            composition
                .launcher_for_role(&planned.instance.role, &zaf)
                .map_err(|error| error.to_string())
        });
    let runner = match runner {
        Ok(runner) => runner,
        Err(why) => {
            crate::eprintln_zaf!("zaf {path}: {}: {why}", planned.instance);
            // Nothing ran: the slot is freed, and the epic told.
            let code = match spawn::fail(board.as_ref(), &context, &planned) {
                Ok(()) => BACKEND,
                Err(error) => super::spawn::failed(&path, &error),
            };
            ask_for_a_tick(&path, &composition, &planned.instance);
            return code;
        }
    };
    let request = spawn::request(&context, &planned);
    let runtime = composition.container_runtime();
    let code = match spawn::run_begun_on(
        board.as_ref(),
        runner.as_ref(),
        &context,
        &planned,
        &request,
        runtime.as_deref(),
    ) {
        Ok(done) => match done.exit.problem() {
            Some(problem) => {
                crate::eprintln_zaf!("zaf {path}: {}: {problem}", done.instance);
                BACKEND
            }
            None => OK,
        },
        Err(error) => super::spawn::failed(&path, &error),
    };
    ask_for_a_tick(&path, &composition, &planned.instance);
    code
}

/// Asks the running scheduler for a tick now that the planning or challenger run `instance` has
/// ended, however it ended (D52): its slot is free and its epic may move. With no scheduler
/// running nothing is written; a request that cannot be written leaves it to the timer.
fn ask_for_a_tick(path: &str, composition: &Composition, instance: &Instance) {
    let instance = InstanceName::from(instance.to_string());
    let asked = request::planner_ended(
        &composition.state_dir(),
        &instance,
        SystemTime::now(),
        &process::alive,
    );
    if let Err(not_asked) = asked {
        let who = request::planner_end(&instance);
        crate::eprintln_zaf!("zaf {path}: {}", not_asked.left_to_the_timer(&who));
    }
}
