//! The sections of `ZAF.toml`, with the pack's defaults for the ones a project leaves out.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::domain::{
    Budget, DEFAULT_RESERVE, ImageRef, Login, Profile, Release, ReleaseNumber, RepoPath,
    RuntimeKind, SizeTable, StartAt, TaskSize, VolumeName,
};
use crate::newtype::text_newtype;

text_newtype! {
    /// The project's name, only for logs and ticket prefixes.
    ProjectName
}

text_newtype! {
    /// A repository on a forge or board, as `owner/name`.
    RepoName
}

text_newtype! {
    /// A forge instance's base URL, as `http(s)://host[:port]`: the address a person opens, not
    /// its API's (`[board] url`, `[forge] url`).
    ForgeUrl
}

text_newtype! {
    /// The name of an environment variable, such as the one holding a forge's token
    /// (`[board] token_env`); never its value.
    EnvVarName
}

/// The one `ZAF_` variable the scheduler keeps: the zaf home it was given.
pub const SCHEDULER_KEEPS: &str = "ZAF_HOME";

/// The prefix of every Claude variable (`CLAUDECODE`, `CLAUDE_CONFIG_DIR`, ...), none of which
/// the scheduler inherits.
pub const CLAUDE_PREFIX: &str = "CLAUDE";

/// Whether the scheduler drops the variable `name` from what it inherits: every `ZAF_` one but
/// [`SCHEDULER_KEEPS`], and every one whose name starts with [`CLAUDE_PREFIX`]. The one rule the
/// scheduler drops by and the manifest refuses a `token_env` by (D24), so the two cannot drift.
pub fn scheduler_drops(name: &str) -> bool {
    (name.starts_with("ZAF_") && name != SCHEDULER_KEEPS) || name.starts_with(CLAUDE_PREFIX)
}

/// The rule [`scheduler_drops`] holds, in words, for a refusal to name.
pub fn scheduler_drop_rule() -> String {
    format!(
        "the scheduler drops every `ZAF_` variable but `{SCHEDULER_KEEPS}`, \
         and every one starting `{CLAUDE_PREFIX}`"
    )
}

text_newtype! {
    /// A tool named under `[requires]`.
    ToolName
}

text_newtype! {
    /// A runner named under `[runners.<name>]`.
    RunnerName
}

text_newtype! {
    /// A model a role runs on.
    ModelName
}

text_newtype! {
    /// A rung of the ask ladder: a runner or a model, tried in order.
    Rung
}

text_newtype! {
    /// A branch name pattern with `{version}`, `{epic}` and `{task}` placeholders.
    BranchPattern
}

text_newtype! {
    /// A shell command line, possibly with `{placeholders}`.
    CommandLine
}

/// The name of an action, now the domain's (the scheduling core names phases by it); kept here
/// so `crate::manifest::ActionName` still names it.
pub use crate::domain::ActionName;

/// `[project]`: who the manifest is for.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSection {
    /// The project's name.
    pub name: ProjectName,
}

/// The board backends zaf knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, strum::Display)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub enum BoardKind {
    /// Issues of a forge repository, with sub-issues and labels.
    GithubIssues,
    /// Issues of a forge repository on a GitHub Project, each task's state in a field of the
    /// Project instead of a label.
    GithubProjects,
    /// Issues of a repository on a Forgejo instance, read and written over its REST API: an
    /// epic depends on its tasks, and a ticket's type and state are scoped labels.
    ForgejoIssues,
    /// Files under the state folder's `board/`, with no token and no repository (0.6.1 D4): each
    /// ticket a folder of change files, written as `[board] login`.
    Local,
}

/// The variable a Forgejo board or forge reads its token from, unless `token_env` names another.
pub const DEFAULT_TOKEN_ENV: &str = "FORGEJO_TOKEN";

/// The single-select field a `github-projects` board keeps each task's state in, unless
/// `[board] state_field` names another.
pub const DEFAULT_STATE_FIELD: &str = "zaf state";

/// `[board]`: required; the one port every project has.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardSection {
    /// The backend.
    pub kind: BoardKind,
    /// The repository holding the issues.
    #[serde(default)]
    pub repo: Option<RepoName>,
    /// `github-projects`: the Project's number among its owner's projects.
    #[serde(default)]
    pub project: Option<u64>,
    /// `github-projects`: the user or organization owning the Project; the repository's
    /// owner when absent.
    #[serde(default)]
    pub owner: Option<String>,
    /// `github-projects`: the single-select field holding each task's state;
    /// [`DEFAULT_STATE_FIELD`] when absent.
    #[serde(default)]
    pub state_field: Option<String>,
    /// `forgejo-issues`: the instance's base URL.
    #[serde(default)]
    pub url: Option<ForgeUrl>,
    /// `forgejo-issues`: the variable holding the instance's token; [`DEFAULT_TOKEN_ENV`]
    /// when absent. The token itself is never in a manifest.
    #[serde(default)]
    pub token_env: Option<EnvVarName>,
    /// The logins whose zaf comments the board trusts beside the login its own token posts as
    /// (signatures, challenger reports, plan records, filing marks); a login is the same
    /// whatever the case of its letters. When none is listed, only the token's own login is.
    #[serde(default)]
    pub trusted_logins: Vec<String>,
    /// The login zaf writes with where the board records its authors itself (the local board,
    /// 0.6.1 D4); the operating system's user when absent, read once at load.
    #[serde(default = "os_user")]
    pub login: Login,
}

/// The operating system's user: the name the user database gives the process's real user, else
/// `USER`, else `uid <n>`. The database comes first, so the environment cannot change it.
pub(crate) fn os_user() -> Login {
    // SAFETY: `getuid` takes nothing and cannot fail.
    let uid = unsafe { libc::getuid() };
    passwd_name(uid)
        .or_else(|| std::env::var("USER").ok().filter(|name| !name.is_empty()))
        .map_or_else(|| Login::from(format!("uid {uid}")), Login::from)
}

/// The name the user database gives `uid`, when it has one that is UTF-8 and not empty.
fn passwd_name(uid: libc::uid_t) -> Option<String> {
    let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut buffer = vec![0 as libc::c_char; 16 * 1024];
    let mut found: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY: every pointer is to memory this frame owns and that outlives the call, and
    // `buffer`'s length goes with it.
    let code = unsafe {
        libc::getpwuid_r(
            uid,
            entry.as_mut_ptr(),
            buffer.as_mut_ptr(),
            buffer.len(),
            &raw mut found,
        )
    };
    if code != 0 || found.is_null() {
        return None;
    }
    // SAFETY: on success `found` points at `entry`, whose `pw_name` is a NUL-terminated string
    // in `buffer`; both are still alive.
    let name = unsafe { std::ffi::CStr::from_ptr((*found).pw_name) };
    name.to_str()
        .ok()
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

impl BoardSection {
    /// The variable the board's token is read from: `token_env`, else [`DEFAULT_TOKEN_ENV`].
    pub fn token_env(&self) -> EnvVarName {
        self.token_env
            .clone()
            .unwrap_or_else(|| EnvVarName::from(DEFAULT_TOKEN_ENV))
    }
}

/// The VCS backends zaf knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, strum::Display)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub enum VcsKind {
    /// Jujutsu.
    Jj,
    /// Git.
    Git,
}

text_newtype! {
    /// The `git` or `jj` the actions run (`[vcs] program`): a program name looked up on `PATH`,
    /// or a path to one.
    VcsProgram
}

/// How many times an action tries a refused remote command again when `[vcs]` names none.
pub const DEFAULT_VCS_RETRIES: u32 = 3;

/// How many seconds an action waits between two tries when `[vcs]` names none.
pub const DEFAULT_VCS_RETRY_WAIT_SECONDS: u32 = 30;

