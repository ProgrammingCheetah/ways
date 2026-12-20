//! `zaf doctor`: verify the tools the manifest requires and the folders it names.
//!
//! The manifest itself is validated when it loads, so a report exists only for a
//! manifest that already parsed. Tools are asked for `<tool> --version` through
//! [`Commands`], which tests fake and the command line backs with real processes.
//! Each generated profile is asked whether it carries a login, by `claude auth status`
//! run with `CLAUDE_CONFIG_DIR` set to it; a missing login is reported with its fix,
//! never fixed, and does not fail the doctor. Its line also says what its `.credentials.json`
//! is: shared with the Claude home, or a copy that goes stale; the token is never printed.
//! Each profile that carries the pack reports the version [`profile::installed_version`] reads from
//! its `plugins/installed_plugins.json` (the reader `zaf profile init` uses), or that the pack is missing; a missing pack, or a version other than the source
//! pack's `plugin.json` declares, fails the report, and `zaf profile init` installs or updates it. Every action either tier provides is
//! reported with its validity and its mode; an invalid file fails the report (see [`ActionCheck`]).
//! Every action name the project needs is reported with the tier that provides it; a needed name
//! with no provider fails the report (see [`NeededCheck`]). Every action a `[phases]` list names is
//! reported too; one with no provider, no `kind` or no `ends` fails the report (see
//! [`PhaseCheck`]). A board or a forge reached over an API rather than a required tool (a
//! Forgejo board or forge) is asked whether its instance answers and its token reads and writes
//! the repository; a failed answer fails the report (see [`BackendCheck`]). A forge beside a
//! board on the same instance, repository and token asks only what the board's checks did not.
//! `gh` is GitHub's tool: when neither the board nor the forge is on GitHub, a `gh` the manifest
//! requires but the machine lacks is reported as not needed, and does not fail the report.
//! The hub service is reported too, installed or not, running or not, and on which port (see
//! [`HubCheck`]); it is informational and never fails the report. So is the MCP line: whether the
//! Engineer's own Claude holds zaf's MCP server at user scope, asked as `claude mcp get zaf` (see
//! [`McpCheck`]). Each generated profile is asked the same of its own Claude and its `settings.json`
//! is read for the MCP rules and keys; a part missing or wrong fails the report (see
//! [`ProfileMcpCheck`]). Its settings are read again for the hardened rules (0.6.1 D11): each deny
//! rule of the profile module's list it lacks, and each `Bash(<word> *)` allow rule it still
//! holds, is a line of its own that fails the report (see [`ProfileGap`]). A manifest that still
//! sets `[isolation]` gets a warning that it does nothing, which never fails the report, and an
//! isolated project with no `[state] home` a warning that the machine's own actions serve it
//! (0.6.1 D8), which never fails it either. A project's own `.zaf/roles/*.md` that tells a model to
//! type `zaf` in Bash gets a note, informational too (see [`RoleOverrideNote`]). A manifest with
//! no `[design]` section gets a warning that names what the section is for; it never fails the
//! report (D24). A manifest with `[container]` gets a line each for the runtime, its rootless
//! mode, the image, and `claude` and `zaf` inside it, read through the container probe (see
//! [`ContainerCheck`]); without it, none. With it, no saved login of zaf's own fails the report
//! too. A `[vcs] kind = "git"` project or a
//! `[forge] kind = "local"` gets one `git version` line against [`GIT_FLOOR`]; below it fails the
//! report, and for a local forge the line names `git merge-tree --write-tree` (see
//! [`GitVersionCheck`]). A `[board] kind = "local"` board asks no token and no network: it gets a
//! line for its folder, which must be makeable and writable, and without `[container]` a warning
//! that its trust is advisory (see [`LocalBoardCheck`]). The pack's actions are checked against
//! the project's zaf home, `[state] home` when set, each missing one named (see
//! [`HomeActionsCheck`]). zaf's own login gets a line with the day it ends, a warning from a month
//! before that day, and a warning when there is none; it never fails the report (see
//! [`ZafLoginCheck`]). One more line says whether planning sessions run locked, asked of the
//! box port; it never fails the report (see [`SessionLockCheck`]).

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::app::actions::ACTIONS_DIR;
use crate::app::profile::{self, CONFIG_DIR_VAR, CREDENTIALS_FILE};
use crate::domain::screen::{Line, Meaning};
use crate::manifest::{
    BoardKind, DesignSection, ForgeKind, Manifest, PROJECT_DIR, Requirement, ToolName, VcsKind,
    declares_section, files_read, project_dir,
};
use crate::ports::{AccessCheck, Board, Forge};

pub(crate) use paint::plain;
use paint::{bold, piece, with_commands};

mod actions;
pub mod container;
pub mod fake;
mod home_actions;
pub mod hub;
pub mod local_board;
mod mcp;
mod needed;
mod old_guard_file;
mod older_actions;
mod overrides;
mod paint;
mod phases;
mod profile_gaps;
mod profile_mcp;
mod release_files;
mod release_told;
mod repository;
mod session_lock;
mod zaf_login;

pub use actions::ActionCheck;
pub use container::ContainerCheck;
pub use home_actions::{HomeActionsCheck, check as home_actions_check};
pub use hub::HubCheck;
pub use local_board::LocalBoardCheck;
pub use mcp::McpCheck;
pub use needed::NeededCheck;
pub use old_guard_file::OldGuardFile;
pub use older_actions::{OlderAction, check as older_actions_check};
pub use overrides::{RoleOverrideNote, bash_zaf_lines};
pub use phases::PhaseCheck;
pub use profile_gaps::{GapKind, ProfileGap};
pub use profile_mcp::ProfileMcpCheck;
pub use release_files::UnreadReleaseFile;
pub use release_told::ReleaseUntold;
pub use repository::{GIT_FLOOR, GitVersionCheck, RepositoryCheck};
pub use session_lock::SessionLockCheck;
pub use zaf_login::ZafLoginCheck;

