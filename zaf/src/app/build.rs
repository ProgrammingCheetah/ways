//! The build start (design 0.5.2, M20, I9 and I10): the one step that opens a version's build.
//!
//! [`start`] checks first and acts after. It refuses, changing nothing, when the release folder's
//! objectives (or scope) or design is not signed or was edited since, and when the repository has no
//! remote. Then it runs the actions `base-open` and `papers-commit` through the one actions runner,
//! with `ZAF_VERSION` (the release's number), `ZAF_BASE` and `ZAF_RELEASE_DIR` (its key's folder)
//! set, and reads [`Started`] from what they printed. The board, the signatures, the scheduler and its lock are not touched here, and nobody
//! calling it is told anything but the result.
//!
//! In isolated mode (0.6.1 D3) the start runs `store-sync` first, copies the checkout's untracked
//! `CLAUDE.md` and `CLAUDE.local.md` into zaf's clone again, runs `base-open` unchanged against
//! the store (zaf's clone's only remote, which the no-remote refusal reads), and runs no
//! `papers-commit`: the papers stay in the excluded `.zaf/`. Nothing is pushed to the team.
//!
//! The build's container (0.6.1 D13, Q6): with `[container]` set, [`start`] ensures it from
//! [`prepared_spec`] once its actions have run (its profiles copied and every bind source made,
//! 0.6.3 D69 and D71), and a container that does not start refuses the
//! start, saying why. [`open_release`] is the build's finish, the one path every release caller
//! takes (D7): once it has opened the release pull request, or in isolated mode delivered
//! (ruling #1538), it ends the container. The build's
//! stop ends it too ([`crate::app::spawn::stop::build`]). Without `[container]` none of this runs.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use thiserror::Error;

use super::actions::{
    Caller, MINUTE, NO_SUCH_ACTION, Nesting, PhaseEnv, RunOutcome, RunRelease, RunRequest,
    RunResult, SliceContext, Terminal, run_action,
};
use super::container::{BuildContainer, container_name, prepared_spec};
use super::deliver::{DeliverRefusal, Delivered, deliver_release};
use super::isolate::copy_instructions;
use super::release::{Phase, ReleaseFolder, phase_due};
use super::spawn::start_record::StartStep;
use super::versions::refuse_build;
use crate::composition::Composition;
use crate::domain::{ReleaseNumber, ReleaseVersion};
use crate::manifest::{EnvRelease, IsolatedSection};
use crate::ports::{BranchName, ContainerRuntime, PrNumber};

/// The action that opens the integration branch on the remote.
const OPEN_ACTION: &str = "base-open";

/// The action that opens the release pull request.
const RELEASE_OPEN_ACTION: &str = "release-open";

/// The action that fetches the checkout's base into the store, in isolated mode.
const SYNC_ACTION: &str = "store-sync";

/// The action that commits the release folder to the integration branch.
const COMMIT_ACTION: &str = "papers-commit";

/// What the actions run as: the phase name they carry in `ZAF_PHASE`.
const PHASE: &str = "build";

/// What `base-open` prints when it makes the branch.
const MADE_PREFIX: &str = "made ";

/// What `papers-commit` prints when it commits.
const COMMITTED_PREFIX: &str = "committed ";

/// The placeholder for the version in the integration branch pattern.
const VERSION_PLACEHOLDER: &str = "{version}";

/// What the start did, for the one line each caller prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    /// The integration branch (`ZAF_BASE`), made now or handed back.
    pub branch: BranchName,
    /// Whether the branch was made by this start (`false`: it was on the remote already).
    pub made: bool,
    /// The commit the papers went in, `None` when the branch held them as they stand.
    pub commit: Option<String>,
}

/// The release pull request `release-open` handed back (design 0.5.2, I12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleasePullRequest {
    /// The pull request's number.
    pub number: PrNumber,
    /// Its link, when the action gave one.
    pub link: Option<String>,
}

/// How a built version was released (0.6.1 D7): its release pull request, or in isolated mode
/// the branch delivered into the checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Released {
    /// The release pull request `release-open` handed back.
    PullRequest(ReleasePullRequest),
    /// The integration branch the delivery made or moved in the checkout.
    Delivered(Delivered),
}

