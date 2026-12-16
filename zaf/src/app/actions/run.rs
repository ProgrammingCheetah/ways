//! Running an action: the one runner every caller uses (docs/zaf-actions.md §3, §5).
//!
//! The file runs in the caller's directory with its arguments as given and the caller's
//! environment plus the `ZAF_*` of §3. Everything it writes goes to a log of its own. A run
//! past its time bound is killed with all its children, nested runs included. What comes back
//! says whether the body ran: [`RunResult::NotRun`] and exit 125 mean it never did, so a caller
//! never reads a refusal as a declared code.
//!
//! An action that declares `terminal: yes` keeps the caller's terminal instead ([`StdioPlan`]):
//! its stdin, stdout and stderr are zaf's, it stays in zaf's process group so the terminal lets it
//! read, its log holds one line saying so, and only a bound it declares itself applies. It runs
//! only when the caller has a terminal ([`Terminal`]), never as a hook. A caller that holds a
//! pseudo-terminal (the chair's phase pane) hands over its side as a plain file descriptor
//! ([`PtySide`]): the body gets it as stdin, stdout, stderr and controlling terminal, in a session
//! of its own, so this layer names no terminal crate.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::{BorrowedFd, OwnedFd, RawFd};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use super::caller::Caller;
use super::metadata::{ActionKind, ActionMetadata, parse};
use super::phase::{Phase, derive_phase, gather_phase_facts};
use super::records::{SliceRecords, end_records_after, end_records_before, keep_hand_back};
use super::resolve::{
    GIT_SUFFIX, HOOKS_DIR, ResolveError, Resolved, Tier, can_shadow, check_name, hook_file,
    hook_file_in, list_for, resolve_for, resolve_in_for, same_file,
};
use super::slice_env::{SliceContext, SliceEnv, VERSION_VAR};
use crate::adapters::process;
use crate::app::environment::{Consumer, Env, environment_for};
use crate::composition::{ZAF_HOME_VAR, default_state_dir};
use crate::domain::{DeliverableId, TicketId, without_deleted};
use crate::manifest::{Manifest, VcsKind, VcsSection};
use crate::ports::{LockPlan, SessionLock};

/// The exit code of a body that never ran; no action may declare it.
pub const NOT_RUN_EXIT: u8 = 125;

/// The exit code of a run past its time bound.
pub const TIMEOUT_EXIT: u8 = 2;

/// The reason of a `NOT_RUN` for a name no tier provides. A verb that names the action it needs
/// tells this reason from every other by comparing against it.
pub const NO_SUCH_ACTION: &str = "no such action";

/// A call this deep starts nothing: a body calling itself stops here.
pub const MAX_DEPTH: u32 = 8;

/// The project root, unset outside a project.
pub const ROOT_VAR: &str = "ZAF_ROOT";

/// The project's state folder, from `[state] root`; unset outside a project (0.6.1 D8, I9).
pub const STATE_VAR: &str = "ZAF_STATE";

/// The project's workspaces folder, from `[workspaces] path`; unset outside a project (0.6.1 D8,
/// I9).
pub const WORKSPACES_VAR: &str = "ZAF_WORKSPACES";

/// Where a project keeps zaf's own folders, as its actions find them: the state folder in
/// [`STATE_VAR`] and the workspaces folder in [`WORKSPACES_VAR`], so no action names a `.zaf`
/// path of its own. Built by [`Composition::action_places`](crate::composition::Composition::action_places).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionPlaces {
    /// The state folder: `Composition::state_dir`.
    pub state: PathBuf,
    /// The workspaces folder: `[workspaces] path` under the project root.
    pub workspaces: PathBuf,
}

/// The project's VCS: `jj` or `git`, from the manifest's `[vcs] kind`; unset without one.
pub const VCS_VAR: &str = "ZAF_VCS";

/// The `git` or `jj` the actions run: the manifest's `[vcs] program`, else the kind's own; unset
/// without a `[vcs]`.
pub const VCS_PROGRAM_VAR: &str = "ZAF_VCS_PROGRAM";

/// How many times an action tries a refused remote command again: `[vcs] retries`, else 3; unset
/// without a `[vcs]`.
pub const VCS_RETRIES_VAR: &str = "ZAF_VCS_RETRIES";

/// The seconds between two tries: `[vcs] retry_wait_seconds`, else 30; unset without a `[vcs]`.
pub const VCS_RETRY_WAIT_VAR: &str = "ZAF_VCS_RETRY_WAIT";

/// The action's name.
pub const ACTION_VAR: &str = "ZAF_ACTION";

/// How many `zaf do` calls are above this one.
pub const DEPTH_VAR: &str = "ZAF_DEPTH";

/// The names of the running calls, outermost first: what a refusal at the depth bound names.
pub const CHAIN_VAR: &str = "ZAF_ACTION_CHAIN";

/// The running action's log: where a nested call writes the path of its own.
pub const LOG_VAR: &str = "ZAF_ACTION_LOG";

/// The prefix of the variables that carry an action's own settings (`[actions.<name>]`).
pub const SETTING_PREFIX: &str = "ZAF_SETTING_";

/// The variable a setting reaches its action's run as: the key upper-cased, `-` written as `_`,
/// after [`SETTING_PREFIX`]. `None` for a key no variable can carry (anything but letters, digits,
/// `-` and `_`, or empty).
pub fn setting_var(key: &str) -> Option<String> {
    let carries = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    carries.then(|| {
        format!(
            "{SETTING_PREFIX}{}",
            key.to_ascii_uppercase().replace('-', "_")
        )
    })
}

/// The prefix of zaf's own variables, which no `[env]` name may start with.
const RESERVED_PREFIX: &str = "ZAF_";

/// What an executable action opens with: the kernel's marker for an interpreter line.
const SHEBANG: &[u8] = b"#!";

/// How [`CHAIN_VAR`] and a refusal join the names.
const CHAIN_SEPARATOR: &str = " > ";

/// The folder of a tier's home that holds the logs.
const LOGS_DIR: &str = "logs";

/// How often the run looks at the child.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Why a `terminal: yes` action does not run for a caller with no terminal.
pub const NO_TERMINAL: &str = "it needs a terminal, and this run has none";

/// Why a `terminal: yes` file does not run as a hook.
pub const HOOK_HAS_NO_TERMINAL: &str = "it needs a terminal, and a hook runs with no one there";

/// How many times a start is tried while the file is held open for writing.
const BUSY_TRIES: u32 = 5;

/// How long a start waits before trying a busy file again.
const BUSY_WAIT: Duration = Duration::from_millis(50);

/// How a run ended, in the words zaf prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display)]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
pub enum RunResult {
    /// The body ran and exited 0.
    Ok,
    /// The body ran and did not exit 0, or ran past its time bound.
    Fail,
    /// The body never ran.
    NotRun,
}

/// Whether the caller has a terminal: zaf's own stdin and stdout are both one, or a pseudo-terminal
/// it holds for the body. The CLI tells it, so a test can say either without a real terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminal {
    /// zaf's stdin and stdout are a terminal: someone may be there to answer.
    Present,
    /// One of them is not, as in a model's shell, a pipe or a detached launch: no one can answer.
    Absent,
    /// The caller holds a pseudo-terminal and draws it for someone who answers there: the chair's
    /// phase pane. A `terminal: yes` body runs on its side ([`StdioPlan::OnPty`]).
    Pty(PtySide),
}

/// The side of a pseudo-terminal a body runs on (the slave), as the plain file descriptor the
/// caller holds open for as long as the run lasts. The run takes copies of it and never closes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtySide(RawFd);

impl PtySide {
    /// The side open at `fd`, which the caller keeps open until the run returns.
    pub fn new(fd: RawFd) -> Self {
        Self(fd)
    }

    /// Its file descriptor.
    pub fn fd(self) -> RawFd {
        self.0
    }

    /// A copy of it, for one of the body's stdio streams.
    fn copy(self) -> io::Result<OwnedFd> {
        // SAFETY: the caller keeps the descriptor open for the whole run (`PtySide::new`), so it
        // is valid while it is borrowed here to be duplicated.
        unsafe { BorrowedFd::borrow_raw(self.0) }.try_clone_to_owned()
    }
}

/// What a run is for: the file is found by its own rules, and only an action may take the
/// terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunsAs {
    /// An action a caller named.
    Action,
    /// A hook, run on its event with no one there.
    Hook,
}

/// Where a body's stdin, stdout and stderr go, and what follows from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StdioPlan {
    /// The log takes stdout and stderr and stdin is empty, or holds what a hook is told. The body
    /// leads a process group of its own, so a kill takes all it started, and the manifest's bound
    /// applies when the file declares none.
    Logged,
    /// The body keeps zaf's stdin, stdout and stderr and stays in zaf's process group, the one the
    /// terminal lets read. Its log holds one line saying it ran here, and only a bound the file
    /// declares applies: a person at the terminal takes the time they take.
    OnTerminal,
    /// The body's stdin, stdout and stderr are the caller's pseudo-terminal side, which is also its
    /// controlling terminal, in a session (and process group) of its own: a hang-up or a resize
    /// reaches it as from a terminal. Its log holds one line saying so, and only a bound the file
    /// declares applies, as on the terminal.
    OnPty(PtySide),
}

