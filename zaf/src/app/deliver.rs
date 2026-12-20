//! Delivery (0.6.1 D7, M6): in isolated mode the one `open_release` delivers in place of
//! `release-open`. zaf checks, in order, that `store-sync` fetches the checkout's base again, that
//! the base and the integration branch merge with no conflict (`git merge-tree --write-tree` in the
//! store), that the change (`git diff --name-only <base>...<integration>`) names no zaf file
//! outside `[isolated] carry`, and that the gate passes on the merged tree in a CI checkout
//! ([`gate_tree_for`], ruling #1539): the one diff before the gate's full run, so a change that
//! fails both is refused without the run. Then the `deliver` action pushes the integration branch
//! into the checkout as `[isolated] branch`, only when the move adds commits.
//!
//! A failed check delivers nothing and raises one question naming what failed, on the version's
//! lowest epic, through [`board::question`]: the same failure asked again finds the question
//! still open and opens no second one. A port that fails ([`DeliverRefusal::Port`]) is
//! machinery, not a check, and raises none; the caller tries again.
//!
//! zaf only reads the store here: every move of a branch, the store's or the checkout's, is an
//! action's (`store-sync`, `deliver`).
//!
//! A release has two names (0.6.6 D25): the build takes its number (the integration branch, the
//! delivered branch, `ZAF_VERSION`), the papers its key (the release folder, the epics).

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use super::actions::RunResult;
use super::board;
use super::build::{Runs, judge};
use super::isolate::copied_instructions;
use super::local_ci::gate_tree_for;
use super::release::ReleaseFolder;
use super::schedule::gather::integration_branch_of;
use crate::composition::Composition;
use crate::domain::{ReleaseNumber, ReleaseVersion, RepoPath, TicketId, of_version};
use crate::manifest::{IsolatedSection, PROJECT_DIR, ROOT_FILE};
use crate::ports::{Board, BranchName, CheckState, CommitId, NewQuestion, PortError, TreeId};

/// The action that fetches the checkout's base into the store.
const SYNC_ACTION: &str = "store-sync";

/// The action that pushes the integration branch into the checkout.
const DELIVER_ACTION: &str = "deliver";

/// The manifest's old name, which a delivered branch may not hold either.
const OLD_ROOT_FILE: &str = "ZAF.toml";

/// The placeholder for the version in `[isolated] branch` and `[release] folder`.
const VERSION_PLACEHOLDER: &str = "{version}";

/// What delivery made in the checkout (ruling #1542):
/// `pub struct Delivered { pub branch: BranchName, pub head: CommitId }`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivered {
    /// The branch made or moved in the checkout.
    pub branch: BranchName,
    /// The commit it is at.
    pub head: CommitId,
}

/// Why nothing was delivered: the check that failed (ruling #1542):
/// `pub enum DeliverRefusal { Sync(String), Conflict(Vec<RepoPath>), Gate, ZafFiles(Vec<RepoPath>), NotFastForward, Port(PortError) }`
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeliverRefusal {
    /// `store-sync` could not fetch the checkout's base; its words.
    #[error("the store could not fetch the base: {0}")]
    Sync(String),
    /// The base and the integration branch conflict on these paths.
    #[error("the base conflicts with the integration branch on {} paths", .0.len())]
    Conflict(Vec<RepoPath>),
    /// The gate failed on the merged tree.
    #[error("the gate failed on the merged tree")]
    Gate,
    /// The change names these zaf files.
    #[error("the change names {} of zaf's files", .0.len())]
    ZafFiles(Vec<RepoPath>),
    /// The checkout's branch has commits the integration branch does not.
    #[error("the checkout's branch would move other than forward")]
    NotFastForward,
    /// A port call failed.
    #[error(transparent)]
    Port(#[from] PortError),
}

/// Delivers release `version`'s integration branch into the checkout, once every check passes.
///
/// Refused with [`PortError::Rejected`] in a project that is not isolated. A failed check is its
/// refusal, and raises one question on the version's lowest epic naming what failed; nothing is
/// delivered.
pub fn deliver(composition: &Composition, version: &str) -> Result<Delivered, DeliverRefusal> {
    // The project's home: `[state] home` when it names one, else the machine's (0.6.1 D8).
    let home = composition.home_dir();
    let home = std::path::absolute(&home).unwrap_or(home);
    deliver_with_home(composition, version, &home)
}

/// The two names a delivery takes. A release numbered before labels has one text for both.
#[derive(Debug, Clone, Copy)]
struct Names<'a> {
    /// What the papers are named by: the release folder and the epics.
    key: &'a str,
    /// What the build is named by: the branches and `ZAF_VERSION`.
    number: &'a ReleaseNumber,
}