/// Where a credentials file holds its access token's expiry, in milliseconds since the epoch.
const EXPIRES_AT: &str = "/claudeAiOauth/expiresAt";
/// A plugin's own manifest, under its source folder.
const PLUGIN_FILE: &str = ".claude-plugin/plugin.json";
/// What an installed pack that records no version is reported as.
const UNKNOWN_VERSION: &str = profile::UNKNOWN_VERSION;
/// GitHub's command-line tool, which only a board or a forge on GitHub needs.
const GITHUB_TOOL: &str = "gh";

/// What a finished command wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// Standard output and standard error, as captured.
    pub text: String,
    /// Whether the command exited with success.
    pub success: bool,
}

/// Runs a program to completion; the tiny seam that keeps the checks testable.
pub trait Commands {
    /// Runs `program` with `args`; an error means it could not be started (not installed).
    fn run(&self, program: &str, args: &[&str]) -> io::Result<CommandOutput>;
}

/// How one required tool stands.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ToolStatus {
    /// Installed and satisfying its requirement.
    Ok {
        /// The installed version.
        found: String,
    },
    /// Could not be started.
    Missing,
    /// Installed, but its version does not satisfy the requirement.
    TooOld {
        /// The installed version.
        found: String,
        /// The requirement as written in the manifest.
        wanted: String,
    },
    /// Installed, but its `--version` output holds no semantic version.
    Unknown,
    /// Not as the requirement asks, but not needed: `gh` when neither the board nor the forge is
    /// on GitHub. It passes.
    NotNeeded {
        /// What was found instead, as its status prints: `missing`, `too old …`.
        found: String,
    },
}

impl ToolStatus {
    /// Whether the tool counts as present and right, or as not needed.
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok { .. } | Self::NotNeeded { .. })
    }

    /// What the status means on a screen: `ok` done, a not-needed tool an aside, the rest failed.
    fn meaning(&self) -> Meaning {
        match self {
            Self::Ok { .. } => Meaning::Done,
            Self::NotNeeded { .. } => Meaning::Dim,
            Self::Missing | Self::TooOld { .. } | Self::Unknown => Meaning::Failed,
        }
    }
}

impl ToolCheck {
    /// `<tool>: <status>`, as pieces: the tool a noun, the status by its meaning.
    pub fn painted(&self) -> Line {
        vec![
            piece(Meaning::Noun, &self.tool),
            bold(": "),
            piece(self.status.meaning(), self.status.to_string()),
        ]
    }
}

impl fmt::Display for ToolStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ok { .. } => write!(formatter, "ok"),
            Self::Missing => write!(formatter, "missing"),
            Self::TooOld { found, wanted } => write!(formatter, "too old {found} < {wanted}"),
            Self::Unknown => write!(formatter, "unknown (no version in the output)"),
            Self::NotNeeded { found } => write!(
                formatter,
                "{found}, not needed: neither the board nor the forge is on GitHub"
            ),
        }
    }
}

/// One `[requires]` entry, checked.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ToolCheck {
    /// The tool's name.
    pub tool: String,
    /// The requirement as written in the manifest.
    pub wanted: String,
    /// How the tool stands.
    #[serde(flatten)]
    pub status: ToolStatus,
}

/// A folder the manifest names, checked.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PathCheck {
    /// What the folder is for.
    pub what: &'static str,
    /// Where it is, resolved against the project root.
    pub path: PathBuf,
    /// Whether it passes.
    pub ok: bool,
}

/// What a profile's `.credentials.json` is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Credentials {
    /// There is none: the login, if any, comes from elsewhere, such as `[auth] token_env`.
    Absent,
    /// A symlink to the file of the Claude home: the one live token.
    Shared,
    /// A symlink to anything else, which is never called shared.
    Foreign,
    /// A regular file, not past its `expiresAt` as far as it can be read.
    Copy,
    /// A regular file whose access token is past its `expiresAt`.
    Stale,
}

impl Credentials {
    /// The words the profile's line adds; `None` when there is no file to speak of.
    fn words(self) -> Option<&'static str> {
        match self {
            Self::Absent => None,
            Self::Shared => Some("shared"),
            Self::Foreign => Some("links outside the Claude home"),
            Self::Copy => Some("copy"),
            Self::Stale => Some("copy, stale"),
        }
    }
}

/// One thing the board's or the forge's backend was asked, and what it answered (see
/// [`crate::ports::Board::access`] and [`crate::ports::Forge::access`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BackendCheck {
    /// What was asked: `instance`, `token`.
    pub what: String,
    /// Whether it passed.
    pub ok: bool,
    /// What the backend said: `Forgejo 15.0.11 at <url>`, or why it failed.
    pub detail: String,
}

impl BackendCheck {
    /// `<port> <what>: ok (<detail>)`, or `<port> <what> failed: <detail>`, `port` being
    /// `board` or `forge`.
    pub fn line(&self, port: &str) -> String {
        plain(&self.painted(port))
    }

    /// [`BackendCheck::line`] as pieces: `ok` done, a failure red.
    pub fn painted(&self, port: &str) -> Line {
        if self.ok {
            vec![
                bold(format!("{port} {}: ", self.what)),
                piece(Meaning::Done, "ok"),
                bold(format!(" ({})", self.detail)),
            ]
        } else {
            vec![piece(
                Meaning::Failed,
                format!("{port} {} failed: {}", self.what, self.detail),
            )]
        }
    }
}

