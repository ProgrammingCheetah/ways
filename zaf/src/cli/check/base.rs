//! `zaf check base [--version <name>]` (0.6.3 D12): says whether zaf's own gate passes on the head
//! of the release's integration branch. Exit 0 on a pass or with no `[gate] full`; exit 1 with the
//! gate's last lines when it fails.
//!
//! The name is any of the release's (0.6.6 design D8): its number, its ID or its label, else
//! `ZAF_VERSION`, the number of the build a run is for. It is resolved here, and the branch is the
//! release's number's (D25). A number no release has yet names its branch all the same; any other
//! name no release has, and a release with no number, is refused (exit 1).

use std::path::Path;

use super::super::Cli;
use super::super::build_release;
use super::super::exit::{self, BACKEND, OK, REFUSED};
use super::super::slice::VERSION_VAR;
use crate::app::check::base::run_base;
use crate::app::releases::ResolveError;
use crate::composition::Composition;
use crate::domain::ReleaseNumber;
use crate::domain::screen::clean;
use crate::ports::CheckState;

/// How many of the gate's last lines a failure prints.
const LAST_LINES: usize = 20;

/// Runs `zaf check base`, for the release `version` names or else `ZAF_VERSION`.
pub fn run(cli: &Cli, version: Option<&str>) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    // With no gate there is no base to check, whichever release is named.
    if composition.manifest().gate.is_none() {
        println!("base passes");
        return OK;
    }
    let name = version
        .map(str::to_owned)
        .or_else(|| std::env::var(VERSION_VAR).ok())
        .filter(|name| !name.is_empty());
    let Some(name) = name else {
        crate::eprintln_zaf!(
            "zaf {path}: name the release whose base to check: --version <name>, or {VERSION_VAR}"
        );
        return REFUSED;
    };
    let number = match number_of(&composition, &name) {
        Ok(number) => number,
        Err((code, why)) => {
            crate::eprintln_zaf!("zaf {path}: {why}");
            return code;
        }
    };
    let run = match run_base(&composition, &number) {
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

/// The number of the release `name` names, whose integration branch the base is (D8, D25): a
/// number no release has yet stands for itself. Else the exit code and why there is none.
fn number_of(composition: &Composition, name: &str) -> Result<ReleaseNumber, (u8, String)> {
    match build_release::find(composition, name) {
        Ok(release) => release.number.clone().ok_or_else(|| {
            (
                REFUSED,
                format!(
                    "{} has no number yet, so it has no integration branch to check",
                    release.shown()
                ),
            )
        }),
        Err(ResolveError::NoSuchRelease(_)) => ReleaseNumber::parse(name)
            .ok_or_else(|| (REFUSED, format!("no release is called {name}"))),
        Err(ResolveError::Unreadable(why)) => {
            Err((BACKEND, format!("the releases cannot be read: {why}")))
        }
    }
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