/// [`deliver_with_home`] for a release by its two names (0.6.6 D25): the branch takes its number,
/// the release folder and the epics its key. A release numbered before labels has its number for
/// its key.
pub fn deliver_release(
    composition: &Composition,
    key: &ReleaseVersion,
    number: &ReleaseNumber,
    home: &Path,
) -> Result<Delivered, DeliverRefusal> {
    let board = composition.board().ok();
    release_asking(composition, key, number, home, board.as_deref())
}

/// [`deliver_release`] raising its question on `board`; none raised with no board.
fn release_asking(
    composition: &Composition,
    key: &ReleaseVersion,
    number: &ReleaseNumber,
    home: &Path,
    board: Option<&dyn Board>,
) -> Result<Delivered, DeliverRefusal> {
    let names = Names {
        key: key.as_str(),
        number,
    };
    delivering(composition, names, home, board)
}

/// [`deliver`] with the zaf home given instead of read from the environment.
pub fn deliver_with_home(
    composition: &Composition,
    version: &str,
    home: &Path,
) -> Result<Delivered, DeliverRefusal> {
    let board = composition.board().ok();
    deliver_asking(composition, version, home, board.as_deref())
}

/// [`deliver_with_home`] raising its question on `board`; none raised with no board. `version` is
/// the one text of a release numbered before labels, so it must read as a number: one that does
/// not is refused with [`PortError::Rejected`], as a release with no number is.
fn deliver_asking(
    composition: &Composition,
    version: &str,
    home: &Path,
    board: Option<&dyn Board>,
) -> Result<Delivered, DeliverRefusal> {
    let Some(number) = ReleaseNumber::parse(version) else {
        return Err(PortError::Rejected(format!(
            "{version} is not a release number: only a numbered release is delivered"
        ))
        .into());
    };
    let names = Names {
        key: version,
        number: &number,
    };
    delivering(composition, names, home, board)
}

/// The delivery of `names`, raising a failed check's question on `board`.
fn delivering(
    composition: &Composition,
    names: Names<'_>,
    home: &Path,
    board: Option<&dyn Board>,
) -> Result<Delivered, DeliverRefusal> {
    let delivered = checked(composition, names, home);
    if let Err(refusal) = &delivered
        && let Some(text) = question_text(composition, names, refusal)
        && let Some(board) = board
    {
        // The refusal is the answer whether or not the question could be raised: a board that
        // cannot answer now is asked again at the caller's next try.
        let _ = raise(board, names.key, &text);
    }
    delivered
}

/// The checks of D7, in order, then the `deliver` action.
fn checked(
    composition: &Composition,
    names: Names<'_>,
    home: &Path,
) -> Result<Delivered, DeliverRefusal> {
    let isolated = isolated_of(composition)?;
    let integration = integration_of(composition, names.number)?;
    let folder = ReleaseFolder::of(composition.root(), composition.manifest(), names.key);
    let vcs = composition
        .vcs()
        .map_err(|error| PortError::Unavailable(error.to_string()))?;
    let run = Runs {
        composition,
        home,
        version: names.number.as_str(),
        folder: folder.path(),
        vcs: vcs.as_ref(),
    };
    let store = composition.store_dir();

    // 1. The store fetches the checkout's base again; the action names the store's branch.
    let base_arg: Vec<OsString> = isolated
        .base
        .iter()
        .map(|base| OsString::from(base.as_str()))
        .collect();
    let synced = run
        .action_with(SYNC_ACTION, &base_arg)
        .map_err(|error| DeliverRefusal::Sync(error.to_string()))?;
    let base = last_line(&synced)
        .map(BranchName::from)
        .ok_or_else(|| DeliverRefusal::Sync(format!("{SYNC_ACTION} named no branch")))?;

    // 2. The base and the integration branch merge with no conflict.
    let tree = merged_tree(&store, &base, &integration)?;

    // 3. The change names no zaf file outside `carry`: one diff, so before the gate's full run.
    let rules = ZafFiles::of(composition, isolated, names.key);
    let named: Vec<RepoPath> = changed(&store, &base, &integration)?
        .into_iter()
        .filter(|path| rules.forbids(path))
        .collect();
    if !named.is_empty() {
        return Err(DeliverRefusal::ZafFiles(named));
    }

    // 4. The gate passes on the merged tree.
    if gate_tree_for(composition, names.number.as_str(), &tree)? != CheckState::Passed {
        return Err(DeliverRefusal::Gate);
    }

    // Then the action, which moves the checkout's branch only forward.
    let branch = delivered_branch(isolated, names.number);
    let outcome = run
        .outcome(DELIVER_ACTION, &[OsString::from(branch.as_str())])
        .map_err(|error| PortError::Backend(error.to_string()))?;
    // Every other refusal of `deliver` is ruled out by the checks above: zaf's clone, the store
    // and the integration branch were all read, and the branch names are the manifest's.
    if outcome.result == RunResult::Fail && outcome.exit == 1 {
        return Err(DeliverRefusal::NotFastForward);
    }
    let printed = judge(&outcome).map_err(|error| PortError::Backend(error.to_string()))?;
    let head = last_line(&printed)
        .ok_or_else(|| PortError::Backend(format!("{DELIVER_ACTION} named no delivered commit")))?;
    Ok(Delivered {
        branch,
        head: CommitId::from(head),
    })
}

