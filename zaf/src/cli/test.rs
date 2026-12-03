//! `zaf test <name>`: runs one named test through the `[gate] tests` line, in the current
//! workspace with the gate's environment, and prints what it printed.
//!
//! Exit `0` when the test passed; `1` when it failed, for a name that is empty or holds a line
//! break, and for a project with no `[gate] tests` line; `2` when a backend failed (the shell, a
//! timeout, the manifest).

use serde_json::json;

use super::Cli;
use super::exit::{self, OK, REFUSED};
use crate::app::test::{self, TestName};
use crate::composition::Composition;
use crate::ports::GateVerdict;

/// Runs the test `name` names.
pub fn run(cli: &Cli, name: &TestName) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let gate_run = match test::test(&composition, name) {
        Ok(gate_run) => gate_run,
        Err(error) => return exit::fail(&path, &error),
    };
    let passed = gate_run.verdict == GateVerdict::Passed;
    if cli.json {
        println!(
            "{}",
            json!({
                "test": name.as_str(),
                "passed": passed,
                "output": gate_run.output,
            })
        );
    } else {
        print!("{}", gate_run.output);
        if !passed {
            crate::eprintln_zaf!("zaf {path}: {name} failed");
        }
    }
    if passed { OK } else { REFUSED }
}