impl StdioPlan {
    /// The minutes the run may take, none for no bound: what the file declares, else the
    /// manifest's `default` for a logged run, else none.
    pub fn time_bound(self, declared: Option<u64>, default: u64) -> Option<u64> {
        match self {
            Self::Logged => Some(declared.unwrap_or(default)),
            Self::OnTerminal | Self::OnPty(_) => declared,
        }
    }

    /// Whether the body leads a process group of its own, so a kill takes the whole group.
    fn leads_group(self) -> bool {
        !matches!(self, Self::OnTerminal)
    }
}

/// The plan for a body whose file declares `metadata`, run as `runs_as` for a caller with or
/// without a terminal. A file without `terminal: yes` is logged; one with it is on the terminal (on
/// the caller's pseudo-terminal when it holds one), or refused with the words of the `NOT_RUN` line
/// when the run is a hook or the caller has no terminal.
pub fn stdio_plan(
    metadata: &ActionMetadata,
    runs_as: RunsAs,
    terminal: Terminal,
) -> Result<StdioPlan, &'static str> {
    if !metadata.terminal {
        return Ok(StdioPlan::Logged);
    }
    match (runs_as, terminal) {
        (RunsAs::Hook, _) => Err(HOOK_HAS_NO_TERMINAL),
        (RunsAs::Action, Terminal::Absent) => Err(NO_TERMINAL),
        (RunsAs::Action, Terminal::Present) => Ok(StdioPlan::OnTerminal),
        (RunsAs::Action, Terminal::Pty(side)) => Ok(StdioPlan::OnPty(side)),
    }
}

/// Where a call sits among the calls above it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Nesting {
    /// How many `zaf do` calls are above this one.
    pub above: u32,
    /// Their names, outermost first.
    pub chain: Vec<String>,
    /// The log of the call right above this one.
    pub outer_log: Option<PathBuf>,
}

impl Nesting {
    /// Reads the variables a running action leaves for a call from its body. A depth that is
    /// no number is an error: the guard fails closed rather than starting from zero.
    pub fn from_env() -> Result<Self, String> {
        let Some(depth) = std::env::var_os(DEPTH_VAR) else {
            return Ok(Self::default());
        };
        let depth = depth
            .to_str()
            .and_then(|depth| depth.parse::<u32>().ok())
            .ok_or_else(|| format!("{DEPTH_VAR} is {depth:?}, not a number"))?;
        let chain = std::env::var(CHAIN_VAR)
            .or_else(|_| std::env::var(ACTION_VAR))
            .unwrap_or_default();
        Ok(Self {
            above: depth.saturating_add(1),
            chain: chain
                .split(CHAIN_SEPARATOR)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect(),
            outer_log: std::env::var_os(LOG_VAR).map(PathBuf::from),
        })
    }
}

/// The action a `[forbidden]` command names, when it is a `zaf do` line: `zaf do land`,
/// `zaf do --tier machine land` and `zaf --more do land 12` all name `land`. Flags anywhere
/// before the name are skipped (`--tier` takes a value); `None` for any other command, and for a
/// bare `zaf do`, which names no action.
pub fn forbidden_action(command: &str) -> Option<&str> {
    let mut words = command.split_whitespace();
    if words.next()? != "zaf" {
        return None;
    }
    let mut after_do = false;
    while let Some(word) = words.next() {
        match word {
            "--tier" => {
                words.next();
            }
            flag if flag.starts_with('-') => {}
            "do" if !after_do => after_do = true,
            _ if !after_do => return None,
            name => return Some(name),
        }
    }
    None
}

/// The refusal of a forbidden name (docs/zaf-actions.md §5): an instance calling `name` when no
/// `zaf do` is above the call. The merge paths are forbidden to every profile, yet their action
/// bodies still run nested inside `slice-merge` and `release`, where the permission layer does
/// not see them. The Engineer is under no profile and is never refused. Returns the words of
/// the `NOT_RUN` line.
pub fn refuse_forbidden<'a>(
    name: &str,
    forbidden: impl IntoIterator<Item = &'a str>,
    caller: &Caller,
    nesting: &Nesting,
) -> Option<String> {
    caller.role()?;
    if nesting.above > 0 {
        return None;
    }
    forbidden
        .into_iter()
        .filter_map(forbidden_action)
        .any(|forbidden| forbidden == name)
        .then(|| format!("forbidden for {caller}"))
}

/// The action that holds zaf's own model login (0.6.3, D58).
const LOGIN_ACTION: &str = "login";

/// The refusal of the `login` action to an instance, brokered or not, whatever its tier or mode,
/// nested calls included: zaf reads the token by its own locked call, which does not come through
/// here. The git version's file name is the same action, and a file system that folds case finds
/// it under any case. Returns the words of the `NOT_RUN` line.
fn refuse_login(name: &str, caller: &Caller) -> Option<String> {
    caller.role()?;
    let name = name.to_ascii_lowercase();
    (name.strip_suffix(GIT_SUFFIX).unwrap_or(&name) == LOGIN_ACTION)
        .then(|| format!("not permitted for {caller}"))
}

/// One run to make.
#[derive(Debug, Clone)]
pub struct RunRequest<'a> {
    /// The action's name.
    pub name: &'a str,
    /// The arguments, as given.
    pub args: &'a [OsString],
    /// The caller's directory.
    pub cwd: &'a Path,
    /// The project root; `None` outside a project, where only the machine's actions exist.
    pub project_root: Option<&'a Path>,
    /// The project's state and workspaces folders, set on the body as `ZAF_STATE` and
    /// `ZAF_WORKSPACES`; `None` (no project) sets neither and removes those the caller held.
    pub places: Option<ActionPlaces>,
    /// The zaf home.
    pub home: &'a Path,
    /// `[actions] timeout_minutes`, for a file that declares no `timeout`.
    pub timeout_minutes: u64,
    /// How long one minute of a time bound lasts: [`MINUTE`] for every real run, shorter in
    /// a test that watches a kill without waiting for one.
    pub minute: Duration,
    /// Where this call sits.
    pub nesting: Nesting,
    /// Who asks: the file's mode decides for them before anything starts.
    pub caller: Caller,
    /// `zaf do --tier machine`: look in this tier alone, skipping the other. `None` takes the
    /// first tier that has the name. Only the tier is skipped: the mode check applies as ever.
    pub only: Option<Tier>,
    /// What names a task's slice and the integration branch; `None` outside a project, where
    /// `ZAF_BASE` is unset and a `target: task` action starts nothing.
    pub slice: Option<SliceContext<'a>>,
    /// The manifest's `[env]` with its placeholders filled: set on the body on top of the
    /// inherited environment, a name here replacing an inherited one. Empty outside a project.
    pub env: BTreeMap<String, String>,
    /// The project's manifest, whose `[environment.actions]` shapes the body's environment before
    /// zaf's variables are added (D12 of 0.6.1); `None` outside a project, where there is no table
    /// and the body gets the inherited environment as it is.
    pub manifest: Option<&'a Manifest>,
    /// Whether the caller has a terminal: a `terminal: yes` action runs only when it does.
    pub terminal: Terminal,
    /// The phase run folder the run is a step of, set on the body as `ZAF_RUN` so a question it
    /// raises is recorded in that run, and who is told the body's process once it has started;
    /// `None` keeps whatever the caller's environment holds.
    pub run: Option<RunStep<'a>>,
    /// The phase a `zaf begin` run carries, set on the body as the `ZAF_PHASE*` variables; `None`
    /// for every other run, which then sets none of them. Only [`RunRequest::with_phase`] sets it.
    pub phase: Option<PhaseEnv>,
    /// The manifest's `[vcs]`: its kind set on the body as `ZAF_VCS`, its program, retries and wait
    /// as `ZAF_VCS_PROGRAM`, `ZAF_VCS_RETRIES` and `ZAF_VCS_RETRY_WAIT`; `None` (no `[vcs]`, or no
    /// project) sets none of them and removes those the caller held. On a git project a name also
    /// resolves to its `<name>.git` first and passes over a file marked `vcs: jj` (a hook never
    /// does).
    pub vcs: Option<VcsSection>,
    /// The settings of the action being run (`[actions.<name>]`), key and value: each reaches the
    /// body as `ZAF_SETTING_<KEY>` ([`setting_var`]), and no other `ZAF_SETTING_*` variable does,
    /// the caller's own included. Empty for an action with no table.
    pub settings: BTreeMap<String, String>,
}