/// `[vcs]`: absent means no VCS port.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VcsSection {
    /// The backend.
    pub kind: VcsKind,
    /// The program the actions run; the kind's own (`jj` or `git`) when absent.
    #[serde(default)]
    pub program: Option<VcsProgram>,
    /// How many times an action tries a refused remote command again;
    /// [`DEFAULT_VCS_RETRIES`] when absent. A negative or non-number value is refused at load.
    #[serde(default)]
    pub retries: Option<u32>,
    /// The seconds between two tries; [`DEFAULT_VCS_RETRY_WAIT_SECONDS`] when absent. A negative
    /// or non-number value is refused at load.
    #[serde(default)]
    pub retry_wait_seconds: Option<u32>,
}

impl VcsSection {
    /// The program the actions run: `program`, else the kind's own.
    pub fn program(&self) -> VcsProgram {
        self.program
            .clone()
            .unwrap_or_else(|| VcsProgram::from(self.kind.to_string()))
    }

    /// How many times a refused remote command is tried again: `retries`, else
    /// [`DEFAULT_VCS_RETRIES`].
    pub fn retries(&self) -> u32 {
        self.retries.unwrap_or(DEFAULT_VCS_RETRIES)
    }

    /// The seconds between two tries: `retry_wait_seconds`, else
    /// [`DEFAULT_VCS_RETRY_WAIT_SECONDS`].
    pub fn retry_wait_seconds(&self) -> u32 {
        self.retry_wait_seconds
            .unwrap_or(DEFAULT_VCS_RETRY_WAIT_SECONDS)
    }
}

/// The forge backends zaf knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, strum::Display)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub enum ForgeKind {
    /// A GitHub repository.
    Github,
    /// A repository on a Forgejo instance, read and written over its REST API: checks are the
    /// commit statuses of a pull request's head.
    Forgejo,
    /// zaf's own forge in isolated mode (0.6.1 D5): the store `store.git` beside the project and
    /// the records under `<state>/forge/`; it needs no `repo`, `url` or token.
    Local,
}

impl ForgeKind {
    /// Whether zaf reads this forge's CI workflows, so `[forge] workflows` can name their
    /// folders. A forge with no CI lookup (the local forge, D5) refuses that key at load.
    pub fn has_ci_lookup(self) -> bool {
        match self {
            Self::Github | Self::Forgejo => true,
            Self::Local => false,
        }
    }
}

/// `[forge]`: absent means no forge port and no PR checks.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForgeSection {
    /// The backend.
    pub kind: ForgeKind,
    /// The code repository.
    #[serde(default)]
    pub repo: Option<RepoName>,
    /// `forgejo`: the instance's base URL.
    #[serde(default)]
    pub url: Option<ForgeUrl>,
    /// `forgejo`: the variable holding the instance's token; [`DEFAULT_TOKEN_ENV`] when
    /// absent.
    #[serde(default)]
    pub token_env: Option<EnvVarName>,
    /// The folders the CI lookup reads, in order, in place of the forge's own (D22); absent
    /// means the forge's own. An empty list is refused when the manifest loads.
    #[serde(default)]
    pub workflows: Option<Vec<WorkflowsFolder>>,
    /// What a pull request the CI lookup finds no workflow for counts as (D22): absent, the phase
    /// raises the `No check:` question at once; `"pass"`, no CI is expected and it passes. Any
    /// other value is refused when the manifest loads.
    #[serde(default)]
    pub no_check: Option<NoCheck>,
    /// `local`: how many CI checkouts the local CI keeps, so how many gate runs go at once
    /// (0.6.1 D6, Q4); absent means [`DEFAULT_CI_SLOTS`]. Zero, or the key on another forge, is
    /// refused when the manifest loads.
    #[serde(default)]
    pub ci_slots: Option<NonZeroU32>,
    /// `local`: the folders of a CI checkout its cleaning keeps, such as build caches (`target`),
    /// as paths in the repository (0.6.1 Q4). A path that leaves the repository, or the key on
    /// another forge, is refused when the manifest loads.
    #[serde(default)]
    pub keep: Vec<RepoPath>,
    /// The pull request's title, a template over [`PR_PLACEHOLDERS`] (0.6.1 D17); absent means
    /// the mode's default, which `zaf forge open` picks.
    #[serde(default)]
    pub pr_title: Option<PrTemplate>,
    /// The pull request's body, a template over [`PR_PLACEHOLDERS`] (0.6.1 D17); absent means
    /// the mode's default, which `zaf forge open` picks.
    #[serde(default)]
    pub pr_body: Option<PrTemplate>,
}

/// The names a pull request template may hold, each as `{name}` (0.6.1 D17).
pub const PR_PLACEHOLDERS: [&str; 5] = ["title", "body", "task", "epic", "version"];

/// One piece of a [`PrTemplate`]: text as written, or a placeholder of [`PR_PLACEHOLDERS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrPiece<'a> {
    /// Text kept as it is.
    Text(&'a str),
    /// A placeholder's name, without its braces.
    Name(&'a str),
}

/// `[forge] pr_title` or `pr_body`: text with `{title}`, `{body}`, `{task}`, `{epic}` and
/// `{version}` in it. Any other `{name}` is refused when the manifest loads; a `{` with no `}`
/// after it is text.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(try_from = "String")]
pub struct PrTemplate(String);

impl PrTemplate {
    /// The template as written.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The template's pieces, in order.
    pub fn pieces(&self) -> Vec<PrPiece<'_>> {
        pr_pieces(&self.0)
    }
}

impl TryFrom<String> for PrTemplate {
    type Error = String;

    /// Takes any text whose every `{name}` is one of [`PR_PLACEHOLDERS`]; refuses the first
    /// other, naming the ones it takes.
    fn try_from(text: String) -> Result<Self, Self::Error> {
        let unknown = pr_pieces(&text).into_iter().find_map(|piece| match piece {
            PrPiece::Name(name) if !PR_PLACEHOLDERS.contains(&name) => Some(name.to_owned()),
            _ => None,
        });
        match unknown {
            Some(name) => Err(format!(
                "a pull request template holds `{{{name}}}`, which zaf cannot fill; it takes \
                 only {}",
                PR_PLACEHOLDERS
                    .map(|name| format!("`{{{name}}}`"))
                    .join(", ")
            )),
            None => Ok(Self(text)),
        }
    }
}

impl From<&str> for PrTemplate {
    /// A template zaf writes itself (a mode's default), whose names are all known.
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

/// `text` cut into its text and its `{name}` groups: a group runs from a `{` to the next `}`, and
/// a `{` with no `}` after it is text.
fn pr_pieces(text: &str) -> Vec<PrPiece<'_>> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}') else {
            break;
        };
        if open > 0 {
            pieces.push(PrPiece::Text(&rest[..open]));
        }
        pieces.push(PrPiece::Name(&rest[open + 1..open + close]));
        rest = &rest[open + close + 1..];
    }
    if !rest.is_empty() {
        pieces.push(PrPiece::Text(rest));
    }
    pieces
}

/// How many CI checkouts the local CI keeps when `[forge] ci_slots` names none.
pub const DEFAULT_CI_SLOTS: u32 = 1;

/// `[forge] no_check`: what a pull request with no workflow counts as, when the project says.
/// Its one value is `"pass"`; any other is refused when the manifest loads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(try_from = "String")]
pub enum NoCheck {
    /// No CI is expected: no workflow counts as a passing check, and no question is raised.
    Pass,
}

impl TryFrom<String> for NoCheck {
    type Error = String;

    /// Takes `pass`; refuses anything else, naming the one value and what leaving it out does.
    fn try_from(text: String) -> Result<Self, Self::Error> {
        match text.as_str() {
            "pass" => Ok(Self::Pass),
            _ => Err(format!(
                "`[forge] no_check` takes only \"pass\" (no CI is expected), not \"{text}\"; \
                 leave it out to raise the `No check:` question when no workflow is found"
            )),
        }
    }
}