/// The words every caller prints after `zaf built <version>: `: `release pull request #12, <link>`
/// or `delivered feature/0.6.1 at <commit>`.
impl std::fmt::Display for Released {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PullRequest(ReleasePullRequest {
                number,
                link: Some(link),
            }) => write!(formatter, "release pull request {number}, {link}"),
            Self::PullRequest(ReleasePullRequest { number, link: None }) => {
                write!(formatter, "release pull request {number}")
            }
            Self::Delivered(Delivered { branch, head }) => {
                write!(formatter, "delivered {branch} at {head}")
            }
        }
    }
}

/// Why the build did not start.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BuildError {
    /// A document is missing, unsigned, malformed, or edited since it was signed. Nothing was
    /// changed.
    #[error(
        "{document} is not signed, or was edited after signing; run `zaf begin --version <version>` to sign it again"
    )]
    Unsigned {
        /// The document's file name: `objectives.md`, `scope.md` or `design.md`.
        document: String,
    },
    /// The repository has no remote to open the integration branch on. Nothing was changed.
    #[error("the repository has no remote: the integration branch is opened on one")]
    NoRemote,
    /// An action refused (exit 1), in its own sentence.
    #[error("{0}")]
    Refused(String),
    /// A backend failed, an action failed (any other exit) or never ran.
    #[error("{0}")]
    Backend(String),
}

impl BuildError {
    /// The sentence a caller prints for `version`: for a document not signed it names the version in
    /// the command to run, as [`Display`](std::fmt::Display) cannot.
    pub fn sentence(&self, version: &str) -> String {
        match self {
            Self::Unsigned { document } => format!(
                "{document} is not signed, or was edited after signing; run `zaf begin --version {version}` to sign it again"
            ),
            other => other.to_string(),
        }
    }
}

/// `start(composition, version)`: opens the build of the release stored under the key `version`,
/// from signed papers. The folder is the key's; the branch, `ZAF_VERSION` and the build's container
/// take the release's number (0.6.6 D25, D29), and a release with none is [`BuildError::Refused`]
/// before any action runs.
///
/// Refuses with [`BuildError::Unsigned`] naming the objectives or the design document that is not
/// signed, and with [`BuildError::NoRemote`] when the repository has none, before any action runs.
/// Then runs `base-open` and `papers-commit`, the actions of the project's or the machine's tier,
/// as the Engineer would; in isolated mode `store-sync` and `base-open`, with the instructions
/// copied again between them (0.6.1 D3). An action's exit 1 is [`BuildError::Refused`] with the sentence it ended
/// on, and so is an action found in neither tier (the sentence names it and says to run `zaf update`
/// again); any other failure, and an action that never ran for another reason, is
/// [`BuildError::Backend`].
pub fn start(composition: &Composition, version: &str) -> Result<Started, BuildError> {
    start_with_home(composition, version, &actions_home(composition))
}

/// [`start`], telling `before` each later step of the start before it runs it (0.6.5 design D1):
/// [`StartStep::CheckingBase`] once the branch is open, then [`StartStep::PlacingPapers`], which
/// `[isolated]` mode has not. An error `before` answers stops the start there, with that error.
pub fn start_stepped(
    composition: &Composition,
    version: &str,
    before: &mut dyn FnMut(StartStep) -> Result<(), BuildError>,
) -> Result<Started, BuildError> {
    let runtime = composition.container_runtime();
    let home = actions_home(composition);
    start_on_stepped(composition, version, &home, runtime.as_deref(), before)
}

/// The home whose actions are the project's machine tier: `[state] home` when it names one, else
/// the machine's zaf home (0.6.1 D8), made absolute.
fn actions_home(composition: &Composition) -> PathBuf {
    let home = composition.home_dir();
    std::path::absolute(&home).unwrap_or(home)
}

/// [`start`] with the zaf home given instead of read from the environment.
pub(crate) fn start_with_home(
    composition: &Composition,
    version: &str,
    home: &Path,
) -> Result<Started, BuildError> {
    let runtime = composition.container_runtime();
    start_on(composition, version, home, runtime.as_deref())
}

/// [`start_with_home`] on the container runtime `runtime`, none without `[container]`.
fn start_on(
    composition: &Composition,
    version: &str,
    home: &Path,
    runtime: Option<&dyn ContainerRuntime>,
) -> Result<Started, BuildError> {
    start_on_stepped(composition, version, home, runtime, &mut |_| Ok(()))
}