impl RunRequest<'_> {
    /// The manifest's `[vcs] kind`; none without a `[vcs]`.
    pub fn vcs_kind(&self) -> Option<VcsKind> {
        self.vcs.as_ref().map(|vcs| vcs.kind)
    }

    /// The project's state folder, where the run's log and the slice records go: the places'
    /// `state`, else the default state folder of the project root; none outside a project.
    pub fn state_dir(&self) -> Option<PathBuf> {
        match (&self.places, self.project_root) {
            (Some(places), _) => Some(places.state.clone()),
            (None, Some(root)) => Some(default_state_dir(root)),
            (None, None) => None,
        }
    }

    /// This run, carrying `phase`'s environment: `with_phase(PhaseEnv)`.
    #[must_use]
    pub fn with_phase(mut self, phase: PhaseEnv) -> Self {
        self.phase = Some(phase);
        self
    }
}

/// The pull request's head the land phase was derived at. Set by zaf on a run of the land phase
/// alone and passed through every nested `zaf do`; the manifest's `[env]` cannot set it.
pub const HEAD_VAR: &str = "ZAF_HEAD";

/// The phase's name: `design`, `objectives`, and so on.
pub const PHASE_VAR: &str = "ZAF_PHASE";

/// The release's folder, absolute.
pub const RELEASE_DIR_VAR: &str = "ZAF_RELEASE_DIR";

/// The file a phase reads its input from; set only when the phase has one (objectives and design).
pub const PHASE_INPUT_VAR: &str = "ZAF_PHASE_INPUT";

/// The file `zaf begin ready` writes when the session judges its document done; set only when
/// someone watches for it (the chair's phase pane), which then ends the session.
pub const READY_VAR: &str = "ZAF_READY";

/// The header of a boxed phase session's opening prompt (0.6.5 D40); set only on such a session.
pub const HEADER_VAR: &str = "ZAF_PHASE_HEADER";

/// The Deliverable a reopened Understanding changes, as `DL<n>`; set only on a reopen.
pub const DELIVERABLE_VAR: &str = "ZAF_DELIVERABLE";

/// What an action run for a release phase is told (docs/zaf-actions.md §3, epic #92 §5):
/// `PhaseEnv { version, phase, release_dir, input: Option<PathBuf>, ready: Option<PathBuf>,
/// deliverable: Option<DeliverableId> }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhaseEnv {
    /// The release the branches build toward: `ZAF_VERSION`.
    pub version: String,
    /// The phase's name: `ZAF_PHASE`.
    pub phase: String,
    /// The release's folder: `ZAF_RELEASE_DIR`, made absolute when it is not.
    pub release_dir: PathBuf,
    /// The input file: `ZAF_PHASE_INPUT`, set only when the phase has one (objectives: the
    /// folder's `understanding.md`; design: the signed objectives).
    pub input: Option<PathBuf>,
    /// The ready file: `ZAF_READY`, set only when a caller watches for it (the chair).
    pub ready: Option<PathBuf>,
    /// The Deliverable a reopened Understanding changes: `ZAF_DELIVERABLE`, as `DL<n>`; unset
    /// when none (0.6.4 D12, I5).
    pub deliverable: Option<DeliverableId>,
    /// The box a planning phase's session runs in (0.6.5 D37); `None` runs it unboxed.
    pub lock: Option<SessionBox>,
    /// The header of the session's opening prompt: `ZAF_PHASE_HEADER`, set only on a boxed
    /// session (0.6.5 D40).
    pub header: Option<String>,
}

/// The lock that puts a phase action in its box, shared by every run that carries it.
#[derive(Clone)]
pub struct SessionBox(pub std::sync::Arc<dyn SessionLock + Send + Sync>);

impl std::fmt::Debug for SessionBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SessionBox")
    }
}

impl PartialEq for SessionBox {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SessionBox {}

/// The phases whose session runs in the box (D37): the planning ones.
const BOXED_PHASES: [&str; 3] = ["understanding", "objectives", "design"];

impl PhaseEnv {
    /// This phase's environment with `lock` putting its action in the box.
    #[must_use]
    pub fn with_lock(mut self, lock: SessionBox) -> Self {
        self.lock = Some(lock);
        self
    }

    /// This phase's environment with `ZAF_PHASE_HEADER` holding `header`.
    #[must_use]
    pub fn with_header(mut self, header: String) -> Self {
        self.header = Some(header);
        self
    }

    /// This phase's environment with `ZAF_READY` naming `file`, which the caller watches for.
    #[must_use]
    pub fn with_ready(mut self, file: PathBuf) -> Self {
        self.ready = Some(file);
        self
    }

    /// This phase's environment with `ZAF_DELIVERABLE` naming `id`, the Deliverable a reopened
    /// Understanding changes.
    #[must_use]
    pub fn with_deliverable(mut self, id: DeliverableId) -> Self {
        self.deliverable = Some(id);
        self
    }

    /// Puts the variables on `command`.
    fn apply(&self, command: &mut Command) {
        let release_dir =
            std::path::absolute(&self.release_dir).unwrap_or_else(|_| self.release_dir.clone());
        command
            .env(VERSION_VAR, &self.version)
            .env(PHASE_VAR, &self.phase)
            .env(RELEASE_DIR_VAR, release_dir);
        match &self.input {
            Some(input) => command.env(PHASE_INPUT_VAR, input),
            None => command.env_remove(PHASE_INPUT_VAR),
        };
        match &self.ready {
            Some(ready) => command.env(READY_VAR, ready),
            None => command.env_remove(READY_VAR),
        };
        match &self.deliverable {
            Some(id) => command.env(DELIVERABLE_VAR, id.as_str()),
            None => command.env_remove(DELIVERABLE_VAR),
        };
        match &self.header {
            Some(header) => command.env(HEADER_VAR, header),
            None => command.env_remove(HEADER_VAR),
        };
    }
}

/// The phase run folder a run is a step of (the tick's inline run of a `zaf`-kind action), and who
/// is told the body's process id as soon as the body has started, before the run waits on it: the
/// tick records it, so the run reads as running while its body lives, whatever becomes of the
/// tick.
#[derive(Clone, Copy)]
pub struct RunStep<'a> {
    /// The run folder, set on the body as `ZAF_RUN`; none for a caller that only wants the pid
    /// (`zaf begin window`), which then leaves `ZAF_RUN` as the body inherits it.
    pub dir: Option<&'a Path>,
    /// The head Land was derived at, set on the body as `ZAF_HEAD` for a run of the land phase;
    /// `None` for any other phase, whose body then has none.
    pub head: Option<&'a str>,
    /// Told the body's process id once it has started.
    pub started: &'a dyn Fn(u32),
}

impl std::fmt::Debug for RunStep<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RunStep")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

/// One minute of a time bound.
pub const MINUTE: Duration = Duration::from_secs(60);

/// What a run came to.
#[derive(Debug, Clone, PartialEq)]
pub struct RunOutcome {
    /// `OK`, `FAIL` or `NOT_RUN`.
    pub result: RunResult,
    /// The action's name.
    pub name: String,
    /// The tier the file is in; `None` when no file was found.
    pub tier: Option<Tier>,
    /// The exit code the caller passes on.
    pub exit: u8,
    /// What the code means, `undeclared` when the file does not say, why for a body that
    /// never ran; `None` on `OK`.
    pub meaning: Option<String>,
    /// How long the body ran.
    pub seconds: f64,
    /// The log; `None` for a body that never ran.
    pub log: Option<PathBuf>,
    /// Whether the body ran on the terminal, or on a caller's pseudo-terminal: what it wrote went
    /// there and never to the log, so a `FAIL` quotes no lines of it.
    pub on_terminal: bool,
}

impl RunOutcome {
    /// A body that never ran, for a caller refused before it could ask for a run.
    pub fn not_run(name: &str, tier: Option<Tier>, reason: String) -> Self {
        Self {
            result: RunResult::NotRun,
            name: name.to_owned(),
            tier,
            exit: NOT_RUN_EXIT,
            meaning: Some(reason),
            seconds: 0.0,
            log: None,
            on_terminal: false,
        }
    }

    /// The one line a run prints, `None` on `OK`.
    pub fn headline(&self) -> Option<String> {
        let Self {
            name,
            exit,
            meaning,
            log,
            ..
        } = self;
        let meaning = meaning.as_deref().unwrap_or_default();
        match self.result {
            RunResult::Ok => None,
            RunResult::NotRun => Some(format!("{}: {meaning}", self.prefix(name))),
            RunResult::Fail => {
                let log = log.as_deref().unwrap_or(Path::new("")).display();
                Some(format!(
                    "{}: exit {exit}, {meaning}, log {log}",
                    self.prefix(name)
                ))
            }
        }
    }

    fn prefix(&self, name: &str) -> String {
        format!("{} {name}", self.result)
    }
}