/// A folder of workflow files, relative to the repository root, as `a/b`: one or more parts of
/// letters, digits, `.`, `-` and `_`, none of them `.` or `..`. A path that is absolute, leaves
/// the repository or names a part a forge's contents API could not address is refused when the
/// manifest loads (`[forge] workflows`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, derive_more::Display)]
#[serde(try_from = "String")]
pub struct WorkflowsFolder(String);

impl WorkflowsFolder {
    /// The folder, as `a/b`.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for WorkflowsFolder {
    type Error = String;

    /// Takes `ci/flows` and `ci/flows/`; refuses an empty path, an absolute one (`/ci`, `\ci`,
    /// `C:ci`), one with a `.` or `..` part, and a part with any other character.
    fn try_from(text: String) -> Result<Self, Self::Error> {
        let refuse = |why: &str| Err(format!("`[forge] workflows` entry `{text}` {why}"));
        if text.starts_with(['/', '\\']) || text.contains(':') {
            return refuse("must be relative to the repository root");
        }
        let trimmed = text.strip_suffix('/').unwrap_or(&text);
        if trimmed.is_empty() {
            return refuse("must name a folder below the repository root");
        }
        for part in trimmed.split('/') {
            if part == ".." {
                return refuse("must stay inside the repository");
            }
            if part.is_empty() || part == "." {
                return refuse("must name each folder once, as `a/b`");
            }
            if !part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
            {
                return refuse("must be letters, digits, `.`, `-`, `_` and `/` only");
            }
        }
        Ok(Self(trimmed.to_owned()))
    }
}

impl ForgeSection {
    /// How many CI checkouts the local CI keeps: `ci_slots`, else [`DEFAULT_CI_SLOTS`].
    pub fn ci_slots(&self) -> u32 {
        self.ci_slots.map_or(DEFAULT_CI_SLOTS, NonZeroU32::get)
    }

    /// The folders the CI lookup reads in place of the forge's own, in order; `None` when
    /// `workflows` is left out.
    pub fn workflow_folders(&self) -> Option<Vec<RepoPath>> {
        self.workflows.as_ref().map(|folders| {
            folders
                .iter()
                .map(|folder| RepoPath::from(folder.as_str()))
                .collect()
        })
    }

    /// Whether a pull request the CI lookup finds no workflow for passes with no check
    /// (`no_check = "pass"`); false when the key is left out, and the phase asks instead.
    pub fn no_workflow_passes(&self) -> bool {
        self.no_check == Some(NoCheck::Pass)
    }

    /// The variable the forge's token is read from: `token_env`, else [`DEFAULT_TOKEN_ENV`].
    pub fn token_env(&self) -> EnvVarName {
        self.token_env
            .clone()
            .unwrap_or_else(|| EnvVarName::from(DEFAULT_TOKEN_ENV))
    }
}

/// The design sources zaf knows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, strum::Display)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub enum DesignKind {
    /// A separate repository cloned beside the code.
    GitSibling,
    /// A folder committed in the code repository.
    RepoDir,
    /// No design source: the tickets, epics and rulings are the design.
    #[default]
    None,
}

/// `[design]`: where the design pages live. Default: none.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DesignSection {
    /// The source.
    pub kind: DesignKind,
    /// The repository, for `git-sibling`.
    pub repo: Option<RepoName>,
    /// Where the pages are, relative to the project.
    pub path: Option<PathBuf>,
    /// The page index, relative to the design path.
    pub index: Option<PathBuf>,
}

/// The design index's file name when `[design] index` names none.
pub const DEFAULT_DESIGN_INDEX: &str = "index.md";

impl DesignSection {
    /// Where the design pages are on disk, for a project rooted at `root`; `None` for kind `none`.
    ///
    /// `path` is relative to the project root, so `path = "../x-design"` lands beside the
    /// project. A `git-sibling` without `path` defaults to `<parent of root>/<repo name>`.
    /// Every reader of the design folder goes through this, so none can disagree.
    pub fn dir(&self, root: &Path) -> Option<PathBuf> {
        match self.kind {
            DesignKind::None => None,
            DesignKind::RepoDir => self.path.as_ref().map(|path| root.join(path)),
            DesignKind::GitSibling => match &self.path {
                Some(path) => Some(root.join(path)),
                None => {
                    let repo = self.repo.as_ref()?.as_ref();
                    let name = repo.rsplit('/').next().unwrap_or(repo);
                    let name = name.strip_suffix(".git").unwrap_or(name);
                    Some(root.parent().unwrap_or(root).join(name))
                }
            },
        }
    }

    /// Where the design index is on disk, for a project rooted at `root`: `[design] index`
    /// (default [`DEFAULT_DESIGN_INDEX`]) inside [`dir`](Self::dir); `None` for kind `none`.
    /// `doctor`, the design adapter, `ask` and `brief` all take the index from here.
    pub fn index_path(&self, root: &Path) -> Option<PathBuf> {
        let index = self
            .index
            .as_deref()
            .unwrap_or(Path::new(DEFAULT_DESIGN_INDEX));
        self.dir(root).map(|dir| dir.join(index))
    }
}

/// `[style]`: the project's style file. Absent means the project declares none.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StyleSection {
    /// The style file, relative to the project root.
    pub path: PathBuf,
}

/// `[workspaces]`: where slice workspaces go.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorkspacesSection {
    /// A path below the manifest's folder, since discovery walks up from a workspace to find
    /// its project. Default: `.zaf/workspaces`.
    pub path: PathBuf,
}

impl Default for WorkspacesSection {
    fn default() -> Self {
        Self {
            path: PathBuf::from(".zaf/workspaces"),
        }
    }
}

/// The default of `[state] root`: the state folder under the manifest's folder.
pub const DEFAULT_STATE_ROOT: &str = ".zaf";

/// `[state]`: where zaf keeps a project's state, and the zaf home it reads for it (0.6.1 D8).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StateSection {
    /// The state folder: runs, logs, phases, profiles and slice records. A relative path is
    /// taken from the manifest's folder. Default: `.zaf`.
    pub root: PathBuf,
    /// The project's zaf home, in place of the machine's. A relative path is taken from the
    /// manifest's folder. Default: none, the machine's zaf home.
    pub home: Option<PathBuf>,
}

impl Default for StateSection {
    fn default() -> Self {
        Self {
            root: PathBuf::from(DEFAULT_STATE_ROOT),
            home: None,
        }
    }
}

impl StateSection {
    /// The state folder of the project whose manifest sits in `root`.
    pub fn root_in(&self, root: &Path) -> PathBuf {
        root.join(&self.root)
    }

    /// The zaf home `[state] home` names for the project whose manifest sits in `root`; none
    /// when it names none.
    pub fn home_in(&self, root: &Path) -> Option<PathBuf> {
        self.home.as_ref().map(|home| root.join(home))
    }
}

/// `[container]`: the one container a build runs its instances and local CI in (0.6.1 D13).
/// Absent means no container; set or not independently of `[isolated]`. A runtime zaf does
/// not know, or a missing `image`, refuses the manifest at load, naming the key (O2). The
/// vocabulary's `container.section`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContainerSection {
    /// The runtime; podman when absent.
    #[serde(default)]
    pub runtime: RuntimeKind,
    /// The image the build's container runs from.
    pub image: ImageRef,
    /// Named volumes to mount, such as a package cache. Each sits at `/caches/<name>` inside
    /// the container, read-write (ruling #1737). A project points its tool at one through the
    /// environment tables, for example `CARGO_HOME = "/caches/cargo"` under
    /// `[environment.instances] set`.
    #[serde(default)]
    pub caches: Vec<VolumeName>,
}

/// `[branches]`: how integration and task branches are named.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BranchesSection {
    /// One per release. Default: `feature/{version}`.
    pub integration: BranchPattern,
    /// One per task; must hold `{task}`. Default: `feature/{version}-{epic}-{task}`.
    pub task: BranchPattern,
}

impl Default for BranchesSection {
    fn default() -> Self {
        Self {
            integration: BranchPattern::from("feature/{version}"),
            task: BranchPattern::from("feature/{version}-{epic}-{task}"),
        }
    }
}

