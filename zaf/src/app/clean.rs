//! `zaf clean`: a finished task's processes ended, then its recorded workspace dropped (0.6.1, D15).
//!
//! A task is finished when its slice has ended (the drop is recorded before `clean` runs, so its
//! records sit in the ended folder with their `dropped` time) or when the pull request its open
//! slice records has merged, which the forge says (rulings #1444, #1459). A task whose open slice
//! has not merged is refused, since a fix round reuses its workspace.
//!
//! Only the workspace the task's slice record names is touched: the processes whose working folder
//! is in it, and the folder itself, through the project's `workspace-drop`, which takes the slice
//! name read back from that record. A process with a terminal may be someone at work there, so it
//! is named and left running. So is one that carries no run of the task as its `ZAF_RUN`, such as
//! an editor's language server or a terminal multiplexer the Engineer started there, and one whose
//! environment cannot be read: only a process the task's own runs started is ended
//! ([`task_runs`]). Each such is asked to stop, then killed after [`GRACE`]. No run's recorded
//! process group is ended (ruling #1443).
//!
//! The task's runs are its phase run folders (`<state>/phases/`, whose `task` names it) and the
//! launches made inside them (`<state>/runs/`), each known by a process group both folders record:
//! `zaf launch` records the instance's group in its own folder and in the phase run it was made in.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use crate::app::actions::{
    Caller, MINUTE, Nesting, PHASES_DIR, RELEASE_VAR, RunRequest, RunResult, SliceRecords,
    Terminal, VERSION_VAR, run_action, run_env,
};
use crate::app::schedule::record::{groups, task_of};
use crate::app::spawn::RUNS_DIR;
use crate::composition::{Composition, zaf_home};
use crate::domain::{Pid, TicketId};
use crate::ports::{Forge, Found, PortError, Processes, SliceName};

/// How long a process asked to stop has before it is killed.
pub const GRACE: Duration = Duration::from_secs(5);

/// The action that removes a slice's workspace.
const WORKSPACE_DROP: &str = "workspace-drop";

/// What a clean did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    /// The processes it ended.
    pub ended: Vec<Pid>,
    /// The processes holding a terminal, warned about and left running.
    pub left: Vec<Pid>,
    /// The processes, with no terminal, that carry no run of the task (or whose run cannot be
    /// read), warned about and left running.
    pub unowned: Vec<Pid>,
    /// The workspace was dropped.
    pub dropped: bool,
}

/// Why a clean did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CleanError {
    /// The task is neither merged nor dropped.
    #[error("{0} is not merged or dropped")]
    Open(TicketId),
    /// No slice record names a workspace for the task.
    #[error("no slice record names a workspace for {0}")]
    NoRecord(TicketId),
    /// The recorded workspace is not a slice of the project's workspaces folder, so
    /// `workspace-drop` would remove some other folder than the one the record names.
    #[error("{task}'s recorded workspace {} is not inside the workspaces folder", workspace.display())]
    Outside {
        /// The task.
        task: TicketId,
        /// The workspace its record names.
        workspace: PathBuf,
    },
    /// A port call failed.
    #[error(transparent)]
    Port(#[from] PortError),
    /// `workspace-drop` failed, with its message.
    #[error("workspace-drop failed: {0}")]
    Drop(String),
}

/// What a clean reads and acts through.
pub struct CleanPorts<'a> {
    /// The project's slice records.
    pub records: &'a SliceRecords,
    /// The project's workspaces folder, absolute: every slice's workspace is a folder in it.
    pub workspaces: &'a Path,
    /// The project's state folder, whose run folders say which processes the task's runs
    /// started ([`task_runs`]).
    pub state_dir: &'a Path,
    /// The forge, or why there is none; read only for an open slice, to ask whether it merged.
    pub forge: Result<&'a dyn Forge, String>,
    /// The machine's processes.
    pub processes: &'a dyn Processes,
    /// Removes a slice's workspace: the project's `workspace-drop`, or why it failed.
    pub drop: &'a dyn Fn(&SliceName) -> Result<(), String>,
}

/// Ends the processes `task`'s recorded workspace left, then drops that workspace.
pub fn clean(composition: &Composition, task: TicketId) -> Result<Cleaned, CleanError> {
    let records = composition.slice_records();
    let workspaces = composition.workspaces_dir();
    let state_dir = composition.state_dir();
    let forge = composition.forge().map_err(|error| error.to_string());
    let processes = composition.processes();
    let drop = |slice: &SliceName| drop_workspace(composition, slice);
    clean_with(
        &CleanPorts {
            records: &records,
            workspaces: &workspaces,
            state_dir: &state_dir,
            forge: forge.as_deref().map_err(Clone::clone),
            processes: processes.as_ref(),
            drop: &drop,
        },
        task,
    )
}

/// [`clean`] over the ports it is handed.
pub fn clean_with(ports: &CleanPorts<'_>, task: TicketId) -> Result<Cleaned, CleanError> {
    let workspace = finished_workspace(ports, task)?;
    let slice = slice_of(ports.workspaces, &workspace).ok_or_else(|| CleanError::Outside {
        task,
        workspace: workspace.clone(),
    })?;
    // This process never ends itself, wherever it was started.
    let own = Pid::from(std::process::id());
    let (left, rest): (Vec<Found>, Vec<Found>) = ports
        .processes
        .under(&workspace)?
        .into_iter()
        .filter(|found| found.pid != own)
        .partition(|found| found.terminal);
    let runs = task_runs(ports.state_dir, task);
    let (ended, unowned): (Vec<Pid>, Vec<Pid>) =
        rest.into_iter().map(|found| found.pid).partition(|pid| {
            ports
                .processes
                .run_of(*pid)
                .is_some_and(|run| runs.contains(&resolved(&run)))
        });
    if !ended.is_empty() {
        ports.processes.end(&ended, GRACE)?;
    }
    (ports.drop)(&slice).map_err(CleanError::Drop)?;
    Ok(Cleaned {
        ended,
        left: left.into_iter().map(|found| found.pid).collect(),
        unowned,
        dropped: true,
    })
}