impl From<AccessCheck> for BackendCheck {
    fn from(check: AccessCheck) -> Self {
        Self {
            what: check.what,
            ok: check.ok,
            detail: check.detail,
        }
    }
}

/// Asks the board whether its backend answers and its credential reads and writes the
/// repository (a board reached through a required tool answers nothing there), then whose zaf
/// comments it trusts ([`trust_check`]).
pub fn board_checks(board: &dyn Board) -> Vec<BackendCheck> {
    let access = board.access().into_iter().map(BackendCheck::from);
    access.chain([trust_check(board)]).collect()
}

/// Asks the board whose zaf comments it trusts (see [`Board::trusted_logins`]): the `trusted
/// logins` check. It fails when the board lists none and cannot read the login its token posts
/// as, which would otherwise fail every read of an epic that carries a signature or a plan
/// record; the board's error names the fix.
fn trust_check(board: &dyn Board) -> BackendCheck {
    let what = "trusted logins".to_owned();
    match board.trusted_logins() {
        Ok(logins) => BackendCheck {
            what,
            ok: true,
            detail: logins
                .iter()
                .map(|login| login.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        },
        Err(error) => BackendCheck {
            what,
            ok: false,
            detail: error.to_string(),
        },
    }
}

/// Asks the forge whether its backend answers and its credential reads the repository and
/// writes its pull requests; a forge reached through a required tool answers nothing.
pub fn forge_checks(forge: &dyn Forge) -> Vec<BackendCheck> {
    forge.access().into_iter().map(BackendCheck::from).collect()
}

/// Whether a profile carries a login, as `claude auth status` inside it says.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LoginCheck {
    /// The profile's name.
    pub profile: String,
    /// Its home, `CLAUDE_CONFIG_DIR` for its runs.
    pub path: PathBuf,
    /// Whether it is logged in; a profile not generated yet is not.
    pub ok: bool,
    /// What its credentials file is.
    pub credentials: Credentials,
}

impl LoginCheck {
    /// `profile <name>: login ok`, or `login missing`, then in brackets what its credentials
    /// file is and the fix as a worksheet line, whichever apply.
    pub fn line(&self) -> String {
        plain(&self.painted())
    }

    /// [`LoginCheck::line`] as pieces: `login ok` done, `login missing` red, the details an aside
    /// with its commands cyan.
    pub fn painted(&self) -> Line {
        let (state, meaning) = if self.ok {
            ("login ok", Meaning::Done)
        } else {
            ("login missing", Meaning::Failed)
        };
        let mut line = vec![
            bold(format!("profile {}: ", self.profile)),
            piece(meaning, state),
        ];
        let details = match (self.credentials.words(), self.fix()) {
            (None, None) => return line,
            (Some(words), None) => words.to_owned(),
            (None, Some(fix)) => format!("fix: {fix}"),
            (Some(words), Some(fix)) => format!("{words}; fix: {fix}"),
        };
        line.push(bold(" ("));
        line.extend(with_commands(Meaning::Dim, &details));
        line.push(bold(")"));
        line
    }

    /// What the Engineer does about this login; `None` when nothing is wrong yet.
    fn fix(&self) -> Option<String> {
        let relink = || {
            format!(
                "remove {} and run `zaf profile init`",
                self.path.join(CREDENTIALS_FILE).display()
            )
        };
        match (self.ok, self.credentials) {
            (true, Credentials::Absent | Credentials::Shared | Credentials::Copy) => None,
            (_, Credentials::Foreign | Credentials::Stale) | (false, Credentials::Copy) => {
                Some(relink())
            }
            (false, Credentials::Shared) => Some("log in to your Claude home".to_owned()),
            (false, Credentials::Absent) => Some(format!(
                "log in to your Claude home and run `zaf profile init`, which links its \
                 {CREDENTIALS_FILE} into {}, \
                 or set [auth] token_env = \"<VAR>\" in .zaf/local.toml and export that token",
                self.path.display()
            )),
        }
    }
}

/// Which pack version a profile has installed, as its `plugins/installed_plugins.json` says,
/// against the version the source pack declares.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PackCheck {
    /// The profile's name.
    pub profile: String,
    /// The pack as `<plugin>@<marketplace>`, when the manifest names one Claude can know.
    pub pack: Option<String>,
    /// The version the profile has installed, when the pack is installed there.
    pub version: Option<String>,
    /// The version the source pack's `.claude-plugin/plugin.json` declares, when it declares one.
    pub source_version: Option<String>,
    /// Whether the pack is installed at the source's version (or the source declares none).
    pub ok: bool,
}

impl PackCheck {
    /// Whether the profile holds a version other than the one the source declares.
    ///
    /// An installed pack that records no version is never stale: there is nothing to compare.
    pub fn stale(&self) -> bool {
        match (&self.version, &self.source_version) {
            (Some(have), Some(wanted)) => have != UNKNOWN_VERSION && have != wanted,
            _ => false,
        }
    }

    /// `profile <name>: pack <pack>@<marketplace> <version> ok`; a stale pack names both versions
    /// and its fix; a missing one says `pack missing` and that `zaf profile init` installs it.
    pub fn line(&self) -> String {
        plain(&self.painted())
    }