/// The default of `[release] folder`.
pub const DEFAULT_RELEASE_FOLDER: &str = ".teams/releases/{version}";

/// `[release] folder = "<path with {version}>"`: where a version's release documents live.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReleaseSection {
    /// A path relative to the project root, holding `{version}`. Default:
    /// `.teams/releases/{version}`.
    pub folder: PathBuf,
    /// The tag of a released version, holding `{version}`: `zaf-v{version}`. A version is
    /// released when the version control has that tag. Absent, no version counts as released.
    pub tag: Option<String>,
}

impl Default for ReleaseSection {
    fn default() -> Self {
        Self {
            folder: PathBuf::from(DEFAULT_RELEASE_FOLDER),
            tag: None,
        }
    }
}

/// `[merge] per_tick = <n>`: how many merges one tick may land.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MergeSection {
    /// A whole number of at least 1; 0 fails the load. Default: 1.
    pub per_tick: u32,
}

impl Default for MergeSection {
    fn default() -> Self {
        Self { per_tick: 1 }
    }
}

/// The page Pretty reads its principles from when `[pretty] page` is not set (release 0.6.3, D62).
pub const DEFAULT_PRETTY_PAGE: &str = "divide";

/// `[pretty] page = "<id>"`: the design page whose `###` headings are the principles Pretty's
/// review may name. Default: `divide`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PrettySection {
    /// The page's id in the design source.
    pub page: String,
}

impl Default for PrettySection {
    fn default() -> Self {
        Self {
            page: DEFAULT_PRETTY_PAGE.to_owned(),
        }
    }
}

/// `[gate]`: the project's own checks. Absent means no gate port.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GateSection {
    /// Everything CI runs.
    pub full: CommandLine,
    /// The quick subset.
    #[serde(default)]
    pub light: Option<CommandLine>,
    /// One named test, with `{name}` and other placeholders.
    #[serde(default)]
    pub tests: Option<CommandLine>,
    /// The command prefix of the machine's build slot: with it a gate line runs as
    /// `<slot> sh -c '<line>'`, so every gate level waits for and holds the slot.
    #[serde(default)]
    pub slot: Option<CommandLine>,
    /// A command whose output joins what a gate pass is keyed on (0.6.3, D76, E14): the
    /// toolchain's versions, such as `cargo --version && rustc --version`. Absent, the gate's key
    /// holds no toolchain.
    #[serde(default)]
    pub toolchain: Option<CommandLine>,
}

/// `[runners.<name>]`: a command that runs a role, with `{prompt}`, `{dir}` and `{root}` placeholders (`{model}`, `{effort}` and `{turns}` for a role).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerSection {
    /// The command line.
    pub command: CommandLine,
    /// Minutes before a run is killed. Default: 45.
    #[serde(default = "default_runner_timeout_minutes")]
    pub timeout_minutes: u64,
}

/// The runner timeout when `[runners.<name>]` gives none.
fn default_runner_timeout_minutes() -> u64 {
    45
}

/// How hard a model works on a role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, strum::Display)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Effort {
    /// Low.
    Low,
    /// Medium.
    Medium,
    /// High.
    High,
    /// Extra high.
    Xhigh,
    /// Maximum.
    Max,
}

/// `[roles.<name>]`: how a role runs. Roles the project leaves out take the pack's defaults.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleSection {
    /// The model.
    pub model: ModelName,
    /// The effort.
    pub effort: Effort,
    /// The context profile.
    pub profile: Profile,
    /// The turn budget.
    pub turns: u32,
    /// How many tasks one instance takes in a batch, for roles that batch.
    #[serde(default)]
    pub batch: Option<u32>,
    /// The tools a launch of this role may not use besides the pack's own list for it
    /// ([`RoleSection::pack_tool_limits`]): a project may tighten a role, never loosen it (release
    /// 0.6.3, E5 D20).
    ///
    /// Interface `role.tool-limits`: `pub struct RoleSection { pub disallowed_tools: Vec<ToolName>
    /// }`.
    #[serde(default)]
    pub disallowed_tools: Vec<ToolName>,
}

impl RoleSection {
    /// The pack's own tool limit for a role, copied from the role's agent file
    /// (`plugins/teams/agents/<role>.md`, its `disallowedTools`). Empty for a role the pack
    /// limits nowhere (the designer's agent file names none).
    pub fn pack_tool_limits(role: &str) -> &'static [&'static str] {
        match role {
            "planning" | "release" => &["Agent", "Edit", "Write", "NotebookEdit"],
            "challenger" => &[
                "Agent",
                "Edit",
                "Write",
                "NotebookEdit",
                "Bash",
                "WebFetch",
                "WebSearch",
            ],
            _ => &[],
        }
    }

    /// The tools a launch of `role` may not use: the pack's list, then each of `added`, the
    /// manifest's, that is not on it yet.
    pub fn tool_limits(role: &str, added: &[ToolName]) -> Vec<ToolName> {
        let mut limits: Vec<ToolName> = Self::pack_tool_limits(role)
            .iter()
            .map(|tool| ToolName::from(*tool))
            .collect();
        for tool in added {
            if !limits.contains(tool) {
                limits.push(tool.clone());
            }
        }
        limits
    }

    /// The pack's roles: a programmer (copied by `pretty` and `fast`), a team instance, a
    /// planning instance, the challenger and the Bookkeeper.
    pub(crate) fn pack_defaults() -> [(&'static str, Self); 7] {
        let programmer = Self {
            model: ModelName::from("sonnet"),
            effort: Effort::High,
            profile: Profile::Lean,
            turns: 60,
            batch: None,
            disallowed_tools: Vec::new(),
        };
        let team = Self {
            model: ModelName::from("opus"),
            effort: Effort::Xhigh,
            profile: Profile::Build,
            turns: 200,
            batch: Some(4),
            disallowed_tools: Vec::new(),
        };
        let planning = Self {
            model: ModelName::from("opus"),
            effort: Effort::Xhigh,
            profile: Profile::Build,
            turns: 80,
            batch: None,
            disallowed_tools: Vec::new(),
        };
        let challenger = Self {
            turns: 60,
            ..planning.clone()
        };
        let bookkeeper = Self {
            model: ModelName::from("fable"),
            turns: 200,
            ..planning.clone()
        };
        // `pretty` and `fast` copy the programmer's settings until a need differs (D65).
        [
            ("pretty", programmer.clone()),
            ("fast", programmer.clone()),
            ("programmer", programmer),
            ("team", team),
            ("planning", planning),
            ("challenger", challenger),
            ("bookkeeper", bookkeeper),
        ]
    }
}

/// What `zaf check` can be pointed at.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Deserialize, strum::Display,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum CheckTarget {
    /// A task: its acceptance checks.
    Task,
    /// A pull request: CI, bots, runner reviews.
    Pr,
    /// A milestone: objectives and release reviews.
    Milestone,
}

/// How long after the `ci` step starts an empty check list still counts as pending, in seconds.
pub const DEFAULT_CI_GRACE_SECONDS: u64 = 120;

/// `[check]`: the `ci` grace and, beside it, one `[check.<target>]` table per target.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct ChecksSection {
    /// Seconds after the `ci` step starts during which an empty check list is pending, because
    /// the forge lists no checks for a while after a push. Default: 120.
    pub ci_grace_seconds: u64,
    /// The targets; one left out runs no steps.
    #[serde(flatten)]
    pub targets: BTreeMap<CheckTarget, CheckSection>,
}

impl Default for ChecksSection {
    fn default() -> Self {
        Self {
            ci_grace_seconds: DEFAULT_CI_GRACE_SECONDS,
            targets: BTreeMap::new(),
        }
    }
}

/// `[check.<target>]`: the steps run for that target, in the step syntax of the check verb.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckSection {
    /// The steps.
    pub steps: Vec<String>,
}