/// One line of `zaf do`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedAction {
    /// The name.
    pub name: String,
    /// The tier it resolves to.
    pub tier: Tier,
    /// Its description; for a file without valid metadata, what is wrong with it.
    pub description: String,
    /// Its declared kind; none for a file without valid metadata or without a `kind`.
    pub kind: Option<ActionKind>,
    /// Whether it declares `terminal: yes`; false for a file without valid metadata.
    pub terminal: bool,
}

/// The file a name resolves to; outside a project only the machine's tier exists. With `only`,
/// that tier alone is looked in: the other is skipped, and a name it alone has resolves to
/// nothing. A file found this way shadows nothing, since the tier above it was never read.
fn find_action(
    vcs: Option<VcsKind>,
    project_root: Option<&Path>,
    home: &Path,
    name: &str,
    only: Option<Tier>,
) -> Result<Option<Resolved>, ResolveError> {
    match (only, project_root) {
        (Some(Tier::Project), None) => {
            check_name(name)?;
            Ok(None)
        }
        (Some(tier), root) => resolve_in_for(vcs, tier, root.unwrap_or(home), home, name),
        (None, Some(root)) => resolve_for(vcs, root, home, name),
        (None, None) => resolve_in_for(None, Tier::Machine, home, home, name),
    }
}

/// Whether `caller` may read a file whose metadata came out as `metadata`. Without metadata there
/// is no mode to grant anything, so a role is closed out; the Engineer, who repairs the file, is
/// not, and sees it to do so.
fn may_read(caller: &Caller, metadata: &Result<ActionMetadata, String>) -> bool {
    match metadata {
        Ok(metadata) => caller.permits_read(metadata.mode, &metadata.group),
        Err(_) => *caller == Caller::Engineer,
    }
}

/// Every name the tiers provide that `caller` may read, with its tier and description.
pub fn list_actions(
    vcs: Option<VcsKind>,
    project_root: Option<&Path>,
    home: &Path,
    caller: &Caller,
) -> Result<Vec<ListedAction>, ResolveError> {
    // `list` always reads a project tier. Outside a project it is pointed at a folder that
    // cannot be a project, so a `.zaf/actions` lying about is never taken for one.
    let no_project = home.join(super::resolve::ACTIONS_DIR);
    let found = list_for(vcs, project_root.unwrap_or(&no_project), home)?;
    Ok(found
        .into_iter()
        .filter_map(|found| {
            let metadata = read_metadata(&found.path);
            may_read(caller, &metadata).then(|| ListedAction {
                kind: metadata.as_ref().ok().and_then(|metadata| metadata.kind),
                terminal: metadata.as_ref().is_ok_and(|metadata| metadata.terminal),
                description: metadata.map_or_else(
                    |reason| format!("invalid metadata: {reason}"),
                    |metadata| metadata.description,
                ),
                name: found.name,
                tier: found.tier,
            })
        })
        .collect())
}

/// The bytes of the file `name` resolves to, when `caller` may read it. The decision is made on
/// the bytes returned, so an edit between the two cannot slip a file past its mode.
pub fn read_action(
    vcs: Option<VcsKind>,
    project_root: Option<&Path>,
    home: &Path,
    name: &str,
    only: Option<Tier>,
    caller: &Caller,
) -> Result<Vec<u8>, Refused> {
    let found = find_action(vcs, project_root, home, name, only)
        .map_err(|error| Refused::before_the_file(error.to_string()))?
        .ok_or_else(|| Refused::before_the_file(NO_SUCH_ACTION.to_owned()))?;
    let refused = |reason: String| Refused {
        tier: Some(found.tier),
        reason,
    };
    let bytes = fs::read(&found.path)
        .map_err(|error| refused(format!("cannot read {}: {error}", found.path.display())))?;
    if !may_read(caller, &metadata_in(&found.path, &bytes)) {
        return Err(refused(format!("not permitted for {caller}")));
    }
    Ok(bytes)
}

/// Runs the action, under the contract of §3, keeps what a slice name hands back and moves the
/// records of a slice that ended aside: a drop's before its body starts, a merge's after its body
/// exits 0. Every way a run can end is in the outcome.
pub fn run_action(request: &RunRequest<'_>) -> RunOutcome {
    end_records_after(
        request,
        keep_hand_back(
            request,
            run_body(request, find_action_of, RunsAs::Action, None),
        ),
    )
}

/// Runs the hook of one event, `request.name` being `hooks/<event>` (docs/zaf-actions.md §5.1): the
/// project's file, else the machine's, under the modes, the log and the time bound of an action,
/// with no slice and no phase. The one way a hook runs, since `zaf do` refuses its name. The log
/// ends with a line that holds the exit code, so the log alone says how the hook ended. A hook
/// leaves no slice record to keep or forget, and a file that declares `terminal: yes` is refused,
/// whatever `request.terminal` says: a hook runs with no one there.
pub fn run_hook(request: &RunRequest<'_>) -> RunOutcome {
    run_hook_with_input(request, None)
}

/// [`run_hook`] with `input` on the hook's stdin, for a hook that is told something (`post-phase`
/// gets the phase's outcome). A hook that does not read it is no error.
pub fn run_hook_with_input(request: &RunRequest<'_>, input: Option<&str>) -> RunOutcome {
    let outcome = run_body(request, find_hook_of, RunsAs::Hook, input);
    if let Some(log) = &outcome.log {
        let line = match outcome.result {
            RunResult::Ok | RunResult::Fail => {
                format!("zaf: {} exit {}\n", outcome.name, outcome.exit)
            }
            RunResult::NotRun => String::new(),
        };
        // A log that cannot take the line leaves the outcome as it was.
        let _ = OpenOptions::new()
            .append(true)
            .open(log)
            .and_then(|mut file| file.write_all(line.as_bytes()));
    }
    outcome
}