    /// [`PackCheck::line`] as pieces: `ok` done, a stale or missing pack red, the fix an aside
    /// with its command cyan.
    pub fn painted(&self) -> Line {
        let head = bold(format!("profile {}: ", self.profile));
        match (&self.pack, &self.version) {
            (Some(pack), Some(have)) if self.stale() => vec![
                head,
                bold("pack "),
                piece(Meaning::Noun, pack),
                bold(" "),
                piece(Meaning::Noun, have),
                piece(Meaning::Failed, " is stale"),
                bold(format!(
                    ": the source pack is {} ",
                    self.source_version.as_deref().unwrap_or(UNKNOWN_VERSION)
                )),
                piece(Meaning::Dim, "(fix: "),
                piece(Meaning::Verb, "zaf profile init"),
                piece(Meaning::Dim, " updates it)"),
            ],
            (Some(pack), Some(version)) => vec![
                head,
                bold("pack "),
                piece(Meaning::Noun, pack),
                bold(" "),
                piece(Meaning::Noun, version),
                bold(" "),
                piece(Meaning::Done, "ok"),
            ],
            // `zaf profile init` installs only a pack the marketplace file names; without one it
            // changes nothing, so the fix is the file's first (#2848).
            (None, _) => vec![
                head,
                piece(Meaning::Failed, "pack missing"),
                piece(
                    Meaning::Dim,
                    " (fix: name the pack in .claude-plugin/marketplace.json, then ",
                ),
                piece(Meaning::Verb, "zaf profile init"),
                piece(Meaning::Dim, " installs it)"),
            ],
            _ => vec![
                head,
                piece(Meaning::Failed, "pack missing"),
                piece(Meaning::Dim, " (fix: "),
                piece(Meaning::Verb, "zaf profile init"),
                piece(Meaning::Dim, " installs it)"),
            ],
        }
    }
}

/// Everything `doctor` found.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Report {
    /// One entry per `[requires]` tool, in name order.
    pub tools: Vec<ToolCheck>,
    /// The design folder, when the design kind is not `none`.
    pub design: Option<PathCheck>,
    /// The design index file, when the design kind is not `none`.
    pub design_index: Option<PathCheck>,
    /// The workspaces folder, which must be creatable.
    pub workspaces: PathCheck,
    /// The project's own actions folder, `<root>/.zaf/actions`; `zaf setup` makes it.
    pub actions_dir: PathCheck,
    /// One entry per generated profile; informational, it never fails the report.
    pub logins: Vec<LoginCheck>,
    /// zaf's own login and when it ends; filled by the caller, which holds the composition.
    /// Informational, it never fails the report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zaf_login: Option<ZafLoginCheck>,
    /// Whether planning sessions run locked (0.6.5 D41); filled by the caller, which holds the
    /// box port. Informational, it never fails the report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_lock: Option<SessionLockCheck>,
    /// Whether the Engineer's own Claude holds zaf's MCP server at user scope; informational,
    /// it never fails the report.
    pub mcp: McpCheck,
    /// One entry per generated profile whose home exists: zaf's MCP server and the settings that
    /// go with it; a missing or wrong part fails the report.
    pub profile_mcp: Vec<ProfileMcpCheck>,
    /// One entry per hardened rule a written profile lacks and per `Bash(<word> *)` allow rule it
    /// still holds (0.6.1 D11); any fails the report.
    pub profile_gaps: Vec<ProfileGap>,
    /// Whether the manifest still sets `[isolation]` (`kind = "process"`, the only kind that
    /// loads), which does nothing (release 0.6.1, D1); a warning, it never fails the report.
    pub isolation: bool,
    /// Whether the manifest sets `[isolated]` with no `[state] home` (0.6.1 D8), so the machine's
    /// own actions serve it and one such as `bug-report` could file a work project's details on
    /// the Engineer's own board; a warning, it never fails the report.
    pub isolated_without_home: bool,
    /// One entry per project role override that tells a model to type `zaf` in Bash;
    /// informational, it never fails the report.
    pub role_overrides: Vec<RoleOverrideNote>,
    /// One entry per generated profile that carries the pack, when the manifest has a `[pack]`;
    /// a stale or a missing pack fails the report.
    pub packs: Vec<PackCheck>,
    /// One entry per generated profile older than the manifest or zaf, or with no stamp;
    /// any fails the report, as `zaf spawn` refuses it.
    pub stale: Vec<profile::StaleProfile>,
    /// One entry per action either tier provides, in name order; an invalid one fails the report.
    pub actions: Vec<ActionCheck>,
    /// Why the actions folders could not be read, when they could not; it fails the report.
    pub actions_error: Option<String>,
    /// One entry per action name the project needs, in name order, with the tier that provides it;
    /// a name with no provider fails the report.
    pub needed: Vec<NeededCheck>,
    /// One entry per action of a `[phases]` list, in task type and list order; one that no tier
    /// provides, or that has no `kind` or no `ends`, fails the report.
    pub phases: Vec<PhaseCheck>,
    /// The folder against the repository kind `[vcs]` names; none without a `[vcs]`. A failure
    /// fails the report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<RepositoryCheck>,
    /// `git --version` against the floor, for a `[vcs] kind = "git"` project or a
    /// `[forge] kind = "local"`; a failure fails the report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_version: Option<GitVersionCheck>,
    /// The manifest files the load read, highest layer first; informational. Printed as
    /// `manifest: <files>`.
    pub manifest: Vec<PathBuf>,
    /// The other `.toml` files directly inside the project's `.zaf/` folder, which nothing
    /// reads; a warning, it never fails the report.
    pub unread: Vec<PathBuf>,
    /// Whether no manifest file declares a `[design]` section (D24); a warning, it never fails
    /// the report.
    pub no_design_section: bool,
    /// What the board's backend answered, when `zaf doctor` asked it (see [`board_checks`]);
    /// empty for a board reached through a required tool. A failed one fails the report.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub board: Vec<BackendCheck>,
    /// What the forge's backend answered, when `zaf doctor` asked it (see [`forge_checks`]);
    /// empty for a forge reached through a required tool, or none. A failed one fails the
    /// report.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub forge: Vec<BackendCheck>,
    /// Whether the hub service runs (see [`hub::check`]); informational, except a unit that
    /// crash-loops or ended `failed`, which fails the report. Filled by the caller, which holds the process table and the LAN address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hub: Option<HubCheck>,
    /// The container of `[container]`, when the manifest sets it (see [`container::check`]);
    /// none without it, which prints no container line. Filled by the caller, which holds the
    /// probe, the host's OS and zaf's login. A missing runtime or image, a tool that fails inside
    /// the image, a macOS host or no saved login fails the report; a rootful runtime only warns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<ContainerCheck>,
    /// The board on disk's folder and its trust, for `[board] kind = "local"` (see
    /// [`local_board::check`]); none for any other board. Filled by the caller, which knows the
    /// folder. A folder that cannot be made or written fails the report; the advisory trust only
    /// warns.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_board: Option<LocalBoardCheck>,
    /// The pack's actions against the project's zaf home (see [`home_actions_check`]); none
    /// without an installed pack. Filled by the caller, which knows the home. A missing action
    /// fails the report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_actions: Option<HomeActionsCheck>,
    /// The project's actions that shadow a differing pack action of the same name (see
    /// [`older_actions_check`]); filled by the caller. A warning, it never fails the report.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub older_actions: Vec<OlderAction>,
    /// One line per failure of the tick's own preflight ([`crate::app::preflight`]), stale
    /// profiles aside (they are `stale`'s); filled by the caller, which holds the composition.
    /// Any fails the report.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub preflight: Vec<String>,
    /// Guard's settings left in the state folder's old `local.toml`, which guard no longer reads;
    /// it fails the report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_guard_file: Option<OldGuardFile>,
    /// Set when no tag pattern is set and the forge cannot answer for a merged pull request, so
    /// no version's release can be told (D29); a warning, it never fails the report.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_untold: Option<ReleaseUntold>,
    /// One entry per release whose `release.toml` does not read, so it reads as unknown and
    /// nothing of it starts (0.6.6 design D4); any fails the report.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub release_files: Vec<UnreadReleaseFile>,
}

