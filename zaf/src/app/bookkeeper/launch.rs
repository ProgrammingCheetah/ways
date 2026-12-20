//! A batch's Bookkeeper launched (design 0.6.2, D4): detached, through `zaf launch`, with no
//! marker on any ticket. The vocabulary's `bookkeeper.launch`.
//!
//! [`launch_batch`] does, in order, under `spawn.lock`:
//!
//! 1. numbers the instance from the spawner's counter and names it `bookkeeper instance <n> on
//!    #<q>`, `#<q>` the batch's lowest question (the name grammar is unchanged: `Instance.epic`
//!    names a question for this role);
//! 2. reserves its run folder, `<state>/runs/<slug>/`, as every launch does (the launch record is
//!    unchanged), and writes `batch` there, one question number per line, and the brief
//!    ([`write_brief_ruled`], its rulings read through the cache) beside the role's standing
//!    brief: a copy of the project's own `<state>/roles/bookkeeper.md`, else the pack's (an
//!    instance may not read `roles`, D16);
//! 3. refreshes its workspace, a checkout of the main branch at its head ([`main_workspace`]),
//!    once per batch: the run reads the released docs and notes there (QA C4).
//!
//! It then starts `zaf launch bookkeeper --dir <workspace> --prompt <text>` on a thread of its own
//! that the caller never joins, and returns: the launch is detached from the tick. The thread
//! ([`supervise`]) runs the line through the process runner with the time bound
//! `[bookkeeper] timeout_minutes`, as planning's launch runs, and records how it ended in the run
//! folder: the exit code, `timeout` for a run past its bound (its process group is ended, as a
//! timed-out launch's is), or `error`. It then asks the running scheduler for a tick
//! ([`tick_request::bookkeeper_ended`]). It touches no board: the Bookkeeper posts no launch
//! marker and no exit marker on any ticket, and `prepare` posts none for a lost run of this role.
//!
//! A launch that fails once its run folder is reserved, before any model, keeps the folder as an
//! ended run (`error`) whose last line is the error, so `bookkeeper.failed` reads it as any run
//! that filed nothing and no tick retries it (design 0.6.3, D10).
//!
//! The role's flags (`--tools Read,Grep,Glob` and zaf's MCP server alone, D4) are the launcher's:
//! `zaf launch` builds the line from `[roles.bookkeeper]` and `bookkeeper.tools`.
//!
//! Trust: the workspace is read by a model whose tools only read, from a commit zaf resolved, with
//! git's hooks and file system monitor off ([`host_git_config_env`]); the papers it is given are
//! those of the integration branch's head whose signature verifies, staged in the run folder's
//! `papers/` ([`stage_papers`]).

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::SystemTime;

use crate::adapters::process;
use crate::adapters::runner::{ERRORS_FILE, ProcessRunner, single_quote};
use crate::app::actions::{RunVars, run_vars};
use crate::app::bookkeeper::brief::{BatchBrief, PAPERS_DIR, Paper, write_brief_ruled};
use crate::app::bookkeeper::runs::{BATCH_FILE, BOOKKEEPER_ROLE};
use crate::app::chair::ReleaseVersion;
use crate::app::launch::{papers_release, stage_papers};
use crate::app::schedule::{binary, request as tick_request};
use crate::app::spawn::runs;
use crate::app::spawn::{BRIEF_FILE, LaunchExit, PlannedLaunch, ROLES_DIR, SpawnError, lock};
use crate::composition::Composition;
use crate::domain::{
    Instance, InstanceName, InstanceNumber, Profile, RepoPath, RoleName, TicketId,
};
use crate::manifest::CommandLine;
use crate::ports::{
    Board, ContainerRuntime, INSTANCE_VAR, PortError, RUN_VAR, RunRequest, Runner,
    host_git_config_env,
};

/// The Bookkeeper's standing brief when the project keeps none of its own (D8).
pub const BOOKKEEPER_BRIEF: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/spawn/bookkeeper-brief.md"
));