/// What finds the file of a run: an action by its name, a hook by its event.
type Lookup = fn(&RunRequest<'_>) -> Result<Option<Resolved>, ResolveError>;

/// The hook file of the request's `hooks/<event>`, in the project's tier first.
fn find_hook_of(request: &RunRequest<'_>) -> Result<Option<Resolved>, ResolveError> {
    let event = request
        .name
        .strip_prefix(HOOKS_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(request.name);
    match request.project_root {
        Some(root) => hook_file(root, request.home, event),
        None => hook_file_in(Tier::Machine, request.home, request.home, event),
    }
}

/// The file of the request's action, as [`find_action`] has it.
fn find_action_of(request: &RunRequest<'_>) -> Result<Option<Resolved>, ResolveError> {
    find_action(
        request.vcs_kind(),
        request.project_root,
        request.home,
        request.name,
        request.only,
    )
}

/// The run itself: the body from start to end, nothing kept of it.
fn run_body(
    request: &RunRequest<'_>,
    lookup: Lookup,
    runs_as: RunsAs,
    input: Option<&str>,
) -> RunOutcome {
    let started_at = Instant::now();
    let started = match start(request, lookup, runs_as, input) {
        Ok(started) => started,
        Err(refused) => return RunOutcome::not_run(request.name, refused.tier, refused.reason),
    };
    let Started {
        mut child,
        tier,
        metadata,
        log,
        limit_minutes,
        plan,
    } = started;
    if let Some(outer) = &request.nesting.outer_log {
        write_path_into(outer, request.name, &log);
    }
    let bound = limit_minutes.map(|minutes| request.minute.saturating_mul(saturated(minutes)));
    let ended = {
        // Held while the body has the terminal, and only then: zaf outlives a Ctrl-C to report.
        let _keys = (plan == StdioPlan::OnTerminal).then(TerminalKeysIgnored::new);
        wait(
            &mut child,
            started_at,
            bound,
            plan,
            request.run.and_then(|step| step.dir),
        )
    };
    let (result, exit, meaning) = match ended {
        Ended::Exited(status) => judge(status, &metadata),
        Ended::TimedOut => (
            RunResult::Fail,
            TIMEOUT_EXIT,
            Some(format!(
                "timed out after {} min",
                limit_minutes.unwrap_or_default()
            )),
        ),
        Ended::Lost(error) => (
            RunResult::Fail,
            TIMEOUT_EXIT,
            Some(format!("cannot wait for the body: {error}")),
        ),
    };
    RunOutcome {
        result,
        name: request.name.to_owned(),
        tier: Some(tier),
        exit,
        meaning,
        seconds: started_at.elapsed().as_secs_f64(),
        log: Some(log),
        on_terminal: plan != StdioPlan::Logged,
    }
}

/// The last `count` lines of a log, bytes that are no text replaced.
pub fn last_lines(log: &Path, count: usize) -> io::Result<Vec<String>> {
    let mut reader = BufReader::new(File::open(log)?);
    let mut tail = std::collections::VecDeque::with_capacity(count + 1);
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line)? > 0 {
        tail.push_back(
            String::from_utf8_lossy(&line)
                .trim_end_matches(['\r', '\n'])
                .to_owned(),
        );
        if tail.len() > count {
            tail.pop_front();
        }
        line.clear();
    }
    Ok(tail.into())
}

/// A body on its way.
struct Started {
    child: Child,
    tier: Tier,
    metadata: ActionMetadata,
    log: PathBuf,
    /// The bound in minutes; none for a body on the terminal that declares none.
    limit_minutes: Option<u64>,
    plan: StdioPlan,
}

/// Why a body never ran, or a file was not shown.
#[derive(Debug)]
pub struct Refused {
    /// The tier of the file, once a name has resolved to one.
    pub tier: Option<Tier>,
    /// What stopped it.
    pub reason: String,
}

impl Refused {
    /// A refusal that came before any file: the caller, the place, the name.
    pub fn before_the_file(reason: String) -> Self {
        Self { tier: None, reason }
    }
}

/// Everything up to a running body: the guard, the file, what it shadows, its metadata, its mode,
/// the terminal it needs, the log, the start.
fn start(
    request: &RunRequest<'_>,
    lookup: Lookup,
    runs_as: RunsAs,
    input: Option<&str>,
) -> Result<Started, Refused> {
    let RunRequest { name, nesting, .. } = request;
    if nesting.above >= MAX_DEPTH {
        return Err(Refused::before_the_file(format!(
            "depth {MAX_DEPTH} reached: {}",
            chain_with(nesting, name)
        )));
    }
    // Before any file is looked for: no tier's file and no mode lets an instance run it.
    if let Some(reason) = refuse_login(name, &request.caller) {
        return Err(Refused::before_the_file(reason));
    }
    let found = lookup(request)
        .map_err(|error| Refused::before_the_file(error.to_string()))?
        .ok_or_else(|| Refused::before_the_file(NO_SUCH_ACTION.to_owned()))?;
    let refused = |reason: String| Refused {
        tier: Some(found.tier),
        reason,
    };
    let shadowed = shadowed_metadata(request, &found).map_err(refused)?;
    let metadata = read_metadata(&found.path).map_err(refused)?;
    if !may_run(&request.caller, &metadata, shadowed.as_ref()) {
        return Err(refused(format!("not permitted for {}", request.caller)));
    }
    let mode = fs::metadata(&found.path)
        .map_err(|error| refused(format!("cannot read {}: {error}", found.path.display())))?
        .permissions()
        .mode();
    if mode & 0o111 == 0 {
        return Err(refused(format!(
            "{} is not executable",
            found.path.display()
        )));
    }
    // On Linux the C library would run a file with no shebang under `/bin/sh`, on macOS
    // `posix_spawnp` does: the refusal is zaf's, so every platform answers the same.
    if !has_shebang(&found.path)
        .map_err(|error| refused(format!("cannot read {}: {error}", found.path.display())))?
    {
        return Err(refused(format!(
            "{} has no shebang (#!) on its first line",
            found.path.display()
        )));
    }
    // Before the board is read and before a log exists: a body that needs a terminal starts
    // nothing where there is none, and leaves nothing behind.
    let plan = stdio_plan(&metadata, runs_as, request.terminal)
        .map_err(|reason| refused(reason.to_owned()))?;
    // Before a log exists, like the next: a task in the wrong phase, or one whose phase cannot be
    // read, starts nothing and leaves nothing behind.
    check_phase(request, &metadata).map_err(refused)?;
    // Before a log exists: a board that cannot answer starts nothing and leaves nothing behind.
    let slice_env = SliceEnv::for_run(request, metadata.target.is_some()).map_err(refused)?;
    // A hook's name has a slash, which no log's name may.
    let (log, log_file) = open_log(&logs_dir(request), &name.replace(['/', '\\'], "_"))
        .map_err(|error| refused(format!("cannot open a log: {error}")))?;
    // Last before the body, once every refusal above has passed: a drop is recorded first, and
    // records that cannot be ended start nothing and leave no log.
    end_records_before(request).map_err(|reason| {
        let _ = fs::remove_file(&log);
        refused(reason)
    })?;
    let body = Body {
        file: &found.path,
        log: &log,
        log_file,
        plan,
        input,
    };
    let child = spawn_body(request, body, &slice_env).map_err(|error| {
        // Nothing ran, so nothing is left to read: no empty log beside the real ones.
        let _ = fs::remove_file(&log);
        refused(format!("cannot start {}: {error}", found.path.display()))
    })?;
    if let Some(step) = request.run {
        (step.started)(child.id());
    }
    Ok(Started {
        child,
        tier: found.tier,
        limit_minutes: plan.time_bound(metadata.timeout, request.timeout_minutes),
        metadata,
        log,
        plan,
    })
}

/// The phase guard (docs/zaf-actions.md §3): an action with `target: task` and `phases:` runs only
/// while its task is in one of them. An action naming no phase may run in any, and so reads none.
/// Every way the phase cannot be told is a refusal too, the guard failing closed: a first argument
/// that is no task, no project, and a board, a forge or a version control that cannot be built or
/// read. The error is the words of the `NOT_RUN` line.
fn check_phase(request: &RunRequest<'_>, metadata: &ActionMetadata) -> Result<(), String> {
    if metadata.target.is_none() || metadata.phases.is_empty() {
        return Ok(());
    }
    let task = request
        .args
        .first()
        .and_then(|task| task.to_str())
        .and_then(|task| task.parse::<TicketId>().ok())
        .ok_or("a `target: task` action needs the task number as its first argument")?;
    let unavailable = |what: &str, reason: &String| {
        format!("cannot read the phase of {task}: no {what}: {reason}")
    };
    let (Some(state), Some(context)) = (request.state_dir(), request.slice.as_ref()) else {
        return Err(format!(
            "cannot read the phase of {task}: no project to read it in"
        ));
    };
    let board = context
        .board
        .as_ref()
        .map_err(|reason| unavailable("board", reason))?;
    let forge = context
        .forge
        .as_ref()
        .map_err(|reason| unavailable("forge", reason))?;
    let vcs = context
        .vcs
        .as_ref()
        .map_err(|reason| unavailable("version control", reason))?;
    let records = SliceRecords::in_state_dir(&state);
    let facts = gather_phase_facts(*board, *forge, *vcs, &records, task)
        .map_err(|unreadable| unreadable.to_string())?;
    let phase = derive_phase(&facts);
    if metadata.phases.contains(&phase) {
        return Ok(());
    }
    let allowed: Vec<String> = metadata.phases.iter().map(ToString::to_string).collect();
    let reason = format!("{task} is in {phase}, not {}", allowed.join(", "));
    // A land the workspace keeps the task from says why: it does not hold the head.
    match facts.head_not_held() {
        Some(held) if metadata.phases.contains(&Phase::Land) => Err(format!("{held}; {reason}")),
        _ => Err(reason),
    }
}

/// Whether the file's first two bytes are `#!`.
fn has_shebang(file: &Path) -> io::Result<bool> {
    let mut start = Vec::with_capacity(SHEBANG.len());
    File::open(file)?
        .take(SHEBANG.len() as u64)
        .read_to_end(&mut start)?;
    Ok(start == SHEBANG)
}

/// The metadata of the file `found` shadows, none when it shadows nothing; an error when `found`
/// may not stand in for it. A shadowed file whose mode cannot be read refuses like one whose mode
/// says no: the guard fails closed.
fn shadowed_metadata(
    request: &RunRequest<'_>,
    found: &Resolved,
) -> Result<Option<ActionMetadata>, String> {
    let (Some(tier), Some(root)) = (found.shadows, request.project_root) else {
        return Ok(None);
    };
    // A hook's name is `hooks/<file>`, which `resolve_in` refuses as an action's.
    let shadowed = match found
        .name
        .strip_prefix(HOOKS_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
    {
        Some(file) => hook_file_in(tier, root, request.home, file),
        None => resolve_in_for(request.vcs_kind(), tier, root, request.home, &found.name),
    }
    .map_err(|error| error.to_string())?;
    let Some(shadowed) = shadowed.filter(|shadowed| !same_file(&found.path, &shadowed.path)) else {
        return Ok(None);
    };
    let (file, over) = (found.path.display(), shadowed.path.display());
    let metadata = read_metadata(&shadowed.path)
        .map_err(|reason| format!("{file} may not shadow {over}: it has no mode: {reason}"))?;
    if !can_shadow(metadata.mode) {
        let mode = metadata.mode;
        return Err(format!(
            "{file} may not shadow {over}: its mode {mode} has no owner w"
        ));
    }
    Ok(Some(metadata))
}

/// Whether `caller` may run a file: by its own mode and group, and by those of the file it shadows.
/// Each file is asked about the caller, rather than the two modes masked digit by digit, because a
/// role a shadow adds to its `group` reads the group digit there and the others digit here: only
/// asking both keeps that from widening.
fn may_run(caller: &Caller, metadata: &ActionMetadata, shadowed: Option<&ActionMetadata>) -> bool {
    std::iter::once(metadata)
        .chain(shadowed)
        .all(|file| caller.permits(file.mode, &file.group))
}

/// The file's metadata, or why it has none that holds.
fn read_metadata(file: &Path) -> Result<ActionMetadata, String> {
    let bytes =
        fs::read(file).map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    metadata_in(file, &bytes)
}

/// The metadata `bytes` of `file` hold, or why they hold none. Bytes that are not text are none.
fn metadata_in(file: &Path, bytes: &[u8]) -> Result<ActionMetadata, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    parse(file, text)
        .map(|parsed| parsed.metadata)
        .map_err(|error| error.to_string())
}

/// The names of the calls above, then this one.
fn chain_with(nesting: &Nesting, name: &str) -> String {
    nesting
        .chain
        .iter()
        .map(String::as_str)
        .chain([name])
        .collect::<Vec<_>>()
        .join(CHAIN_SEPARATOR)
}

/// `<state>/logs` of the project, else `logs` of the zaf home.
fn logs_dir(request: &RunRequest<'_>) -> PathBuf {
    request
        .state_dir()
        .map_or_else(|| request.home.join(LOGS_DIR), |state| state.join(LOGS_DIR))
}

/// Makes the run's log: `<stamp>_<name>.log`, then `.2.log`, `.3.log` for runs in the same
/// second. The file is created exclusively, so two runs at once never share one, and is the
/// caller's alone: a body may write what its environment holds.
fn open_log(dir: &Path, name: &str) -> io::Result<(PathBuf, File)> {
    fs::create_dir_all(dir)?;
    let stamp: String = humantime::format_rfc3339_seconds(SystemTime::now())
        .to_string()
        .chars()
        .filter(|c| !matches!(c, '-' | ':'))
        .collect();
    let mut attempt = 1_u32;
    loop {
        let file_name = if attempt == 1 {
            format!("{stamp}_{name}.log")
        } else {
            format!("{stamp}_{name}.{attempt}.log")
        };
        let path = dir.join(file_name);
        match OpenOptions::new()
            .append(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => attempt += 1,
            Err(error) => return Err(error),
        }
    }
}

/// The file a run starts and where its stdio goes.
struct Body<'a> {
    /// The action's file.
    file: &'a Path,
    /// Its log.
    log: &'a Path,
    /// The log, open for appending.
    log_file: File,
    /// Where its stdio goes.
    plan: StdioPlan,
    /// What a hook is told on stdin.
    input: Option<&'a str>,
}

