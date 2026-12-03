//! The CI filter on GitHub: the workflows of `.github/workflows`, or of the folders
//! `[forge] workflows` names, read through the contents API at the base branch's ref
//! (`gh api repos/{repo}/contents/{path} -f ref={base}`), never at a pull request's head.

use serde::Deserialize;

use super::GhCommand;
use crate::adapters::ci_filter::{is_plain_name, is_workflow_name, read_workflow, unreadable};
use crate::domain::{RepoPath, WorkflowFilter};
use crate::ports::{BranchName, CiFilter, PortError};

/// The folder GitHub Actions reads workflows from.
const WORKFLOW_DIR: &str = ".github/workflows";

/// The header that makes the contents API answer a file's own text.
const RAW: &str = "Accept: application/vnd.github.raw+json";

/// The workflows of one GitHub repository.
#[derive(Debug, Clone)]
pub struct GithubCiFilter {
    gh: GhCommand,
    /// The folders read in place of [`WORKFLOW_DIR`], in order (`[forge] workflows`).
    folders: Option<Vec<RepoPath>>,
}

impl From<GhCommand> for GithubCiFilter {
    fn from(gh: GhCommand) -> Self {
        Self { gh, folders: None }
    }
}

/// One entry of a folder as `GET contents/{dir}` lists it.
#[derive(Debug, Deserialize)]
struct EntryRow {
    #[serde(default)]
    name: String,
    #[serde(default, rename = "type")]
    kind: String,
}

/// Whether a failed call is GitHub's 404.
fn is_missing(error: &PortError) -> bool {
    matches!(error, PortError::NotFound(_))
        || matches!(error, PortError::Backend(message) if message.contains("HTTP 404"))
}

impl GithubCiFilter {
    /// The text of the file at `path` on `base`; none when GitHub refuses it.
    fn text(&self, path: &str, base: &str) -> Option<String> {
        self.gh
            .api_text(
                &format!("contents/{path}"),
                &["--method", "GET", "-H", RAW, "-f", &format!("ref={base}")],
            )
            .ok()
    }

    /// The same lookup reading `folders`, in order, and no folder of its own; `None` keeps its
    /// own.
    pub fn with_folders(self, folders: Option<Vec<RepoPath>>) -> Self {
        Self { folders, ..self }
    }

    /// The folders read, in order.
    fn folders(&self) -> Vec<&str> {
        match &self.folders {
            Some(folders) => folders.iter().map(RepoPath::as_str).collect(),
            None => vec![WORKFLOW_DIR],
        }
    }

    /// The workflows of the folder `dir` at `base`, in name order; GitHub's 404 when the folder
    /// is not there.
    fn folder(&self, dir: &str, base: &BranchName) -> Result<Vec<WorkflowFilter>, PortError> {
        let text = self.gh.api_text(
            &format!("contents/{dir}"),
            &["--method", "GET", "-f", &format!("ref={base}")],
        )?;
        let entries: Vec<EntryRow> = serde_json::from_str(&text).map_err(|error| {
            PortError::Backend(format!("gh api contents/{dir}: not a list: {error}"))
        })?;
        let mut names: Vec<(String, String)> = entries
            .into_iter()
            .filter(|entry| entry.kind != "dir" && is_workflow_name(&entry.name))
            .map(|entry| (entry.name, entry.kind))
            .collect();
        names.sort();
        Ok(names
            .into_iter()
            .map(|(name, kind)| {
                let path = format!("{dir}/{name}");
                if kind != "file" || !is_plain_name(&name) {
                    return unreadable(&path);
                }
                match self.text(&path, base.as_str()) {
                    Some(text) => read_workflow(&path, &text),
                    None => unreadable(&path),
                }
            })
            .collect())
    }
}

impl CiFilter for GithubCiFilter {
    /// Each folder, in order, is listed at the base's ref and each `.yml` and `.yaml` file read at
    /// the same ref. A file that cannot be fetched is unreadable. A folder GitHub answers 404 for
    /// has no workflows when the base exists, and is an error when it does not: a missing base
    /// must not read as a repository with no CI.
    fn workflows(&self, base: &BranchName) -> Result<Vec<WorkflowFilter>, PortError> {
        if !base.is_usable() {
            return Err(PortError::Rejected(format!(
                "`{base}` is not a branch to read workflows at"
            )));
        }
        let mut found = Vec::new();
        for dir in self.folders() {
            match self.folder(dir, base) {
                Ok(workflows) => found.extend(workflows),
                Err(error) if is_missing(&error) => {
                    if self.gh.api_text(&format!("branches/{base}"), &[]).is_err() {
                        return Err(error.into_backend());
                    }
                }
                Err(error) => return Err(error),
            }
        }
        Ok(found)
    }
}
