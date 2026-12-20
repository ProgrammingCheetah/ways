//! The composition root: the one place that reads the manifest and names the adapters.
//!
//! Nothing else knows which backend is live. Every port comes out as a boxed
//! trait object picked by the manifest's kind; a port the manifest leaves out
//! is [`CompositionError::Absent`], which a verb turns into a skipped step or a
//! refusal, never a crash.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::adapters::container::CliRuntime;
use crate::adapters::design::{DirDesign, PapersDesign, WithPapers};
use crate::adapters::forgejo::{ForgejoApi, ForgejoBoard, ForgejoCiFilter, ForgejoForge, PageSize};
use crate::adapters::gate::ShellGate;
use crate::adapters::git::GitVcs;
use crate::adapters::github::{GhCommand, GithubBoard, GithubCiFilter, GithubForge, ProjectRef};
use crate::adapters::jj::JjVcs;
use crate::adapters::local_board::LocalBoard;
use crate::adapters::local_forge::LocalForge;
use crate::adapters::processes::MachineProcesses;
use crate::adapters::runner::{ProcessRunner, single_quote};
use crate::adapters::shell::{Launcher, SystemShell};
use crate::adapters::slot::{self, Slot};
use crate::app::actions::{ActionPlaces, BROKERED_VAR, ROOT_VAR, SliceRecords, VERSION_VAR};
use crate::app::brief::RUNS_DIR;
use crate::app::container::container_spec;
use crate::app::environment::{Consumer, Env, environment_for};
use crate::app::forge::record::RecordingForge;
use crate::app::profile::{self, CONFIG_DIR_VAR};
use crate::app::releases::Releases;
use crate::domain::{BookkeeperState, Caller, Profile, RoleName};
use crate::manifest::{
    BoardKind, CommandLine, DEFAULT_STATE_FIELD, DEFAULT_STATE_ROOT, DesignKind, Effort,
    FOLDER_FILE, ForgeKind, LEGACY_FILE, Manifest, ManifestError, ModelName, ProjectFiles,
    ROOT_FILE, RunnerName, StateSection, VcsKind, workspaces_path_lenient,
};
use crate::ports::{
    Board, CiFilter, ContainerProbe, ContainerRuntime, Design, Forge, Gate, Login, PortError,
    Processes, RunRequest, Runner, Shell, SliceName, Vcs,
};

/// The retired manifest file name at the project root; `zaf setup` still writes it.
pub const MANIFEST_FILE: &str = LEGACY_FILE;

/// The variable naming the zaf home, where the machine's `config.toml` lives.
pub const ZAF_HOME_VAR: &str = "ZAF_HOME";

/// The variable naming the user's home, under which `.zaf` is the zaf home by default.
pub const HOME_VAR: &str = "HOME";

/// The name of the state folder under the project root when the manifest names no `[state] root`.
/// No production path joins it: the state folder is [`Composition::state_dir`], or
/// [`state_dir_of`] for a project zaf does not run in.
pub const STATE_DIR: &str = DEFAULT_STATE_ROOT;

/// The zaf home's folder under the user's home, `~/.zaf`: the machine's, never a project's state
/// folder, so `[state] root` does not move it.
pub const USER_HOME_DIR: &str = ".zaf";

/// The local forge's store, a bare repository beside the project in zaf's own place
/// (`<place>/store.git` beside `<place>/repo`, 0.6.1 D2).
pub const STORE_DIR: &str = "store.git";

/// The folder under the state folder that holds the local forge's records (0.6.1 D5, I3).
pub const FORGE_RECORDS_DIR: &str = "forge";

/// The folder under the state folder that is the board on disk, `[board] kind = "local"`
/// (0.6.1 D4).
pub const BOARD_DIR: &str = "board";

/// The folder under the state folder that is the project's zaf home when neither `[state] home`
/// nor the machine names one.
pub const HOME_FALLBACK_DIR: &str = "home";

/// The runner a role's launch goes through: `[runners.claude]`.
pub const ROLE_RUNNER: &str = "claude";

/// The role that rules a batch of questions (release 0.6.2, D4).
const BOOKKEEPER_ROLE: &str = "bookkeeper";

/// The only built-in tools a Bookkeeper's launch makes available (D4): an allowlist, so a tool
/// Claude Code adds later is not given to it. The challenger's blocklist is not used for it.
const BOOKKEEPER_TOOLS: [&str; 3] = ["Read", "Grep", "Glob"];

/// The characters that end, wrap or redirect a shell command, or comment the rest of a line out.
/// A role's tool limit is added to the end of the `[runners.claude]` command, so it lands on
/// `claude` only when the command holds none of them. No shell is parsed: a quote is refused with
/// the rest, since one can wrap the whole command (`sh -c '...'`).
const ENDS_OR_WRAPS_A_COMMAND: [char; 14] = [
    '|', '&', ';', '<', '>', '(', ')', '`', '\'', '"', '\\', '#', '\n', '\r',
];

/// How long one shell line may take before it is killed: a command step, a named test,
/// a tool's `--version`. A gate is longer than any of them and has its own, unbounded run.
pub const SHELL_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// Why an adapter could not be built from the manifest.
#[derive(Debug, thiserror::Error)]
pub enum CompositionError {
    /// The manifest could not be loaded.
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    /// No manifest file in this directory or any parent.
    #[error(
        "no {ROOT_FILE}, {FOLDER_FILE} or {LEGACY_FILE} found in {start} or any directory above it"
    )]
    NoProject {
        /// Where the search started.
        start: PathBuf,
    },
    /// The manifest declares no backend for this port.
    #[error("the manifest declares no [{section}] section; the {port} port is absent")]
    Absent {
        /// The port that has no backend.
        port: &'static str,
        /// The manifest section that would declare one.
        section: &'static str,
    },
    /// The section lacks a key its kind needs. The manifest checks this when it
    /// loads, so this is the defensive form of an unreachable unwrap.
    #[error("[{section}] needs `{key}` for kind `{kind}`")]
    MissingKey {
        /// The section.
        section: &'static str,
        /// The key.
        key: &'static str,
        /// The kind that needs it.
        kind: String,
    },
    /// The manifest names a kind the port has no adapter for yet.
    #[error("[{section}] kind `{kind}` is not built yet: the {port} port has no adapter for it")]
    NotBuilt {
        /// The port.
        port: &'static str,
        /// The manifest section naming the kind.
        section: &'static str,
        /// The kind.
        kind: String,
    },
    /// The port's adapter could not be opened over what it works on.
    #[error("the {port} port could not be opened: {source}")]
    Open {
        /// The port.
        port: &'static str,
        /// Why.
        source: crate::ports::PortError,
    },
    /// The manifest names no runner by that name.
    #[error("no [runners.{0}] in the manifest")]
    NoRunner(RunnerName),
    /// The manifest names no role by that name.
    #[error("no [roles.{0}] in the manifest")]
    NoRole(RoleName),
    /// The claude runner's command is more than one plain command, so a role's tool limit added
    /// to its end might not land on `claude`.
    #[error(
        "[runners.{ROLE_RUNNER}] command holds `{found}`, so the {role}'s tool limit ({flag}, added to the end of the command) might not reach claude; make the command one plain command: no pipe, redirect, quote, `;`, `&`, `#` or subshell (a wrapper script may hold them)"
    )]
    ToolLimitMisplaced {
        /// The first character found that ends or wraps a command, as it prints.
        found: String,
        /// The role whose limit it is.
        role: RoleName,
        /// The limit's first flag, as the line carries it.
        flag: &'static str,
    },
}