/// The one line the log of a body on the terminal holds, above the paths of any nested runs.
fn on_terminal_line(name: &str) -> String {
    format!("zaf: {name} ran on the terminal; its output went there and is not kept here\n")
}

/// The one line the log of a body on a caller's pseudo-terminal holds.
fn on_pty_line(name: &str) -> String {
    format!(
        "zaf: {name} ran on a pseudo-terminal zaf drew; its output went there and is not kept here\n"
    )
}

/// In the child, before it runs the body: a session of its own, with `side` (already its stdin) as
/// its controlling terminal, so the terminal's hang-up and resize reach it, and nothing of its
/// parent's but stdin, stdout and stderr once it runs (`limit` as
/// [`process::close_above_stdio`] takes it): the chair holds the real terminal and its log.
fn take_pty_as_terminal(limit: libc::c_int) -> io::Result<()> {
    // SAFETY: called between fork and exec, where only async-signal-safe calls may be made: setsid
    // and ioctl are. Descriptor 0 is the pseudo-terminal's side, set as stdin before this runs.
    unsafe {
        if libc::setsid() < 0 {
            return Err(io::Error::last_os_error());
        }
        // The request's type differs by platform (c_ulong on macOS, where the constant is a u32).
        #[allow(clippy::unnecessary_cast)]
        let request = libc::TIOCSCTTY as _;
        if libc::ioctl(0, request, 0) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    process::close_above_stdio(limit);
    Ok(())
}

/// Starts the file. A logged body runs in a process group of its own, its output in the log and
/// nothing on stdin, bar the `input` a hook is told: no one can answer a prompt whose question went
/// to a file. A body on the terminal keeps zaf's stdin, stdout and stderr and zaf's process group,
/// the one the terminal lets read, and its log gets the one line that says so. A body on a caller's
/// pseudo-terminal gets its side as stdin, stdout and stderr and as its controlling terminal, in a
/// session of its own, and its log gets the one line that says so.
fn spawn_body(request: &RunRequest<'_>, body: Body<'_>, slice_env: &SliceEnv) -> io::Result<Child> {
    let RunRequest { name, nesting, .. } = request;
    let Body {
        file,
        log,
        mut log_file,
        plan,
        input,
    } = body;
    // A body on the terminal stays in zaf's group; every other body leads a group zaf makes for it.
    let own_group = plan.leads_group();
    let mut command = Command::new(file);
    command.args(request.args).current_dir(request.cwd);
    // Before every zaf variable, so nothing in the tables can stand in for one.
    apply_environment(&mut command, request);
    put_running_zaf_first(&mut command, request.home);
    command
        .env(ZAF_HOME_VAR, request.home)
        .env(ACTION_VAR, name)
        .env(DEPTH_VAR, nesting.above.to_string())
        .env(CHAIN_VAR, chain_with(nesting, name))
        .env(LOG_VAR, log);
    // A parent's settings are the parent's: a nested run starts from none and gets its own.
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with(SETTING_PREFIX) {
            command.env_remove(name);
        }
    }
    for (key, value) in &request.settings {
        if let Some(var) = setting_var(key) {
            command.env(var, value);
        }
    }
    match request.project_root {
        Some(root) => command.env(ROOT_VAR, root),
        None => command.env_remove(ROOT_VAR),
    };
    match &request.places {
        Some(places) => command
            .env(STATE_VAR, &places.state)
            .env(WORKSPACES_VAR, &places.workspaces),
        None => command.env_remove(STATE_VAR).env_remove(WORKSPACES_VAR),
    };
    apply_vcs(&mut command, request.vcs.as_ref());
    if let Some(run) = request.run {
        if let Some(dir) = run.dir {
            command.env(crate::ports::RUN_VAR, dir);
        }
        // A run of a phase says its head or has none: an inherited one is never the phase's.
        match run.head {
            Some(head) => command.env(HEAD_VAR, head),
            None => command.env_remove(HEAD_VAR),
        };
    }
    // Last, so nothing the caller or an earlier line set can stand in for these.
    slice_env.apply(&mut command);
    if let Some(phase) = &request.phase {
        phase.apply(&mut command);
        // A planning phase's action runs in the box, a project's own included (D37). With no
        // box there is no session (D41): the error stops the run.
        if let Some(lock) = phase
            .lock
            .as_ref()
            .filter(|_| BOXED_PHASES.contains(&phase.phase.as_str()))
        {
            let release = std::path::absolute(&phase.release_dir)
                .unwrap_or_else(|_| phase.release_dir.clone());
            let plan = LockPlan {
                root: request.project_root.unwrap_or(request.cwd).to_owned(),
                writable: vec![release],
                read_only: Vec::new(),
                hidden: request
                    .state_dir()
                    .into_iter()
                    .chain([request.home.to_owned()])
                    .collect(),
                unset: Vec::new(),
            };
            command = lock
                .0
                .wrap(command, &plan)
                .map_err(|no| io::Error::other(no.to_string()))?;
        }
    }
    // After the wrap, which makes a command of its own.
    match plan {
        StdioPlan::Logged => {
            command
                .stdin(if input.is_some() {
                    Stdio::piped()
                } else {
                    Stdio::null()
                })
                .stdout(Stdio::from(log_file.try_clone()?))
                .stderr(Stdio::from(log_file))
                .process_group(0);
        }
        // A hook is never on the terminal, so there is no `input` to tell.
        StdioPlan::OnTerminal => {
            log_file.write_all(on_terminal_line(name).as_bytes())?;
            command
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit());
        }
        StdioPlan::OnPty(side) => {
            log_file.write_all(on_pty_line(name).as_bytes())?;
            command
                .stdin(Stdio::from(side.copy()?))
                .stdout(Stdio::from(side.copy()?))
                .stderr(Stdio::from(side.copy()?));
            let limit = process::descriptor_limit();
            // SAFETY: the hook makes only async-signal-safe calls (`take_pty_as_terminal`).
            unsafe { command.pre_exec(move || take_pty_as_terminal(limit)) };
        }
    }
    spawn_when_free(&mut command).map(|child| {
        if own_group {
            record_body_group(&command, &child);
        }
        told(child, input)
    })
}

/// Starts `command`, trying again while its file is held open for writing (`ETXTBSY`): a file
/// written a moment ago is busy for as long as a child another thread forked still holds it.
///
/// # Errors
///
/// The start's own error, the busy one included once the tries are spent.
pub(crate) fn spawn_when_free(command: &mut Command) -> io::Result<Child> {
    let mut tries = 1;
    loop {
        match command.spawn() {
            Err(error)
                if error.kind() == io::ErrorKind::ExecutableFileBusy && tries < BUSY_TRIES =>
            {
                tries += 1;
                thread::sleep(BUSY_WAIT);
            }
            other => return other,
        }
    }
}