/// The action timeout when `[actions]` gives none, in minutes.
pub const DEFAULT_ACTION_TIMEOUT_MINUTES: u64 = 30;

/// `[actions]`: how long an action may run, and beside it one `[actions.<name>]` table of string
/// settings per action.
///
/// A setting value that is not a string, or a table name that is not a valid action name, fails
/// the load naming the key, so a bad table never reaches an action's run. Layers merge key by key,
/// the project's over the machine's.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(try_from = "RawActions")]
pub struct ActionsSection {
    /// Minutes before an action run is killed, at least 1. Default: 30.
    pub timeout_minutes: u64,
    settings: BTreeMap<ActionName, BTreeMap<String, String>>,
}

impl Default for ActionsSection {
    fn default() -> Self {
        Self {
            timeout_minutes: DEFAULT_ACTION_TIMEOUT_MINUTES,
            settings: BTreeMap::new(),
        }
    }
}

/// `[actions]` as written: `timeout_minutes` and, for every other key, a value to check.
#[derive(serde::Deserialize)]
struct RawActions {
    #[serde(default = "default_action_timeout_minutes")]
    timeout_minutes: u64,
    #[serde(flatten)]
    tables: BTreeMap<String, toml::Value>,
}

fn default_action_timeout_minutes() -> u64 {
    DEFAULT_ACTION_TIMEOUT_MINUTES
}

impl TryFrom<RawActions> for ActionsSection {
    type Error = String;

    fn try_from(raw: RawActions) -> Result<Self, Self::Error> {
        let mut settings = BTreeMap::new();
        for (name, value) in raw.tables {
            check_action_table_name(&name)?;
            let toml::Value::Table(table) = value else {
                return Err(format!(
                    "[actions] `{name}` is not a setting: an action's settings are a table, `[actions.{name}]`, and the only key of `[actions]` itself is `timeout_minutes`"
                ));
            };
            let mut pairs = BTreeMap::new();
            for (key, value) in table {
                let toml::Value::String(text) = value else {
                    return Err(format!(
                        "[actions.{name}] `{key}` must be a string, got {}",
                        value.type_str()
                    ));
                };
                pairs.insert(key, text);
            }
            settings.insert(ActionName::from(name), pairs);
        }
        Ok(Self {
            timeout_minutes: raw.timeout_minutes,
            settings,
        })
    }
}

impl ActionsSection {
    /// The actions with an `[actions.<name>]` table, in name order.
    pub fn names(&self) -> impl Iterator<Item = &ActionName> {
        self.settings.keys()
    }

    /// The settings of the action `name`, as ordered key/value pairs; none when it has no table.
    pub fn settings(&self, name: &str) -> impl Iterator<Item = (&str, &str)> {
        self.settings
            .get(&ActionName::from(name))
            .into_iter()
            .flat_map(|pairs| {
                pairs
                    .iter()
                    .map(|(key, value)| (key.as_str(), value.as_str()))
            })
    }
}

/// An action's name as a table name, held to the rule `zaf do` holds a name to: not empty, no
/// whitespace or control character, no path separator, not `.` or `..`.
fn check_action_table_name(name: &str) -> Result<(), String> {
    let reason = if name.is_empty() {
        "is empty"
    } else if name.chars().any(|c| c.is_whitespace() || c.is_control()) {
        "has whitespace or a control character"
    } else if name.contains(['/', '\\']) {
        "has a path separator"
    } else if name == "." || name == ".." {
        "climbs out of the actions folder"
    } else {
        return Ok(());
    };
    Err(format!(
        "[actions.{name}] is not a valid action name: it {reason}"
    ))
}

/// `[ask]`: the ladder of models a question climbs when a quote check fails.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AskSection {
    /// The rungs, in order. Default: `haiku`, then `sonnet`.
    pub ladder: Vec<Rung>,
    /// The most questions per ask, 1 to 5. Default: 5.
    pub max: usize,
    /// Hours an answered question is served from the log. Default: 24.
    pub cache_hours: u64,
}

impl Default for AskSection {
    fn default() -> Self {
        Self {
            ladder: vec![Rung::from("haiku"), Rung::from("sonnet")],
            max: crate::domain::MAX_QUESTIONS,
            cache_hours: 24,
        }
    }
}

/// `[bookkeeper]`: whether the project's questions go to the Bookkeeper, when a batch starts,
/// how long a run may take, and the design notes it reads (design 0.6.2, D22). The vocabulary's
/// `bookkeeper.section`.
///
/// A project that leaves the section out takes every default, the Bookkeeper off. The load
/// refuses a `start_at` or `timeout_minutes` of 0 and a `timeout_minutes` above
/// `longest_wait_minutes`, which would break O4's bound; the manifest refuses `enabled` with no
/// `[roles.bookkeeper]`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(try_from = "RawBookkeeper")]
pub struct BookkeeperSection {
    /// `enabled`: whether this project's questions go to the Bookkeeper.
    pub enabled: bool,
    /// `start_at`: how many waiting questions start a batch.
    pub start_at: StartAt,
    /// `quiet_seconds`: once `start_at` questions wait, how long with no new question before the
    /// batch starts.
    pub quiet: Duration,
    /// `longest_wait_minutes`: the longest a question waits before a batch takes it.
    pub longest_wait: Duration,
    /// `timeout_minutes`: a run's time limit, never longer than `longest_wait`.
    pub timeout: Duration,
    /// `notes`: the project's design notes the Bookkeeper reads, folders or files.
    pub notes: Vec<RepoPath>,
}

/// `[bookkeeper] start_at` when the section leaves it out.
const DEFAULT_BOOKKEEPER_START_AT: u32 = 10;
/// `[bookkeeper] quiet_seconds` when the section leaves it out.
const DEFAULT_BOOKKEEPER_QUIET_SECONDS: u64 = 120;
/// `[bookkeeper] longest_wait_minutes` when the section leaves it out.
const DEFAULT_BOOKKEEPER_LONGEST_WAIT_MINUTES: u64 = 20;
/// `[bookkeeper] timeout_minutes` when the section leaves it out.
const DEFAULT_BOOKKEEPER_TIMEOUT_MINUTES: u64 = 20;

impl BookkeeperSection {
    /// The settings the batch rule reads.
    #[must_use]
    pub const fn rule(&self) -> crate::domain::BatchRule {
        crate::domain::BatchRule {
            start_at: self.start_at,
            quiet: self.quiet,
            longest_wait: self.longest_wait,
        }
    }
}

impl Default for BookkeeperSection {
    fn default() -> Self {
        Self::try_from(RawBookkeeper::default()).expect("the defaults are within the bounds")
    }
}

/// `[bookkeeper]` as written, each key defaulted (D22).
#[derive(serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawBookkeeper {
    enabled: bool,
    start_at: u32,
    quiet_seconds: u64,
    longest_wait_minutes: u64,
    timeout_minutes: u64,
    notes: Vec<RepoPath>,
}

impl Default for RawBookkeeper {
    fn default() -> Self {
        Self {
            enabled: false,
            start_at: DEFAULT_BOOKKEEPER_START_AT,
            quiet_seconds: DEFAULT_BOOKKEEPER_QUIET_SECONDS,
            longest_wait_minutes: DEFAULT_BOOKKEEPER_LONGEST_WAIT_MINUTES,
            timeout_minutes: DEFAULT_BOOKKEEPER_TIMEOUT_MINUTES,
            notes: Vec::new(),
        }
    }
}

impl TryFrom<RawBookkeeper> for BookkeeperSection {
    type Error = String;