/// The Bookkeeper's workspace, under the state folder: a checkout of the main branch's head.
pub const WORKSPACE_DIR: &str = "bookkeeper-workspace";

/// The refs `main` is read from, in order: the remote's first, since a local branch may be
/// behind it (the VCS port reads a branch the same way).
const MAIN_REFS: [&str; 2] = ["origin/main", "main"];

/// A batch's Bookkeeper, started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookkeeperLaunched {
    /// Its instance, `bookkeeper instance <n> on #<q>`, `#<q>` the batch's lowest question.
    pub instance: crate::domain::InstanceName,
    /// Its run folder, `<state>/runs/<slug>/`, holding `batch`, the brief and the launch record.
    pub run_dir: PathBuf,
    /// The batch's questions, oldest first.
    pub batch: Vec<TicketId>,
}

/// Launches the Bookkeeper on `batch`, the version's waiting questions (D4), and returns once it
/// is started: the run goes on detached, and ends when its process does or at `[bookkeeper]
/// timeout_minutes`.
///
/// # Errors
///
/// [`SpawnError::Port`] for an empty batch, a board that fails, a role or runner the manifest does
/// not build, or a workspace git cannot make; [`SpawnError::Read`] and [`SpawnError::Write`] for a
/// state file or the run folder. A failure after the run folder is reserved leaves it as an ended
/// run; an earlier one leaves nothing.
pub fn launch_batch(
    composition: &Composition,
    version: &ReleaseVersion,
    batch: &[TicketId],
) -> Result<BookkeeperLaunched, SpawnError> {
    let board = composition.board().map_err(unbuilt)?;
    let prepared = prepare(composition, version, batch, board.as_ref())?;
    let runner = match runner_for(composition, &prepared) {
        Ok(runner) => runner,
        Err(error) => {
            record_failure(&prepared.launched.run_dir, &error.to_string());
            return Err(error);
        }
    };
    let run_dir = prepared.launched.run_dir.clone();
    let request = prepared.request;
    let runtime = composition.sendable_container_runtime();
    let supervised = thread::Builder::new()
        .name("bookkeeper".to_owned())
        .spawn(move || {
            let runtime = runtime
                .as_deref()
                .map(|runtime| runtime as &dyn ContainerRuntime);
            supervise_on(&runner, &run_dir, &request, runtime);
        });
    if let Err(source) = supervised {
        record_failure(&prepared.launched.run_dir, &source.to_string());
        return Err(SpawnError::Write {
            path: prepared.launched.run_dir,
            source,
        });
    }
    Ok(prepared.launched)
}

/// A launch made ready: everything written, nothing started.
struct Prepared {
    launched: BookkeeperLaunched,
    request: RunRequest,
    workspace: PathBuf,
}

/// Reserves the run folder and fills it, and refreshes the workspace; starts nothing. A failure
/// after the reservation is recorded in the folder ([`record_failure`]).
fn prepare(
    composition: &Composition,
    version: &ReleaseVersion,
    batch: &[TicketId],
    board: &dyn Board,
) -> Result<Prepared, SpawnError> {
    let Some(&lowest) = batch.iter().min() else {
        return Err(refused("a batch holds at least one question"));
    };
    let role = RoleName::from(BOOKKEEPER_ROLE);
    let state_dir = composition.state_dir();
    let (instance, run_dir) = {
        let _held = lock(&state_dir)?;
        let (mut state, _) = crate::app::spawn::derive(&state_dir, &process::alive)?;
        let instance = Instance {
            role,
            epic: lowest,
            number: InstanceNumber::from(state.next_instance),
        };
        let holder = process::holder_of(std::process::id())
            .ok_or_else(|| unavailable("cannot read this process's start time"))?;
        let now = humantime::format_rfc3339_seconds(SystemTime::now()).to_string();
        let planned = PlannedLaunch {
            instance: instance.clone(),
        };
        let run_dir = runs::reserve(&state_dir, &planned, &holder, &now)?;
        state.next_instance = state.next_instance.saturating_add(1);
        if let Err(error) = crate::app::spawn::save(&state_dir, &state) {
            runs::unreserve(&run_dir);
            return Err(error);
        }
        (instance, run_dir)
    };
    match fill(composition, version, batch, board, &instance, &run_dir) {
        Ok((request, workspace)) => Ok(Prepared {
            launched: BookkeeperLaunched {
                instance: crate::domain::InstanceName::from(instance.to_string()),
                run_dir,
                batch: batch.to_vec(),
            },
            request,
            workspace,
        }),
        Err(error) => {
            record_failure(&run_dir, &error.to_string());
            Err(error)
        }
    }
}