/// [`start_on`], telling `before` each step as [`start_stepped`] says.
fn start_on_stepped(
    composition: &Composition,
    version: &str,
    home: &Path,
    runtime: Option<&dyn ContainerRuntime>,
    before: &mut dyn FnMut(StartStep) -> Result<(), BuildError>,
) -> Result<Started, BuildError> {
    let root = composition.root();
    let folder = ReleaseFolder::of(root, composition.manifest(), version);
    check_signed(&folder, version)?;

    let vcs = composition
        .vcs()
        .map_err(|error| BuildError::Backend(error.to_string()))?;
    let remote = vcs.has_remote(root).map_err(|error| {
        BuildError::Backend(format!("cannot tell if there is a remote: {error}"))
    })?;
    if !remote {
        return Err(BuildError::NoRemote);
    }

    if let Some(why) = refuse_build(composition, version) {
        return Err(BuildError::Refused(why));
    }
    let release = RunRelease::read(folder.path(), version);
    let Some(number) = release.number() else {
        return Err(BuildError::Refused(format!(
            "{version} has no number: its build cannot start until its release.toml gives one"
        )));
    };
    let branch = integration_branch(composition, number)?;
    let run = Runs {
        composition,
        home,
        version,
        folder: folder.path(),
        vcs: vcs.as_ref(),
    };
    // The steps by mode (0.6.1 D3, M6): in isolated mode the store syncs first and the papers,
    // in the excluded `.zaf/`, are never committed.
    let (opened, committed) = match &composition.manifest().isolated {
        None => {
            let opened = run.action(OPEN_ACTION)?;
            before(StartStep::CheckingBase)?;
            before(StartStep::PlacingPapers)?;
            (opened, run.action(COMMIT_ACTION)?)
        }
        Some(isolated) => {
            let opened = open_isolated(&run, isolated, root)?;
            before(StartStep::CheckingBase)?;
            (opened, String::new())
        }
    };
    if let Some(runtime) = runtime {
        // The bind sources are made first (D71), and the profiles copied (D69).
        let spec = prepared_spec(composition, number).map_err(|error| {
            BuildError::Refused(format!(
                "the build's container did not start: cannot make its mounts: {error}"
            ))
        })?;
        runtime.ensure(&spec).map_err(|error| {
            BuildError::Refused(format!("the build's container did not start: {error}"))
        })?;
    }
    Ok(Started {
        made: line_after(&opened, MADE_PREFIX).is_some(),
        commit: line_after(&committed, COMMITTED_PREFIX),
        branch,
    })
}

/// The isolated start's steps before the build (0.6.1 D3): `store-sync` fetches the checkout's
/// base into the store, the checkout's untracked `CLAUDE.md` and `CLAUDE.local.md` are copied into
/// zaf's clone at `root` again, so an edit reaches this build, and `base-open` runs unchanged
/// against the store, zaf's clone's only remote. Hands back what `base-open` printed.
fn open_isolated(
    run: &Runs<'_>,
    isolated: &IsolatedSection,
    root: &Path,
) -> Result<String, BuildError> {
    let base: Vec<OsString> = isolated
        .base
        .iter()
        .map(|base| OsString::from(base.as_str()))
        .collect();
    run.action_with(SYNC_ACTION, &base)?;
    copy_instructions(isolated.source.as_path(), root).map_err(|error| {
        BuildError::Backend(format!(
            "cannot copy the checkout's CLAUDE.md and CLAUDE.local.md: {error}"
        ))
    })?;
    run.action(OPEN_ACTION)
}

/// `open_release(composition, key, number)`: the one release step every caller takes (0.6.1 D7):
/// the scheduler's, the hub's watch and `zaf begin` at the built stage. The release is named by its
/// two names (0.6.6 D25): its number names the build, its key the papers; a release numbered before
/// labels has its number for its key. It runs the action `release-open` for the number, with
/// `ZAF_VERSION` and the branch from the number and `ZAF_RELEASE` and `ZAF_RELEASE_DIR` from the
/// key's folder, and hands back the pull request it names, the one already open when there is one.
/// An action's exit 1 is [`BuildError::Refused`] with the sentence it ended on; any other failure,
/// an action that never ran, and an answer that holds no pull request number are
/// [`BuildError::Backend`].
///
/// In isolated mode it runs the delivery ([`deliver_release`]: the branch by the number, the
/// release folder and the epics by the key) in place of `release-open` and hands back the branch
/// delivered: a failed check is [`BuildError::Refused`], its question raised, and a port that
/// failed is [`BuildError::Backend`].
///
/// It is the build's finish: once the pull request is open or the branch delivered, the build's
/// container, named by the number, is ended. A container that would not end is
/// [`BuildError::Backend`], naming the release; a call again hands back the same release and ends
/// it then.
pub fn open_release(
    composition: &Composition,
    key: &ReleaseVersion,
    number: &ReleaseNumber,
) -> Result<Released, BuildError> {
    open_release_with_home(composition, key, number, &actions_home(composition))
}