impl Report {
    /// Whether every check passed.
    pub fn passed(&self) -> bool {
        self.tools.iter().all(|check| check.status.is_ok())
            && self.packs.iter().all(|check| check.ok)
            && self.profile_mcp.iter().all(|check| check.ok)
            && self.profile_gaps.is_empty()
            && self.stale.is_empty()
            && self.preflight.is_empty()
            && self.actions.iter().all(|check| check.ok)
            && self.actions_error.is_none()
            && self.needed.iter().all(|check| check.ok)
            && self.phases.iter().all(|check| check.ok)
            && self.design.as_ref().is_none_or(|check| check.ok)
            && self.design_index.as_ref().is_none_or(|check| check.ok)
            && self.hub.as_ref().is_none_or(|check| !check.failed())
            && self.workspaces.ok
            && self.repository.as_ref().is_none_or(|check| check.ok)
            && self.git_version.as_ref().is_none_or(|check| check.ok)
            && self.actions_dir.ok
            && self.board.iter().all(|check| check.ok)
            && self.forge.iter().all(|check| check.ok)
            && self.container.as_ref().is_none_or(ContainerCheck::passed)
            && self.local_board.as_ref().is_none_or(|check| check.ok)
            && self.home_actions.as_ref().is_none_or(HomeActionsCheck::ok)
            && self.old_guard_file.is_none()
            && self.release_files.is_empty()
    }

    /// The tools that are missing, too old or unknown.
    pub fn failing_tools(&self) -> impl Iterator<Item = &ToolCheck> {
        self.tools.iter().filter(|check| !check.status.is_ok())
    }

    /// One line per check, the way the command line prints them without colour.
    pub fn lines(&self) -> Vec<String> {
        self.painted().iter().map(plain).collect()
    }

    /// One line per check as pieces, each with what it means; [`Report::lines`] is these joined.
    /// The lines of a check that fails the report come first, a check's lines together; the rest
    /// follow. Each half keeps the order the checks run in.
    pub fn painted(&self) -> Vec<Line> {
        let (failing, passing): (Vec<Group>, Vec<Group>) =
            self.groups().into_iter().partition(|group| group.failed);
        failing
            .into_iter()
            .chain(passing)
            .flat_map(|group| group.lines)
            .collect()
    }

