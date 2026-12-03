//! The local forge's repository, `store.git` (0.6.1 D2, D5): a bare repository read and written
//! with `git -C <store>`, with no worktree.
//!
//! The reads run under a fixed environment: no pager, no colour, no prompt, and neither the
//! system nor the user's git config, so nothing the user set changes what is parsed. The squash
//! commit is made with the user's config too, so it carries the identity git resolves for them,
//! and never signed. A branch is always named as `refs/heads/<name>`, so no name reads as an
//! option.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::domain::RepoPath;
use crate::ports::{BranchName, CommitId, PortError};

/// The bare repository the local forge keeps its branches in.
#[derive(Debug, Clone)]
pub(super) struct Store(PathBuf);

/// The two parts of a squash commit's message.
pub(super) struct Message<'a> {
    pub title: &'a str,
    pub body: &'a str,
}

impl Store {
    /// The store at `path`: [`PortError::NotFound`] unless it is a bare repository (a folder
    /// inside some other repository's worktree is not one).
    pub fn at(path: &Path) -> Result<Self, PortError> {
        let store = Self(path.to_path_buf());
        let answer = store.output(&["rev-parse", "--is-bare-repository"], true)?;
        if answer.status.success() && stdout(&answer).trim() == "true" {
            Ok(store)
        } else {
            Err(PortError::NotFound(format!(
                "the local forge's store {}",
                path.display()
            )))
        }
    }

    /// The commit `branch` is at; none when the store has no such branch.
    pub fn commit_of(&self, branch: &BranchName) -> Result<Option<CommitId>, PortError> {
        let name = format!("refs/heads/{}^{{commit}}", branch.as_str());
        let args = ["rev-parse", "--verify", "--quiet", name.as_str()];
        let answer = self.output(&args, true)?;
        match answer.status.code() {
            Some(0) => Ok(Some(CommitId::from(stdout(&answer).trim()))),
            Some(1) => Ok(None),
            _ => Err(failed(&args, &answer)),
        }
    }

    /// When `commit` was committed.
    pub fn commit_time(&self, commit: &CommitId) -> Result<SystemTime, PortError> {
        let spec = format!("{}^{{commit}}", commit.as_str());
        let seconds = self.read(&["log", "-1", "--format=%ct", spec.as_str(), "--"])?;
        let seconds: u64 = seconds.trim().parse().map_err(|_| {
            PortError::Backend(format!("git gave no commit time for {commit}: {seconds}"))
        })?;
        Ok(UNIX_EPOCH + Duration::from_secs(seconds))
    }

    /// The branch the store's `HEAD` names: the base, which setup names `main` and `store-sync`
    /// names each time it lands one (0.6.1 D3), never the branch the checkout had out.
    pub fn default_branch(&self) -> Result<BranchName, PortError> {
        let name = self.read(&["symbolic-ref", "--short", "HEAD"])?;
        let name = name.trim();
        if name.is_empty() {
            return Err(PortError::Backend(
                "the local forge's store names no default branch".to_owned(),
            ));
        }
        Ok(BranchName::from(name))
    }

    /// Every file `head` changes against its merge base with `base`, as `git diff --name-status`
    /// lists them, a rename under its old name and then its new one.
    pub fn changed(&self, base: &CommitId, head: &CommitId) -> Result<Vec<RepoPath>, PortError> {
        let range = format!("{}...{}", base.as_str(), head.as_str());
        let listed = self.read(&[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--find-renames",
            "--name-status",
            "-z",
            range.as_str(),
            "--",
        ])?;
        let mut words = listed.split('\0').filter(|word| !word.is_empty());
        let mut paths = Vec::new();
        while let Some(status) = words.next() {
            let names = if status.starts_with(['R', 'C']) { 2 } else { 1 };
            for _ in 0..names {
                let path = words.next().ok_or_else(|| {
                    PortError::Backend(format!("git diff {range}: a status with no path"))
                })?;
                paths.push(RepoPath::from(path));
            }
        }
        Ok(paths)
    }