    fn try_from(raw: RawBookkeeper) -> Result<Self, Self::Error> {
        let start_at = NonZeroU32::new(raw.start_at)
            .map(StartAt::from)
            .ok_or("[bookkeeper] `start_at` must be at least 1")?;
        if raw.timeout_minutes == 0 {
            return Err("[bookkeeper] `timeout_minutes` must be at least 1".to_owned());
        }
        if raw.timeout_minutes > raw.longest_wait_minutes {
            return Err(format!(
                "[bookkeeper] `timeout_minutes` ({}) must not exceed `longest_wait_minutes` ({}): \
                 O4's bound, that no question waits longer than the run limit plus one batch, \
                 is `longest_wait_minutes + timeout_minutes` only while a run is no longer than \
                 the longest wait",
                raw.timeout_minutes, raw.longest_wait_minutes
            ));
        }
        Ok(Self {
            enabled: raw.enabled,
            start_at,
            quiet: Duration::from_secs(raw.quiet_seconds),
            longest_wait: minutes(raw.longest_wait_minutes),
            timeout: minutes(raw.timeout_minutes),
            notes: raw.notes,
        })
    }
}

/// `count` minutes as a duration.
const fn minutes(count: u64) -> Duration {
    Duration::from_secs(count.saturating_mul(60))
}

/// `[spawn]`: how many instances run at once, when the budget guard steps in, and the
/// machine budget a launch must fit.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpawnSection {
    /// Concurrent instances, at least 1. Default: 1.
    pub slots: u32,
    /// Budget percentages at which the guard tightens, ascending. Default: 70, 85, 95.
    pub guard: Vec<u8>,
    /// The machine budget, `[spawn] budget = <units>`, a positive integer read only from the
    /// zaf home's `config.toml`: a project file that sets it fails the load. Unset means no
    /// machine cap.
    pub budget: Option<NonZeroU32>,
    /// The reserve an E leaves of the budget, `[spawn] reserve = <units>`, read only from the
    /// zaf home's `config.toml` like `budget`: a project file that sets it fails the load, and
    /// so does a reserve at or above the budget. An E costs the budget minus the reserve.
    /// Default: 6.
    pub reserve: u32,
    /// The minutes between the ticks of `zaf spawn --watch`, `[spawn] tick_minutes = <n>`, a
    /// positive integer; 0 fails the load. Read from any project manifest layer, since it paces
    /// one project's ticks and holds no machine resource (#421 ruling 25, the ruling on #428).
    /// Default: 5.
    pub tick_minutes: u32,
    /// `[spawn.sizes]`: the units each size costs, over the defaults XS 1, S 2, M 4, L 8 and
    /// XL 16.
    pub sizes: SizesSection,
}

/// The minutes between `zaf spawn --watch` ticks when `[spawn] tick_minutes` is unset.
pub const DEFAULT_TICK_MINUTES: u32 = 5;

impl Default for SpawnSection {
    fn default() -> Self {
        Self {
            slots: 1,
            guard: vec![70, 85, 95],
            budget: None,
            reserve: DEFAULT_RESERVE,
            tick_minutes: DEFAULT_TICK_MINUTES,
            sizes: SizesSection::default(),
        }
    }
}

impl SpawnSection {
    /// The machine budget, its reserve and the size table these settings make.
    #[must_use]
    pub fn budget(&self) -> Budget {
        Budget {
            units: self.budget.map(NonZeroU32::get),
            reserve: self.reserve,
            sizes: self.sizes.table(),
        }
    }
}

/// `[spawn.sizes]`: the units a size costs, each a positive integer; a size left out keeps
/// its default. The keys are XS, S, M, L and XL; any other key, `E` among them, fails the
/// load, since an E costs the budget minus the reserve.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SizesSection {
    /// The cost of an XS. Default: 1.
    #[serde(rename = "XS")]
    pub xs: Option<NonZeroU32>,
    /// The cost of an S. Default: 2.
    #[serde(rename = "S")]
    pub s: Option<NonZeroU32>,
    /// The cost of an M. Default: 4.
    #[serde(rename = "M")]
    pub m: Option<NonZeroU32>,
    /// The cost of an L. Default: 8.
    #[serde(rename = "L")]
    pub l: Option<NonZeroU32>,
    /// The cost of an XL. Default: 16.
    #[serde(rename = "XL")]
    pub xl: Option<NonZeroU32>,
}

impl SizesSection {
    /// The size table: the defaults with each size set here laid over them.
    #[must_use]
    pub fn table(&self) -> SizeTable {
        [
            (TaskSize::XS, self.xs),
            (TaskSize::S, self.s),
            (TaskSize::M, self.m),
            (TaskSize::L, self.l),
            (TaskSize::XL, self.xl),
        ]
        .into_iter()
        .fold(SizeTable::default(), |table, (size, units)| match units {
            Some(units) => table.with(size, units.get()),
            None => table,
        })
    }
}

/// The kind an old `[isolation]` section names (release 0.6.1, D1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, strum::Display)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum IsolationKind {
    /// What zaf already does; the section changes nothing, and doctor says it can go.
    #[default]
    Process,
    /// Refused at load: containers are the `[container]` section.
    Container,
}

/// `[isolation]`, kept only so a manifest that sets it still loads (release 0.6.1, D1): nothing
/// acts on it. `kind = "process"` loads and doctor warns that it can be removed;
/// `kind = "container"` refuses the manifest, naming `[container]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct IsolationSection {
    /// The kind; default `process`.
    pub kind: IsolationKind,
    /// The image an old `container` kind named; read only so such a section is refused for its
    /// kind, not for an unknown key.
    pub image: Option<String>,
}

/// The team's checkout an isolated project was made from (`[isolated] source`): the store
/// fetches the base from it and delivers into it (0.6.1 D2). The manifest refuses one that is
/// not an absolute path to a git checkout.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Deserialize)]
#[serde(transparent)]
pub struct CheckoutPath(PathBuf);

impl CheckoutPath {
    /// The checkout at `path`.
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    /// The checkout's folder.
    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

text_newtype! {
    /// A ref of the team's checkout, such as `origin/main` or `main` (`[isolated] base`).
    RefName
}

/// The default of `[isolated] branch`: the branch the delivery makes in the checkout.
pub const DEFAULT_ISOLATED_BRANCH: &str = "feature/{version}";

/// The default of `[release] folder` in isolated mode: inside the excluded `.zaf/`, so the
/// papers stay in zaf's place and are never committed (0.6.1 D3).
pub const ISOLATED_RELEASE_FOLDER: &str = ".zaf/releases/{version}";

/// `[isolated]`: zaf works in its own place, made from the team's checkout, and delivers one
/// branch back to it (0.6.1 D1, D2, D7). An unknown key, a `source` that is not an absolute
/// path to a git checkout, an empty `base` or `branch`, or a `carry` path that leaves the
/// repository refuses the manifest at load, naming the key (O2).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IsolatedSection {
    /// The team's checkout.
    pub source: CheckoutPath,
    /// The checkout's ref the base is fetched from; `None` when the key is absent, and the
    /// `store-sync` action then picks the checkout's `origin/main`, else `main` (ruling #1644).
    #[serde(default)]
    pub base: Option<RefName>,
    /// The branch the delivery makes in the checkout; may hold `{version}`. Default:
    /// `feature/{version}`.
    #[serde(default = "default_isolated_branch")]
    pub branch: BranchPattern,
    /// zaf's files the delivery may carry all the same, as paths in the repository. Default:
    /// none.
    #[serde(default)]
    pub carry: Vec<RepoPath>,
}

fn default_isolated_branch() -> BranchPattern {
    BranchPattern::from(DEFAULT_ISOLATED_BRANCH)
}

/// `[pack]`: where the pack a profile carries comes from: a local checkout or a release tag.
///
/// Exactly one key: `path` (the pack's folder, relative to the project root) or `tag`
/// (a release installed from the marketplace). Absent means the profiles carry no pack.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PackSection {
    /// The pack's folder, relative to the project root.
    pub path: Option<PathBuf>,
    /// The release tag installed from the marketplace.
    pub tag: Option<String>,
}

impl PackSection {
    /// The pack's folder on disk for a project rooted at `root`, when `path` is given.
    pub fn dir(&self, root: &Path) -> Option<PathBuf> {
        self.path.as_ref().map(|path| root.join(path))
    }
}

