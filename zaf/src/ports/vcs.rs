//! The VCS, in slice terms, for what zaf reads of a slice: its latest commit and its change.
//!
//! Slice terms, not VCS terms (branch, worktree, bookmark, stage), because
//! VCSes disagree on the latter and a verb should not care.

use std::fmt;
use std::path::Path;
use std::time::SystemTime;

use super::PortError;
use crate::newtype::text_newtype;

text_newtype! {
    /// The name of a slice: one task's line of work and its workspace.
    SliceName
}

text_newtype! {
    /// The line a slice starts from and merges back into (the integration line).
    BaseName
}

/// The id the VCS gave a commit, now the domain's (the scheduling core keys facts on the pull
/// request's head); kept here so `crate::ports::CommitId` still names it.
pub use crate::domain::{CommitId, TreeId};

/// Lines added and removed in one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStat {
    /// The file, relative to the repository root.
    pub path: String,
    /// Lines added.
    pub added: u32,
    /// Lines removed.
    pub removed: u32,
}

/// A slice's change against its base, file by file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffStat {
    /// The changed files, in path order.
    pub files: Vec<FileStat>,
}

impl fmt::Display for DiffStat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for file in &self.files {
            writeln!(formatter, "{} +{} -{}", file.path, file.added, file.removed)?;
        }
        let added: u32 = self.files.iter().map(|file| file.added).sum();
        let removed: u32 = self.files.iter().map(|file| file.removed).sum();
        writeln!(formatter, "{} files +{added} -{removed}", self.files.len())
    }
}

/// The settings every git zaf or its actions run on the host carries when `[container]` is set
/// (0.6.1 D13, QA C5): hooks read from an empty place and no file system monitor, so code in the
/// container cannot plant a hook or a monitor command that the host's git then runs. Each is a
/// key and its value, as `git -c <key>=<value>` takes them.
pub const HOST_GIT_CONFIG: [(&str, &str); 2] =
    [("core.hooksPath", "/dev/null"), ("core.fsmonitor", "false")];

/// The variable git reads the number of its `GIT_CONFIG_KEY_<n>` and `GIT_CONFIG_VALUE_<n>` pairs
/// from.
pub const GIT_CONFIG_COUNT: &str = "GIT_CONFIG_COUNT";