/// Ends the run folder of a launch that never started a model: `why`, on one line, closes its
/// `errors.log`, and its exit is `error`. A folder that cannot be written is left to its holder to
/// say it ended.
fn record_failure(run_dir: &Path, why: &str) {
    note_error(run_dir, why);
    let _ = runs::finish(run_dir, &LaunchExit::Error(why.to_owned()).status());
}

/// Appends `why` to the run's `errors.log`, on a line of its own.
fn note_error(run_dir: &Path, why: &str) {
    let line = why.split_whitespace().collect::<Vec<_>>().join(" ");
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(run_dir.join(ERRORS_FILE));
    if let Ok(mut log) = log {
        let _ = writeln!(log, "\n{line}");
    }
}

/// Writes the run folder's `batch`, the brief and the role's brief, refreshes the workspace, and
/// builds the run's request; the request comes with the workspace.
fn fill(
    composition: &Composition,
    version: &ReleaseVersion,
    batch: &[TicketId],
    board: &dyn Board,
    instance: &Instance,
    run_dir: &Path,
) -> Result<(RunRequest, PathBuf), SpawnError> {
    // First, so a launch that fails below still says which questions it took.
    let mut numbers = String::new();
    for question in batch {
        numbers.push_str(&format!("{}\n", question.get()));
    }
    write(&run_dir.join(BATCH_FILE), &numbers)?;
    let workspace = main_workspace(composition)?;

    let papers = run_papers(composition, version, run_dir)?;
    let brief = batch_brief(composition, batch, board, papers)?;
    // The ruled questions through the rulings cache (D14), never every ruling on the board.
    let state_dir = composition.state_dir();
    write_brief_ruled(run_dir, &brief, board, &|| {
        crate::app::bookkeeper::rulings::read_cached(board, &state_dir, version)
    })?;

    let standing = standing_brief(composition, run_dir)?;
    let manifest = composition.manifest();
    let absolute_run = std::path::absolute(run_dir).unwrap_or_else(|_| run_dir.to_owned());
    let prompt = prompt(
        instance,
        manifest.project.name.as_ref(),
        &standing,
        &absolute_run.join(crate::app::bookkeeper::brief::BRIEF_FILE),
    );
    let mut env = release_env(composition, version);
    env.insert(INSTANCE_VAR.to_owned(), instance.to_string());
    env.insert(RUN_VAR.to_owned(), absolute_run.display().to_string());
    let request = RunRequest {
        role: instance.role.clone(),
        profile: Profile::Build,
        prompt,
        dir: run_dir.to_owned(),
        env,
        holder_file: Some(run_dir.join(runs::HOLDER_FILE)),
    };
    // The role and its runner must build before anything starts (the tool limit included).
    composition
        .role_launch_in(&request, &workspace)
        .map_err(unbuilt)?;
    Ok((request, workspace))
}

/// The variables of the release the batch is of, `version` any of its names (0.6.6 design D8,
/// D26): the manifest's `[env]` filled for it, then the variables that name it ([`run_vars`]).
fn release_env(composition: &Composition, version: &ReleaseVersion) -> BTreeMap<String, String> {
    let RunVars { mut env, names } = run_vars(
        composition.root(),
        composition.manifest(),
        Some(version.as_ref()),
        None,
    );
    env.extend(names);
    env
}

