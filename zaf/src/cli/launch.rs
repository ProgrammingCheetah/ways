//! `zaf launch <role> --dir <workspace> --prompt <text>`: starts the role's model in the workspace
//! with an environment that holds no token, and waits for it (0.6.1 D9).
//!
//! The instance is the `<role>` instance with the number and epic of `ZAF_INSTANCE`, the instance
//! the calling action runs as. Its ticket is the task of the phase run folder `ZAF_RUN` names,
//! else that epic. Exit `0` when the model exits `0`; `1`, starting nothing, while the build is
//! stopped or, for a role with zaf tools, when no broker answers; `2` with no `ZAF_INSTANCE`, a
//! manifest that does not build the role's runner, a run folder or process that could not be
//! made, a build's container that could not run (with `[container]`, or no `ZAF_VERSION` to name
//! it by), or a model that failed. `--more` prints the run folder.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::Cli;
use super::exit::{self, BACKEND, OK, REFUSED};
use crate::app::launch::{self, LaunchError, LaunchRequest};
use crate::composition::Composition;
use crate::domain::{Instance, RoleName};
use crate::ports::{INSTANCE_VAR, RUN_VAR};

/// Starts `role` in `dir` on `prompt` and waits for it.
pub fn run(cli: &Cli, role: &RoleName, dir: &Path, prompt: &str) -> u8 {
    let path = cli.verb.path();
    let text = std::env::var(INSTANCE_VAR).unwrap_or_default();
    let Ok(caller) = text.parse::<Instance>() else {
        crate::eprintln_zaf!(
            "zaf {path}: set {INSTANCE_VAR} to `<role> instance <number> on #<epic>`, got `{text}`"
        );
        return BACKEND;
    };
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let task = std::env::var_os(RUN_VAR)
        .filter(|run| !run.is_empty())
        .and_then(|run| launch::phase_task(Path::new(&run)))
        .unwrap_or(caller.epic);
    let request = LaunchRequest {
        role: role.clone(),
        instance: Instance {
            role: role.clone(),
            ..caller
        },
        task,
        dir: std::path::absolute(dir).unwrap_or_else(|_| PathBuf::from(dir)),
        prompt: prompt.to_owned(),
    };
    match launch::launch(&composition, &request) {
        Ok(launched) => {
            if cli.json {
                println!(
                    "{}",
                    json!({
                        "instance": request.instance.to_string(),
                        "run": launched.run.display().to_string(),
                        "exit": launched.exit,
                    })
                );
            } else if cli.more {
                println!("{}", launched.run.display());
            }
            if launched.exit == 0 {
                OK
            } else {
                crate::eprintln_zaf!("zaf {path}: {} exited {}", request.instance, launched.exit);
                BACKEND
            }
        }
        Err(LaunchError::Composition(error)) => exit::fail_composition(&path, &error),
        Err(error @ (LaunchError::Stopped { .. } | LaunchError::NoBroker { .. })) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            REFUSED
        }
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
    }
}
