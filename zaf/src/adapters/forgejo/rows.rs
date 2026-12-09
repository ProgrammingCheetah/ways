//! What Forgejo's REST API answers, as far as the adapters read it, and the times it writes.

use std::time::{Duration, SystemTime};

use serde::{Deserialize, Deserializer};

use crate::ports::Login;

/// The state Forgejo gives an open issue.
pub(super) const OPEN: &str = "open";

/// An issue as `GET /repos/{owner}/{repo}/issues/{index}` and the issue lists print it.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct IssueRow {
    pub number: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub title: String,
    #[serde(default, deserialize_with = "or_default")]
    pub body: String,
    #[serde(default, deserialize_with = "or_default")]
    pub labels: Vec<LabelRow>,
    /// `open` or `closed`.
    #[serde(default, deserialize_with = "or_default")]
    pub state: String,
    /// The page a person opens.
    #[serde(default, deserialize_with = "or_default")]
    pub html_url: String,
    /// Set for a pull request, `null` for an issue.
    #[serde(default)]
    pub pull_request: Option<serde_json::Value>,
    /// When it was opened, RFC 3339 with the instance's offset.
    #[serde(default)]
    pub created_at: Option<String>,
    /// When it was closed; `null` while it is open.
    #[serde(default)]
    pub closed_at: Option<String>,
    /// The login that opened it; none for a deleted account.
    #[serde(
        default,
        rename = "user",
        deserialize_with = "crate::adapters::issues::author_login"
    )]
    pub author: Option<Login>,
}

impl IssueRow {
    /// When it was opened, when Forgejo said in a form that reads.
    pub fn opened(&self) -> Option<SystemTime> {
        self.created_at.as_deref().and_then(parse_time)
    }

    /// When it was closed: none while it is open, or when Forgejo did not say in a form that reads.
    pub fn closed(&self) -> Option<SystemTime> {
        if self.is_open() {
            return None;
        }
        self.closed_at.as_deref().and_then(parse_time)
    }

    /// Whether it carries the label `name`.
    pub fn has_label(&self, name: &str) -> bool {
        self.labels.iter().any(|label| label.name == name)
    }

    /// Its labels' names, in the order Forgejo lists them.
    pub fn label_names(&self) -> impl Iterator<Item = &str> {
        self.labels.iter().map(|label| label.name.as_str())
    }

    /// Whether it is open.
    pub fn is_open(&self) -> bool {
        self.state == OPEN
    }

    /// Whether it is a pull request.
    pub fn is_pull(&self) -> bool {
        self.pull_request.is_some()
    }
}

/// A label, on an issue or in a repository's list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(super) struct LabelRow {
    pub id: u64,
    pub name: String,
    /// Whether it is exclusive within its `scope/`.
    #[serde(default)]
    pub exclusive: bool,
}

/// A comment on an issue as `GET /repos/{owner}/{repo}/issues/{index}/comments` prints it.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct CommentRow {
    /// The id the API edits it by.
    pub id: u64,
    #[serde(default, deserialize_with = "or_default")]
    pub body: String,
    /// When it was posted, RFC 3339 with the instance's offset.
    #[serde(default)]
    pub created_at: Option<String>,
    /// When it was last edited, RFC 3339; the repository's comment list is read by this time.
    #[serde(default)]
    pub updated_at: Option<String>,
    /// The API address of the issue it is on (`.../repos/{owner}/{repo}/issues/{index}`), which
    /// the repository's comment list gives in place of the issue.
    #[serde(default)]
    pub issue_url: Option<String>,
    /// The login that posted it (Forgejo's `user`); none for a deleted account. A plan record
    /// or filing mark counts only from a trusted login.
    #[serde(
        default,
        rename = "user",
        deserialize_with = "crate::adapters::issues::author_login"
    )]
    pub author: Option<Login>,
}

impl CommentRow {
    /// When it was posted, when Forgejo said in a form that reads.
    pub fn posted(&self) -> Option<SystemTime> {
        self.created_at.as_deref().and_then(parse_time)
    }

    /// When it was last changed, else when it was posted, when Forgejo said in a form that reads.
    pub fn changed(&self) -> Option<SystemTime> {
        self.updated_at
            .as_deref()
            .and_then(parse_time)
            .or_else(|| self.posted())
    }

    /// The number of the issue it is on, read from the end of its issue link.
    pub fn issue_number(&self) -> Option<u64> {
        self.issue_url.as_deref()?.rsplit('/').next()?.parse().ok()
    }
}

/// The repository as `GET /repos/{owner}/{repo}` prints it, read for what its caller may do and
/// the branch it opens on.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct RepositoryRow {
    #[serde(default)]
    pub permissions: Option<PermissionRow>,
    /// The branch the repository opens on.
    #[serde(default, deserialize_with = "or_default")]
    pub default_branch: String,
}

/// What the caller may do in a repository.
#[derive(Debug, Clone, Copy, Deserialize)]
pub(super) struct PermissionRow {
    #[serde(default)]
    pub pull: bool,
    #[serde(default)]
    pub push: bool,
}

/// What `GET /version` prints.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct VersionRow {
    pub version: String,
}

/// A pull request as `GET /repos/{owner}/{repo}/pulls/{index}` and the pull request list print
/// it.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct PullRow {
    pub number: u64,
    /// `open` or `closed`; a merged pull request is `closed` and `merged`.
    #[serde(default, deserialize_with = "or_default")]
    pub state: String,
    #[serde(default)]
    pub merged: bool,
    /// The page a person opens.
    #[serde(default, deserialize_with = "or_default")]
    pub html_url: String,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub merged_at: Option<String>,
    /// Whether Forgejo says the pull request merges into its base; `null` or absent while it
    /// has not worked that out.
    #[serde(default)]
    pub mergeable: Option<bool>,
    #[serde(default)]
    pub head: Option<BranchRow>,
    #[serde(default)]
    pub base: Option<BranchRow>,
}