/// [`open_release`] with the zaf home given instead of read from the environment.
pub fn open_release_with_home(
    composition: &Composition,
    key: &ReleaseVersion,
    number: &ReleaseNumber,
    home: &Path,
) -> Result<Released, BuildError> {
    let runtime = composition.container_runtime();
    open_release_on(composition, key, number, home, runtime.as_deref())
}

/// [`open_release_with_home`] on the container runtime `runtime`, none without `[container]`.
fn open_release_on(
    composition: &Composition,
    key: &ReleaseVersion,
    number: &ReleaseNumber,
    home: &Path,
    runtime: Option<&dyn ContainerRuntime>,
) -> Result<Released, BuildError> {
    let released = if composition.manifest().isolated.is_some() {
        Released::Delivered(deliver_release(composition, key, number, home).map_err(refused)?)
    } else {
        Released::PullRequest(pull_request(composition, key, number, home)?)
    };
    if let Some(runtime) = runtime {
        let container = BuildContainer {
            runtime,
            name: container_name(composition, number.as_str()),
        };
        container.end().map_err(|error| {
            BuildError::Backend(format!(
                "{released}, but the build's container did not end: {error}"
            ))
        })?;
    }
    Ok(released)
}

/// Runs `release-open` for the release numbered `number`, stored under `key`, and hands back the
/// pull request it names: the action is given the number, and runs from the key's folder.
fn pull_request(
    composition: &Composition,
    key: &ReleaseVersion,
    number: &ReleaseNumber,
    home: &Path,
) -> Result<ReleasePullRequest, BuildError> {
    let folder = ReleaseFolder::of(composition.root(), composition.manifest(), key.as_str());
    let vcs = composition
        .vcs()
        .map_err(|error| BuildError::Backend(error.to_string()))?;
    let run = Runs {
        composition,
        home,
        version: key.as_str(),
        folder: folder.path(),
        vcs: vcs.as_ref(),
    };
    let printed = run.action_with(RELEASE_OPEN_ACTION, &[OsString::from(number.as_str())])?;
    pull_request_of(&printed)
}

/// A delivery that delivered nothing, as the release step's error: a failed check is a refusal,
/// a port that failed is a backend's failure.
fn refused(refusal: DeliverRefusal) -> BuildError {
    match refusal {
        DeliverRefusal::Port(error) => BuildError::Backend(error.to_string()),
        check => BuildError::Refused(format!("nothing was delivered: {check}")),
    }
}

/// The pull request `release-open` printed: its number, then its link, as the last two non-empty
/// lines of its log (I12). The log also holds what the action said on stderr, before them.
fn pull_request_of(printed: &str) -> Result<ReleasePullRequest, BuildError> {
    let mut lines = printed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .rev();
    let link = lines.next().unwrap_or_default();
    let number = lines.next().unwrap_or_default();
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let parsed = number
        .parse::<PrNumber>()
        .ok()
        .filter(|_| is_number(number));
    let Some(number) = parsed.filter(|_| !is_number(link)) else {
        return Err(BuildError::Backend(format!(
            "{RELEASE_OPEN_ACTION} gave no pull request number: {number:?}"
        )));
    };
    Ok(ReleasePullRequest {
        number,
        link: Some(link.to_owned()),
    })
}

/// Refuses unless the objectives and the design are both signed.
fn check_signed(folder: &ReleaseFolder, version: &str) -> Result<(), BuildError> {
    let document = match phase_due(folder, &[], version).phase {
        Phase::Nothing => return Ok(()),
        Phase::Understanding => folder.understanding_document(),
        Phase::Objectives => folder
            .objectives_document()
            .unwrap_or_else(|| folder.path().join("objectives.md")),
        Phase::Design => folder.design_document(),
    };
    let name = document.file_name().map_or_else(
        || document.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    Err(BuildError::Unsigned { document: name })
}

/// The integration branch of the release numbered `number`, from `[branches] integration`.
fn integration_branch(composition: &Composition, number: &str) -> Result<BranchName, BuildError> {
    let pattern: &str = composition.manifest().branches.integration.as_ref();
    let branch = pattern.replace(VERSION_PLACEHOLDER, number);
    if branch.contains("{task}") || branch.contains("{epic}") {
        return Err(BuildError::Backend(format!(
            "[branches] integration {pattern} names a ticket: there is none to build a version from"
        )));
    }
    Ok(BranchName::from(branch))
}

/// What one action run needs, shared by the start, the release and the delivery
/// ([`super::deliver`]).
pub(super) struct Runs<'a> {
    pub(super) composition: &'a Composition,
    pub(super) home: &'a Path,
    pub(super) version: &'a str,
    pub(super) folder: &'a Path,
    pub(super) vcs: &'a dyn crate::ports::Vcs,
}