/// A project as zaf sees it: its root, its manifest, and the adapters it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Composition {
    root: PathBuf,
    manifest: Manifest,
    /// The machine's zaf home the manifest was loaded with, if the machine has one.
    machine_home: Option<PathBuf>,
    page_sizes: PageSizes,
}

/// The page-size cells of the Forgejo doors this composition builds, one for each host and
/// repository, so the board and the forge on one repository read `settings/api` once.
/// Clones of a composition share them; two compositions are equal whatever they hold.
#[derive(Debug, Clone, Default)]
struct PageSizes(Arc<Mutex<Vec<(String, String, PageSize)>>>);

impl PartialEq for PageSizes {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for PageSizes {}

impl PageSizes {
    fn cell(&self, url: &str, repo: &str) -> PageSize {
        let url = url.to_ascii_lowercase();
        let mut cells = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((_, _, cell)) = cells.iter().find(|(u, r, _)| *u == url && r == repo) {
            return cell.clone();
        }
        let cell = PageSize::default();
        cells.push((url, repo.to_owned(), cell.clone()));
        cell
    }
}

/// The zaf home, where the machine's `config.toml` lives: `ZAF_HOME`, else `~/.zaf`, else
/// none (neither `ZAF_HOME` nor `HOME` set), and then the machine layer is absent.
pub fn zaf_home() -> Option<PathBuf> {
    zaf_home_from(std::env::var_os(ZAF_HOME_VAR), std::env::var_os(HOME_VAR))
}

/// [`zaf_home`] from the two variables' values; an empty value counts as unset.
pub fn zaf_home_from(zaf_home: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let set = |value: Option<OsString>| value.filter(|value| !value.is_empty());
    set(zaf_home)
        .map(PathBuf::from)
        .or_else(|| set(home).map(|home| PathBuf::from(home).join(USER_HOME_DIR)))
}

/// The state folder of the project whose manifest sits in `folder`, as its
/// [`Composition::state_dir`] gives it: for a project zaf reads from outside (the hub's and the
/// chair's list, a process asked about from another project). A folder whose manifest does not
/// load has the default state folder.
pub fn state_dir_of(folder: &Path) -> PathBuf {
    Composition::load(folder)
        .map_or_else(|_| default_state_dir(folder), |project| project.state_dir())
}

/// The state folder a project at `folder` has when its manifest names no `[state] root`: for a
/// folder with no manifest to read it from.
pub fn default_state_dir(folder: &Path) -> PathBuf {
    StateSection::default().root_in(folder)
}

/// `path` as zaf prints it to the project at `root`: relative to the root when under it, else
/// whole. The default state folder prints as `.zaf/…`, as it always has.
pub fn shown_under(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

impl Composition {
    /// Loads the manifest of the project at `project_root` from its manifest files and the
    /// machine's `config.toml`.
    pub fn load(project_root: &Path) -> Result<Self, ManifestError> {
        Self::load_with_home(project_root, zaf_home().as_deref())
    }

    /// [`load`](Self::load) with the zaf home given instead of read from the environment.
    pub fn load_with_home(project_root: &Path, home: Option<&Path>) -> Result<Self, ManifestError> {
        let mut manifest = Manifest::load_layers(project_root, home)?;
        if !manifest.versions.is_empty() {
            // A key, a number and a label are all a release folder's, so neither the version
            // control nor the forge is asked: a tagged version no folder holds is its own key.
            let state_dir = manifest.state.root_in(project_root);
            let releases = Releases::read(project_root, &manifest, &state_dir, None, None);
            manifest.key_versions(|name| releases.resolve(name).ok().map(|one| one.key.clone()))?;
        }
        Ok(Self {
            root: project_root.to_owned(),
            manifest,
            machine_home: home.map(Path::to_owned),
            page_sizes: PageSizes::default(),
        })
    }

    /// `api` reading its page size through the cell of its host and repository.
    fn paged(&self, api: ForgejoApi) -> ForgejoApi {
        let cell = self
            .page_sizes
            .cell(api.url().as_str(), api.repo().as_str());
        api.with_page_size(cell)
    }

    /// Finds the project root by walking up from `start`.
    ///
    /// Every directory on the way up with a manifest file (`.zaf.toml`, `.zaf/config.toml`
    /// or the retired `ZAF.toml`) is a candidate; the zaf home's own `config.toml` is not a
    /// project's. The root is the topmost candidate whose `[workspaces]` path holds every
    /// candidate below it, so a manifest copied into a slice workspace still resolves to
    /// its project; failing that, the nearest candidate is the root.
    pub fn discover(start: &Path) -> Result<Self, CompositionError> {
        Self::discover_with_home(start, zaf_home().as_deref())
    }

    /// [`discover`](Self::discover) with the zaf home given instead of read from the environment.
    pub fn discover_with_home(start: &Path, home: Option<&Path>) -> Result<Self, CompositionError> {
        let mut candidates: Vec<&Path> = Vec::new();
        for dir in start.ancestors() {
            let files = ProjectFiles::find(dir, home);
            if files.is_empty() {
                continue;
            }
            // The retired file beside a new one is an error wherever it is found.
            files.refuse_legacy_beside_new()?;
            candidates.push(dir);
        }
        // Nearest first; the loop below tries the topmost first.
        for (index, candidate) in candidates.iter().enumerate().rev() {
            let below = &candidates[..index];
            let holds_below = |workspaces: &Path| {
                let workspaces = normalized(&candidate.join(workspaces));
                below
                    .iter()
                    .all(|lower| normalized(lower).starts_with(&workspaces))
            };
            match Self::load_with_home(candidate, home) {
                Ok(composition) if holds_below(&composition.manifest.workspaces.path) => {
                    return Ok(composition);
                }
                Ok(_) => {}
                // A root whose manifest does not load is that error, never a fall-through
                // to the copy in a workspace below it. Its workspaces path is read without
                // the typed parse, so a copy below it is still recognised as its workspace.
                Err(error) if holds_below(&workspaces_path_lenient(candidate, home)) => {
                    return Err(error.into());
                }
                Err(_) => {}
            }
        }
        match candidates.first() {
            Some(nearest) => Ok(Self::load_with_home(nearest, home)?),
            None => Err(CompositionError::NoProject {
                start: start.to_owned(),
            }),
        }
    }

    /// Finds the project root from the current directory, as every verb but `setup` does.
    /// A project still on the retired `ZAF.toml` loads as it is, with one line on stderr
    /// ([`legacy_notice`](Self::legacy_notice)); nothing is moved and stdout is untouched.
    pub fn discover_here() -> Result<Self, CompositionError> {
        let composition = Self::discover_here_quiet()?;
        if let Some(notice) = composition.legacy_notice() {
            eprintln!("{notice}");
        }
        Ok(composition)
    }

    /// [`discover_here`](Self::discover_here) without the legacy warning: `setup`'s, which
    /// is the verb that moves the file.
    pub fn discover_here_quiet() -> Result<Self, CompositionError> {
        let brokered = std::env::var_os(BROKERED_VAR).is_some();
        let told = std::env::var_os(ROOT_VAR);
        Self::discover_told(brokered.then_some(told).flatten())
    }

    /// [`discover_here_quiet`](Self::discover_here_quiet) with the root a brokered verb was told
    /// given (`ZAF_ROOT`, read only under the broker): a workspace may hold a manifest of its
    /// own, so a told root is loaded as it is and the walk up from here is left for a process
    /// that was told nothing.
    pub fn discover_told(told: Option<OsString>) -> Result<Self, CompositionError> {
        if let Some(root) = told.filter(|root| !root.is_empty()) {
            return Ok(Self::load(Path::new(&root))?);
        }
        let here = std::env::current_dir().map_err(|source| {
            CompositionError::Manifest(ManifestError::Read {
                path: PathBuf::from("."),
                source,
            })
        })?;
        Self::discover(&here)
    }

    /// The project root: the directory holding the manifest.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The warning for a project that still has the retired root `ZAF.toml`: the line that
    /// says to run `zaf setup`; `None` once it is `.zaf.toml`.
    pub fn legacy_notice(&self) -> Option<String> {
        self.root.join(LEGACY_FILE).is_file().then(|| {
            format!(
                "zaf: {LEGACY_FILE} is the retired name; run `zaf setup` to move it to {ROOT_FILE}"
            )
        })
    }

    /// The state folder, from `[state] root`: `<root>/.zaf` unless it names another, taken from
    /// the manifest's folder when relative (0.6.1 D8).
    ///
    /// With [`home_dir`](Self::home_dir), the plan's `state-root.working`: the behaviour the state
    /// home, the pack actions' install, the action variables and the local board wait for.
    pub fn state_dir(&self) -> PathBuf {
        self.manifest.state.root_in(&self.root)
    }

    /// The workspaces folder, from `[workspaces] path` under the project root: where every slice's
    /// workspace lies.
    pub fn workspaces_dir(&self) -> PathBuf {
        self.root.join(&self.manifest.workspaces.path)
    }

    /// The state and workspaces folders the project's actions receive as `ZAF_STATE` and
    /// `ZAF_WORKSPACES` (0.6.1 D8, I9).
    pub fn action_places(&self) -> ActionPlaces {
        ActionPlaces {
            state: self.state_dir(),
            workspaces: self.workspaces_dir(),
        }
    }

    /// The machine's zaf home the manifest was loaded with, which `[state] home` does not move:
    /// where zaf's one model login is. None on a machine with none.
    pub fn machine_home(&self) -> Option<&Path> {
        self.machine_home.as_deref()
    }

    /// The project's zaf home, from `[state] home`: its `config.toml` layer and its machine-tier
    /// actions, in place of the machine's (0.6.1 D8). Unset, it is the machine's zaf home; on a
    /// machine with none, the project's own `<state>/home`, never the state folder itself, whose
    /// `config.toml` and `actions` are the project's.
    pub fn home_dir(&self) -> PathBuf {
        self.manifest
            .state
            .home_in(&self.root)
            .or_else(|| self.machine_home.clone())
            .unwrap_or_else(|| self.state_dir().join(HOME_FALLBACK_DIR))
    }

    /// The project's slice records, kept in the state folder.
    pub fn slice_records(&self) -> SliceRecords {
        SliceRecords::in_state_dir(&self.state_dir())
    }

    /// A profile's home, `<state>/profiles/<profile>`: what `CLAUDE_CONFIG_DIR` points at.
    pub fn profile_dir(&self, profile: Profile) -> PathBuf {
        profile::home(&self.state_dir(), profile)
    }

    /// The project's manifest.
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Whether the project's questions go to the Bookkeeper, `[bookkeeper] enabled` (design 0.6.2,
    /// D22): the one value every view reads it through, such as the tick's waiting lines and
    /// `zaf epic wait` (D21).
    pub const fn bookkeeper_on(&self) -> bool {
        self.manifest.bookkeeper.enabled
    }

    /// [`Self::bookkeeper_on`] as the MCP's policy and the watch view take it (D15, D19).
    pub const fn bookkeeper_state(&self) -> BookkeeperState {
        if self.bookkeeper_on() {
            BookkeeperState::On
        } else {
            BookkeeperState::Off
        }
    }

    /// The board the manifest names. `[board] kind = "local"` opens the board on disk at
    /// [`Self::board_dir`], written as `[board] login` for the caller this process runs as
    /// (`ZAF_INSTANCE`, `ZAF_BROKERED`), so a write that came through the broker names its
    /// instance (D4, I2); a caller the variables do not name is the board's error, failing
    /// closed. In 0.6.1's plan that arm is `board.kind-local` (D4).
    pub fn board(&self) -> Result<Box<dyn Board>, CompositionError> {
        let section = &self.manifest.board;
        let trusted: Vec<Login> = section
            .trusted_logins
            .iter()
            .map(|login| login.trim())
            .filter(|login| !login.is_empty())
            .map(Login::from)
            .collect();
        match section.kind {
            BoardKind::GithubIssues => {
                let repo = section.repo.clone().ok_or(CompositionError::MissingKey {
                    section: "board",
                    key: "repo",
                    kind: section.kind.to_string(),
                })?;
                Ok(Box::new(
                    GithubBoard::from(GhCommand::from(repo)).trusting(trusted),
                ))
            }
            BoardKind::GithubProjects => {
                let missing = |key: &'static str| CompositionError::MissingKey {
                    section: "board",
                    key,
                    kind: section.kind.to_string(),
                };
                let repo = section.repo.clone().ok_or_else(|| missing("repo"))?;
                let number = section.project.ok_or_else(|| missing("project"))?;
                let owner = section.owner.clone().unwrap_or_else(|| {
                    repo.as_ref()
                        .split_once('/')
                        .map_or_else(|| repo.to_string(), |(owner, _)| owner.to_owned())
                });
                let project = ProjectRef {
                    owner,
                    number,
                    field: section
                        .state_field
                        .clone()
                        .unwrap_or_else(|| DEFAULT_STATE_FIELD.to_owned()),
                };
                Ok(Box::new(
                    GithubBoard::on_project(GhCommand::from(repo), project).trusting(trusted),
                ))
            }
            BoardKind::ForgejoIssues => {
                let missing = |key: &'static str| CompositionError::MissingKey {
                    section: "board",
                    key,
                    kind: section.kind.to_string(),
                };
                let repo = section.repo.clone().ok_or_else(|| missing("repo"))?;
                let url = section.url.clone().ok_or_else(|| missing("url"))?;
                let api = self.paged(ForgejoApi::from_env(url, repo, section.token_env()));
                Ok(Box::new(ForgejoBoard::from(api).trusting(trusted)))
            }
            BoardKind::Local => {
                let open = |source| CompositionError::Open {
                    port: "Board",
                    source,
                };
                let caller = Caller::from_env().map_err(|said| open(PortError::Rejected(said)))?;
                let board = LocalBoard::open(&self.board_dir(), section.login.clone())
                    .map_err(open)?
                    .for_caller(caller);
                Ok(Box::new(board.trusting(trusted)))
            }
        }
    }