    /// The lines of each check in the order the checks run: one group per check, so the lines
    /// under a check's head stay with it.
    fn groups(&self) -> Vec<Group> {
        fn each<T>(
            items: impl IntoIterator<Item = T>,
            failed: impl Fn(&T) -> bool,
            line: impl Fn(T) -> Line,
        ) -> Vec<Group> {
            items
                .into_iter()
                .map(|item| Group {
                    failed: failed(&item),
                    lines: vec![line(item)],
                })
                .collect()
        }
        let mut groups = each(&self.tools, |c| !c.status.is_ok(), ToolCheck::painted);
        groups.extend(each(&self.design, |c| !c.ok, PathCheck::painted));
        groups.extend(each(&self.design_index, |c| !c.ok, PathCheck::painted));
        groups.extend(each(&self.board, |c| !c.ok, |check| check.painted("board")));
        groups.extend(
            self.local_board
                .iter()
                .flat_map(LocalBoardCheck::painted)
                .map(|(failed, line)| Group {
                    failed,
                    lines: vec![line],
                }),
        );
        groups.extend(each(&self.forge, |c| !c.ok, |check| check.painted("forge")));
        groups.extend(each(&self.repository, |c| !c.ok, RepositoryCheck::painted));
        groups.extend(each(&self.git_version, |c| !c.ok, GitVersionCheck::painted));
        groups.extend(self.container.iter().flat_map(ContainerCheck::painted).map(
            |(failed, line)| Group {
                failed,
                lines: vec![line],
            },
        ));
        groups.extend(each([&self.actions_dir], |c| !c.ok, PathCheck::painted));
        groups.extend(each(
            &self.home_actions,
            |c| !c.ok(),
            HomeActionsCheck::painted,
        ));
        groups.extend(each(&self.older_actions, |_| false, OlderAction::painted));
        groups.extend(each(&self.old_guard_file, |_| true, OldGuardFile::painted));
        groups.extend(each(
            &self.release_files,
            |_| true,
            UnreadReleaseFile::painted,
        ));
        groups.extend(each(
            &self.release_untold,
            |_| false,
            ReleaseUntold::painted,
        ));
        // Informational: a missing login never fails the report, so it keeps its place.
        groups.extend(each(&self.logins, |_| false, LoginCheck::painted));
        groups.extend(each(&self.zaf_login, |_| false, ZafLoginCheck::painted));
        groups.extend(each(
            &self.session_lock,
            |_| false,
            SessionLockCheck::painted,
        ));
        groups.push(Group::passing(self.mcp.painted()));
        groups.extend(each(&self.packs, |c| !c.ok, PackCheck::painted));
        groups.extend(each(&self.profile_mcp, |c| !c.ok, ProfileMcpCheck::painted));
        groups.extend(each(&self.profile_gaps, |_| true, ProfileGap::painted));
        if self.isolation {
            groups.push(Group::passing(vec![
                bold("[isolation]: "),
                piece(
                    Meaning::Waiting,
                    "does nothing and can be removed from the manifest",
                ),
                piece(Meaning::Dim, " (containers are the [container] section)"),
            ]));
        }
        if self.isolated_without_home {
            groups.push(Group::passing(vec![
                bold("state home: "),
                piece(Meaning::Waiting, "not set (warning)"),
                piece(
                    Meaning::Dim,
                    ": an isolated project should set `[state] home`, so a machine action such \
                     as bug-report cannot file this project's details on the machine's own board",
                ),
            ]));
        }
        groups.extend(each(
            &self.role_overrides,
            |_| false,
            RoleOverrideNote::painted,
        ));
        groups.extend(each(
            profile::stale_line(&self.stale),
            |_| true,
            |stale| with_commands(Meaning::Failed, &stale),
        ));
        groups.extend(each(
            &self.preflight,
            |_| true,
            |line| with_commands(Meaning::Failed, line),
        ));
        groups.extend(self.actions.iter().map(|check| Group {
            failed: !check.ok,
            lines: check.painted(),
        }));
        groups.extend(each(
            &self.actions_error,
            |_| true,
            |error| with_commands(Meaning::Failed, error),
        ));
        groups.extend(self.needed.iter().map(|check| Group {
            failed: !check.ok,
            lines: check.painted(),
        }));
        groups.extend(self.phases.iter().map(|check| Group {
            failed: !check.ok,
            lines: check.painted(),
        }));
        groups.extend(each([&self.workspaces], |c| !c.ok, PathCheck::painted));
        groups.extend(each(&self.hub, |c| c.failed(), HubCheck::painted));
        if self.no_design_section {
            groups.push(Group::passing(no_design_line()));
        }
        if !self.manifest.is_empty() {
            let files: Vec<String> = self
                .manifest
                .iter()
                .map(|file| file.display().to_string())
                .collect();
            groups.push(Group::passing(vec![
                bold("manifest: "),
                piece(Meaning::Noun, files.join(", ")),
            ]));
        }
        for file in &self.unread {
            if let Some(name) = file.file_name() {
                groups.push(Group::passing(vec![
                    bold("unread: "),
                    piece(
                        Meaning::Noun,
                        format!("{PROJECT_DIR}/{}", name.to_string_lossy()),
                    ),
                ]));
            }
        }
        groups
    }
}

/// One check's lines, and whether the check fails the report.
struct Group {
    failed: bool,
    lines: Vec<Line>,
}

impl Group {
    /// A check of one line that never fails the report.
    fn passing(line: Line) -> Self {
        Self {
            failed: false,
            lines: vec![line],
        }
    }
}

/// The warning for a manifest with no `[design]` section: what is missing, then what it is for.
fn no_design_line() -> Line {
    vec![
        bold("design: "),
        piece(Meaning::Waiting, "no [design] section (warning)"),
        piece(
            Meaning::Dim,
            ": it names where the design pages live, which `zaf ask` and `zaf brief` read",
        ),
    ]
}

/// The `.toml` files directly inside `<root>/.zaf/` that no load reads: every one but the
/// project's `config.toml` and `local.toml`, in name order.
fn unread_tomls(root: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(project_dir(root)) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "toml"))
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name != "config.toml" && name != "local.toml")
        })
        .collect();
    files.sort();
    files
}

impl PathCheck {
    /// `<what>: ok (<path>)`, or the failure with the absolute path tried:
    /// `<what> not found: <path>`, and `workspaces dir not creatable: <path>`.
    /// As pieces: `ok` done, a failure red, the path a noun.
    fn painted(&self) -> Line {
        let path = piece(Meaning::Noun, self.path.display().to_string());
        match (self.what, self.ok) {
            (what, true) => vec![
                bold(format!("{what}: ")),
                piece(Meaning::Done, "ok"),
                bold(" ("),
                path,
                bold(")"),
            ],
            ("workspaces dir", false) => vec![
                piece(Meaning::Failed, "workspaces dir not creatable"),
                bold(": "),
                path,
            ],
            (what, false) => vec![
                piece(Meaning::Failed, format!("{what} not found")),
                bold(": "),
                path,
            ],
        }
    }
}

