//! `zaf check base`: the integration branch's head tree through zaf's own gate (D12). This module
//! picks the tree; the gate runner ([`gate_tree_logged`]) runs it, answering at once for a tree
//! the record of passed trees holds.
//!
//! In a store (isolated mode, the local forge) the branch is the store's own. Elsewhere the head
//! is the remote's, fetched first, since pull requests merge there; a branch no remote holds is
//! the local one.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::app::local_ci::{gate_repository, gate_tree_logged};
use crate::app::schedule::gather::integration_branch_of;
use crate::composition::Composition;
use crate::domain::ReleaseNumber;
use crate::ports::{BranchName, CheckState, PortError, TreeId};

/// The remote asked for a branch that tracks none.
const DEFAULT_REMOTE: &str = "origin";

/// How `git ls-remote --exit-code` ends when the remote has no such branch.
const NO_SUCH_REF: i32 = 2;

/// How the base answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseRun {
    /// Passed or failed.
    pub state: CheckState,
    /// The file holding the gate's output; none when there is no gate to run.
    pub output: Option<PathBuf>,
}

/// Run the gate on the integration head of the build numbered `number`; `Passed` with no `[gate]
/// full`.
pub fn check_base(
    composition: &Composition,
    number: &ReleaseNumber,
) -> Result<CheckState, PortError> {
    run_base(composition, number).map(|run| run.state)
}

/// [`check_base`], with where the gate's output is. The branch, the gate's key, its `ZAF_VERSION`
/// and its container are the build's, so all are named by the number, never by a release's key
/// (0.6.6 design D25).
pub fn run_base(composition: &Composition, number: &ReleaseNumber) -> Result<BaseRun, PortError> {
    if let Some(passed) = passed_without_gate(composition) {
        return Ok(passed);
    }
    let branch =
        integration_branch_of(&composition.manifest().branches, number).ok_or_else(|| {
            PortError::Rejected(format!(
                "[branches] integration makes no usable branch for version {:?}",
                number.as_str()
            ))
        })?;
    let tree = head_tree(composition, &branch)?;
    let (state, output) = gate_tree_logged(composition, number.as_str(), &tree)?;
    Ok(BaseRun {
        state,
        output: Some(output),
    })
}

/// How any base answers in a project with no `[gate] full`: passed, with no output. A build with
/// no number x.y.z, which names no integration branch, starts there as it always has.
pub fn passed_without_gate(composition: &Composition) -> Option<BaseRun> {
    composition.manifest().gate.is_none().then_some(BaseRun {
        state: CheckState::Passed,
        output: None,
    })
}

/// The tree at the head of `branch`, in the repository the gate checks out from.
fn head_tree(composition: &Composition, branch: &BranchName) -> Result<TreeId, PortError> {
    let repository = gate_repository(composition);
    let name = branch.as_str();
    let mut reference = format!("refs/heads/{name}");
    if repository != composition.store_dir()
        && let Some(remote) = remote_holding(&repository, name)?
    {
        let tracking = format!("refs/remotes/{remote}/{name}");
        let refspec = format!("+{reference}:{tracking}");
        let args = ["fetch", "--quiet", "--no-tags", &remote, &refspec];
        let output = git(&repository, &args)?;
        if !output.status.success() {
            return Err(git_failed(&args, &output));
        }
        reference = tracking;
    }
    let spec = format!("{reference}^{{tree}}");
    let output = git(&repository, &["rev-parse", "--verify", "--quiet", &spec])?;
    let tree = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !output.status.success() || tree.is_empty() {
        return Err(PortError::NotFound(format!(
            "the integration branch {name}"
        )));
    }
    Ok(TreeId::from(tree.as_str()))
}

/// The remote that holds `branch`: the one it tracks, else `origin`; none when the repository has
/// no such remote or the remote no such branch.
fn remote_holding(repository: &Path, branch: &str) -> Result<Option<String>, PortError> {
    let key = format!("branch.{branch}.remote");
    let tracked = git(repository, &["config", "--get", &key])?;
    let tracked = String::from_utf8_lossy(&tracked.stdout).trim().to_owned();
    let remote = if tracked.is_empty() || tracked == "." {
        DEFAULT_REMOTE.to_owned()
    } else {
        tracked
    };
    let url = git(repository, &["remote", "get-url", &remote])?;
    if !url.status.success() {
        return Ok(None);
    }
    let reference = format!("refs/heads/{branch}");
    let args = ["ls-remote", "--exit-code", &remote, &reference];
    let output = git(repository, &args)?;
    match output.status.code() {
        Some(0) => Ok(Some(remote)),
        Some(NO_SUCH_REF) => Ok(None),
        _ => Err(git_failed(&args, &output)),
    }
}

/// Runs git in `dir` with no hook and no prompt; how it ended.
fn git(dir: &Path, args: &[&str]) -> Result<Output, PortError> {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(["-c", "core.fsmonitor=false"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| PortError::Unavailable(format!("cannot run git: {error}")))
}

/// A git command that failed, with what git said.
fn git_failed(args: &[&str], output: &Output) -> PortError {
    PortError::Backend(format!(
        "git {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}
