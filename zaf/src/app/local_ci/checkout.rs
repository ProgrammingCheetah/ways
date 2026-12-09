//! The CI checkouts (0.6.1 D6, Q4): `[forge] ci_slots` worktrees of the store at
//! `<state>/ci/<slot>`, reused across runs so a build stays warm.
//!
//! A checkout is busy while someone holds its lock, an OS lock on `<state>/ci/<slot>.lock`: a run
//! holds it for its whole life and loses it when it ends, even by a crash, so a checkout is never
//! shared and never stays taken by a dead run. Before each run the checkout is made the head
//! (or the tree) exactly: tracked files reset, and every untracked file removed, ignored ones
//! too, except the folders `[forge] keep` names.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::domain::RepoPath;
use crate::ports::{CommitId, PortError, TreeId};

/// What a checkout is made: a commit, or a tree no commit holds (delivery's merged tree).
#[derive(Debug, Clone, Copy)]
pub(super) enum At<'a> {
    /// A pull request's head or the integration branch's.
    Commit(&'a CommitId),
    /// A tree.
    Tree(&'a TreeId),
}

/// A CI checkout taken: its slot and its folder, busy while this value lives.
#[derive(Debug)]
pub(super) struct Taken {
    /// The checkout's number.
    pub slot: u32,
    /// The checkout, `<state>/ci/<slot>`.
    pub dir: PathBuf,
    /// The open lock file; its lock goes with it.
    pub lock: File,
}

/// Takes the first free checkout of the `slots` under `dir` (`<state>/ci`); none when every one
/// is busy.
pub(super) fn take_free(dir: &Path, slots: u32) -> Result<Option<Taken>, PortError> {
    fs::create_dir_all(dir).map_err(|error| io_failed(dir, &error))?;
    for slot in 0..slots {
        let path = dir.join(format!("{slot}.lock"));
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|error| io_failed(&path, &error))?;
        match lock.try_lock() {
            Ok(()) => {
                return Ok(Some(Taken {
                    slot,
                    dir: dir.join(slot.to_string()),
                    lock,
                }));
            }
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(io_failed(&path, &error)),
        }
    }
    Ok(None)
}

/// Makes the checkout `checkout`, a worktree of `store`, hold `at` exactly: made when it is not a
/// worktree yet, its tracked files set to `at`, and every other file removed but those under the
/// folders `keep` names.
pub(super) fn prepare(
    store: &Path,
    checkout: &Path,
    at: At<'_>,
    keep: &[RepoPath],
) -> Result<(), PortError> {
    if !checkout.join(".git").exists() {
        if checkout.exists() {
            fs::remove_dir_all(checkout).map_err(|error| io_failed(checkout, &error))?;
        }
        git(store, &["worktree", "prune"])?;
        let place = checkout.display().to_string();
        git(
            store,
            &["worktree", "add", "--detach", "--force", &place, "HEAD"],
        )?;
    }
    match at {
        At::Commit(commit) => {
            let spec = format!("{}^{{commit}}", commit.as_str());
            git(
                checkout,
                &["checkout", "--quiet", "--force", "--detach", &spec],
            )?;
        }
        At::Tree(tree) => {
            let spec = format!("{}^{{tree}}", tree.as_str());
            git(checkout, &["read-tree", "--reset", "-u", &spec])?;
        }
    }
    let mut clean = vec!["clean".to_owned(), "-ffdxq".to_owned()];
    for folder in keep {
        clean.push("-e".to_owned());
        clean.push(format!("/{}", folder.as_str().trim_matches('/')));
    }
    let clean: Vec<&str> = clean.iter().map(String::as_str).collect();
    git(checkout, &clean)?;
    Ok(())
}

/// The tree `commit` holds in the bare `store`; none when the store does not have the commit.
pub(super) fn tree_in_store(store: &Path, commit: &CommitId) -> Option<TreeId> {
    let spec = format!("{}^{{tree}}", commit.as_str());
    let output = git(store, &["rev-parse", "--verify", "--quiet", &spec]).ok()?;
    let printed = String::from_utf8_lossy(&output.stdout);
    let tree = printed.trim();
    (!tree.is_empty()).then(|| TreeId::from(tree))
}

/// Runs git in `dir` with no hook and no prompt; its failure names the command and what git said.
fn git(dir: &Path, args: &[&str]) -> Result<Output, PortError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| PortError::Unavailable(format!("cannot run git: {error}")))?;
    if output.status.success() {
        return Ok(output);
    }
    Err(PortError::Backend(format!(
        "git {} in {}: {}",
        args.join(" "),
        dir.display(),
        String::from_utf8_lossy(&output.stderr).trim()
    )))
}

/// A file system failure at `path`.
fn io_failed(path: &Path, error: &std::io::Error) -> PortError {
    PortError::Backend(format!("{}: {error}", path.display()))
}