/// Records the group a body leads, the one zaf made for it, in the phase run folder the body is a
/// step of: the `ZAF_RUN` it was started with, set by the run or inherited (design 0.6.1, D14). A
/// body with no run folder records nothing. A record that cannot be written leaves the body
/// running as before: a stop then reaches it through the launcher's group alone.
fn record_body_group(command: &Command, child: &Child) {
    let set = command
        .get_envs()
        .find(|(name, _)| *name == crate::ports::RUN_VAR)
        .map(|(_, value)| value.map(std::ffi::OsStr::to_owned));
    let Some(run_dir) = set
        .unwrap_or_else(|| std::env::var_os(crate::ports::RUN_VAR))
        .filter(|dir| !dir.is_empty())
    else {
        return;
    };
    let _ = crate::app::schedule::record::record_led_group(
        Path::new(&run_dir),
        crate::domain::Pid::from(child.id()),
        crate::adapters::process::holder_of(child.id()).as_ref(),
    );
}

/// Puts the manifest's `[vcs]` on `command` as `ZAF_VCS`, `ZAF_VCS_PROGRAM`, `ZAF_VCS_RETRIES` and
/// `ZAF_VCS_RETRY_WAIT`. The manifest's word alone: a value the caller held never stands in for
/// one, and without a `[vcs]` all four are removed.
fn apply_vcs(command: &mut Command, vcs: Option<&VcsSection>) {
    match vcs {
        Some(vcs) => command
            .env(VCS_VAR, vcs.kind.to_string())
            .env(VCS_PROGRAM_VAR, vcs.program().as_str())
            .env(VCS_RETRIES_VAR, vcs.retries().to_string())
            .env(VCS_RETRY_WAIT_VAR, vcs.retry_wait_seconds().to_string()),
        None => command
            .env_remove(VCS_VAR)
            .env_remove(VCS_PROGRAM_VAR)
            .env_remove(VCS_RETRIES_VAR)
            .env_remove(VCS_RETRY_WAIT_VAR),
    };
}

/// Writes `input` to the child's stdin and closes it. A child that has gone, or never reads, has
/// closed its end: that is its business, and the write's error is dropped.
fn told(mut child: Child, input: Option<&str>) -> Child {
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = stdin.write_all(input.as_bytes());
    }
    child
}

/// Puts the manifest's `[env]` on `command`, on top of the inherited environment: a name in the
/// table replaces an inherited one. A name starting with `ZAF_` (whatever its case) is skipped:
/// the manifest refuses such a table when it loads, and this keeps a table that got here some
/// other way from setting `ZAF_INSTANCE`, which would dodge the modes (docs/zaf-actions.md §3).
fn apply_manifest_env(command: &mut Command, env: &BTreeMap<String, String>) {
    for (name, value) in env {
        if !is_reserved(name) {
            command.env(name, value);
        }
    }
}

/// Whether `name` is one of zaf's own variables, whatever its case.
fn is_reserved(name: &str) -> bool {
    name.to_ascii_uppercase().starts_with(RESERVED_PREFIX)
}

/// Builds the body's environment before any of zaf's variables is added (D12 of 0.6.1): the
/// inherited environment with the manifest's `[env]` on top ([`apply_manifest_env`]), then shaped
/// by `[environment.actions]` through [`environment_for`], so its `clean`, `keep`, `unset` and
/// `set` take effect. Tokens stay, since an action reaches the forge with them (QA C11).
///
/// The table shapes only the body's own variables: an inherited `ZAF_` one (`ZAF_INSTANCE`, who
/// calls a nested `zaf do`, above all) never reaches it, so no `clean` or `unset` can make a nested
/// call the Engineer's. An inherited variable the table keeps as it is stays untouched, bytes and
/// all; one that is not UTF-8 is read lossily, and goes when the table drops its name.
fn apply_environment(command: &mut Command, request: &RunRequest<'_>) {
    apply_manifest_env(command, &request.env);
    let Some(manifest) = request.manifest else {
        return;
    };
    let inherited: Vec<(OsString, String, String)> = std::env::vars_os()
        .map(|(name, value)| {
            let text = name.to_string_lossy().into_owned();
            (name, text, value.to_string_lossy().into_owned())
        })
        .filter(|(_, name, _)| !is_reserved(name))
        .collect();
    let mut base: BTreeMap<String, String> = inherited
        .iter()
        .map(|(_, name, value)| (name.clone(), value.clone()))
        .collect();
    for (name, value) in &request.env {
        if !is_reserved(name) {
            base.insert(name.clone(), value.clone());
        }
    }
    let made = environment_for(manifest, Consumer::Actions, &Env::from(base.clone()));
    let made = made.vars();
    for (name, text, _) in &inherited {
        if !made.contains_key(text) {
            command.env_remove(name);
        }
    }
    for name in request.env.keys() {
        if !is_reserved(name) && !made.contains_key(name) {
            command.env_remove(name);
        }
    }
    for (name, value) in made {
        if base.get(name) != Some(value) {
            command.env(name, value);
        }
    }
}

/// The folder of the zaf links, under the zaf home.
const BIN_DIR: &str = "state/bin";

/// The link a zaf folder holds, and its only file.
const ZAF_LINK: &str = "zaf";

/// Puts a folder with only the running zaf first on the `PATH` the action gets (the manifest's
/// `PATH`, if it set one, else the inherited one), so `zaf` in a body is this binary and not an older
/// one found earlier, and no other tool beside the binary comes with it ([`zaf_folder`]). When that
/// folder cannot be made, the folder the binary lives in goes first instead, with one warning line
/// naming the folder that could not be made (ruling #578). The rest of `PATH` and its separator
/// follow only when it is set and not empty: an empty entry would search the current folder. When
/// the running binary's path cannot be read, `PATH` is passed unchanged.
fn put_running_zaf_first(command: &mut Command, home: &Path) {
    // The binary of a unit test is the test harness, not zaf: a `zaf` linked to it would stand in
    // for the fake `zaf` a test puts on the manifest's `PATH`. `tests/do_action.rs` runs the real one.
    if cfg!(test) {
        return;
    }
    let Ok(exe) = std::env::current_exe().map(without_deleted) else {
        return;
    };
    let folder = match zaf_folder(home, &exe) {
        Ok(folder) => folder,
        Err((folder, error)) => {
            eprintln!(
                "zaf: cannot make {}: {error}; the folder of the running zaf goes first on PATH",
                folder.display()
            );
            match exe.parent() {
                Some(parent) => parent.to_path_buf(),
                None => return,
            }
        }
    };
    let set = command
        .get_envs()
        .find(|(name, _)| *name == "PATH")
        .map(|(_, value)| value.map(OsString::from));
    let rest = match set {
        Some(value) => value,
        None => std::env::var_os("PATH"),
    }
    .unwrap_or_default();
    let rest = if rest.is_empty() {
        Vec::new()
    } else {
        std::env::split_paths(&rest).collect()
    };
    let paths = std::iter::once(folder).chain(rest);
    if let Ok(joined) = std::env::join_paths(paths) {
        command.env("PATH", joined);
    }
}

/// `$ZAF_HOME/state/bin/<hash>`, a folder of mode 700 holding one symlink, `zaf`, to `exe`; `<hash>`
/// is a hash of `exe`'s path, so two binaries never share a folder. It is made under a temporary
/// name beside it and renamed into place. A folder already there whose link points at `exe` is
/// used as it is; one whose link points elsewhere, or whose mode is wider, is set aside and
/// replaced the same way. On failure, the folder that could not be made comes back with the error.
fn zaf_folder(home: &Path, exe: &Path) -> Result<PathBuf, (PathBuf, io::Error)> {
    use sha2::{Digest, Sha256};
    use std::os::unix::ffi::OsStrExt;
    let bin = home.join(BIN_DIR);
    let digest = Sha256::digest(exe.as_os_str().as_bytes());
    let name: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let folder = bin.join(&name);
    make_zaf_folder(&bin, &folder, &name, exe).map_err(|error| (folder.clone(), error))?;
    Ok(folder)
}

fn make_zaf_folder(bin: &Path, folder: &Path, name: &str, exe: &Path) -> io::Result<()> {
    if links_only(folder, exe) {
        return Ok(());
    }
    fs::create_dir_all(bin)?;
    let nonce = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos())
    );
    let fresh = bin.join(format!(".{name}.{nonce}.new"));
    let old = bin.join(format!(".{name}.{nonce}.old"));
    fs::DirBuilder::new().mode(0o700).create(&fresh)?;
    let made = std::os::unix::fs::symlink(exe, fresh.join(ZAF_LINK))
        // The umask may narrow a made folder's mode, never widen it: set it as it must be.
        .and_then(|()| fs::set_permissions(&fresh, fs::Permissions::from_mode(0o700)))
        .and_then(|()| {
            // A folder that is there and wrong goes aside, so the rename can take its place.
            if fs::symlink_metadata(folder).is_ok() {
                let _ = fs::rename(folder, &old);
            }
            fs::rename(&fresh, folder)
        });
    let _ = fs::remove_dir_all(&old);
    match made {
        Ok(()) => Ok(()),
        // Another run put its own in place in the meantime: use it when it is right.
        Err(_) if links_only(folder, exe) => {
            let _ = fs::remove_dir_all(&fresh);
            Ok(())
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&fresh);
            Err(error)
        }
    }
}