impl Runs<'_> {
    /// Runs the action `name` and hands back what it printed, or why it did not end well.
    fn action(&self, name: &str) -> Result<String, BuildError> {
        self.action_with(name, &[])
    }

    /// [`Runs::action`] with arguments.
    pub(super) fn action_with(&self, name: &str, args: &[OsString]) -> Result<String, BuildError> {
        judge(&self.outcome(name, args)?)
    }

    /// Runs the action `name` with `args` and hands back how it ended, for a caller that reads
    /// an exit itself.
    pub(super) fn outcome(&self, name: &str, args: &[OsString]) -> Result<RunOutcome, BuildError> {
        let root = self.composition.root();
        let manifest = self.composition.manifest();
        let release = RunRelease::read(self.folder, self.version);
        let env = manifest
            .env
            .resolve(root, EnvRelease::new(release.number(), release.key()));
        let slice = SliceContext {
            board: Err("the build start reads no board".to_owned()),
            forge: Err("the build start reads no forge".to_owned()),
            vcs: Ok(self.vcs),
            branches: &manifest.branches,
            release: Some(release.clone()),
        };
        let request = RunRequest {
            name,
            args,
            cwd: root,
            project_root: Some(root),
            places: Some(self.composition.action_places()),
            home: self.home,
            timeout_minutes: manifest.actions.timeout_minutes,
            minute: MINUTE,
            nesting: Nesting::default(),
            caller: Caller::Engineer,
            only: None,
            slice: Some(slice),
            env,
            manifest: Some(manifest),
            terminal: Terminal::Absent,
            run: None,
            phase: None,
            vcs: manifest.vcs.clone(),
            settings: manifest
                .actions
                .settings(name)
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
        }
        .with_phase(PhaseEnv {
            release,
            phase: PHASE.to_owned(),
            input: None,
            ready: None,
            deliverable: None,
            lock: None,
            header: None,
        });
        Ok(run_action(&request))
    }
}

/// What a run printed, or the error its end is.
pub(super) fn judge(outcome: &RunOutcome) -> Result<String, BuildError> {
    let printed = outcome
        .log
        .as_deref()
        .map(std::fs::read_to_string)
        .transpose()
        .map_err(|error| {
            BuildError::Backend(format!("cannot read the log of {}: {error}", outcome.name))
        })?
        .unwrap_or_default();
    match outcome.result {
        RunResult::Ok => Ok(printed),
        RunResult::NotRun if outcome.meaning.as_deref() == Some(NO_SUCH_ACTION) => {
            Err(BuildError::Refused(format!(
                "{} is missing: run `zaf update` again; it installs the new actions",
                outcome.name
            )))
        }
        RunResult::NotRun => Err(BuildError::Backend(
            outcome
                .headline()
                .unwrap_or_else(|| format!("NOT_RUN {}", outcome.name)),
        )),
        RunResult::Fail if outcome.exit == 1 => Err(BuildError::Refused(
            last_sentence(&printed)
                .or_else(|| outcome.meaning.clone())
                .unwrap_or_else(|| format!("{} refused", outcome.name)),
        )),
        RunResult::Fail => Err(BuildError::Backend(
            outcome
                .headline()
                .unwrap_or_else(|| format!("FAIL {}", outcome.name)),
        )),
    }
}

/// The last line that says anything: what a refusing action ends on.
fn last_sentence(printed: &str) -> Option<String> {
    printed
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map(str::to_owned)
}

/// What follows `prefix` on the first line of `printed` that starts with it.
fn line_after(printed: &str, prefix: &str) -> Option<String> {
    printed
        .lines()
        .find_map(|line| line.strip_prefix(prefix))
        .map(|rest| rest.trim().to_owned())
        .filter(|rest| !rest.is_empty())
}

#[cfg(test)]
mod tests;