impl PullRow {
    /// Whether it is open.
    pub fn is_open(&self) -> bool {
        self.state == OPEN
    }

    /// The commit its head is at, when Forgejo says.
    pub fn head_sha(&self) -> Option<&str> {
        self.head
            .as_ref()
            .map(|head| head.sha.as_str())
            .filter(|sha| !sha.is_empty())
    }

    /// Whether its head is the branch `name` of the repository it merges into, not a fork's.
    pub fn is_from(&self, name: &str) -> bool {
        let Some(head) = &self.head else {
            return false;
        };
        let same_repo = match (
            head.repo_id,
            self.base.as_ref().and_then(|base| base.repo_id),
        ) {
            (Some(head), Some(base)) => head == base,
            _ => true,
        };
        head.name == name && same_repo
    }
}

/// A pull request's head or base.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct BranchRow {
    /// The branch's name.
    #[serde(rename = "ref", default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    pub sha: String,
    #[serde(default)]
    pub repo_id: Option<u64>,
}

/// A branch as `GET /repos/{owner}/{repo}/branches/{branch}` prints it: only the commit it is at.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct BranchHeadRow {
    #[serde(default)]
    pub commit: Option<BranchCommitRow>,
}

impl BranchHeadRow {
    /// The commit the branch is at, when Forgejo says.
    pub fn sha(&self) -> Option<&str> {
        self.commit
            .as_ref()
            .map(|commit| commit.id.as_str())
            .filter(|id| !id.is_empty())
    }

    /// The time of the commit the branch is at, when Forgejo gives one that reads; the zero time
    /// a Go server prints for one it does not have is none.
    pub fn committed_at(&self) -> Option<SystemTime> {
        let text = self.commit.as_ref()?.timestamp.as_deref()?;
        parse_time(text).filter(|at| *at > SystemTime::UNIX_EPOCH)
    }
}

/// The commit a branch is at.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct BranchCommitRow {
    #[serde(default, deserialize_with = "or_default")]
    pub id: String,
    /// When the commit was made.
    #[serde(default)]
    pub timestamp: Option<String>,
}

/// A commit status as `GET /repos/{owner}/{repo}/commits/{ref}/statuses` prints it: one row per
/// post, so a context's latest row is where it stands.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct StatusRow {
    pub id: u64,
    /// `pending`, `success`, `error`, `failure` or `warning`.
    #[serde(default, deserialize_with = "or_default")]
    pub status: String,
    /// The check's name; Forgejo Actions posts `<workflow> / <job> (<event>)`.
    #[serde(default, deserialize_with = "or_default")]
    pub context: String,
    #[serde(default)]
    pub target_url: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// A user as the API prints one; a deleted account prints none.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct UserRow {
    pub login: String,
}

/// A review as `GET /repos/{owner}/{repo}/pulls/{index}/reviews` prints it.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct ReviewRow {
    pub id: u64,
    #[serde(default)]
    pub user: Option<UserRow>,
    #[serde(default, deserialize_with = "or_default")]
    pub body: String,
    /// `APPROVED`, `COMMENT`, `REQUEST_CHANGES`, `REQUEST_REVIEW` or `PENDING` (a draft).
    #[serde(default, deserialize_with = "or_default")]
    pub state: String,
    #[serde(default)]
    pub commit_id: Option<String>,
    #[serde(default)]
    pub submitted_at: Option<String>,
    #[serde(default)]
    pub comments_count: u64,
}

/// A line comment of a review as `GET …/pulls/{index}/reviews/{id}/comments` prints it.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct ReviewCommentRow {
    #[serde(default)]
    pub user: Option<UserRow>,
    #[serde(default, deserialize_with = "or_default")]
    pub body: String,
    #[serde(default, deserialize_with = "or_default")]
    pub path: String,
    /// The line on the new side of the diff; 0 for a comment on a removed line.
    #[serde(default)]
    pub position: Option<u32>,
    #[serde(default)]
    pub commit_id: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// A changed file as `GET /repos/{owner}/{repo}/pulls/{index}/files` prints it.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct ChangedFileRow {
    pub filename: String,
    /// The name a renamed file had before; empty or absent for any other change.
    #[serde(default)]
    pub previous_filename: Option<String>,
}

/// What `GET /settings/api` prints, read only for the page size.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct ApiSettingsRow {
    pub max_response_items: u64,
}

/// A field Forgejo may print as `null` read as its default, as when it is absent.
fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// An RFC 3339 time as Forgejo writes it, in UTC (`…Z`) or with the instance's offset
/// (`…-07:00`); `None` when it does not read.
pub(super) fn parse_time(text: &str) -> Option<SystemTime> {
    let text = text.trim();
    if text.ends_with('Z') {
        return humantime::parse_rfc3339(text).ok();
    }
    let split = text.len().checked_sub(6)?;
    let (local, offset) = (text.get(..split)?, text.get(split..)?);
    let (sign, hours_minutes) = (offset.get(..1)?, offset.get(1..)?);
    let (hours, minutes) = hours_minutes.split_once(':')?;
    let seconds = (hours.parse::<u64>().ok()? * 60 + minutes.parse::<u64>().ok()?) * 60;
    let as_utc = humantime::parse_rfc3339(&format!("{local}Z")).ok()?;
    match sign {
        // Local time ahead of UTC: UTC is earlier.
        "+" => as_utc.checked_sub(Duration::from_secs(seconds)),
        "-" => as_utc.checked_add(Duration::from_secs(seconds)),
        _ => None,
    }
}