/// `[forbidden]`: commands no profile may run. Default: none.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ForbiddenSection {
    /// The commands.
    pub commands: Vec<CommandLine>,
}

/// `[profiles]`: what every generated profile carries beyond zaf's own rules (0.6.1 D11).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProfilesSection {
    /// The Engineer's own deny rules, appended after zaf's to every profile's deny list.
    /// Default: none.
    pub deny: Vec<PermissionRule>,
    /// Whose HOME an instance runs with (0.6.1 D12): the user's, the default, or its profile's
    /// own under the state folder. Any other value is refused at load.
    pub home: HomeKind,
    /// The paths under the user's home an own HOME links to, such as `.cargo` and `.rustup`.
    /// Read only when `home` is `"own"`. Default: none.
    pub home_links: Vec<HomeLink>,
}

/// `[profiles] home`: the HOME an instance runs with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, strum::Display)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub enum HomeKind {
    /// The user's own HOME, as zaf was started with.
    #[default]
    User,
    /// The profile's own HOME under the state folder: a `.gitconfig` with the user's name and
    /// email only and a link for each `home_links` path, so the user's `~/.claude/CLAUDE.md` and
    /// git credential helper are out of reach.
    Own,
}

/// The paths an own HOME never links: what it hides (`.claude`) or writes itself (`.gitconfig`).
const UNLINKABLE: [&str; 2] = [".claude", ".gitconfig"];

/// One `[profiles] home_links` entry: a path relative to the user's home, with no `..`, that is
/// neither `.claude` nor `.gitconfig` nor under them. Anything else is refused when the manifest
/// loads, so a link never reaches outside the user's home or brings back what an own HOME hides.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, derive_more::Display)]
#[serde(try_from = "String")]
#[display("{}", _0.display())]
pub struct HomeLink(PathBuf);

impl HomeLink {
    /// The path, relative to a home.
    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

impl TryFrom<String> for HomeLink {
    type Error = String;

    /// Takes `.cargo` and `.local/bin`; refuses an empty path, an absolute one, one with `..`
    /// and one that is or lies under `.claude` or `.gitconfig`.
    fn try_from(text: String) -> Result<Self, Self::Error> {
        let refuse = |why: &str| {
            Err(format!(
                "`[profiles] home_links` entry `{text}` {why}; a link is a path under the user's \
                 home, such as `.cargo`"
            ))
        };
        let path = PathBuf::from(&text);
        let mut parts = path.components();
        let first = match parts.next() {
            Some(std::path::Component::Normal(first)) => first,
            Some(std::path::Component::CurDir) | None => return refuse("names no path"),
            Some(_) => return refuse("is not relative to the home"),
        };
        if !parts.all(|part| matches!(part, std::path::Component::Normal(_))) {
            return refuse("leaves the home");
        }
        if UNLINKABLE
            .iter()
            .any(|hidden| first == std::ffi::OsStr::new(hidden))
        {
            return refuse("is what an own home hides or writes itself");
        }
        Ok(Self(path))
    }
}

/// One Claude Code permission rule, as `Tool` or `Tool(specifier)`: a tool name of letters,
/// digits, `_`, `-` and `*` that starts with a letter, then at most one bracketed, non-empty
/// specifier that closes the rule. Anything else is refused when the manifest loads, so a rule
/// Claude Code would not read never reaches a profile as a deny it silently ignores.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, derive_more::Display)]
#[serde(try_from = "String")]
pub struct PermissionRule(String);

impl PermissionRule {
    /// The rule, as a profile's settings write it.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PermissionRule {
    type Error = String;

    /// Takes `Bash(curl *)`, `WebFetch` and `mcp__github__*`; refuses an empty rule, one with
    /// space round it, a tool name with any other character, and a specifier that is empty, does
    /// not close the rule or is not opened.
    fn try_from(text: String) -> Result<Self, Self::Error> {
        let refuse = |why: &str| {
            Err(format!(
                "`[profiles] deny` entry `{text}` {why}; a rule is `Tool` or `Tool(specifier)`, \
                 such as `Bash(curl *)`"
            ))
        };
        if text.trim() != text {
            return refuse("has space round it");
        }
        let (tool, specifier) = match text.split_once('(') {
            Some((tool, rest)) => match rest.strip_suffix(')') {
                Some(inner) => (tool, Some(inner)),
                None => return refuse("does not close its `(` at its end"),
            },
            None => (text.as_str(), None),
        };
        if !tool.starts_with(|first: char| first.is_ascii_alphabetic()) {
            return refuse("does not start with a tool name");
        }
        if !tool
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'*'))
        {
            return refuse("names no tool Claude Code knows the shape of");
        }
        match specifier {
            Some(inner) if inner.trim().is_empty() => refuse("has an empty specifier"),
            None if text.contains(')') => refuse("closes a `(` it never opened"),
            _ => Ok(Self(text)),
        }
    }
}

/// The placeholder in an `[env]` value for the absolute project root.
const ROOT_PLACEHOLDER: &str = "{root}";

/// The placeholder in an `[env]` value for the release's number.
const VERSION_PLACEHOLDER: &str = "{version}";

/// The placeholder in an `[env]` value for the release's key.
const RELEASE_PLACEHOLDER: &str = "{release}";

/// What of a release fills `[env]`: its number and its key, each when there is one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EnvRelease<'a> {
    number: Option<&'a str>,
    key: Option<&'a str>,
}

impl<'a> EnvRelease<'a> {
    /// The release stored under `key`, numbered `number` once given.
    pub fn new(number: Option<&'a str>, key: &'a str) -> Self {
        Self {
            number,
            key: Some(key),
        }
    }

    /// The release a run knows by its version alone, which is its number and its key, as for
    /// one numbered before labels. A blank version names none.
    pub fn of_version(version: Option<&'a str>) -> Self {
        let version = version.filter(|version| !version.is_empty());
        Self {
            number: version,
            key: version,
        }
    }
}

impl<'a> From<&'a Release> for EnvRelease<'a> {
    fn from(release: &'a Release) -> Self {
        Self {
            number: release.number.as_ref().map(ReleaseNumber::as_str),
            key: Some(release.key.as_ref()),
        }
    }
}

/// The prefix of the variables zaf sets itself; no `[env]` key may start with it.
const RESERVED_PREFIX: &str = "ZAF_";

/// The variable that points a Claude process at its profile's home; zaf sets it for each
/// profile, so no `[env]` key may be it.
const PROFILE_HOME_VAR: &str = "CLAUDE_CONFIG_DIR";

/// `[env]`: variables every child zaf starts gets, as `NAME = "value"` pairs.
///
/// A value may use `{root}` for the absolute project root, `{version}` for the release's
/// number and `{release}` for its key. No namemay start with `ZAF_` (whatever its case): those are zaf's own, and a
/// manifest setting `ZAF_INSTANCE` would dodge the modes. `CLAUDE_CONFIG_DIR` is refused too:
/// zaf sets it for each profile, and a manifest pointing it elsewhere would take an instance
/// out of its profile's denies. The check runs when the manifest
/// loads, so a bad table never reaches a child. Default: no variables.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(try_from = "BTreeMap<String, toml::Value>")]
pub struct EnvSection {
    vars: BTreeMap<String, String>,
}

impl TryFrom<BTreeMap<String, toml::Value>> for EnvSection {
    type Error = String;

    fn try_from(table: BTreeMap<String, toml::Value>) -> Result<Self, Self::Error> {
        let mut vars = BTreeMap::new();
        for (name, value) in table {
            check_env_name(&name)?;
            let toml::Value::String(text) = value else {
                return Err(format!(
                    "[env] `{name}` must be a string, got {}",
                    value.type_str()
                ));
            };
            if text.contains('\0') {
                return Err(format!("[env] `{name}` must not hold a NUL character"));
            }
            vars.insert(name, text);
        }
        Ok(Self { vars })
    }
}