/// Whether `folder` is ours, mode 700, and holds only a `zaf` symlink to `exe`.
fn links_only(folder: &Path, exe: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(meta) = fs::symlink_metadata(folder) else {
        return false;
    };
    // SAFETY: `geteuid` takes no arguments and cannot fail.
    let mine = meta.uid() == unsafe { libc::geteuid() };
    if !meta.is_dir() || !mine || meta.mode() & 0o7777 != 0o700 {
        return false;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    let names: Vec<OsString> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect();
    names == [OsString::from(ZAF_LINK)]
        && fs::read_link(folder.join(ZAF_LINK)).is_ok_and(|target| target == exe)
}

/// Writes the inner log's path into the outer log, straight to the file so a body capturing
/// or silencing the call does not lose it. Best effort, and it never makes a file: the path
/// comes from the environment.
fn write_path_into(outer: &Path, name: &str, log: &Path) {
    if let Ok(mut file) = OpenOptions::new().append(true).open(outer) {
        let _ = writeln!(file, "zaf do {name}: log {}", log.display());
    }
}

/// How the wait ended.
enum Ended {
    Exited(ExitStatus),
    TimedOut,
    Lost(io::Error),
}

/// Waits for the body until the bound, measured from `from`, or for as long as it runs with no
/// bound; past it, kills all it started.
fn wait(
    child: &mut Child,
    from: Instant,
    bound: Option<Duration>,
    plan: StdioPlan,
    waits: Option<&Path>,
) -> Ended {
    let deadline = bound.and_then(|bound| from.checked_add(bound));
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ended::Exited(status),
            Ok(None) => {}
            Err(error) => break Ended::Lost(error),
        }
        // The bound is the action's own plus the gate's slot waits (D46), read when it is reached.
        let past = deadline.is_some_and(|deadline| Instant::now() >= deadline);
        if past
            && deadline
                .and_then(|deadline| deadline.checked_add(gate_waits(waits)))
                .is_some_and(|extended| Instant::now() >= extended)
        {
            break Ended::TimedOut;
        }
        thread::sleep(POLL_INTERVAL);
    };
    kill_all_under(child.id(), plan);
    let _ = child.kill();
    let _ = child.wait();
    ended
}

/// The seconds the gate's slot waits in the run folder `run` add up to, from its `gate-waits` file
/// (D46): one line per wait with its whole seconds. No folder, no file, or a line that is no number
/// adds nothing.
fn gate_waits(run: Option<&Path>) -> Duration {
    let Some(run) = run else {
        return Duration::ZERO;
    };
    let text = fs::read_to_string(run.join(crate::domain::GATE_WAITS_FILE)).unwrap_or_default();
    text.lines()
        .filter_map(|line| line.trim().parse::<u64>().ok())
        .fold(Duration::ZERO, |sum, seconds| {
            sum.saturating_add(Duration::from_secs(seconds))
        })
}

/// While it lives, zaf ignores the terminal's interrupt and quit keys, as `system(3)` does while a
/// command runs. Both go to every process in the terminal's foreground group, zaf and a body on the
/// terminal alike, so without this a Ctrl-C meant for the body would end zaf, the shell would take
/// the terminal back, and the body would be left without one. The body was started before, with the
/// dispositions zaf had, so it takes the keys as it means to. Dropped, those dispositions are back.
struct TerminalKeysIgnored {
    /// What zaf did on an interrupt and on a quit before, when it could be changed.
    before: [(libc::c_int, Option<libc::sighandler_t>); 2],
}

impl TerminalKeysIgnored {
    fn new() -> Self {
        let before = [libc::SIGINT, libc::SIGQUIT].map(|signal| {
            // SAFETY: `SIG_IGN` runs no code of zaf's on a signal, so no handler can break an
            // invariant; the call only changes how this process takes `signal`, and the answer is
            // the disposition to put back, or `SIG_ERR` when nothing changed.
            let old = unsafe { libc::signal(signal, libc::SIG_IGN) };
            (signal, (old != libc::SIG_ERR).then_some(old))
        });
        Self { before }
    }
}

impl Drop for TerminalKeysIgnored {
    fn drop(&mut self) {
        for (signal, old) in self.before {
            if let Some(old) = old {
                // SAFETY: `old` is the disposition `signal` returned for this signal, so putting it
                // back restores what zaf had: the default, or ignoring it.
                unsafe { libc::signal(signal, old) };
            }
        }
    }
}

/// The code a finished body passes on, the result, and what the code means. A body killed by
/// a signal has no code, so it gets the shell's `128 + n`.
fn judge(status: ExitStatus, metadata: &ActionMetadata) -> (RunResult, u8, Option<String>) {
    let Some(code) = status.code() else {
        let signal = status.signal().unwrap_or_default();
        return (
            RunResult::Fail,
            u8::try_from(128 + signal).unwrap_or(u8::MAX),
            Some(format!("killed by signal {signal}")),
        );
    };
    let code = u8::try_from(code).unwrap_or(u8::MAX);
    if code == 0 {
        return (RunResult::Ok, code, None);
    }
    let meaning = if code == NOT_RUN_EXIT {
        "a nested action did not run".to_owned()
    } else {
        metadata
            .codes
            .get(&code)
            .cloned()
            .unwrap_or_else(|| "undeclared".to_owned())
    };
    (RunResult::Fail, code, Some(meaning))
}

/// Kills the body's process group and the groups of the nested runs under it, each of which
/// is its own: a nested `zaf do` dying does not take its body along. A body on the terminal leads
/// no group, it shares zaf's, so its processes there are killed one by one and the group never is.
fn kill_all_under(leader: u32, plan: StdioPlan) {
    let doomed = doomed_under(leader, plan.leads_group());
    let targets = doomed
        .groups
        .iter()
        .map(|group| format!("-{group}"))
        .chain(doomed.pids.iter().map(ToString::to_string));
    for target in targets {
        let _ = Command::new("kill")
            .arg("-KILL")
            .arg("--")
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .status();
    }
}

/// What a kill under a body takes.
#[derive(Debug)]
struct Doomed {
    /// Whole groups: the body's own when it leads one, and every other group a descendant is in.
    groups: BTreeSet<u32>,
    /// The descendants in zaf's own group, killed one by one: only a body on the terminal has any.
    pids: BTreeSet<u32>,
}

/// `leader`'s group when it `leads` one, every group holding a descendant of it but zaf's own, and
/// the descendants in zaf's own group, from one reading of the process table. Without a table only
/// the leader's group is known, and that is still killed.
fn doomed_under(leader: u32, leads: bool) -> Doomed {
    let mut groups = BTreeSet::new();
    if leads {
        groups.insert(leader);
    }
    let Ok(output) = Command::new("ps")
        .args(["-A", "-o", "pid=", "-o", "ppid=", "-o", "pgid="])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .output()
    else {
        return Doomed {
            groups,
            pids: BTreeSet::new(),
        };
    };
    let table = process_table(&String::from_utf8_lossy(&output.stdout));
    // The run's own group is the caller's: a kill sent there would end zaf, never the body, so it
    // is never one of the groups, and its members are found only as descendants.
    let me = std::process::id();
    let own = table.iter().find(|row| row.0 == me).map(|row| row.2);
    let mut pids = BTreeSet::from([leader]);
    loop {
        let known = pids.len() + groups.len();
        for &(pid, parent, group) in &table {
            if pids.contains(&parent) || groups.contains(&group) {
                pids.insert(pid);
                if Some(group) != own {
                    groups.insert(group);
                }
            }
        }
        if pids.len() + groups.len() == known {
            break;
        }
    }
    let pids = table
        .iter()
        .filter(|&&(pid, _, group)| pid != me && Some(group) == own && pids.contains(&pid))
        .map(|row| row.0)
        .collect();
    Doomed { groups, pids }
}

/// The rows of `ps`: pid, parent and group.
fn process_table(text: &str) -> Vec<(u32, u32, u32)> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace().map(str::parse::<u32>);
            match (fields.next(), fields.next(), fields.next()) {
                (Some(Ok(pid)), Some(Ok(parent)), Some(Ok(group))) => Some((pid, parent, group)),
                _ => None,
            }
        })
        .collect()
}

/// A count of minutes as the multiplier a duration takes.
fn saturated(minutes: u64) -> u32 {
    u32::try_from(minutes).unwrap_or(u32::MAX)
}
