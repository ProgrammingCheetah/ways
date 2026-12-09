//! The gate on one tree (0.6.1 D7 step 3): delivery merges the base and the integration branch
//! with `git merge-tree --write-tree` and asks whether the gate passes on that tree, in a CI
//! checkout, with every `token_env` name removed (ruling #1539).
//!
//! It takes a checkout as a run does, waiting while every one is busy, makes it the tree, runs
//! `[gate] full` there in the foreground and answers how it ended. It writes no check record: the
//! tree is no commit any record could name. The gate's output is kept in a run folder of its own,
//! for whoever reads why delivery stopped.

use std::path::PathBuf;
use std::time::Duration;

use super::checkout::{At, take_free};
use super::run::{OUTPUT_FILE, gate_at, new_run_dir, passed_at};
use super::{checkouts_dir, version_here};
use crate::composition::Composition;
use crate::ports::{CheckState, PortError, TreeId};

/// How long `gate_tree` waits between two looks for a free checkout.
const WAIT: Duration = Duration::from_secs(1);

/// Runs the gate on `tree` in a free CI checkout and gives its verdict, `Passed` or `Failed`,
/// for the build toward `ZAF_VERSION`; refused when that is not set.
pub fn gate_tree(composition: &Composition, tree: &TreeId) -> Result<CheckState, PortError> {
    gate_tree_for(composition, &version_here()?, tree)
}

/// [`gate_tree`] for the build toward `version`.
pub fn gate_tree_for(
    composition: &Composition,
    version: &str,
    tree: &TreeId,
) -> Result<CheckState, PortError> {
    gate_tree_logged(composition, version, tree).map(|(verdict, _)| verdict)
}

/// [`gate_tree_for`], with the file the gate's output went to.
pub fn gate_tree_logged(
    composition: &Composition,
    version: &str,
    tree: &TreeId,
) -> Result<(CheckState, PathBuf), PortError> {
    // A passed tree costs nothing: no checkout is waited for or taken.
    let (_, run_dir) = new_run_dir(&composition.state_dir())?;
    let output = run_dir.join(OUTPUT_FILE);
    if let Some(verdict) = passed_at(composition, version, &At::Tree(tree), &output)? {
        return Ok((verdict, output));
    }
    let slots = super::ci_slots(composition);
    let dir = checkouts_dir(composition);
    let taken = loop {
        if let Some(taken) = take_free(&dir, slots)? {
            break taken;
        }
        std::thread::sleep(WAIT);
    };
    let verdict = gate_at(composition, version, &taken.dir, &At::Tree(tree), &output);
    drop(taken);
    Ok((verdict?, output))
}