/// The brief's facts: the batch, the other open questions, the open escalations, the papers and
/// the sources by path (D5).
fn batch_brief(
    composition: &Composition,
    batch: &[TicketId],
    board: &dyn Board,
    papers: Vec<Paper>,
) -> Result<BatchBrief, SpawnError> {
    let mut sorted = batch.to_vec();
    sorted.sort();
    let mut open: Vec<TicketId> = board
        .questions()?
        .into_iter()
        .map(|question| question.id)
        .filter(|id| !batch.contains(id))
        .collect();
    open.sort();
    open.dedup();
    let manifest = composition.manifest();
    let root = composition.root();
    let mut notes: Vec<RepoPath> = Vec::new();
    if let Some(index) = manifest.design.index_path(root)
        && let Ok(relative) = index.strip_prefix(root)
    {
        notes.push(RepoPath::from(relative.display().to_string()));
    }
    notes.extend(manifest.bookkeeper.notes.iter().cloned());
    Ok(BatchBrief {
        batch: sorted,
        open,
        escalated: board.escalations()?,
        papers,
        notes,
    })
}

/// The version's papers staged in the run folder ([`stage_papers`]), each signed one named by its
/// staged copy, which the brief reads.
fn run_papers(
    composition: &Composition,
    version: &ReleaseVersion,
    run_dir: &Path,
) -> Result<Vec<Paper>, SpawnError> {
    let release = papers_release(composition, version.as_ref())?;
    let mut papers = stage_papers(composition, &release, run_dir)?;
    for paper in papers.iter_mut().filter(|paper| paper.signed) {
        if let Some(file) = Path::new(paper.name.as_str()).file_name() {
            let copy = run_dir.join(PAPERS_DIR).join(file);
            paper.name = RepoPath::from(copy.display().to_string());
        }
    }
    Ok(papers)
}

/// The role's standing brief, written into the run folder: a copy of the project's own, else the
/// pack's. The role briefs are zaf's to read, denied to every instance (D16), so the prompt names
/// the copy. Returns the file the prompt names.
fn standing_brief(composition: &Composition, run_dir: &Path) -> Result<PathBuf, SpawnError> {
    let own = composition
        .state_dir()
        .join(ROLES_DIR)
        .join(format!("{BOOKKEEPER_ROLE}.md"));
    let text = if own.is_file() {
        fs::read_to_string(&own).map_err(|error| SpawnError::Read {
            path: own,
            reason: error.to_string(),
        })?
    } else {
        BOOKKEEPER_BRIEF.to_owned()
    };
    let file = run_dir.join(BRIEF_FILE);
    write(&file, &text)?;
    Ok(std::path::absolute(&file).unwrap_or(file))
}

/// What the Bookkeeper's launch may read in its own run folder `run_dir`, each where it is there:
/// the standing brief, the batch's brief, and the folders `batch`, `papers`, `questions` and
/// `rulings` it reads from. The launch records beside them (`launch.toml`, `launch.json`) are not
/// listed, so they stay closed.
pub fn readable_in(run_dir: &Path) -> Vec<PathBuf> {
    [
        BRIEF_FILE,
        crate::app::bookkeeper::brief::BRIEF_FILE,
        BATCH_FILE,
        PAPERS_DIR,
        crate::app::bookkeeper::brief::QUESTIONS_DIR,
        crate::app::bookkeeper::brief::RULINGS_DIR,
    ]
    .iter()
    .map(|name| run_dir.join(name))
    .filter(|path| path.exists())
    .collect()
}

/// The launch prompt: one line naming the instance and the batch's lowest question, pointing at
/// the standing brief and the batch's brief.
fn prompt(instance: &Instance, project: &str, standing: &Path, batch_brief: &Path) -> String {
    format!(
        "You are {instance}, the bookkeeper instance for the batch led by question {} of project \
         {project}. Read {} first, then {}, and follow them exactly.",
        instance.epic,
        standing.display(),
        batch_brief.display(),
    )
}