    /// The board on disk's folder, `<state>/board` (0.6.1 D4).
    pub fn board_dir(&self) -> PathBuf {
        self.state_dir().join(BOARD_DIR)
    }

    /// The version control the manifest names. With `[container]` set, every git it runs on the
    /// host has hooks and the file system monitor off (0.6.1 D13, QA C5).
    pub fn vcs(&self) -> Result<Box<dyn Vcs>, CompositionError> {
        let section = self.manifest.vcs.as_ref().ok_or(CompositionError::Absent {
            port: "Vcs",
            section: "vcs",
        })?;
        let hooks_off = self.manifest.container.is_some();
        match (section.kind, hooks_off) {
            (VcsKind::Jj, false) => Ok(Box::new(JjVcs::new())),
            (VcsKind::Jj, true) => Ok(Box::new(JjVcs::with_hooks_off())),
            (VcsKind::Git, false) => Ok(Box::new(GitVcs::new())),
            (VcsKind::Git, true) => Ok(Box::new(GitVcs::with_hooks_off())),
        }
    }

    /// The forge the manifest names.
    pub fn forge(&self) -> Result<Box<dyn Forge>, CompositionError> {
        let section = self
            .manifest
            .forge
            .as_ref()
            .ok_or(CompositionError::Absent {
                port: "Forge",
                section: "forge",
            })?;
        match section.kind {
            ForgeKind::Github => {
                let repo = section.repo.clone().ok_or(CompositionError::MissingKey {
                    section: "forge",
                    key: "repo",
                    kind: section.kind.to_string(),
                })?;
                Ok(self.recording(Box::new(GithubForge::from(GhCommand::from(repo)))))
            }
            ForgeKind::Forgejo => {
                let missing = |key: &'static str| CompositionError::MissingKey {
                    section: "forge",
                    key,
                    kind: section.kind.to_string(),
                };
                let repo = section.repo.clone().ok_or_else(|| missing("repo"))?;
                let url = section.url.clone().ok_or_else(|| missing("url"))?;
                let api = self.paged(ForgejoApi::from_env(url, repo, section.token_env()));
                if self.board_api().is_some_and(|board| shares(&board, &api)) {
                    return Ok(self.recording(Box::new(ForgejoForge::beside_board(api))));
                }
                Ok(self.recording(Box::new(ForgejoForge::from(api))))
            }
            ForgeKind::Local => {
                let forge = LocalForge::open(&self.store_dir(), &self.forge_records_dir())
                    .map_err(|source| CompositionError::Open {
                        port: "Forge",
                        source,
                    })?;
                Ok(Box::new(forge))
            }
        }
    }

    /// `forge` as one that records a `forge` pass for each tree whose checks it reads all green
    /// (D78); `forge` as it is when the manifest names no `[vcs]` to read trees with.
    fn recording(&self, forge: Box<dyn Forge>) -> Box<dyn Forge> {
        match self.vcs() {
            Ok(vcs) => Box::new(RecordingForge::new(
                forge,
                vcs,
                self.root.clone(),
                self.state_dir(),
            )),
            Err(_) => forge,
        }
    }

    /// The local forge's store: `store.git` beside the project root, in zaf's own place
    /// (0.6.1 D2).
    pub fn store_dir(&self) -> PathBuf {
        self.root.parent().unwrap_or(&self.root).join(STORE_DIR)
    }

    /// The local forge's records folder, `<state>/forge` (0.6.1 D5, I3).
    pub fn forge_records_dir(&self) -> PathBuf {
        self.state_dir().join(FORGE_RECORDS_DIR)
    }

    /// The CI filter of the forge the manifest names, built from `[forge]` as [`Self::forge`] is.
    pub fn ci_filter(&self) -> Result<Box<dyn CiFilter>, CompositionError> {
        let section = self
            .manifest
            .forge
            .as_ref()
            .ok_or(CompositionError::Absent {
                port: "CiFilter",
                section: "forge",
            })?;
        let missing = |key: &'static str| CompositionError::MissingKey {
            section: "forge",
            key,
            kind: section.kind.to_string(),
        };
        let folders = section.workflow_folders();
        match section.kind {
            ForgeKind::Github => {
                let repo = section.repo.clone().ok_or_else(|| missing("repo"))?;
                Ok(Box::new(
                    GithubCiFilter::from(GhCommand::from(repo)).with_folders(folders),
                ))
            }
            // The local CI runs the gate on every pull request: no workflows to filter, yet.
            ForgeKind::Local => Err(CompositionError::NotBuilt {
                port: "CiFilter",
                section: "forge",
                kind: section.kind.to_string(),
            }),
            ForgeKind::Forgejo => {
                let repo = section.repo.clone().ok_or_else(|| missing("repo"))?;
                let url = section.url.clone().ok_or_else(|| missing("url"))?;
                let api = ForgejoApi::from_env(url, repo, section.token_env());
                Ok(Box::new(ForgejoCiFilter::from(api).with_folders(folders)))
            }
        }
    }

    /// The door to the board's Forgejo instance, when the board is on one.
    fn board_api(&self) -> Option<ForgejoApi> {
        let section = &self.manifest.board;
        match section.kind {
            BoardKind::ForgejoIssues => Some(ForgejoApi::new(
                section.url.clone()?,
                section.repo.clone()?,
                section.token_env(),
                None,
            )),
            BoardKind::GithubIssues | BoardKind::GithubProjects | BoardKind::Local => None,
        }
    }

    /// The design source the manifest names, or `None` for a project without one.
    pub fn design(&self) -> Result<Option<Box<dyn Design>>, CompositionError> {
        let section = &self.manifest.design;
        let (key, kind) = match section.kind {
            DesignKind::None => return Ok(None),
            DesignKind::RepoDir => ("path", section.kind),
            DesignKind::GitSibling => ("repo", section.kind),
        };
        // The one rule for where the folder is, shared with `doctor` and `setup`.
        let dir = section
            .dir(&self.root)
            .ok_or(CompositionError::MissingKey {
                section: "design",
                key,
                kind: kind.to_string(),
            })?;
        let index = section
            .index_path(&self.root)
            .unwrap_or_else(|| dir.clone());
        Ok(Some(Box::new(DirDesign::at(dir, index))))
    }

    /// [`Self::design`] with the release's staged papers (`papers/` of `run_dir`, the folder a
    /// brief staged them in) behind it as the pages `release-objectives` and `release-design`.
    pub fn design_with_papers(
        &self,
        run_dir: &Path,
    ) -> Result<Option<Box<dyn Design>>, CompositionError> {
        let Some(design) = self.design()? else {
            return Ok(None);
        };
        let papers = PapersDesign::new(run_dir.join("papers"));
        Ok(Some(Box::new(WithPapers::new(design, papers))))
    }

    /// The container runtime `[container] runtime` names (D13), built and never started; `None`
    /// for a project without `[container]`. With the section's parse, the vocabulary's
    /// `section.wired`.
    pub fn container_runtime(&self) -> Option<Box<dyn ContainerRuntime>> {
        self.sendable_container_runtime()
            .map(|runtime| runtime as Box<dyn ContainerRuntime>)
    }

    /// [`Composition::container_runtime`] for a run supervised on a thread of its own.
    pub fn sendable_container_runtime(&self) -> Option<Box<dyn ContainerRuntime + Send>> {
        self.manifest.container.as_ref().map(|section| {
            Box::new(CliRuntime::new(section.runtime)) as Box<dyn ContainerRuntime + Send>
        })
    }

    /// What doctor reads the runtime `[container] runtime` names through (D13): its probe, which
    /// mounts the zaf binary at `zaf` into the image as a build's container does; `None` for a
    /// project without `[container]`.
    pub fn container_probe(&self, zaf: &Path) -> Option<Box<dyn ContainerProbe>> {
        self.manifest.container.as_ref().map(|section| {
            Box::new(CliRuntime::new(section.runtime).probing_zaf(zaf)) as Box<dyn ContainerProbe>
        })
    }

    /// The absolute design folder and index the design source reads, as one line for a
    /// failure message; `None` for a project without a design source.
    pub fn design_paths_tried(&self) -> Option<String> {
        let section = &self.manifest.design;
        let dir = section.dir(&self.root)?;
        let index = section.index_path(&self.root)?;
        Some(format!(
            "design dir {}, design index {}",
            dir.display(),
            index.display()
        ))
    }

    /// The gate the manifest names, run at the project root.
    pub fn gate(&self) -> Result<Box<dyn Gate>, CompositionError> {
        self.gate_in(&self.root)
    }

    /// The directory of a slice's workspace, open or not: the project root, the
    /// `[workspaces]` path and the slice name. The manifest alone answers it, so no port is called.
    pub fn slice_dir(&self, slice: &SliceName) -> PathBuf {
        self.workspaces_dir().join(slice.as_ref())
    }

    /// The gate run inside `dir` instead of the project root (a slice workspace).
    pub fn gate_in(&self, dir: &Path) -> Result<Box<dyn Gate>, CompositionError> {
        self.gate_in_with_env(dir, &BTreeMap::new())
    }

    /// [`gate_in`](Self::gate_in) with `env` (see [`project_env`](Self::project_env)) over
    /// zaf's own environment, shaped as [`gate_environment`](Self::gate_environment) says.
    pub fn gate_in_with_env(
        &self,
        dir: &Path,
        env: &BTreeMap<String, String>,
    ) -> Result<Box<dyn Gate>, CompositionError> {
        self.gate_in_from(dir, own_environment(), env)
    }

    /// [`gate_in_with_env`](Self::gate_in_with_env) with `own` standing for zaf's own
    /// environment, so a test hands one over without touching the process's.
    fn gate_in_from(
        &self,
        dir: &Path,
        own: BTreeMap<String, String>,
        env: &BTreeMap<String, String>,
    ) -> Result<Box<dyn Gate>, CompositionError> {
        self.gate_in_via(dir, own, env, self.container_runtime())
    }

    /// [`gate_in_from`](Self::gate_in_from) with the container `runtime` handed over (`None`
    /// runs on the host), so a test stands a fake in for it.
    fn gate_in_via(
        &self,
        dir: &Path,
        own: BTreeMap<String, String>,
        env: &BTreeMap<String, String>,
        runtime: Option<Box<dyn ContainerRuntime>>,
    ) -> Result<Box<dyn Gate>, CompositionError> {
        let section = self
            .manifest
            .gate
            .as_ref()
            .ok_or(CompositionError::Absent {
                port: "Gate",
                section: "gate",
            })?;
        let version = build_version(&own);
        let environment = self.gate_environment(own, env);
        Ok(Box::new(
            ShellGate::new(dir, &self.state_dir().join(RUNS_DIR), section)
                .with_launcher(self.container_launcher(runtime, version, dir, &environment))
                .with_environment(environment)
                .with_slot(self.slot()),
        ))
    }

    /// With `[container]` set, how a script runs inside the build's container: the container is
    /// ensured (idempotent by name, ruling #1530) from [`container_spec`] for the build's version
    /// (`ZAF_VERSION`), then the runtime's `exec` runs `sh -c <script>` in `dir` with exactly
    /// `environment`. `None` without `[container]`, so the line runs on the host. The shell and the
    /// gate take it as they take a slot: they never name the runtime.
    fn container_launcher(
        &self,
        runtime: Option<Box<dyn ContainerRuntime>>,
        version: Option<String>,
        dir: &Path,
        environment: &BTreeMap<String, String>,
    ) -> Option<Launcher> {
        let runtime = runtime?;
        let spec = version.map(|version| container_spec(self, &version));
        let dir = dir.to_owned();
        let env: Vec<(String, String)> = environment
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect();
        Some(Launcher::new(move |script| {
            let spec = spec.as_ref().ok_or_else(|| {
                PortError::Unavailable(format!(
                    "[container] is set, so the line runs in the build's container, which \
                     {VERSION_VAR} names; set {VERSION_VAR}"
                ))
            })?;
            let id = runtime.ensure(spec)?;
            let argv = ["sh".to_owned(), "-c".to_owned(), script.to_owned()];
            Ok(runtime.exec(&id, &dir, &env, &argv))
        }))
    }

    /// The whole environment of every gate run, its levels and its named tests (release
    /// 0.6.1, D12): `own` (zaf's own) with `env` over it, then `[environment.gate]` and the
    /// fixed removal of every `token_env` name, as
    /// [`environment_for`](crate::app::environment::environment_for) decides for the gate.
    /// The gate runs code an instance wrote, so it never sees a token (QA C3).
    fn gate_environment(
        &self,
        mut own: BTreeMap<String, String>,
        env: &BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        own.extend(
            env.iter()
                .map(|(name, value)| (name.clone(), value.clone())),
        );
        environment_for(&self.manifest, Consumer::Gate, &Env::from(own)).into_vars()
    }

    /// The build slot `[gate] slot` names, or none: when the manifest names none, or when
    /// this process already runs inside a held slot (`ZAF_SLOT_HELD` is set), so a nested
    /// run takes no second one.
    pub fn slot(&self) -> Option<Slot> {
        self.slot_unless(slot::held_here(), &slot::holder_here())
    }

    /// [`slot`](Self::slot) with whether a slot is already held and who the holder is given.
    pub fn slot_unless(&self, held: bool, holder: &str) -> Option<Slot> {
        let prefix = self.manifest.gate.as_ref()?.slot.as_ref()?;
        (!held).then(|| Slot::new(prefix.as_ref(), &self.state_dir(), holder))
    }

    /// The shell that runs a task's named tests in `dir` with `env` set: the `[gate] tests`
    /// level, so inside the build slot when `[gate] slot` names one, and in the gate's
    /// environment ([`gate_environment`](Self::gate_environment)).
    pub fn tests_shell_in_with_env(
        &self,
        dir: &Path,
        env: &BTreeMap<String, String>,
    ) -> Box<dyn Shell> {
        self.tests_shell_in_from(dir, own_environment(), env)
    }

    /// [`tests_shell_in_with_env`](Self::tests_shell_in_with_env) with `own` standing for
    /// zaf's own environment.
    fn tests_shell_in_from(
        &self,
        dir: &Path,
        own: BTreeMap<String, String>,
        env: &BTreeMap<String, String>,
    ) -> Box<dyn Shell> {
        self.tests_shell_via(dir, own, env, self.container_runtime())
    }

    /// [`tests_shell_in_from`](Self::tests_shell_in_from) with the container `runtime` handed
    /// over (`None` runs on the host), so a test stands a fake in for it.
    fn tests_shell_via(
        &self,
        dir: &Path,
        own: BTreeMap<String, String>,
        env: &BTreeMap<String, String>,
        runtime: Option<Box<dyn ContainerRuntime>>,
    ) -> Box<dyn Shell> {
        let version = build_version(&own);
        let environment = self.gate_environment(own, env);
        Box::new(
            SystemShell::new(dir, SHELL_TIMEOUT)
                .with_launcher(self.container_launcher(runtime, version, dir, &environment))
                .with_environment(environment)
                .with_slot(self.slot(), "tests"),
        )
    }

    /// The manifest's `[env]` table with `{root}` the absolute project root, and `{version}` and
    /// `{release}` the number and the key of the release `version` names, any of its names
    /// (0.6.6 design D8, D31a): a release with no number leaves `{version}` out. With none given,
    /// a value naming either is left out.
    pub fn project_env(&self, version: Option<&str>) -> BTreeMap<String, String> {
        crate::app::actions::run_env(&self.root, &self.manifest, version, None)
    }

    /// The runner `[runners.<name>]` declares.
    pub fn runner(&self, name: &RunnerName) -> Result<Box<dyn Runner>, CompositionError> {
        self.build_runner(name, None)
    }

    /// The runner `[runners.<name>]` declares, with `{model}` in its command set to `model`.
    pub fn runner_with_model(
        &self,
        name: &RunnerName,
        model: &ModelName,
    ) -> Result<Box<dyn Runner>, CompositionError> {
        self.build_runner(name, Some(model))
    }

    /// The command line `[runners.<name>]` runs for `request`, with `{model}` set to `model`
    /// where given, `{root}` the request's folder (the keeper's ask run, so its `--add-dir`
    /// grants that folder and no other) and `{prompt}` and `{dir}` filled; nothing is run.
    /// What `zaf ask` hands the launcher for a rung of its ladder.
    pub fn runner_line(
        &self,
        name: &RunnerName,
        model: Option<&ModelName>,
        request: &RunRequest,
    ) -> Result<String, CompositionError> {
        Ok(self
            .process_runner_in(name, model, None, None, &request.dir)?
            .command_line(request))
    }

    /// The runner a role launches through: `[runners.claude]` with `{model}` and `{effort}`
    /// from `[roles.<role>]`, run inside the role's profile (`CLAUDE_CONFIG_DIR` set to
    /// [`profile_dir`](Self::profile_dir) for requests carrying that profile).
    pub fn runner_for_role(&self, role: &RoleName) -> Result<Box<dyn Runner>, CompositionError> {
        Ok(Box::new(self.role_runner(role)?))
    }

    /// The runner the tick starts a planning or challenger instance through: the one launcher
    /// (0.6.1 D9), as `zaf launch <role> --dir <the request's folder> --prompt <the prompt>`
    /// run by `zaf`, the binary at that path, from the project root, so it finds the manifest
    /// wherever the state folder lies. The launcher gives the instance its key, its environment
    /// without a token and its recorded group; this runner keeps what the tick reads of a run:
    /// the transcript in `report.md`, the holder and `[runners.claude]`'s time bound. A role
    /// whose own runner cannot be built ([`runner_for_role`](Self::runner_for_role)) is refused
    /// here, before anything starts.
    pub fn launcher_for_role(
        &self,
        role: &RoleName,
        zaf: &Path,
    ) -> Result<Box<dyn Runner>, CompositionError> {
        let line = self.launch_line(role, zaf)?;
        let section = self
            .manifest
            .runners
            .get(&RunnerName::from(ROLE_RUNNER))
            .ok_or_else(|| CompositionError::NoRunner(RunnerName::from(ROLE_RUNNER)))?;
        Ok(Box::new(ProcessRunner::new(
            CommandLine::from(line),
            Duration::from_secs(section.timeout_minutes * 60),
        )))
    }

    /// The template of the `zaf launch` line the tick runs for `role`, `{dir}` and `{prompt}`
    /// left for the run to fill: the one place that decides it, which the dry run prints too.
    /// A role whose own runner cannot be built is refused.
    pub fn launch_line(&self, role: &RoleName, zaf: &Path) -> Result<String, CompositionError> {
        self.role_runner(role)?;
        Ok(format!(
            "cd {} && exec {} launch {} --dir {{dir}} --prompt {{prompt}}",
            single_quote(&self.root.to_string_lossy()),
            single_quote(&zaf.to_string_lossy()),
            single_quote(role.as_str()),
        ))
    }

    /// What [`runner_for_role`](Self::runner_for_role) would run for `request`, without
    /// running it: the command line and the environment it sets.
    pub fn role_launch(
        &self,
        request: &RunRequest,
    ) -> Result<(String, BTreeMap<String, String>), CompositionError> {
        self.role_launch_in(request, &self.root)
    }

    /// What `zaf launch` runs for `request`: [`role_launch`](Self::role_launch) with `{root}`
    /// set to `root`, the instance's workspace, so the line never names the project root (0.6.1
    /// QA C7). The command line and the environment the runner sets; nothing is run.
    pub fn role_launch_in(
        &self,
        request: &RunRequest,
        root: &Path,
    ) -> Result<(String, BTreeMap<String, String>), CompositionError> {
        self.role_launch_granted(request, root, &[])
    }

    /// [`role_launch_in`](Self::role_launch_in) with a read grant for each of `readable`, the
    /// files and folders the launch may read beyond `{root}` ([`read_grants`]), added by zaf so a
    /// manifest's runner command needs no grant of its own. A path not in `readable` is granted
    /// nothing.
    pub fn role_launch_granted(
        &self,
        request: &RunRequest,
        root: &Path,
        readable: &[PathBuf],
    ) -> Result<(String, BTreeMap<String, String>), CompositionError> {
        let runner = self.role_runner_granted(&request.role, root, readable)?;
        Ok((runner.command_line(request), runner.env_for(request)))
    }

    fn role_runner(&self, role: &RoleName) -> Result<ProcessRunner, CompositionError> {
        self.role_runner_granted(role, &self.root, &[])
    }

    /// The role's runner with `{root}` set to `root`, `{model}`, `{effort}` and `{turns}` from
    /// `[roles.<role>]`, and a read grant for each of `readable`, ahead of the role's tool limit,
    /// which ends the line.
    fn role_runner_granted(
        &self,
        role: &RoleName,
        root: &Path,
        readable: &[PathBuf],
    ) -> Result<ProcessRunner, CompositionError> {
        let section = self
            .manifest
            .roles
            .get(role)
            .ok_or_else(|| CompositionError::NoRole(role.clone()))?;
        let mut runner = self.process_runner_in(
            &RunnerName::from(ROLE_RUNNER),
            Some(&section.model),
            Some(section.effort),
            Some(section.turns),
            root,
        )?;
        if !readable.is_empty() {
            runner = runner.with_command_suffix(&read_grants(readable));
        }
        if let Some((flag, limit)) = tool_limit(role, &section.disallowed_tools) {
            // The limit must hold where zaf can test it: a command it might not land on is
            // refused before anything is launched. `process_runner` found the runner above.
            let template = self
                .manifest
                .runners
                .get(&RunnerName::from(ROLE_RUNNER))
                .map(|section| section.command.to_string())
                .unwrap_or_default();
            if let Some(found) = template
                .chars()
                .find(|character| ENDS_OR_WRAPS_A_COMMAND.contains(character))
            {
                return Err(CompositionError::ToolLimitMisplaced {
                    found: found.escape_default().to_string(),
                    role: role.clone(),
                    flag,
                });
            }
            runner = runner.with_command_suffix(&limit);
        }
        Ok(self
            .profile_env(section.profile)
            .into_iter()
            .fold(runner, |runner, (name, value)| {
                runner.with_profile_env(section.profile, name, value)
            }))
    }

    /// What an instance of `profile` runs with for its profile: `CLAUDE_CONFIG_DIR` at
    /// [`profile_dir`](Self::profile_dir), and with `[profiles] home = "own"` the HOME the profile
    /// gives it (0.6.1 D12). The runner sets these; it builds no path itself.
    pub fn profile_env(&self, profile: Profile) -> BTreeMap<String, String> {
        let mut env = profile::home_env(&self.state_dir(), profile, &self.manifest);
        env.insert(
            CONFIG_DIR_VAR.to_owned(),
            self.profile_dir(profile).to_string_lossy().into_owned(),
        );
        env
    }

    fn build_runner(
        &self,
        name: &RunnerName,
        model: Option<&ModelName>,
    ) -> Result<Box<dyn Runner>, CompositionError> {
        Ok(Box::new(self.process_runner(name, model, None)?))
    }

    /// The runner's command with `{root}` set to the project root (single-quoted for the
    /// shell) and `{model}` and `{effort}` filled where given; a placeholder left unfilled
    /// stays as written. `{prompt}` and `{dir}` are the runner's own, filled per run.
    fn process_runner(
        &self,
        name: &RunnerName,
        model: Option<&ModelName>,
        effort: Option<Effort>,
    ) -> Result<ProcessRunner, CompositionError> {
        self.process_runner_in(name, model, effort, None, &self.root)
    }

    /// [`process_runner`](Self::process_runner) with `{turns}` filled where given and `{root}`
    /// set to `root`.
    fn process_runner_in(
        &self,
        name: &RunnerName,
        model: Option<&ModelName>,
        effort: Option<Effort>,
        turns: Option<u32>,
        root: &Path,
    ) -> Result<ProcessRunner, CompositionError> {
        let section = self
            .manifest
            .runners
            .get(name)
            .ok_or_else(|| CompositionError::NoRunner(name.clone()))?;
        let mut command = section.command.to_string();
        if let Some(model) = model {
            command = command.replace("{model}", model.as_ref());
        }
        if let Some(effort) = effort {
            command = command.replace("{effort}", &effort.to_string());
        }
        if let Some(turns) = turns {
            command = command.replace("{turns}", &turns.to_string());
        }
        command = command.replace("{root}", &single_quote(&root.to_string_lossy()));
        let timeout = Duration::from_secs(section.timeout_minutes * 60);
        Ok(ProcessRunner::new(CommandLine::from(command), timeout))
    }

    /// This machine's processes: the same for every project, whatever its manifest says.
    pub fn processes(&self) -> Box<dyn Processes> {
        Box::new(MachineProcesses)
    }

    /// A shell that runs command lines at the project root.
    pub fn shell(&self) -> Box<dyn Shell> {
        Box::new(SystemShell::new(&self.root, SHELL_TIMEOUT))
    }

    /// A shell that runs command lines in `dir` with `env` set on every line, on top of the
    /// inherited environment.
    pub fn shell_in_with_env(&self, dir: &Path, env: &BTreeMap<String, String>) -> Box<dyn Shell> {
        Box::new(SystemShell::new(dir, SHELL_TIMEOUT).with_env(env.clone()))
    }
}