/// The first `major.minor.patch` in the text, ignoring any pre-release or build suffix.
///
/// A tool's own words around it (`gh version 2.40.1 (2024-01-01)`, `claude 2.1.3 (...)`) are skipped.
pub fn first_semver(text: &str) -> Option<semver::Version> {
    let mut previous: Option<char> = None;
    for (index, ch) in text.char_indices() {
        let at_boundary = previous.is_none_or(|before| {
            matches!(before, 'v' | 'V') || !(before.is_ascii_alphanumeric() || before == '.')
        });
        previous = Some(ch);
        if !ch.is_ascii_digit() || !at_boundary {
            continue;
        }
        let rest = &text[index..];
        let end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        if let Ok(version) = semver::Version::parse(rest[..end].trim_end_matches('.')) {
            return Some(version);
        }
    }
    None
}

fn check_tool(commands: &dyn Commands, tool: &ToolName, requirement: &Requirement) -> ToolCheck {
    let status = match commands.run(tool.as_ref(), &["--version"]) {
        Err(_) => ToolStatus::Missing,
        Ok(output) => match first_semver(&output.text) {
            None => ToolStatus::Unknown,
            Some(found) if requirement.is_met_by(&found) => ToolStatus::Ok {
                found: found.to_string(),
            },
            Some(found) => ToolStatus::TooOld {
                found: found.to_string(),
                wanted: requirement.to_string(),
            },
        },
    };
    ToolCheck {
        tool: tool.to_string(),
        wanted: requirement.to_string(),
        status,
    }
}

/// Where the design folder is, as the composition root resolves it; `None` for kind `none`.
///
/// Both ask [`DesignSection::dir`]: a `path` is relative to the project root, and a
/// `git-sibling` without one is `<parent>/<repo name>`.
pub fn design_dir(root: &Path, design: &DesignSection) -> Option<PathBuf> {
    design.dir(root)
}

/// Whether `path` is, or could be made by creating folders under, a writable folder.
fn creatable(path: &Path) -> bool {
    let mut probe = path;
    loop {
        match std::fs::metadata(probe) {
            Ok(meta) => return meta.is_dir() && !meta.permissions().readonly(),
            Err(_) => match probe.parent() {
                Some(parent) => probe = parent,
                None => return false,
            },
        }
    }
}

/// Asks each generated profile under `<root>/.zaf/profiles/` whether it carries a login.
///
/// A profile whose folder is not there yet is missing without asking; one that is
/// there runs `env CLAUDE_CONFIG_DIR=<home> claude auth status`, which exits 0 only
/// when logged in. Each one's credentials file is judged against `claude_home` at `now`.
pub fn logins(
    root: &Path,
    manifest: &Manifest,
    commands: &dyn Commands,
    claude_home: Option<&Path>,
    now: SystemTime,
) -> Vec<LoginCheck> {
    let state_dir = manifest.state.root_in(root);
    profile::generated(manifest)
        .into_iter()
        .map(|name| {
            let path = profile::home(&state_dir, name);
            let ok = path.is_dir() && {
                let setting = format!("{CONFIG_DIR_VAR}={}", path.display());
                commands
                    .run("env", &[&setting, "claude", "auth", "status"])
                    .is_ok_and(|output| output.success)
            };
            let credentials = credentials(&path, claude_home, now);
            LoginCheck {
                profile: name.to_string(),
                path,
                ok,
                credentials,
            }
        })
        .collect()
}

/// What the `.credentials.json` of the profile at `home` is; it looks at the link itself,
/// so a link is never mistaken for the file it leads to.
fn credentials(home: &Path, claude_home: Option<&Path>, now: SystemTime) -> Credentials {
    let file = home.join(CREDENTIALS_FILE);
    let Ok(meta) = fs::symlink_metadata(&file) else {
        return Credentials::Absent;
    };
    if meta.file_type().is_symlink() {
        let shared = claude_home.is_some_and(|home| profile::links_to_claude_home(&file, home));
        return if shared {
            Credentials::Shared
        } else {
            Credentials::Foreign
        };
    }
    if !meta.is_file() {
        return Credentials::Absent;
    }
    if expiry(&file).is_some_and(|expires_at| is_past(expires_at, now)) {
        Credentials::Stale
    } else {
        Credentials::Copy
    }
}

/// The expiry a credentials file holds, in milliseconds since the epoch; `None` when it
/// cannot be read. Nothing else of the file leaves this function.
fn expiry(file: &Path) -> Option<u64> {
    let text = fs::read_to_string(file).ok()?;
    let credentials: serde_json::Value = serde_json::from_str(&text).ok()?;
    credentials.pointer(EXPIRES_AT)?.as_u64()
}

/// Whether `now` is past `expires_at`, in milliseconds since the epoch.
fn is_past(expires_at: u64, now: SystemTime) -> bool {
    now.duration_since(UNIX_EPOCH)
        .is_ok_and(|since| since.as_millis() > u128::from(expires_at))
}

/// Reads, for each generated profile that carries the pack, the version its
/// `plugins/installed_plugins.json` records, and compares it with the source pack's version.
///
/// Reads only: a profile not generated yet, or a pack the project's marketplace file cannot
/// name, is missing and fails the report; the fix is `zaf profile init`, which doctor never runs. Only a `[pack] path`
/// has a source version to compare with.
pub fn packs(root: &Path, manifest: &Manifest) -> Vec<PackCheck> {
    let Some(pack) = &manifest.pack else {
        return Vec::new();
    };
    let pack_ref = profile::pack_ref(root, pack).ok().flatten();
    let source_version = pack
        .path
        .as_deref()
        .and_then(|path| declared_version(&root.join(path)));
    let state_dir = manifest.state.root_in(root);
    profile::generated(manifest)
        .into_iter()
        .filter(|name| profile::carries_pack(*name))
        .map(|name| {
            let home = profile::home(&state_dir, name);
            let version = pack_ref
                .as_ref()
                .and_then(|pack_ref| profile::installed_version(&home, &pack_ref.to_string()));
            let mut check = PackCheck {
                profile: name.to_string(),
                pack: pack_ref.as_ref().map(ToString::to_string),
                version,
                source_version: source_version.clone(),
                ok: false,
            };
            check.ok = check.version.is_some() && !check.stale();
            check
        })
        .collect()
}