/// The process runner for `prepared`: `zaf launch bookkeeper --dir <workspace> --prompt <text>`
/// from the project root, killed at `[bookkeeper] timeout_minutes`. The run's output goes to its
/// run folder (the request's folder), the workspace being the instance's alone.
fn runner_for(composition: &Composition, prepared: &Prepared) -> Result<ProcessRunner, SpawnError> {
    let zaf = binary::path_to_start().map_err(|why| unavailable(&why))?;
    let line = format!(
        "cd {} && exec {} launch {} --dir {} --prompt {{prompt}}",
        single_quote(&composition.root().to_string_lossy()),
        single_quote(&zaf.to_string_lossy()),
        single_quote(BOOKKEEPER_ROLE),
        single_quote(&prepared.workspace.to_string_lossy()),
    );
    Ok(ProcessRunner::new(
        CommandLine::from(line),
        composition.manifest().bookkeeper.timeout,
    ))
}

/// Runs the launch of `request` to its end and records how it ended in `run_dir`: the exit code,
/// `timeout` for a run past the runner's bound, whose process groups are then ended, or `error`.
/// It then asks the running scheduler for a tick. It posts nothing on any ticket: no launch
/// marker, no exit marker. A run folder that cannot be written leaves the run folder's holder to
/// say the run ended, as for any launch.
pub fn supervise(runner: &dyn Runner, run_dir: &Path, request: &RunRequest) {
    supervise_on(runner, run_dir, request, None);
}

/// [`supervise`] with `runtime` as the container runtime, which a run past its bound ends a
/// containerised instance through.
pub fn supervise_on(
    runner: &dyn Runner,
    run_dir: &Path,
    request: &RunRequest,
    runtime: Option<&dyn ContainerRuntime>,
) {
    let now = humantime::format_rfc3339_seconds(SystemTime::now()).to_string();
    let _ = runs::mark_started(run_dir, &now);
    let exit = match runner.run(request) {
        Ok(output) => LaunchExit::Code(output.exit_code),
        Err(error @ PortError::TimedOut { .. }) => {
            // The bound ended `zaf launch`; the instance it started runs in a group of its own.
            crate::app::launch::end_recorded_on(run_dir, runtime);
            LaunchExit::TimedOut(error.to_string())
        }
        Err(error) => {
            note_error(run_dir, &error.to_string());
            LaunchExit::Error(error.to_string())
        }
    };
    let _ = runs::finish(run_dir, &exit.status());
    ask_for_tick(run_dir, request);
}

/// Asks the running scheduler for a tick at the end of the run of `request`, whose folder is
/// `<state>/runs/<slug>/`. A request that cannot be written is said on stderr and changes nothing
/// else: the scheduler's timer picks the end up.
fn ask_for_tick(run_dir: &Path, request: &RunRequest) {
    let Some(state_dir) = run_dir.parent().and_then(Path::parent) else {
        return;
    };
    let Some(instance) = request.env.get(INSTANCE_VAR) else {
        return;
    };
    let instance = InstanceName::from(instance.clone());
    let now = SystemTime::now();
    let asked = tick_request::bookkeeper_ended(state_dir, &instance, now, &process::alive);
    if let Err(not_asked) = asked {
        let who = tick_request::bookkeeper_end(&instance);
        crate::eprintln_zaf!("zaf bookkeeper: {}", not_asked.left_to_the_timer(&who));
    }
}