/// The variables that add [`HOST_GIT_CONFIG`] to an environment whose `GIT_CONFIG_COUNT` is
/// `count`, appended and never replacing (ruling #1545): the settings take the next numbers and
/// the count grows by as many, so the pairs already set keep theirs, and git reads the host's
/// settings last, over them. A count that is absent or no number is taken as none, as git can
/// read no pair under it anyway.
pub fn host_git_config_env(count: Option<&str>) -> Vec<(String, String)> {
    let first = count
        .and_then(|count| count.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let mut vars = Vec::with_capacity(2 * HOST_GIT_CONFIG.len() + 1);
    for (offset, (key, value)) in HOST_GIT_CONFIG.iter().enumerate() {
        let number = first + offset;
        vars.push((format!("GIT_CONFIG_KEY_{number}"), (*key).to_owned()));
        vars.push((format!("GIT_CONFIG_VALUE_{number}"), (*value).to_owned()));
    }
    let total = first + HOST_GIT_CONFIG.len();
    vars.push((GIT_CONFIG_COUNT.to_owned(), total.to_string()));
    vars
}

/// The VCS behind every slice, read only: the slice's own work (open, merge the base in, commit,
/// publish, drop) is the project's `slice-*` actions.
pub trait Vcs {
    /// The workspace's latest commit by its git id, hand-made or not, with uncommitted work no
    /// part of it. The workspace is the one the slice record names. A directory that is no
    /// workspace is [`PortError::NotFound`].
    fn latest_commit(&self, workspace: &Path) -> Result<CommitId, PortError>;

    /// Whether `head` holds the workspace's work: the workspace's latest commit is `head` or an
    /// ancestor of it, and the two commits' trees are equal, so an empty commit on top of the
    /// latest commit holds it and a commit that changes anything does not. A head the repository
    /// does not hold is `false`, never an error: the guard stays short of `land` and never merges
    /// work it has not seen, and a read fetches nothing. A directory that is no workspace is
    /// [`PortError::NotFound`].
    fn holds(&self, workspace: &Path, head: &CommitId) -> Result<bool, PortError>;

    /// The tree of `commit` in the repository at `root`: two commits hold the same files exactly
    /// when their trees are equal, so an empty commit has its parent's tree. A commit the
    /// repository does not hold, and a directory that is no repository, are
    /// [`PortError::NotFound`].
    fn tree_of(&self, root: &Path, commit: &CommitId) -> Result<TreeId, PortError>;

    /// The trees of `commits` in the repository at `root`, in the order given; a commit whose tree
    /// cannot be read is left out. An adapter that must look something up to read a tree does it
    /// once here, not once for each commit. The default asks [`Vcs::tree_of`] for each.
    fn trees_of(&self, root: &Path, commits: &[&CommitId]) -> Vec<(CommitId, TreeId)> {
        commits
            .iter()
            .filter_map(|commit| {
                let tree = self.tree_of(root, commit).ok()?;
                Some(((*commit).clone(), tree))
            })
            .collect()
    }

    /// The change in a workspace against its base, stat only. The workspace is the one the
    /// slice record names and the base comes from the branch pattern: the VCS reads neither
    /// from its own state. A directory that is no workspace is [`PortError::NotFound`].
    fn diff_stat(&self, workspace: &Path, base: &BaseName) -> Result<DiffStat, PortError>;

    /// Whether the repository at `root` holds the tag. A directory that is no repository is
    /// [`PortError::NotFound`].
    fn has_tag(&self, root: &Path, tag: &str) -> Result<bool, PortError>;

    /// Whether the repository at `root` has a remote. A directory that is no repository is
    /// [`PortError::NotFound`], and a VCS that cannot be run is an error, never `false`.
    fn has_remote(&self, root: &Path) -> Result<bool, PortError>;

    /// Every tag of the repository at `root`, by name, in no set order. A directory that is no
    /// repository is [`PortError::NotFound`].
    fn tags(&self, root: &Path) -> Result<Vec<String>, PortError>;

    /// The committer time of the commit the tag points at in the repository at `root` (D12);
    /// `None` when the repository holds no such tag.
    ///
    /// A directory that is no repository is [`PortError::NotFound`].
    ///
    /// The default cannot read one: it is [`PortError::Unavailable`], never `None`.
    fn tag_time(&self, root: &Path, tag: &str) -> Result<Option<SystemTime>, PortError> {
        let _ = (root, tag);
        Err(PortError::Unavailable(
            "this version control does not read the time of a tag".to_owned(),
        ))
    }

    /// Whether `path` (relative to the repository root, a file or a folder) is in the tree at
    /// `revision` in the repository at `root`. A path that is absent is `false`. A revision the
    /// repository does not hold is [`PortError::NotFound`] naming the revision, never `false`, and
    /// so is a directory that is no repository. A branch is read where the remote (`origin`) has
    /// it, as the base of a diff is: a local branch of its name may be absent or stale. A read
    /// fetches nothing.
    fn path_at(&self, root: &Path, revision: &str, path: &str) -> Result<bool, PortError>;

    /// The content of the file `path` (relative to the repository root) in the tree at `revision`
    /// in the repository at `root`, byte for byte, with `revision` read as [`Vcs::path_at`] reads
    /// it. None when the tree holds no such file (a folder and a symbolic link are no file) and
    /// when the repository does not hold the revision. A directory that is no repository is
    /// [`PortError::NotFound`], and a tool that fails is an error, never `None`. A read fetches
    /// nothing.
    ///
    /// The default cannot read a file: it is [`PortError::Unavailable`], never `None`.
    fn file_at(
        &self,
        _root: &Path,
        _revision: &str,
        _path: &str,
    ) -> Result<Option<Vec<u8>>, PortError> {
        Err(PortError::Unavailable(
            "this version control does not read a file at a revision".to_owned(),
        ))
    }

    /// The hunks of one changed file of a workspace against its base, on request; a file
    /// with no change is [`PortError::NotFound`].
    fn diff_hunks(
        &self,
        workspace: &Path,
        base: &BaseName,
        path: &str,
    ) -> Result<String, PortError>;
}

#[cfg(test)]
mod tests;