/// The project's `[isolated]` section; refused when it has none.
fn isolated_of(composition: &Composition) -> Result<&IsolatedSection, PortError> {
    composition.manifest().isolated.as_ref().ok_or_else(|| {
        PortError::Rejected(
            "the project is not isolated: a release is delivered only in isolated mode".to_owned(),
        )
    })
}

/// The integration branch of the release numbered `number`; refused when `[branches] integration`
/// makes none.
fn integration_of(
    composition: &Composition,
    number: &ReleaseNumber,
) -> Result<BranchName, PortError> {
    integration_branch_of(&composition.manifest().branches, number).ok_or_else(|| {
        PortError::Rejected(format!(
            "[branches] integration makes no usable branch for {}",
            number.as_str()
        ))
    })
}

/// The branch delivered into the checkout: `[isolated] branch` with the number in it.
fn delivered_branch(isolated: &IsolatedSection, number: &ReleaseNumber) -> BranchName {
    let pattern: &str = isolated.branch.as_ref();
    BranchName::from(pattern.replace(VERSION_PLACEHOLDER, number.as_str()))
}

/// The tree `git merge-tree --write-tree` makes of `base` and `integration` in the store; the
/// conflicted paths are the refusal.
fn merged_tree(
    store: &Path,
    base: &BranchName,
    integration: &BranchName,
) -> Result<TreeId, DeliverRefusal> {
    let args = [
        "merge-tree",
        "--write-tree",
        "--name-only",
        "--no-messages",
        "-z",
        &heads(base),
        &heads(integration),
    ];
    let output = git(store, &args)?;
    let mut fields = output
        .stdout
        .split(|byte| *byte == 0)
        .map(|field| String::from_utf8_lossy(field).into_owned());
    let tree = fields.next().unwrap_or_default();
    match output.status.code() {
        Some(0) if !tree.trim().is_empty() => Ok(TreeId::from(tree.trim())),
        // git merge-tree: 1 is a merge with conflicts, each conflicted path once.
        Some(1) => Err(DeliverRefusal::Conflict(
            fields
                .filter(|path| !path.is_empty())
                .map(|path| RepoPath::from(path.as_str()))
                .collect(),
        )),
        _ => Err(git_failed(store, &args, &output).into()),
    }
}

/// The paths the integration branch changes since it left `base`, each side of a rename named.
fn changed(
    store: &Path,
    base: &BranchName,
    integration: &BranchName,
) -> Result<Vec<RepoPath>, PortError> {
    let range = format!("{}...{}", heads(base), heads(integration));
    let args = ["diff", "--name-only", "--no-renames", "-z", &range];
    let output = git(store, &args)?;
    if !output.status.success() {
        return Err(git_failed(store, &args, &output));
    }
    Ok(output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|field| !field.is_empty())
        .map(|field| RepoPath::from(String::from_utf8_lossy(field).as_ref()))
        .collect())
}

/// A branch as a full ref, so no tag or file of the same name is read in its place.
fn heads(branch: &BranchName) -> String {
    format!("refs/heads/{}", branch.as_str())
}

/// Which files are zaf's, that a delivered branch may not hold (D7 step 4, decision 3).
struct ZafFiles {
    /// The release folder's root: the folder above the version's own, or the version's own when
    /// the pattern has no folder above it.
    release_root: String,
    /// The instruction files setup copied in.
    copied: Vec<String>,
    /// What `[isolated] carry` lets through: a path, or every path under a folder.
    carry: Vec<String>,
}

