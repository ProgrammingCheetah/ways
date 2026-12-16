//! The one way the jj adapter runs `jj`: in a slice's workspace.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ports::{CommitId, GIT_CONFIG_COUNT, PortError, host_git_config_env};

/// Runs `jj` in one slice's workspace: plain, uncoloured, unpaged, with stderr kept for the error.
#[derive(Debug, Clone)]
pub(super) struct JjCommand {
    workspace: PathBuf,
    /// Whether every run leaves the working copy as it is, snapshotting nothing.
    ignore_working_copy: bool,
    /// Whether any git jj starts has hooks and the file system monitor off: `[container]` is set.
    hooks_off: bool,
}

impl JjCommand {
    /// A runner for the slice workspace at `workspace`.
    pub(super) fn new(workspace: &Path) -> Self {
        Self {
            workspace: workspace.to_owned(),
            ignore_working_copy: false,
            hooks_off: false,
        }
    }

    /// A runner for the project's root, the Engineer's own working copy: every run passes
    /// `--ignore-working-copy`, so a read never snapshots it into a jj operation.
    pub(super) fn read_only(root: &Path) -> Self {
        Self {
            workspace: root.to_owned(),
            ignore_working_copy: true,
            hooks_off: false,
        }
    }

    /// The same runner, whose every git jj starts gets the host's git settings through
    /// `GIT_CONFIG_COUNT`, appended to any the environment already holds, when `hooks_off`.
    pub(super) fn hooks_off(self, hooks_off: bool) -> Self {
        Self { hooks_off, ..self }
    }

    /// Runs `jj` with `args`, snapshotting the working copy first as jj does unless the runner is
    /// [`JjCommand::read_only`]; its stdout, or [`PortError::Backend`] carrying its stderr.
    pub(super) fn run(&self, args: &[&str]) -> Result<String, PortError> {
        let stdout = self.run_bytes(args)?;
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    }

    /// [`JjCommand::run`], with stdout as the bytes jj printed.
    pub(super) fn run_bytes(&self, args: &[&str]) -> Result<Vec<u8>, PortError> {
        let mut command = Command::new("jj");
        command.args(["--no-pager", "--color=never"]);
        if self.ignore_working_copy {
            command.arg("--ignore-working-copy");
        }
        command.current_dir(&self.workspace);
        command.args(args);
        if self.hooks_off {
            let count = std::env::var(GIT_CONFIG_COUNT).ok();
            command.envs(host_git_config_env(count.as_deref()));
        }
        // A process group of its own, so a Ctrl-C meant for zaf does not cut a read short.
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let output = command
            .output()
            .map_err(|error| PortError::Unavailable(format!("jj: {error}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let failure = format!("jj {}: {}", args.join(" "), stderr.trim());
            return Err(PortError::Backend(failure));
        }
        Ok(output.stdout)
    }

    /// The commits a revset names, newest first; an empty revset is an empty list.
    pub(super) fn commit_ids(&self, revset: &str) -> Result<Vec<CommitId>, PortError> {
        let stdout = self.run(&[
            "log",
            "--no-graph",
            "-r",
            revset,
            "-T",
            r#"commit_id ++ "\n""#,
        ])?;
        let commit_ids = stdout.lines().map(CommitId::from).collect();
        Ok(commit_ids)
    }

    /// The one commit a revset names.
    pub(super) fn commit_id(&self, revset: &str) -> Result<CommitId, PortError> {
        let mut commit_ids = self.commit_ids(revset)?;
        if commit_ids.len() != 1 {
            let count = commit_ids.len();
            return Err(PortError::Backend(format!(
                "`{revset}` names {count} commits, not one"
            )));
        }
        Ok(commit_ids.remove(0))
    }
}

/// A string literal for a revset or fileset, quoted and escaped.
pub(super) fn quoted(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// The revset of exactly the commit with the full id `id`, never a bookmark or a change id.
pub(super) fn commit_id_revset(id: &str) -> String {
    format!("commit_id({})", quoted(id))
}

/// Whether `text` is a full commit id, as jj names one: 40 hex digits, or 64 for a SHA-256
/// repository. It is the only text a caller's head may be before it goes into a revset.
pub(super) fn is_commit_id(text: &str) -> bool {
    let hex = text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    matches!(text.len(), 40 | 64) && hex
}

/// The revset of exactly the local bookmark `name`, never a change id that happens to match.
pub(super) fn bookmark(name: &str) -> String {
    format!("bookmarks(exact:{})", quoted(name))
}