    /// Squash-merges `head` onto `base`, which must still be at `old`: the merged tree from
    /// `git merge-tree --write-tree`, one commit over `old` holding it from `git commit-tree`,
    /// then `git update-ref` moving `base` from `old` to it. A merge that conflicts, or a base
    /// that moved away from `old`, is [`PortError::Conflict`] and moves nothing. Answers the
    /// squash commit.
    pub fn squash(
        &self,
        base: &BranchName,
        old: &CommitId,
        head: &CommitId,
        message: &Message<'_>,
    ) -> Result<CommitId, PortError> {
        let args = [
            "merge-tree",
            "--write-tree",
            "--name-only",
            "--no-messages",
            old.as_str(),
            head.as_str(),
        ];
        let merged = self.output(&args, true)?;
        let text = stdout(&merged);
        let mut lines = text.lines();
        let tree = lines.next().unwrap_or_default().trim().to_owned();
        match merged.status.code() {
            Some(0) if !tree.is_empty() => {}
            Some(1) => {
                let paths: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
                return Err(PortError::Conflict(format!(
                    "not mergeable yet: {} conflicts with {} in {}",
                    head.as_str(),
                    base.as_str(),
                    paths.join(", ")
                )));
            }
            _ => return Err(failed(&args, &merged)),
        }
        let mut commit = vec![
            "commit-tree",
            "--no-gpg-sign",
            tree.as_str(),
            "-p",
            old.as_str(),
            "-m",
            message.title,
        ];
        if !message.body.trim().is_empty() {
            commit.extend(["-m", message.body]);
        }
        let made = self.output(&commit, false)?;
        if !made.status.success() {
            return Err(failed(&["commit-tree", tree.as_str()], &made));
        }
        let new = CommitId::from(stdout(&made).trim());
        let reference = format!("refs/heads/{}", base.as_str());
        let moved = self.output(
            &[
                "update-ref",
                "-m",
                "zaf: squash-merge",
                reference.as_str(),
                new.as_str(),
                old.as_str(),
            ],
            true,
        )?;
        if moved.status.success() {
            return Ok(new);
        }
        if self.commit_of(base)?.as_ref() != Some(old) {
            return Err(PortError::Conflict(format!(
                "not mergeable yet: {} moved away from {} while the merge was made",
                base.as_str(),
                old.as_str()
            )));
        }
        Err(failed(&["update-ref", reference.as_str()], &moved))
    }

    /// Runs a read and hands back what it printed; [`PortError::Backend`] when it fails.
    fn read(&self, args: &[&str]) -> Result<String, PortError> {
        let answer = self.output(args, true)?;
        if answer.status.success() {
            Ok(stdout(&answer))
        } else {
            Err(failed(args, &answer))
        }
    }

    /// Runs `git -C <store> <args>`, with the user's config shut out when `fixed`; its output
    /// whatever its exit status, [`PortError::Unavailable`] when git cannot be run.
    fn output(&self, args: &[&str], fixed: bool) -> Result<Output, PortError> {
        let mut command = Command::new("git");
        command.arg("--no-pager").arg("-C").arg(&self.0);
        command.args(["-c", "color.ui=never"]);
        command.args(args);
        if fixed {
            command.env("GIT_CONFIG_NOSYSTEM", "1");
            command.env("GIT_CONFIG_GLOBAL", "/dev/null");
        }
        command.env("GIT_TERMINAL_PROMPT", "0");
        command.env("GIT_PAGER", "cat");
        command.env("LC_ALL", "C");
        for name in ["GIT_DIR", "GIT_INDEX_FILE", "GIT_WORK_TREE"] {
            command.env_remove(name);
        }
        // A process group of its own, so a Ctrl-C meant for zaf does not cut a write short.
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command
            .output()
            .map_err(|error| PortError::Unavailable(format!("git: {error}")))
    }
}

/// What a run printed on its standard output.
fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A git run that failed, with its stderr.
fn failed(args: &[&str], output: &Output) -> PortError {
    PortError::Backend(format!(
        "git {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}