impl ZafFiles {
    /// The rules of `composition`'s project.
    fn of(composition: &Composition, isolated: &IsolatedSection, key: &str) -> Self {
        let pattern = composition
            .manifest()
            .release
            .folder
            .to_string_lossy()
            .into_owned();
        let own = pattern.replace(VERSION_PLACEHOLDER, key);
        // `.teams/releases/{version}` has the root `.teams/releases`; `{version}` has none above
        // the version's own folder, which is then the one kept out.
        let release_root = match pattern.split_once(VERSION_PLACEHOLDER) {
            Some((before, _)) => before
                .rsplit_once('/')
                .map_or(own.as_str(), |(folder, _)| folder),
            None => own.as_str(),
        };
        let copied = copied_instructions(composition.root())
            .iter()
            .filter_map(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        Self {
            release_root: clean(release_root),
            copied,
            carry: isolated
                .carry
                .iter()
                .map(|path| clean(path.as_str()))
                .collect(),
        }
    }

    /// Whether `path` is zaf's and not carried.
    fn forbids(&self, path: &RepoPath) -> bool {
        let path = path.as_str();
        let zafs = path == ROOT_FILE
            || path == OLD_ROOT_FILE
            || under(path, PROJECT_DIR)
            || (!self.release_root.is_empty() && under(path, &self.release_root))
            || self.copied.iter().any(|name| name == path);
        zafs && !self.carry.iter().any(|carried| under(path, carried))
    }
}

/// `path` with no leading `./` or `/` and no trailing `/`.
fn clean(path: &str) -> String {
    path.trim_start_matches("./").trim_matches('/').to_owned()
}

/// Whether `path` is `folder` or lies under it.
fn under(path: &str, folder: &str) -> bool {
    path == folder
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// The one question a failed check raises, naming what failed; none for a port that failed.
fn question_text(
    composition: &Composition,
    names: Names<'_>,
    refusal: &DeliverRefusal,
) -> Option<String> {
    let number = names.number;
    let integration = integration_branch_of(&composition.manifest().branches, number).map_or_else(
        || number.as_str().to_owned(),
        |branch| branch.as_str().to_owned(),
    );
    let failed = match refusal {
        DeliverRefusal::Sync(words) => {
            format!("store-sync could not fetch the checkout's base: {words}")
        }
        DeliverRefusal::Conflict(paths) => format!(
            "the checkout's base and {integration} conflict on {}",
            listed(paths)
        ),
        DeliverRefusal::Gate => {
            format!("the gate failed on the checkout's base merged with {integration}")
        }
        DeliverRefusal::ZafFiles(paths) => format!(
            "{integration} changes zaf's files {}; `[isolated] carry` lists any that should go",
            listed(paths)
        ),
        DeliverRefusal::NotFastForward => {
            let branch = composition
                .manifest()
                .isolated
                .as_ref()
                .map_or_else(String::new, |isolated| {
                    delivered_branch(isolated, number).as_str().to_owned()
                });
            format!("the checkout's {branch} holds commits {integration} lacks")
        }
        DeliverRefusal::Port(_) => return None,
    };
    Some(format!("{}: {failed}.", stopped(names.key)))
}

/// What every question a refused delivery raises begins with: the marker [`waits`] finds it by.
fn stopped(version: &str) -> String {
    format!("Delivery of {version} stopped and nothing was delivered")
}

/// The version's lowest open epic: where a refused delivery raises its question.
fn epic_of(board: &dyn Board, version: &str) -> Result<Option<TicketId>, PortError> {
    Ok(of_version(&board.epics()?, version)
        .map(|epic| epic.id)
        .min())
}

/// Whether a refused delivery of `version` has its question open on `board` (0.6.3 D48): the one
/// [`raise`] opened on the version's lowest epic, found by what it begins with. A board that
/// cannot be read says none is open, so the delivery is tried again.
pub fn waits(board: &dyn Board, version: &str) -> bool {
    let Ok(Some(epic)) = epic_of(board, version) else {
        return false;
    };
    let marker = stopped(version);
    board.questions().is_ok_and(|open| {
        open.iter().any(|ticket| {
            NewQuestion::raised_on(ticket.body.as_str()) == Some(epic)
                && NewQuestion::text_of(ticket).starts_with(&marker)
        })
    })
}

/// `paths`, comma-separated.
fn listed(paths: &[RepoPath]) -> String {
    paths
        .iter()
        .map(RepoPath::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Raises `text` on `version`'s lowest open epic; none raised when the version has none.
fn raise(board: &dyn Board, version: &str, text: &str) -> Result<(), PortError> {
    let Some(epic) = epic_of(board, version)? else {
        return Ok(());
    };
    board::question(
        board,
        &NewQuestion {
            on: epic,
            text: text.to_owned(),
            door: false,
        },
    )
    .map_err(|error| PortError::Backend(error.to_string()))?;
    Ok(())
}

/// The last line of `printed` that says anything.
fn last_line(printed: &str) -> Option<&str> {
    printed
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
}

/// Runs git in `dir` with no hook and no prompt; how it ended.
fn git(dir: &Path, args: &[&str]) -> Result<Output, PortError> {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| PortError::Unavailable(format!("cannot run git: {error}")))
}

/// A git command that failed, with what git said.
fn git_failed(dir: &Path, args: &[&str], output: &Output) -> PortError {
    PortError::Backend(format!(
        "git {} in {}: {}",
        args.join(" "),
        dir.display(),
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

#[cfg(test)]
mod tests;
