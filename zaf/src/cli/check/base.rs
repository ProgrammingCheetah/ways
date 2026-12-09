//! `zaf check base [--version <v>]` (0.6.3 D12): says whether zaf's own gate passes on the head of
//! the version's integration branch. Exit 0 on a pass or with no `[gate] full`; exit 1 with the
//! gate's last lines when it fails.

use std::path::Path;

use super::super::Cli;
use super::super::exit::{self, OK, REFUSED};
use super::super::slice::VERSION_VAR;
use crate::app::chair::ReleaseVersion;
use crate::app::check::base::run_base;
use crate::composition::Composition;
use crate::domain::screen::clean;
use crate::ports::CheckState;

/// How many of the gate's last lines a failure prints.
const LAST_LINES: usize = 20;

/// Runs `zaf check base`, for `version` or else `ZAF_VERSION`.
pub fn run(cli: &Cli, version: Option<&str>) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    // With no version, a branch pattern that names none still resolves.
    let version = version
        .map(str::to_owned)
        .or_else(|| std::env::var(VERSION_VAR).ok())
        .unwrap_or_default();
    let run = match run_base(&composition, &ReleaseVersion::from(version.as_str())) {
        Ok(run) => run,
        Err(error) => return exit::fail(&path, &error),
    };
    if run.state != CheckState::Failed {
        println!("base passes");
        return OK;
    }
    println!("base fails");
    if let Some(output) = &run.output {
        print_last_lines(output);
    }
    REFUSED
}

/// Prints the last lines of the gate's output, then where the whole of it is.
fn print_last_lines(output: &Path) {
    let bytes = std::fs::read(output).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    for line in &lines[lines.len().saturating_sub(LAST_LINES)..] {
        println!("{}", clean(line));
    }
    println!("output: {}", output.display());
}