/// The read grants a launch carries for `readable`, each single-quoted for the shell: a folder as
/// `--add-dir <folder>`, a file as `--allowedTools 'Read(//<file>)'`, a read rule for that file
/// alone, since `--add-dir` takes folders only. Each path is granted as given, made absolute, and
/// no other path is: a file beside a granted one stays closed.
pub fn read_grants(readable: &[PathBuf]) -> String {
    let mut line = String::new();
    for path in readable {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.clone());
        let spelled = path.to_string_lossy();
        let grant = if path.is_file() {
            // The extra leading `/` is Claude Code's "from the file system's root".
            format!(
                " --allowedTools {}",
                single_quote(&format!("Read(/{spelled})"))
            )
        } else {
            format!(" --add-dir {}", single_quote(&spelled))
        };
        line.push_str(&grant);
    }
    line
}

/// The tool limit a role's launch carries at the end of its command, with its first flag; `None`
/// for a role that has none.
///
/// The challenger loses the shell, the web and every write (D22). The Bookkeeper gets only reads
/// and zaf's own server (0.6.2 D4): `--strict-mcp-config` with an `--mcp-config` naming that
/// server alone, so no other server starts, the repository's `.mcp.json` included.
///
/// Interface: bookkeeper.tools, the Bookkeeper's launch flags, which its launch carries.
fn tool_limit(
    role: &RoleName,
    manifest_limits: &[crate::manifest::ToolName],
) -> Option<(&'static str, String)> {
    match role.as_str() {
        BOOKKEEPER_ROLE => {
            let servers = format!(
                r#"{{"mcpServers":{{"{}":{}}}}}"#,
                profile::ZAF_MCP_NAME,
                profile::ZAF_MCP_ENTRY
            );
            // `--mcp-config` is last: it takes every word after it.
            Some((
                "--tools",
                format!(
                    " --tools {} --strict-mcp-config --mcp-config {}",
                    BOOKKEEPER_TOOLS.join(","),
                    single_quote(&servers)
                ),
            ))
        }
        // Every other role: the pack's list and the manifest's together. Last on the line: the
        // flag takes every word after it.
        name => {
            let tools = crate::manifest::RoleSection::tool_limits(name, manifest_limits);
            (!tools.is_empty()).then(|| {
                let names: Vec<&str> = tools.iter().map(AsRef::as_ref).collect();
                (
                    "--disallowedTools",
                    format!(" --disallowedTools {}", names.join(" ")),
                )
            })
        }
    }
}

/// The release the build builds toward, as zaf's environment `own` names it; none when it
/// names none.
fn build_version(own: &BTreeMap<String, String>) -> Option<String> {
    own.get(VERSION_VAR)
        .filter(|version| !version.is_empty())
        .cloned()
}

/// zaf's own environment, as a child would inherit it: the base [`environment_for`] shapes. A
/// name or a value that is not UTF-8 cannot be held by an [`Env`], so it is left out.
fn own_environment() -> BTreeMap<String, String> {
    std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}

/// Whether two doors reach the same repository on the same instance with the same token
/// variable, so what one's doctor checks asked holds for the other.
fn shares(one: &ForgejoApi, other: &ForgejoApi) -> bool {
    one.url()
        .as_str()
        .eq_ignore_ascii_case(other.url().as_str())
        && one.repo() == other.repo()
        && one.token_env() == other.token_env()
}

/// The path with `.` and `..` folded away lexically, so `a/../b` compares as `b`.
fn normalized(path: &Path) -> PathBuf {
    let mut folded = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !folded.pop() {
                    folded.push(component);
                }
            }
            other => folded.push(other),
        }
    }
    folded
}

#[cfg(test)]
mod tests;