impl EnvSection {
    /// The variables as written, placeholders unresolved, by name.
    pub fn vars(&self) -> &BTreeMap<String, String> {
        &self.vars
    }

    /// Whether the table sets nothing.
    pub fn is_empty(&self) -> bool {
        self.vars.is_empty()
    }

    /// The variables with `{root}`, `{version}` and `{release}` filled in, by name.
    ///
    /// `root` is the absolute project root. A value that names `{version}` when the release has
    /// no number, or `{release}` when there is no release, is left out: its variable is not set.
    /// Any other text, braces included, is kept as written.
    pub fn resolve(&self, root: &Path, release: EnvRelease<'_>) -> BTreeMap<String, String> {
        let root = root.to_string_lossy();
        let patterns = [
            (ROOT_PLACEHOLDER, Some(root.as_ref())),
            (VERSION_PLACEHOLDER, release.number),
            (RELEASE_PLACEHOLDER, release.key),
        ];
        self.vars
            .iter()
            .filter_map(|(name, value)| Some((name.clone(), fill_patterns(value, &patterns)?)))
            .collect()
    }
}

/// `value` with each placeholder of `patterns` filled, once; none when it names one that has
/// nothing to fill it.
fn fill_patterns(value: &str, patterns: &[(&str, Option<&str>)]) -> Option<String> {
    let mut text = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('{') {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        let found = patterns
            .iter()
            .find_map(|(placeholder, filler)| Some((rest.strip_prefix(placeholder)?, filler)));
        if let Some((after, filler)) = found {
            text.push_str((*filler)?);
            rest = after;
        } else {
            text.push('{');
            rest = &rest[1..];
        }
    }
    text.push_str(rest);
    Some(text)
}

/// Refuses a name a child process cannot carry or zaf reserves.
fn check_env_name(name: &str) -> Result<(), String> {
    check_variable_name("[env]", name)?;
    check_settable_name("[env]", name)
}

/// Refuses a name a child process cannot carry; `place` names where it was written.
fn check_variable_name(place: &str, name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let starts_well = chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_');
    if !starts_well || !chars.all(|rest| rest.is_ascii_alphanumeric() || rest == '_') {
        return Err(format!(
            "{place} `{name}` is not a variable name: use letters, digits and `_`, not starting with a digit"
        ));
    }
    Ok(())
}

/// Refuses a name zaf sets itself, so no manifest may set it; `place` names where it was written.
fn check_settable_name(place: &str, name: &str) -> Result<(), String> {
    if name.to_ascii_uppercase().starts_with(RESERVED_PREFIX) {
        return Err(format!(
            "{place} `{name}` starts with `{RESERVED_PREFIX}`: those variables are zaf's own and no manifest sets them"
        ));
    }
    if name.eq_ignore_ascii_case(PROFILE_HOME_VAR) {
        return Err(format!(
            "{place} `{name}` is not allowed: zaf sets it for each profile, and no manifest may point an instance away from its profile's denies"
        ));
    }
    Ok(())
}

/// `[environment]`: one table for each kind of process zaf starts, which shapes the environment
/// it gets (release 0.6.1, D12). A key or a table other than these three fails the load.
///
/// The rule that reads them, and the fixed removal of every `token_env` name from the gate and
/// the instances, is `crate::app::environment::environment_for`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EnvironmentSection {
    /// `[environment.gate]`: the gate, its levels and named tests, and the local CI's runs.
    pub gate: EnvironmentTable,
    /// `[environment.actions]`: an action's body.
    pub actions: EnvironmentTable,
    /// `[environment.instances]`: a model launch.
    pub instances: EnvironmentTable,
}

/// One `[environment.<consumer>]` table. Default: today's environment, as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EnvironmentTable {
    /// Start from an empty environment, but for `keep` and `[env]`'s names. Default: `false`.
    pub clean: bool,
    /// What passes through when `clean`.
    pub keep: Vec<EnvVarName>,
    /// What is removed.
    pub unset: Vec<EnvVarName>,
    /// What is set, `NAME = "value"`, after `unset`; no `ZAF_` name nor `CLAUDE_CONFIG_DIR`.
    pub set: EnvironmentSet,
}

/// The `set` of an `[environment.<consumer>]` table: names checked as `[env]`'s are, values
/// plain strings without a NUL character.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(try_from = "BTreeMap<String, toml::Value>")]
pub struct EnvironmentSet {
    vars: BTreeMap<String, String>,
}

impl TryFrom<BTreeMap<String, toml::Value>> for EnvironmentSet {
    type Error = String;

    fn try_from(table: BTreeMap<String, toml::Value>) -> Result<Self, Self::Error> {
        const PLACE: &str = "[environment] set";
        let mut vars = BTreeMap::new();
        for (name, value) in table {
            check_variable_name(PLACE, &name)?;
            check_settable_name(PLACE, &name)?;
            let toml::Value::String(text) = value else {
                return Err(format!(
                    "{PLACE} `{name}` must be a string, got {}",
                    value.type_str()
                ));
            };
            if text.contains('\0') {
                return Err(format!("{PLACE} `{name}` must not hold a NUL character"));
            }
            vars.insert(name, text);
        }
        Ok(Self { vars })
    }
}

impl EnvironmentSet {
    /// The variables, by name.
    pub fn vars(&self) -> &BTreeMap<String, String> {
        &self.vars
    }
}

text_newtype! {
    /// The name of a `[strategies]` entry: `build`.
    StrategyName
}

/// What a task type's `[phases]` entry holds (release 0.6.3, D60): the name of a strategy, or an
/// ordered list of action names, as before.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(untagged)]
pub enum TypePhases {
    /// `Task = "build"`.
    Strategy(StrategyName),
    /// `Task = ["implement", "ci", "merge"]`.
    List(Vec<ActionName>),
}

/// `[versions."<v>"]`: what a release changes for its tasks (release 0.6.3, D60).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionSection {
    /// `[versions."<v>".phases]`: a type's phases for the tasks of this version, which win over
    /// `[phases]`.
    #[serde(default)]
    pub phases: BTreeMap<String, TypePhases>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vcs_kind_git_parses() {
        let section: VcsSection = toml::from_str("kind = \"git\"").expect("parses");
        assert_eq!(section.kind, VcsKind::Git);
        assert_eq!(section.kind.to_string(), "git");
    }

    #[test]
    fn vcs_keys_default_to_the_kind_and_three_tries_thirty_seconds_apart() {
        let section: VcsSection = toml::from_str("kind = \"git\"").expect("parses");
        assert_eq!(section.program().as_str(), "git");
        assert_eq!(section.retries(), DEFAULT_VCS_RETRIES);
        assert_eq!(section.retries(), 3);
        assert_eq!(section.retry_wait_seconds(), 30);
        let set: VcsSection = toml::from_str(
            "kind = \"jj\"\nprogram = \"/opt/jj/bin/jj\"\nretries = 5\nretry_wait_seconds = 0",
        )
        .expect("parses");
        assert_eq!(set.program().as_str(), "/opt/jj/bin/jj");
        assert_eq!(set.retries(), 5);
        assert_eq!(set.retry_wait_seconds(), 0);
    }

    #[test]
    fn vcs_retries_refuse_a_negative_or_non_number_value() {
        for bad in [
            "retries = -1",
            "retries = \"three\"",
            "retries = 2.5",
            "retry_wait_seconds = -30",
            "retry_wait_seconds = \"soon\"",
        ] {
            let text = format!("kind = \"git\"\n{bad}");
            assert!(toml::from_str::<VcsSection>(&text).is_err(), "{bad}");
        }
        assert!(toml::from_str::<VcsSection>("retries = 5").is_err());
    }

    #[test]
    fn vcs_kind_stays_required() {
        assert!(toml::from_str::<VcsSection>("").is_err());
        let unknown = toml::from_str::<VcsSection>("kind = \"tarball\"").expect_err("refused");
        assert!(unknown.to_string().contains("tarball"), "{unknown}");
    }
}