/// The version the pack's own `.claude-plugin/plugin.json` declares under `source`; `None` when
/// the file is missing, unreadable or declares none (the pack is not versioned).
fn declared_version(source: &Path) -> Option<String> {
    let text = fs::read_to_string(source.join(PLUGIN_FILE)).ok()?;
    let plugin: serde_json::Value = serde_json::from_str(&text).ok()?;
    let version = plugin.get("version")?.as_str()?.trim();
    (!version.is_empty()).then(|| version.to_owned())
}

/// Checks the required tools, the design folder, the workspaces folder, the profiles' logins and
/// packs and every action of a loaded manifest; `zaf_home` is the machine's tier of actions.
pub fn doctor(
    root: &Path,
    zaf_home: Option<&Path>,
    manifest: &Manifest,
    commands: &dyn Commands,
) -> Report {
    doctor_with(
        root,
        zaf_home,
        manifest,
        commands,
        profile::claude_home().as_deref(),
        SystemTime::now(),
    )
}

/// [`doctor`] against a given Claude home and clock.
pub fn doctor_with(
    root: &Path,
    zaf_home: Option<&Path>,
    manifest: &Manifest,
    commands: &dyn Commands,
    claude_home: Option<&Path>,
    now: SystemTime,
) -> Report {
    let on_github = on_github(manifest);
    let tools = manifest
        .requires
        .iter()
        .map(|(tool, requirement)| {
            let mut check = check_tool(commands, tool, requirement);
            if tool.as_ref() == GITHUB_TOOL && !on_github && !check.status.is_ok() {
                check.status = ToolStatus::NotNeeded {
                    found: check.status.to_string(),
                };
            }
            check
        })
        .collect();
    // Both paths come from the manifest's own functions, as for `ask`, `brief` and `setup`.
    let design_index = manifest.design.index_path(root).map(|path| PathCheck {
        what: "design index",
        ok: path.is_file(),
        path,
    });
    let design = design_dir(root, &manifest.design).map(|path| PathCheck {
        what: "design dir",
        ok: path.is_dir(),
        path,
    });
    let workspaces_path = root.join(&manifest.workspaces.path);
    let workspaces = PathCheck {
        what: "workspaces dir",
        ok: creatable(&workspaces_path),
        path: workspaces_path,
    };
    let actions_path = project_dir(root).join(ACTIONS_DIR);
    let actions_dir = PathCheck {
        what: "actions dir",
        ok: actions_path.is_dir(),
        path: actions_path,
    };
    let (actions, actions_error) = actions::check_actions(root, zaf_home, manifest);
    let needed = needed::check_needed(root, zaf_home, manifest);
    let phases = phases::check_phases(root, zaf_home, manifest);
    let repository = manifest
        .vcs
        .as_ref()
        .map(|vcs| repository::check_repository(root, vcs.kind));
    // A git project and a local forge both merge with `git merge-tree --write-tree`: one row.
    let local_forge = manifest
        .forge
        .as_ref()
        .is_some_and(|forge| forge.kind == ForgeKind::Local);
    let git_project = manifest
        .vcs
        .as_ref()
        .is_some_and(|vcs| vcs.kind == VcsKind::Git);
    let git_version =
        (git_project || local_forge).then(|| repository::check_git_version(commands, local_forge));
    Report {
        tools,
        design,
        design_index,
        workspaces,
        actions_dir,
        logins: logins(root, manifest, commands, claude_home, now),
        zaf_login: None,
        session_lock: None,
        mcp: mcp::check(commands),
        profile_mcp: profile_mcp::check(root, manifest, commands),
        profile_gaps: profile_gaps::check(root, manifest),
        isolation: manifest.isolation.is_some(),
        isolated_without_home: manifest.isolated.is_some() && manifest.state.home.is_none(),
        role_overrides: overrides::check(root, &manifest.state.root_in(root)),
        packs: packs(root, manifest),
        stale: profile::stale_homes(root, &manifest.state.root_in(root), manifest),
        actions,
        actions_error,
        needed,
        phases,
        manifest: files_read(root, zaf_home),
        unread: unread_tomls(root),
        no_design_section: !declares_section(root, zaf_home, "design"),
        repository,
        git_version,
        board: Vec::new(),
        forge: Vec::new(),
        hub: None,
        container: None,
        local_board: None,
        home_actions: None,
        older_actions: Vec::new(),
        preflight: Vec::new(),
        old_guard_file: old_guard_file::check(root, manifest),
        release_untold: release_told::check(manifest),
        release_files: release_files::check(root, manifest),
    }
}

/// Whether the board or the forge is on GitHub, reached through [`GITHUB_TOOL`].
fn on_github(manifest: &Manifest) -> bool {
    let board = matches!(
        manifest.board.kind,
        BoardKind::GithubIssues | BoardKind::GithubProjects
    );
    let forge = manifest
        .forge
        .as_ref()
        .is_some_and(|forge| forge.kind == ForgeKind::Github);
    board || forge
}

#[cfg(test)]
mod tests;