/// The run folders of `task` under the state folder `state_dir`, each resolved: every phase run
/// folder whose `task` names it, and every launch run folder made inside one of those, which
/// records a process group that phase run records too. A folder that cannot be read is no run of
/// the task, so what only it would name is left running.
pub fn task_runs(state_dir: &Path, task: TicketId) -> BTreeSet<PathBuf> {
    let folders = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.path())
                    .filter(|path| path.is_dir())
                    .collect()
            })
            .unwrap_or_default()
    };
    let phases: Vec<PathBuf> = folders(&state_dir.join(PHASES_DIR))
        .into_iter()
        .filter(|run| task_of(run).ok().flatten() == Some(task))
        .collect();
    let made: BTreeSet<Pid> = phases.iter().flat_map(|run| groups(run)).collect();
    let launches = folders(&state_dir.join(RUNS_DIR))
        .into_iter()
        .filter(|run| groups(run).iter().any(|group| made.contains(group)));
    phases
        .into_iter()
        .chain(launches)
        .map(|run| resolved(&run))
        .collect()
}

/// `path` with its links resolved where it exists, else as it stands.
fn resolved(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

/// The workspace of `task`'s finished slice. An open slice is finished when the pull request it
/// records has merged; with no open slice, an ended one is, by its `dropped` record. A fix reuses
/// an open slice's workspace, so one whose pull request has not merged, or that has none, is open.
fn finished_workspace(ports: &CleanPorts<'_>, task: TicketId) -> Result<PathBuf, CleanError> {
    let records = ports.records;
    let pr = || {
        records
            .pr(task)
            .map_err(|error| PortError::Backend(error.to_string()))
    };
    if let Some(workspace) = records.workspace(task) {
        let Some(pr) = pr()? else {
            return Err(CleanError::Open(task));
        };
        let forge = ports.forge.as_ref().map_err(|reason| {
            PortError::Unavailable(format!("cannot ask whether {task} merged: {reason}"))
        })?;
        return if forge.merged(pr)? {
            Ok(workspace)
        } else {
            Err(CleanError::Open(task))
        };
    }
    if records.dropped(task).is_some()
        && let Some(workspace) = records.ended_workspace(task)
    {
        return Ok(workspace);
    }
    // A pull request record with no workspace record still speaks of an open slice.
    match pr()? {
        Some(_) => Err(CleanError::Open(task)),
        None => Err(CleanError::NoRecord(task)),
    }
}

/// The slice whose workspace `workspace` is: its path below `workspaces`, of plain parts alone,
/// so `workspace-drop` removes this folder and no other. Read as written, then with both resolved
/// when they still exist, for a record written through another spelling of the same folder.
fn slice_of(workspaces: &Path, workspace: &Path) -> Option<SliceName> {
    let below = |base: &Path, path: &Path| -> Option<SliceName> {
        let rest = path.strip_prefix(base).ok()?;
        let mut parts = rest.components().peekable();
        parts.peek()?;
        if !parts.all(|part| matches!(part, Component::Normal(_))) {
            return None;
        }
        rest.to_str().map(SliceName::from)
    };
    below(workspaces, workspace).or_else(|| {
        let base = workspaces.canonicalize().ok()?;
        let path = workspace.canonicalize().ok()?;
        below(&base, &path)
    })
}

/// Runs the project's `workspace-drop <slice>` from the project root, as the caller, nested in
/// whatever action called `zaf clean`.
fn drop_workspace(composition: &Composition, slice: &SliceName) -> Result<(), String> {
    let root = composition.root();
    let manifest = composition.manifest();
    let home = zaf_home().ok_or("no zaf home: neither ZAF_HOME nor HOME is set")?;
    let nesting = Nesting::from_env()?;
    let caller = Caller::from_env()?;
    // The caller's release: `ZAF_RELEASE` when it has one, else the one its number names.
    let version = std::env::var(VERSION_VAR).ok();
    let release = std::env::var(RELEASE_VAR).ok();
    let env = run_env(root, manifest, version.as_deref(), release.as_deref());
    let args = [OsString::from(slice.as_ref())];
    let request = RunRequest {
        name: WORKSPACE_DROP,
        args: &args,
        cwd: root,
        project_root: Some(root),
        places: Some(composition.action_places()),
        home: &home,
        timeout_minutes: manifest.actions.timeout_minutes,
        minute: MINUTE,
        nesting,
        caller,
        only: None,
        slice: None,
        env,
        manifest: Some(manifest),
        terminal: Terminal::Absent,
        run: None,
        phase: None,
        vcs: manifest.vcs.clone(),
        settings: manifest
            .actions
            .settings(WORKSPACE_DROP)
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
    };
    let outcome = run_action(&request);
    match outcome.result {
        RunResult::Ok => Ok(()),
        RunResult::Fail | RunResult::NotRun => Err(outcome
            .headline()
            .unwrap_or_else(|| format!("exit {}", outcome.exit))),
    }
}

#[cfg(test)]
mod tests;