/// The Bookkeeper's workspace: a checkout of the main branch at its head, under the state folder.
///
/// `main` is read as `origin/main`, else `main` (in isolated mode `[isolated] base`, when set,
/// names it the same way): zaf's clone is the repository here, so the clone's refs are the ones
/// read. The workspace is a detached git worktree of that repository, made on the first batch and
/// moved to the head's commit, clean, on every later one. Nothing is fetched. Returns its path.
///
/// # Errors
///
/// [`SpawnError::Port`] when no ref names a commit, when git cannot be run or refuses, or when
/// the workspace's place holds something that is no checkout of the repository.
pub fn main_workspace(composition: &Composition) -> Result<PathBuf, SpawnError> {
    let root = composition.root();
    let commit = main_head(composition)?;
    let dir = composition.state_dir().join(WORKSPACE_DIR);
    let dir = std::path::absolute(&dir).unwrap_or(dir);
    if dir.join(".git").exists() {
        git(&dir, &["checkout", "--force", "--detach", &commit])?;
        git(&dir, &["clean", "-ffdx"])?;
        return Ok(dir);
    }
    if dir.exists() {
        let empty = fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_none());
        if !empty {
            return Err(refused(&format!(
                "{} exists and is no checkout; move it away so the Bookkeeper's workspace can be made",
                dir.display()
            )));
        }
    }
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent).map_err(|source| SpawnError::Write {
            path: parent.to_owned(),
            source,
        })?;
    }
    // A worktree the repository still lists from a folder that is gone would hold the place.
    git(root, &["worktree", "prune"])?;
    git(
        root,
        &[
            "worktree",
            "add",
            "--force",
            "--detach",
            &dir.to_string_lossy(),
            &commit,
        ],
    )?;
    Ok(dir)
}

/// The commit the main branch's head names in the project's repository.
fn main_head(composition: &Composition) -> Result<String, SpawnError> {
    let root = composition.root();
    let base = composition
        .manifest()
        .isolated
        .as_ref()
        .and_then(|isolated| isolated.base.as_ref())
        .map(|base| base.as_ref().to_owned());
    let candidates: Vec<String> = match base {
        Some(base) => {
            let plain = base.strip_prefix("origin/").unwrap_or(&base).to_owned();
            vec![format!("origin/{plain}"), plain]
        }
        None => MAIN_REFS.iter().map(|name| (*name).to_owned()).collect(),
    };
    candidates
        .iter()
        .find_map(|reference| {
            git(
                root,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{reference}^{{commit}}"),
                ],
            )
            .ok()
            .map(|text| text.trim().to_owned())
            .filter(|commit| !commit.is_empty())
        })
        .ok_or_else(|| {
            unavailable(&format!(
                "no main branch to check out: none of {} names a commit in {}",
                candidates.join(", "),
                root.display()
            ))
        })
}

/// Runs `git` in `dir`, hooks and file system monitor off; its stdout, or the failure with git's
/// own words.
fn git(dir: &Path, args: &[&str]) -> Result<String, SpawnError> {
    let mut command = Command::new("git");
    command.current_dir(dir).args(args);
    let count = std::env::var(crate::ports::GIT_CONFIG_COUNT).ok();
    command.envs(host_git_config_env(count.as_deref()));
    // A process group of its own, so a Ctrl-C meant for zaf does not cut a checkout short.
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let output = command
        .output()
        .map_err(|error| unavailable(&format!("git: {error}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(SpawnError::Port(PortError::Backend(format!(
            "git {}: {}",
            args.join(" "),
            stderr.trim()
        ))));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn write(path: &Path, text: &str) -> Result<(), SpawnError> {
    fs::write(path, text).map_err(|source| SpawnError::Write {
        path: path.to_owned(),
        source,
    })
}

fn refused(why: &str) -> SpawnError {
    SpawnError::Port(PortError::Rejected(why.to_owned()))
}

fn unavailable(why: &str) -> SpawnError {
    SpawnError::Port(PortError::Unavailable(why.to_owned()))
}

/// A composition that does not build what the launch needs, as the port error it is.
fn unbuilt(error: impl std::fmt::Display) -> SpawnError {
    SpawnError::Port(PortError::Unavailable(error.to_string()))
}

#[cfg(test)]
mod tests;
