//! `zaf check tree <commit> [--kind gate|forge]` (0.6.3 D79): whether the commit's tree has a
//! recorded pass. Prints `passed at <tree>` and exits 0, or prints nothing and exits 1. The
//! record is read through `gate-passes` alone; with no `--kind` it asks for the gate, for the build
//! toward `ZAF_VERSION`.

use std::path::Path;

use serde_json::json;

use crate::app::actions::VERSION_VAR;
use crate::app::local_ci::{PassKind, gate_key, passed, passed_tree};
use crate::cli::Cli;
use crate::cli::exit::{self, OK, REFUSED};
use crate::cli::json::{or_say, print_json};
use crate::composition::Composition;
use crate::ports::{CommitId, PortError, TreeId};

/// Runs `check tree`.
pub fn run(cli: &Cli, commit: Option<&str>, kind: Option<&str>) -> u8 {
    let path = "check tree";
    let Some(commit) = commit else {
        crate::eprintln_zaf!(
            "zaf {path}: give a commit: `check tree <commit> [--kind gate|forge]`"
        );
        return REFUSED;
    };
    let kind = match kind {
        None | Some("gate") => PassKind::Gate,
        Some("forge") => PassKind::Forge,
        Some(other) => {
            crate::eprintln_zaf!("zaf {path}: `{other}` is not a kind: give `gate` or `forge`");
            return REFUSED;
        }
    };
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(path, &error),
    };
    let vcs = match composition.vcs() {
        Ok(vcs) => vcs,
        Err(error) => return exit::fail_composition(path, &error),
    };
    let tree = match vcs.tree_of(composition.root(), &CommitId::from(commit)) {
        Ok(tree) => tree,
        Err(error) => return exit::fail(path, &error),
    };
    match has_passed(&composition, &composition.state_dir(), kind, &tree) {
        Ok(true) => {
            if cli.json {
                or_say(print_json(
                    &json!({ "passed": true, "tree": tree.as_str() }),
                ));
            } else {
                println!("passed at {}", tree.as_str());
            }
            OK
        }
        Ok(false) => REFUSED,
        Err(error) => exit::fail(path, &error),
    }
}

/// Whether the record holds a pass of `kind` for `tree`. A gate pass is asked for the build toward
/// `ZAF_VERSION`, whose container the toolchain runs in. A forge pass is asked by tree alone: the
/// reader knows the tree and not the checks' names (#2259).
fn has_passed(
    composition: &Composition,
    state: &Path,
    kind: PassKind,
    tree: &TreeId,
) -> Result<bool, PortError> {
    match kind {
        PassKind::Gate => {
            let version = std::env::var(VERSION_VAR).unwrap_or_default();
            Ok(passed(state, &gate_key(composition, &version, tree)?))
        }
        PassKind::Forge => Ok(passed_tree(state, kind, tree)),
    }
}
