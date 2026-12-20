//! `zaf spawn --once`: one tick of the spawner: planning and challenger launches, each open
//! epic getting the one its stage calls for ([`tick`]); a challenged epic's tasks are built by
//! their phases, never by a launched instance; the release branch is not built.
//!
//! Nothing the tick plans from is kept in step by hand: each read derives it.
//! Whether a launch still runs comes from its run folder and the process table
//! ([`runs`]), which launches still hold slots follows from that, a claim counts
//! only while its instance runs (unless its task has a recorded pull request or a running
//! phase, see [`held`]), and the board answers the rest. `.zaf/spawn.state`
//! keeps only the instance counter.
//!
//! [`prepare`] records `lost` for a launch that ended with nobody there to record
//! it, releases every task claimed by an instance that no longer runs, reads the
//! board and the guard, plans the tick with [`tick::plan`] and reserves each planned
//! launch in its run folder, held by the tick until the instance starts; it keeps the open
//! questions it read, by the issue each was raised on, for the tick's label sync
//! ([`crate::app::schedule::labels`]), which sets each open ticket's label from its place.
//! [`detach`]
//! then starts one and returns, never waiting for its end (D52): [`begin`] records the launch on
//! the epic and writes its brief in `.zaf/runs/<instance slug>/`, and the process the caller
//! starts, `zaf spawn launch-run <run folder>`, becomes the run folder's holder. That process
//! runs [`run_begun`] through the Runner port, which is `zaf launch`: the instance's role in
//! that folder, where the runner records the instance's own process, with `ZAF_RUN` naming it
//! and `ZAF_SIZE` its size ([`launch_size`]) in its environment; it keeps the instance's output as
//! `report.md` there and records the exit in the run folder and on the epic, so the tick that
//! started it is long gone by then. Launch and exit are HTML
//! comments on the epic: `<!-- zaf:launch <instance> -->` and
//! `<!-- zaf:exit <instance> <status> -->`, the status being the exit code, `error`
//! when the runner could not run, `timeout` when the run passed its time bound, or
//! `lost`. A timed-out instance's claims go back to the board at its exit.
//!
//! The phase tick's step 3 ([`inline`]) runs every ready `zaf`-kind action with `zaf do`, one
//! after another, at no cost to the budget; [`outcome::TickOutcome`] is what a tick did, its
//! `ran` filled from there. Step 5 ([`crate::app::schedule::ask`]) raises every question the
//! scheduler asks (a failed wait with no `on-fail`, an action getting nowhere, an overdue check
//! wait, a dead dependency, a cycle, an unchallenged epic), at no cost either; it fills
//! `questions` and `asked`. Step 4 ([`waits`])
//! launches every ready `wait` action detached with `zaf spawn phase`, at no cost and never
//! waiting for one; the waits it launched fill `waits`, and they are not the tick's one model start.
//! Step 6 ([`start`]) starts a model phase for each free slot, each the longest ready that fits the budget,
//! never waiting for it; it fills `started`. [`crate::app::schedule::tick`] assembles them: it
//! places every open ticket whose type has a `[phases]` list with the scheduling core, from the
//! forge and the phase run folders, storing none of it, and runs steps 3 to 6 on the lane in that
//! order into one outcome. Such a task is the phase steps' alone: the tick's plan launches no
//! instance for a task. Step 7 ([`post_tick`]) runs the `post-tick` hook with the whole
//! outcome as JSON on its stdin.
//!
//! A dry run ([`plan_only`] and [`dry_run`]) plans the same tick and describes
//! each launch it would make, writing nothing: no state, no run folder, no comment, no label.
//!
//! [`stop`] ends the instance running a task and releases its claim (`zaf spawn stop`).
//!
//! [`phase`] starts one phase action of a task (`zaf spawn phase`) through the same gate as the
//! tick: it releases the task's claim when the instance that holds it has ended
//! ([`release_orphaned`], as [`prepare`] does), takes the next instance number from the same
//! counter, under the same lock, and writes a phase run folder in `.zaf/phases/` rather than
//! `.zaf/runs/`.

pub mod blockers;
pub mod built;
pub mod digest;
pub mod escalations;
mod held_open;
pub mod inline;
pub mod outcome;
pub mod papers;
pub mod phase;
pub mod post_tick;
pub mod profile_use;
pub mod record;
pub mod replans;
pub mod runs;
pub mod scheduler;
pub mod start;
pub mod start_record;
mod state;
pub mod stop;
pub mod tick;
pub mod view;
pub mod waits;
pub mod watch;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub use inline::{run_inline, run_zaf_actions};
pub use outcome::{PassedOver, Ran, Started, TickOutcome};
use runs::Run;
pub use start::{EPIC_SIZE, InUse, PlannedModel, STARVE_AFTER, start_outcome, start_planned};
pub use state::{SpawnState, bookkeeper_launches, derive, holds_slot, load, save};
pub use tick::{
    Closing, EpicCandidate, EpicSkip, HalfFinished, NOT_BUILT, PLANNING_ROLE, PastLaunch, Plan,
    PlannedLaunch, ReplanFacts, Settings, SlotCount, Snapshot, Swept, finish_half_filed,
    replan_facts, sweep,
};
pub use waits::{launch_outcome, launch_waits};

use super::actions::{PHASES_DIR, SliceRecords, ended_instances, running_tasks};
use super::guard::{GUARD_FILE, Level};
use super::plan::again::PlanAgain;
use super::plan::vocabulary_refused::read_vocabulary_refused;
use super::schedule::gather::questions_by_issue;
use super::schedule::last_message::last_message;
use super::schedule::{tick as schedule_tick, ticks};
use crate::domain::plan::read::PlanGraph;
use crate::domain::plan::record::GraphHash;
use crate::domain::schedule::ExitCode;
use crate::domain::{
    CHALLENGER_ROLE, Epic, EpicStage, Instance, Profile, ReleaseVersion, RoleName, RuledQuestion,
    TaskSize, TicketId,
};
use crate::manifest::Manifest;
use crate::ports::{
    Board, ClaimRecord, ContainerRuntime, Holder, NewQuestion, PortError, RUN_VAR, RunRequest,
    Runner, SIZE_VAR,
};

/// The one-line launch prompt of an instance the tick launches (planning, the
/// challenger), with `{instance}`, `{role}`, `{epic}`, `{project}` and `{brief}` placeholders.
pub const EPIC_PROMPT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/spawn/epic-prompt.txt"
));

/// The planning instance's standing brief when the project keeps none of its own.
pub const PLANNING_BRIEF: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/spawn/planning-brief.md"
));

/// The challenger's standing brief when the project keeps none of its own.
pub const CHALLENGER_BRIEF: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/assets/spawn/challenger-brief.md"
));

/// The pack's standing brief for `role`: the challenger's, or the planning instance's for any
/// other role the tick launches.
pub fn pack_brief(role: &RoleName) -> &'static str {
    match role.as_str() {
        CHALLENGER_ROLE => CHALLENGER_BRIEF,
        _ => PLANNING_BRIEF,
    }
}

/// The folder under the state folder holding one run folder per instance.
pub const RUNS_DIR: &str = "runs";

/// The folder under the state folder holding the briefs, which hold no key.
pub use crate::app::brief::BRIEFS_DIR;

/// The folder under the state folder where a project keeps its own standing briefs.
pub const ROLES_DIR: &str = "roles";

/// The instance's output inside its run folder.
pub const REPORT_FILE: &str = "report.md";

/// What the process that supervises a launch writes its own output to, in the run folder.
pub const LAUNCHER_LOG: &str = "launcher.log";

/// The pack's brief, written into the run folder when the project has none.
pub const BRIEF_FILE: &str = "brief.md";

/// Why a tick could not be planned or a launch recorded.
#[derive(Debug, thiserror::Error)]
pub enum SpawnError {
    /// The board failed.
    #[error(transparent)]
    Port(#[from] PortError),
    /// A state file is there but unreadable.
    #[error("cannot read {path}: {reason}")]
    Read {
        /// The file.
        path: PathBuf,
        /// Why.
        reason: String,
    },
    /// A state file or the run folder could not be written.
    #[error("cannot write {path}: {source}")]
    Write {
        /// The file.
        path: PathBuf,
        /// Why.
        source: std::io::Error,
    },
}

/// The part of `.zaf/guard.json` the spawner reads.
#[derive(Debug, serde::Deserialize)]
struct GuardLevel {
    level: Level,
}

/// The guard level from `<state dir>/guard.json`; green when the file is absent.
pub fn read_guard(state_dir: &Path) -> Result<Level, SpawnError> {
    let path = state_dir.join(GUARD_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(Level::Green),
        Err(source) => {
            return Err(SpawnError::Read {
                path,
                reason: source.to_string(),
            });
        }
    };
    serde_json::from_str::<GuardLevel>(&text)
        .map(|guard| guard.level)
        .map_err(|error| SpawnError::Read {
            path,
            reason: error.to_string(),
        })
}

/// Reads what the tick needs from the board: the ready tasks, the open tasks their blockers
/// lead to and the blockers that can never close (see [`blockers`]); the open epics and the
/// issues an open question waits on; and, from `runs`, every launch recorded so far.
pub fn snapshot(board: &dyn Board, runs: &[Run]) -> Result<Snapshot, PortError> {
    read_snapshot(board, runs).map(|(snapshot, _)| snapshot)
}

/// [`snapshot`], with the open questions it read by the issue each was raised on.
fn read_snapshot(board: &dyn Board, runs: &[Run]) -> Result<(Snapshot, Questions), PortError> {
    let ready = board.ready()?;
    let epics = board.epics()?;
    let found = blockers::read(board, &ready, &epics)?;
    let mut open = found.graph;
    let mut ready_waits = blockers::Graph::new();
    for ticket in &ready {
        if let Some(named) = open.remove(&ticket.id) {
            ready_waits.insert(ticket.id, named);
        }
    }
    let questions = board.questions()?;
    let questioned = questions
        .iter()
        .filter_map(|question| NewQuestion::raised_on(question.body.as_str()))
        .collect();
    let by_issue = questions_by_issue(&questions);
    let version_holds = version_holds(board, runs, &by_issue)?;
    let snapshot = Snapshot {
        ready,
        open,
        ready_waits,
        dead: found.dead,
        epics,
        questioned,
        launched: runs.iter().filter_map(past_launch).collect(),
        rulings: Vec::new(),
        version_holds,
        papers_waiting: BTreeMap::new(),
        unnumbered: BTreeMap::new(),
    };
    Ok((snapshot, by_issue))
}

/// The releases a planning run's `vocabulary-refused` record holds (0.6.3 design D9): each with
/// the run's epic and the oldest question in `questions` raised on it at or after the record. A
/// record with no such open question holds nothing. The board times a question in whole seconds,
/// so the record's time is cut to its second.
fn version_holds(
    board: &dyn Board,
    runs: &[Run],
    questions: &Questions,
) -> Result<BTreeMap<ReleaseVersion, (TicketId, TicketId)>, PortError> {
    let mut holds = BTreeMap::new();
    for run in runs {
        let planner = run
            .instance()
            .filter(|instance| instance.role.as_str() == PLANNING_ROLE);
        let Some(planner) = planner else {
            continue;
        };
        let Some(record) = read_vocabulary_refused(&run.dir) else {
            continue;
        };
        let Ok(since_epoch) = record.at.duration_since(SystemTime::UNIX_EPOCH) else {
            continue;
        };
        let refused_at = SystemTime::UNIX_EPOCH + Duration::from_secs(since_epoch.as_secs());
        for &question in questions.get(&planner.epic).into_iter().flatten() {
            let opened = board.opened_at(question)?;
            if opened.is_some_and(|opened| opened >= refused_at) {
                holds.insert(record.version, (planner.epic, question));
                break;
            }
        }
    }
    Ok(holds)
}

/// Why each of `epics` is held, as the tick reads it ([`tick::held::read_hold`]), from the open
/// `questions` and the run folders `runs` already read; `alive` says which runs still run. An
/// epic that is not held is left out. Nothing is stored: `zaf status`, the hub and the chair read
/// it each time (0.6.3 design D5). Rulings are not read: a ruling that clears a hold launches
/// planning at the next tick, and until then the hold shows.
///
/// # Errors
///
/// A [`PortError`] when the board cannot say when a question that may hold a version opened.
pub fn epic_holds(
    board: &dyn Board,
    runs: &[Run],
    epics: &[Epic],
    questions: &[crate::domain::Ticket],
    alive: &dyn Fn(&Holder) -> bool,
) -> Result<BTreeMap<TicketId, crate::domain::spawn::hold::EpicHold>, PortError> {
    let by_issue = questions_by_issue(questions);
    let snapshot = Snapshot {
        epics: epics.to_vec(),
        questioned: by_issue.keys().copied().collect(),
        launched: runs.iter().filter_map(past_launch).collect(),
        version_holds: version_holds(board, runs, &by_issue)?,
        ..Snapshot::default()
    };
    let running: Vec<Instance> = runs
        .iter()
        .filter(|run| run.running(alive))
        .filter_map(Run::instance)
        .collect();
    Ok(epics
        .iter()
        .filter_map(|epic| {
            let mut hold = tick::held::read_hold(epic, &snapshot, &by_issue, &running)?;
            if let crate::domain::spawn::hold::EpicHold::PlannedNothing { said, .. } = &mut hold {
                *said = planner_said(epic.id, runs);
            }
            Some((epic.id, hold))
        })
        .collect())
}

/// The last message of `epic`'s newest planning run, when it left one.
fn planner_said(epic: TicketId, runs: &[Run]) -> Option<String> {
    let (_, newest) = runs
        .iter()
        .filter_map(|run| Some((past_launch(run)?, run)))
        .filter(|(past, _)| {
            past.instance.epic == epic && past.instance.role.as_str() == PLANNING_ROLE
        })
        .max_by_key(|(past, _)| past.reserved_at)?;
    last_message(&newest.dir)
}

/// The open questions by the issue each was raised on.
pub type Questions = BTreeMap<TicketId, BTreeSet<TicketId>>;

/// A run folder's launch, when it records the instance and a readable reservation time. A run
/// that failed on the model login is no launch ([`crate::app::login::run_failed_on_login`]).
fn past_launch(run: &Run) -> Option<PastLaunch> {
    if crate::app::login::run_failed_on_login(&run.dir) {
        return None;
    }
    let record = run.record.as_ref()?;
    Some(PastLaunch {
        instance: record.instance.parse().ok()?,
        reserved_at: humantime::parse_rfc3339_weak(&record.reserved_at).ok()?,
        graph: record.graph_hash(),
        from_ruling: run.from_ruling(),
        exit: run.exit.as_deref().map(|status| {
            status
                .parse::<i32>()
                .map_or(ExitCode::FAILURE, ExitCode::from)
        }),
    })
}

/// The task phases that run now: the live phase run folders, one each.
pub fn live_phases(
    state_dir: &Path,
    alive: &dyn Fn(&Holder) -> bool,
) -> Result<Vec<crate::app::actions::LivePhase>, SpawnError> {
    let dir = state_dir.join(crate::app::actions::PHASES_DIR);
    crate::app::actions::live_phases(&dir, alive)
        .map_err(|reason| SpawnError::Read { path: dir, reason })
}

fn phases_running(state_dir: &Path, alive: &dyn Fn(&Holder) -> bool) -> Result<u32, SpawnError> {
    Ok(u32::try_from(live_phases(state_dir, alive)?.len()).unwrap_or(u32::MAX))
}

/// What [`prepare`] did before any launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// Whether the tick starts no model because a run failed on the model login (D59), as read
    /// under the lock.
    pub login_held: bool,
    /// The releases whose planning waits for their signed papers on the integration branch, each
    /// with why (0.6.5 design D5), as read for this tick.
    pub papers_waiting: BTreeMap<ReleaseVersion, String>,
    /// The releases with no number, each with the start check's sentence (0.6.6 design D22), as
    /// read for this tick.
    pub unnumbered: BTreeMap<ReleaseVersion, String>,
    /// The tick's plan; its launches are reserved in their run folders.
    pub plan: Plan,
    /// Launches that ended with nobody there to record it, each recorded as `lost`.
    pub lost: Vec<String>,
    /// The tasks claimed by an instance that no longer runs, each released.
    pub released: Vec<Released>,
    /// The open questions the plan read, by the issue each was raised on: what the label sync
    /// reads for a project with no `[phases]`, whose tick gathers nothing.
    pub questions: Questions,
    /// The task whose ready `implement` phase was passed over three ticks in a row: the plan held
    /// a slot back from the launches for it, and the phase steps place it first (D21).
    pub owed: Option<TicketId>,
    /// The open epics the snapshot read as done, whose tasks' workspaces the epic sweep cleans
    /// (D15, [`tick::sweep`]).
    pub done: Vec<Epic>,
    /// What closing each done epic did (D25, [`tick::close_done`]); none in a dry run, which
    /// writes nothing.
    pub closed: Vec<Closing>,
    /// The re-plan rulings due on the epics the plan launches planning on, read before the
    /// launches were reserved (D18): what each launch's brief carries ([`LaunchContext::replans`]).
    pub replans: Vec<RuledQuestion>,
    /// The plan-again mark each planning launch the plan makes comes from, by its epic (0.6.3
    /// D8, [`replans::planned_marks`]): what its brief ends with ([`LaunchContext::plan_again`]).
    pub marks: BTreeMap<TicketId, PlanAgain>,
    /// The re-plans planning did not file, each raised as a question on its epic and escalated
    /// before the plan was made (D18, [`escalations::escalate_unfiled_replans`]); none in a dry
    /// run, which writes nothing.
    pub escalated: escalations::ReplanEscalations,
    /// The epics whose challenger ended twice with no report, each raised as a question on its
    /// epic and escalated before the plan was made (D43,
    /// [`escalations::escalate_failed_challenges`]).
    pub failed_challenges: escalations::ChallengeEscalations,
    /// The epics whose planning failed twice, each raised as a question on its epic and escalated
    /// before the plan was made (0.6.3 design D9, [`escalations::escalate_failed_planning`]).
    pub failed_planning: escalations::PlanningEscalations,
    /// The epics held at the re-plan cap, each raised as a question on its epic and escalated
    /// before the plan was made (0.6.3 design D7, [`escalations::escalate_replan_caps`]).
    pub replan_caps: escalations::ReplanCapEscalations,
}

/// The rulings of `snapshot` due on each epic `plan` launches planning on ([`tick::due_replans`]),
/// each once, read with `running` as the plan read them.
fn planned_replans(snapshot: &Snapshot, plan: &Plan, running: &[Instance]) -> Vec<RuledQuestion> {
    let mut due: Vec<RuledQuestion> = Vec::new();
    let planning = plan
        .launches
        .iter()
        .filter(|planned| planned.instance.role.as_str() == PLANNING_ROLE);
    for planned in planning {
        let Some(epic) = snapshot
            .epics
            .iter()
            .find(|epic| epic.id == planned.instance.epic)
        else {
            continue;
        };
        for ruled in tick::due_replans(epic, &snapshot.rulings, &snapshot.launched, running) {
            if !due.iter().any(|kept| kept.question == ruled.question) {
                due.push(ruled.clone());
            }
        }
    }
    due
}

/// The epics of `snapshot` whose stage is done.
fn done_epics(snapshot: &Snapshot) -> Vec<Epic> {
    snapshot
        .epics
        .iter()
        .filter(|epic| epic.stage() == EpicStage::Done)
        .cloned()
        .collect()
}

/// A task released from an instance that no longer runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Released {
    /// The task.
    pub task: TicketId,
    /// The instance that held it.
    pub instance: Instance,
}

/// The file a tick holds locked from reading the counter to saving it, so two ticks never
/// plan the same instance number or the same slot.
pub const SPAWN_LOCK_FILE: &str = "spawn.lock";

/// Takes the spawner's lock, waiting for a tick that holds it; the OS drops it with the file.
/// Every holder keeps it for a few reads and writes: a tick's `prepare`, a phase start, an inline
/// run's opening, and the raising of one question ([`crate::app::schedule::ask::ask`]).
pub(crate) fn lock(state_dir: &Path) -> Result<std::fs::File, SpawnError> {
    let (file, path) = open_lock(state_dir)?;
    file.lock()
        .map(|()| file)
        .map_err(|source| SpawnError::Write { path, source })
}

/// The lock file, created when it is missing, and its path; nothing locked yet.
fn open_lock(state_dir: &Path) -> Result<(std::fs::File, PathBuf), SpawnError> {
    let path = state_dir.join(SPAWN_LOCK_FILE);
    std::fs::create_dir_all(state_dir)
        .and_then(|()| {
            std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
        })
        .map(|file| (file, path.clone()))
        .map_err(|source| SpawnError::Write { path, source })
}

/// Whether another tick holds the spawner's lock right now, found without waiting for it: the
/// lock is taken and let go at once when it is free. A tick that takes it between this look and its
/// own `prepare` is waited for there, as plain `--once` waits (`zaf spawn --once --no-wait`).
pub fn lock_is_held(state_dir: &Path) -> Result<bool, SpawnError> {
    let (file, path) = open_lock(state_dir)?;
    match file.try_lock() {
        Ok(()) => Ok(false),
        Err(std::fs::TryLockError::WouldBlock) => Ok(true),
        Err(std::fs::TryLockError::Error(source)) => Err(SpawnError::Write { path, source }),
    }
}

/// The tasks held by the forge's facts or by a running phase, whatever instance claimed them:
/// those with a recorded pull request (`.zaf/slices/<task>.pr`, read or not) and those with a live
/// phase process (`.zaf/phases/`, #437). A phase run folder that cannot be read is an error, never
/// a guess, and a pull request record that cannot be read holds its task, so no claim is released
/// on a read that failed.
pub fn held(
    state_dir: &Path,
    alive: &dyn Fn(&Holder) -> bool,
) -> Result<BTreeSet<TicketId>, SpawnError> {
    let phases = state_dir.join(PHASES_DIR);
    let mut held = SliceRecords::in_state_dir(state_dir).tasks_with_pr();
    held.extend(
        running_tasks(&phases, alive).map_err(|reason| SpawnError::Read {
            path: phases,
            reason,
        })?,
    );
    Ok(held)
}

/// The instances of the phase run folders (`.zaf/phases/`) that no longer run: an `exit` recorded,
/// or a holder that is gone. A phase run folder that cannot be read is an error, never a guess.
pub fn ended_phases(
    state_dir: &Path,
    alive: &dyn Fn(&Holder) -> bool,
) -> Result<BTreeSet<String>, SpawnError> {
    let phases = state_dir.join(PHASES_DIR);
    ended_instances(&phases, alive).map_err(|reason| SpawnError::Read {
        path: phases,
        reason,
    })
}

/// `orphaned(claims, runs, ended, alive, held)`: the claims held by an instance this machine
/// started that no longer runs: its launch run folder is there and its holder is dead, or its
/// phase run folder is in `ended` (see [`ended_phases`]). A claim by an instance with no run
/// folder here (one started by hand, or on another machine) is not this machine's to judge, so
/// it stays. A task in `held` (see [`held`]) is not orphaned: a task with a recorded pull request
/// is held by its forge facts and one with a running phase by that phase, so its claim stays
/// until the task is done (the ruling on #426).
pub fn orphaned<'a>(
    claims: &'a [ClaimRecord],
    runs: &[Run],
    ended: &BTreeSet<String>,
    alive: &dyn Fn(&Holder) -> bool,
    held: &BTreeSet<TicketId>,
) -> Vec<&'a ClaimRecord> {
    let gone: BTreeSet<&str> = runs
        .iter()
        .filter(|run| !run.running(alive))
        .map(|run| run.slug.as_str())
        .collect();
    claims
        .iter()
        .filter(|claim| {
            gone.contains(slug(&claim.instance).as_str())
                || ended.contains(&claim.instance.to_string())
        })
        .filter(|claim| !held.contains(&claim.task))
        .collect()
}

/// Plans one tick and reserves its launches, each held by `holder`, the process that will
/// run them, until its runner starts the instance. When a reservation or the counter cannot be
/// written, the reservations already made are taken back and the error is the tick's.
///
/// Before planning, the run folders and the process table are read: a launch that ended
/// with nobody to record it gets `lost` on its epic and in its run folder, and every task
/// claimed by an instance that no longer runs is released, so another instance can claim it.
///
/// It reads no ruling, so no re-plan launches: [`prepare_ruled`] is the tick's.
pub fn prepare(
    board: &dyn Board,
    state_dir: &Path,
    manifest: &Manifest,
    alive: &dyn Fn(&Holder) -> bool,
    holder: &Holder,
) -> Result<Prepared, SpawnError> {
    prepare_ruled(board, state_dir, manifest, alive, holder, Vec::new())
}

/// [`prepare`], with `rulings` read through `rulings.cached`: an epic with a due re-plan ruling
/// among them launches planning (D18), and its launch carries the ruling in
/// [`Prepared::replans`].
pub fn prepare_ruled(
    board: &dyn Board,
    state_dir: &Path,
    manifest: &Manifest,
    alive: &dyn Fn(&Holder) -> bool,
    holder: &Holder,
    rulings: Vec<RuledQuestion>,
) -> Result<Prepared, SpawnError> {
    let read_rulings = || rulings.clone();
    prepare_reading(
        board,
        state_dir,
        manifest,
        alive,
        holder,
        &read_rulings,
        &|| false,
        &|_| BTreeMap::new(),
        &|_| None,
    )
}

/// [`prepare_ruled`], with the rulings read by `read_rulings` once the tick holds the lock: a read
/// of the board is made under it, never before (a board that lists its rulings asks the forge).
/// `login_held` is asked under the lock too, since it reads the board's login question (D59); when
/// it holds, no launch is planned or reserved ([`tick::Plan::hold_for_login`]), and
/// [`Prepared::login_held`] says so. `papers_waiting` names, among the releases it is given, those
/// whose planning waits for their signed papers on the integration branch (0.6.5 design D5).
/// `refusal` is the start check: nothing launches for a release it refuses (0.6.6 design D22).
#[allow(clippy::too_many_arguments)]
pub fn prepare_reading(
    board: &dyn Board,
    state_dir: &Path,
    manifest: &Manifest,
    alive: &dyn Fn(&Holder) -> bool,
    holder: &Holder,
    read_rulings: &dyn Fn() -> Vec<RuledQuestion>,
    login_held: &dyn Fn() -> bool,
    papers_waiting: &dyn Fn(&[ReleaseVersion]) -> BTreeMap<ReleaseVersion, String>,
    refusal: &dyn Fn(&ReleaseVersion) -> Option<String>,
) -> Result<Prepared, SpawnError> {
    let _held = lock(state_dir)?;
    let login_held = login_held();
    let rulings = read_rulings();
    let (mut state, found) = state::derive(state_dir, alive)?;
    let mut lost = Vec::new();
    for run in found.iter().filter(|run| run.lost(alive)) {
        let Some(instance) = run.instance() else {
            continue;
        };
        let name = instance.to_string();
        if posts_markers(&instance) {
            board.comment(instance.epic, &exit_marker(&name, runs::LOST))?;
        }
        runs::finish(&run.dir, runs::LOST)?;
        lost.push(name);
    }
    let released = release_orphaned(board, state_dir, &found, alive, None)?;
    let (mut snapshot, questions) = read_snapshot(board, &found)?;
    snapshot.rulings = escalations::with_answered_replans(rulings);
    // A re-plan planning did not file goes to the Engineer before the plan is made, so its open
    // question already holds the epic's launches this tick (D18).
    let escalated = escalations::escalate_unfiled_replans(
        board,
        &snapshot.epics,
        &snapshot.rulings,
        &snapshot.launched,
        &state.running_instances(),
    );
    snapshot
        .questioned
        .extend(escalated.raised.iter().map(|raised| raised.epic));
    // A challenger that ended twice with no report goes to the Engineer the same way (D43).
    let failed_challenges = escalations::escalate_failed_challenges(
        board,
        &snapshot.epics,
        &snapshot.launched,
        &state.running_instances(),
    );
    snapshot
        .questioned
        .extend(failed_challenges.raised.iter().map(|raised| raised.epic));
    // Planning that failed twice goes to the Engineer the same way (0.6.3 design D9).
    let failed_planning = escalations::escalate_failed_planning(
        board,
        state_dir,
        &snapshot.epics,
        &snapshot.launched,
        &state.running_instances(),
    );
    snapshot
        .questioned
        .extend(failed_planning.raised.iter().map(|raised| raised.epic));
    // Planning from rulings that filed no task three times goes to the Engineer (0.6.3 D7).
    let replan_caps = escalations::escalate_replan_caps(
        board,
        &snapshot.epics,
        &snapshot.launched,
        &state.running_instances(),
    );
    snapshot
        .questioned
        .extend(replan_caps.raised.iter().map(|raised| raised.epic));
    // The sweep's epics are read first: a closed epic is not listed again, so this tick is theirs.
    let done = done_epics(&snapshot);
    let closed = tick::close_done(
        &snapshot.epics,
        &snapshot.questioned,
        &crate::domain::done_epics,
        &|epic| board.open_dependencies(epic),
        &|epic| board.close_epic(epic),
    );
    // A closed epic launches nothing.
    snapshot.epics.retain(|epic| {
        !closed
            .iter()
            .any(|closing| closing.epic == epic.id && closing.outcome.is_ok())
    });
    // Asked once per version, after the sweep, so a closed epic's release is not read.
    let versions: BTreeSet<ReleaseVersion> = snapshot
        .epics
        .iter()
        .filter_map(|epic| epic.release().map(ReleaseVersion::from))
        .collect();
    let versions: Vec<ReleaseVersion> = versions.into_iter().collect();
    snapshot.papers_waiting = papers_waiting(&versions);
    snapshot.unnumbered = versions
        .iter()
        .filter_map(|version| Some((version.clone(), refusal(version)?)))
        .collect();
    let level = read_guard(state_dir)?;
    let owed = owed(state_dir);
    let mut plan = tick::plan_owing(
        &snapshot,
        &state,
        level,
        Settings::from(manifest),
        owed.is_some(),
    );
    if login_held {
        plan.hold_for_login();
    }
    plan.phases_running = phases_running(state_dir, alive)?;
    let replans = planned_replans(&snapshot, &plan, &state.running_instances());
    let marks = replans::planned_marks(&snapshot.epics, &plan.launches, &snapshot.launched);
    let now = humantime::format_rfc3339_seconds(SystemTime::now()).to_string();
    let running = state.running_instances();
    // A tick that fails here launches nothing, so what it reserved must not go on holding a slot
    // for as long as `holder` lives.
    let mut reserved = Vec::new();
    let mut reserve = || -> Result<(), SpawnError> {
        for planned in &plan.launches {
            let dir = match challenged_graph(&snapshot, planned) {
                Some(graph) => runs::reserve_challenger(state_dir, planned, holder, &now, &graph)?,
                None => runs::reserve(state_dir, planned, holder, &now)?,
            };
            reserved.push(dir.clone());
            if tick::from_ruling(&snapshot, planned, &running) {
                runs::mark_from_ruling(&dir)?;
            }
            state.next_instance = state
                .next_instance
                .max(planned.instance.number.get().saturating_add(1));
        }
        save(state_dir, &state)
    };
    if let Err(error) = reserve() {
        for dir in &reserved {
            runs::unreserve(dir);
        }
        return Err(error);
    }
    Ok(Prepared {
        done,
        // Only now, so a tick that failed above has not taken a held epic as said.
        closed: held_open::unsaid(state_dir, closed),
        plan,
        lost,
        released,
        questions,
        owed,
        replans,
        marks,
        escalated,
        failed_challenges,
        failed_planning,
        replan_caps,
        login_held,
        papers_waiting: snapshot.papers_waiting,
        unnumbered: snapshot.unnumbered,
    })
}

/// The task whose ready `implement` phase is owed a slot this tick, derived from the last lines of
/// the trace under `state_dir` ([`schedule_tick::owed`], D21); none when the trace has too few.
fn owed(state_dir: &Path) -> Option<TicketId> {
    schedule_tick::owed(&ticks::last(state_dir, schedule_tick::PASSED_OVER_LIMIT))
}

/// The hash of the graph of the epic a challenger's launch is for, read as the tick sees the
/// release now (I14); none for any other role's launch, or an epic the snapshot lacks.
fn challenged_graph(snapshot: &Snapshot, planned: &PlannedLaunch) -> Option<GraphHash> {
    if planned.instance.role.as_str() != CHALLENGER_ROLE {
        return None;
    }
    let epic = snapshot
        .epics
        .iter()
        .find(|epic| epic.id == planned.instance.epic)?;
    Some(PlanGraph::read(epic, &snapshot.epics).hash())
}

/// Releases each task claimed by an instance that no longer runs ([`orphaned`]), or only `task`'s
/// claim when one is named, so another instance can claim it; `runs` are the launch run folders.
/// The caller holds the spawner's lock. A task held by its forge facts or a running phase
/// ([`held`]) keeps its claim.
pub fn release_orphaned(
    board: &dyn Board,
    state_dir: &Path,
    runs: &[Run],
    alive: &dyn Fn(&Holder) -> bool,
    task: Option<TicketId>,
) -> Result<Vec<Released>, SpawnError> {
    let claims: Vec<ClaimRecord> = board
        .claims()?
        .into_iter()
        .filter(|claim| task.is_none_or(|task| claim.task == task))
        .collect();
    let mut released = Vec::new();
    let held = held(state_dir, alive)?;
    let ended = ended_phases(state_dir, alive)?;
    for claim in orphaned(&claims, runs, &ended, alive, &held) {
        board.release(claim.task, &claim.instance)?;
        released.push(Released {
            task: claim.task,
            instance: claim.instance.clone(),
        });
    }
    Ok(released)
}

/// Releases every task in `claims` that `instance` holds, so another instance can claim it.
fn release_held(
    board: &dyn Board,
    claims: &[ClaimRecord],
    instance: &Instance,
) -> Result<Vec<Released>, PortError> {
    let mut released = Vec::new();
    for claim in claims.iter().filter(|claim| &claim.instance == instance) {
        board.release(claim.task, instance)?;
        released.push(Released {
            task: claim.task,
            instance: instance.clone(),
        });
    }
    Ok(released)
}

/// Whether a launch of `instance` is recorded on its epic by a launch comment and an exit
/// comment, the lost-run exit included. The Bookkeeper's is not: its `epic` names a question, and
/// it posts no marker on any ticket (0.6.2 D4). Every reader of `Instance.epic` that posts to it
/// asks here.
pub fn posts_markers(instance: &Instance) -> bool {
    instance.role.as_str() != crate::app::bookkeeper::runs::BOOKKEEPER_ROLE
}

/// The comment that records a launch on its epic.
pub fn launch_marker(instance: &str) -> String {
    format!("<!-- zaf:launch {instance} -->")
}

/// The comment that records an exit on its epic.
pub fn exit_marker(instance: &str, status: &str) -> String {
    format!("<!-- zaf:exit {instance} {status} -->")
}

/// The run folder's name: the instance with spaces and `#` turned into single dashes.
pub fn slug(instance: &Instance) -> String {
    let mut slug = String::new();
    for character in instance.to_string().chars() {
        let character = if character == ' ' || character == '#' {
            '-'
        } else {
            character
        };
        if !(character == '-' && slug.ends_with('-')) {
            slug.push(character);
        }
    }
    slug
}

/// The launch prompt: one line naming the instance, the role, the epic and the project,
/// pointing at the standing brief ([`EPIC_PROMPT`]).
pub fn prompt(launch: &PlannedLaunch, project: &str, brief: &Path) -> String {
    EPIC_PROMPT
        .trim_end()
        .replace("{instance}", &launch.instance.to_string())
        .replace("{role}", launch.instance.role.as_str())
        .replace("{epic}", &launch.instance.epic.to_string())
        .replace("{project}", project)
        .replace("{brief}", &brief.display().to_string())
}

/// Where a launch runs and what it runs with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchContext {
    /// The state folder, `<root>/.zaf`.
    pub state_dir: PathBuf,
    /// The project's name, for the prompt.
    pub project: String,
    /// The launched role's profile.
    pub profile: Profile,
    /// The environment the launch's process runs with, on its [`RunRequest`].
    pub env: BTreeMap<String, String>,
    /// The due re-plan rulings on the launch's epic (D18), each read through `rulings.cached`.
    /// The pack's brief written into the run folder ends with them ([`replans::section`]); a
    /// project's own brief is left as the project keeps it. Empty for a launch with none.
    pub replans: Vec<RuledQuestion>,
    /// The plan-again mark this planning launch came from, when it did (0.6.3 D8). The pack's
    /// brief ends with its note ([`replans::plan_again_section`]).
    pub plan_again: Option<PlanAgain>,
}

/// The manifest's `[env]` table for a launch: `{root}` is the absolute project root, and
/// `{version}` and `{release}` the number and the key of the release the instances build, which
/// `version` (its `ZAF_VERSION`) and `release` (its `ZAF_RELEASE`, when the caller has one) name
/// (0.6.6 design D8, D31a). The runner sets these on top of the inherited environment, and a name
/// set here wins over an inherited one.
pub fn manifest_env(
    manifest: &Manifest,
    root: &Path,
    version: &str,
    release: Option<&str>,
) -> BTreeMap<String, String> {
    crate::app::actions::run_env(root, manifest, Some(version), release)
}

/// How a launched instance ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchExit {
    /// It ran and exited with this code.
    Code(i32),
    /// The runner could not run it.
    Error(String),
    /// The run passed its time bound and was stopped; the runner's message.
    TimedOut(String),
}

impl LaunchExit {
    /// The status word in the exit comment: the exit code, `timeout` or `error`.
    pub fn status(&self) -> String {
        match self {
            Self::Code(code) => code.to_string(),
            Self::TimedOut(_) => "timeout".to_owned(),
            Self::Error(_) => "error".to_owned(),
        }
    }

    /// Whether the run passed its time bound and was stopped.
    pub fn timed_out(&self) -> bool {
        matches!(self, Self::TimedOut(_))
    }

    /// What went wrong, for a run that did not exit on its own.
    pub fn problem(&self) -> Option<&str> {
        match self {
            Self::Code(_) => None,
            Self::Error(reason) | Self::TimedOut(reason) => Some(reason),
        }
    }
}

/// One finished launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launched {
    /// The instance.
    pub instance: Instance,
    /// How it ended.
    pub exit: LaunchExit,
    /// Its run folder, holding `report.md`.
    pub run_dir: PathBuf,
}

/// Runs one reserved launch to its exit and records how it ended in its run folder: [`begin`],
/// then [`run_begun`]. The tick does not run a launch this way: it [`detach`]es it, and the
/// process that supervises it runs [`run_begun`].
pub fn launch(
    board: &dyn Board,
    runner: &dyn Runner,
    context: &LaunchContext,
    planned: &PlannedLaunch,
) -> Result<Launched, SpawnError> {
    let request = begin(board, context, planned)?;
    run_begun(board, runner, context, planned, &request)
}

/// Writes a reserved launch's brief, marks it started and records it on its epic, and gives the
/// request its instance is started with. The standing brief is `<state dir>/roles/<role>.md` when
/// present, else the pack's, written into the run folder. A launch that cannot begin is recorded
/// as an `error` exit, so its slot is free.
pub fn begin(
    board: &dyn Board,
    context: &LaunchContext,
    planned: &PlannedLaunch,
) -> Result<RunRequest, SpawnError> {
    start(board, context, planned).inspect_err(|_| {
        let _ = runs::finish(
            &run_dir(context, planned),
            &LaunchExit::Error(String::new()).status(),
        );
    })
}

/// How a launch is started detached: starts the process that supervises the launch whose run
/// folder is the argument and gives it back as a holder, without waiting for it.
pub type DetachFn<'a> = dyn Fn(&Path) -> Result<Holder, String> + 'a;

/// A launch the tick started and left running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detached {
    /// The instance.
    pub instance: Instance,
    /// Its run folder, which holds its record, its brief and, once it ends, its report.
    pub run_dir: PathBuf,
}

/// Starts a reserved launch through `starter` and returns once it is started, never when it ends
/// (D52): [`begin`], then the supervising process `starter` starts, which becomes the run folder's
/// holder at once, so the launch reads as running after the tick that reserved it has gone. That
/// process runs [`run_begun`]. A launch `starter` cannot start is recorded as an `error` exit on
/// its epic and in its run folder, so its slot is free.
pub fn detach(
    board: &dyn Board,
    context: &LaunchContext,
    planned: &PlannedLaunch,
    starter: &DetachFn<'_>,
) -> Result<Detached, SpawnError> {
    begin(board, context, planned)?;
    let run_dir = run_dir(context, planned);
    let holder = match starter(&run_dir) {
        Ok(holder) => holder,
        Err(why) => {
            fail(board, context, planned)?;
            return Err(SpawnError::Port(PortError::Unavailable(why)));
        }
    };
    if let Err(error) = runs::hold(&run_dir, &holder) {
        let _ = fail(board, context, planned);
        return Err(error);
    }
    Ok(Detached {
        instance: planned.instance.clone(),
        run_dir,
    })
}

/// Records a begun launch that could not run as an `error` exit in its run folder and on its
/// epic, so its slot is free.
pub fn fail(
    board: &dyn Board,
    context: &LaunchContext,
    planned: &PlannedLaunch,
) -> Result<(), SpawnError> {
    let status = LaunchExit::Error(String::new()).status();
    runs::finish(&run_dir(context, planned), &status)?;
    if posts_markers(&planned.instance) {
        board.comment(
            planned.instance.epic,
            &exit_marker(&planned.instance.to_string(), &status),
        )?;
    }
    Ok(())
}

/// The request a begun launch is run with, rebuilt where it is supervised ([`begin`] gave it to
/// the tick, which does not run it).
pub fn request(context: &LaunchContext, planned: &PlannedLaunch) -> RunRequest {
    request_for(context, planned).2
}

/// Runs a begun launch to its exit and records how it ended in its run folder.
///
/// The runner writes the instance's own process into the run folder's `pid` once it starts, so
/// the launch is held by the instance, not by the tick. A runner that cannot run is recorded
/// as an `error` exit, not returned as an error; a board or file failure is.
/// A run that timed out is recorded as a `timeout` exit and every task the
/// instance still held is released; any other exit keeps its claims.
pub fn run_begun(
    board: &dyn Board,
    runner: &dyn Runner,
    context: &LaunchContext,
    planned: &PlannedLaunch,
    request: &RunRequest,
) -> Result<Launched, SpawnError> {
    run_begun_on(board, runner, context, planned, request, None)
}

/// [`run_begun`] with `runtime` as the container runtime, which a run past its time bound ends a
/// containerised instance through.
pub fn run_begun_on(
    board: &dyn Board,
    runner: &dyn Runner,
    context: &LaunchContext,
    planned: &PlannedLaunch,
    request: &RunRequest,
    runtime: Option<&dyn ContainerRuntime>,
) -> Result<Launched, SpawnError> {
    let instance = planned.instance.to_string();
    let run_dir = run_dir(context, planned);
    let (exit, written) = match runner.run(request) {
        Ok(output) => {
            let report = run_dir.join(REPORT_FILE);
            let written =
                std::fs::write(&report, &output.transcript).map_err(|source| SpawnError::Write {
                    path: report,
                    source,
                });
            (LaunchExit::Code(output.exit_code), written)
        }
        Err(error @ PortError::TimedOut { .. }) => {
            // The bound ended `zaf launch`; the instance it started runs in a group of its own.
            crate::app::launch::end_recorded_on(&run_dir, runtime);
            (LaunchExit::TimedOut(error.to_string()), Ok(()))
        }
        Err(error) => (LaunchExit::Error(error.to_string()), Ok(())),
    };
    // The end is recorded before anything that can fail, so the slot is free whatever follows.
    runs::finish(&run_dir, &exit.status())?;
    written?;
    if posts_markers(&planned.instance) {
        board.comment(
            planned.instance.epic,
            &exit_marker(&instance, &exit.status()),
        )?;
    }
    if exit.timed_out() {
        // A timed-out instance is as good as lost: its tasks go back to the board.
        release_held(board, &board.claims()?, &planned.instance)?;
    }
    Ok(Launched {
        instance: planned.instance.clone(),
        exit,
        run_dir,
    })
}

/// A launch's run folder.
fn run_dir(context: &LaunchContext, planned: &PlannedLaunch) -> PathBuf {
    context
        .state_dir
        .join(RUNS_DIR)
        .join(slug(&planned.instance))
}

/// A launch's standing brief: `<state dir>/briefs/<slug>/brief.md`. It holds no key, so the
/// container may mount it, where the run folder (the launch records) is never mounted.
pub fn brief_file(context: &LaunchContext, planned: &PlannedLaunch) -> PathBuf {
    context
        .state_dir
        .join(BRIEFS_DIR)
        .join(slug(&planned.instance))
        .join(BRIEF_FILE)
}

/// Writes the brief, marks the launch started and records it on the epic.
fn start(
    board: &dyn Board,
    context: &LaunchContext,
    planned: &PlannedLaunch,
) -> Result<RunRequest, SpawnError> {
    let instance = planned.instance.to_string();
    let (run_dir, brief, request) = request_for(context, planned);
    std::fs::create_dir_all(&run_dir).map_err(|source| SpawnError::Write {
        path: run_dir.clone(),
        source,
    })?;
    // The project's own brief is copied, so the instance reads its run folder only: the role
    // briefs are zaf's to read, denied to every instance (0.6.2 D16).
    let text = match own_brief(context, &planned.instance.role) {
        Some(own) => std::fs::read_to_string(&own).map_err(|error| SpawnError::Read {
            path: own,
            reason: error.to_string(),
        })?,
        None => run_brief(
            &planned.instance,
            &context.replans,
            context.plan_again.as_ref(),
        ),
    };
    if let Some(folder) = brief.parent() {
        crate::app::brief::ensure_briefs_dir(&context.state_dir)
            .and_then(|_| std::fs::create_dir_all(folder))
            .map_err(|source| SpawnError::Write {
                path: folder.to_owned(),
                source,
            })?;
    }
    std::fs::write(&brief, text).map_err(|source| SpawnError::Write {
        path: brief.clone(),
        source,
    })?;
    let now = humantime::format_rfc3339_seconds(SystemTime::now()).to_string();
    runs::mark_started(&run_dir, &now)?;
    if posts_markers(&planned.instance) {
        board.comment(planned.instance.epic, &launch_marker(&instance))?;
    }
    Ok(request)
}

/// The pack's brief that `instance` gets in its run folder: its role's standing brief, which a
/// planning instance's ends with the due re-plan rulings on its epic (D18). With none, it is the
/// standing brief as it is.
pub fn run_brief(
    instance: &Instance,
    replans: &[RuledQuestion],
    plan_again: Option<&PlanAgain>,
) -> String {
    let mut text = pack_brief(&instance.role).to_owned();
    if instance.role.as_str() != CHALLENGER_ROLE {
        text.push_str(&replans::section(instance.epic, replans));
        text.push_str(&replans::plan_again_section(plan_again));
    }
    text
}

/// The project's own standing brief of `role`, `<state dir>/roles/<role>.md`, when there is one.
fn own_brief(context: &LaunchContext, role: &RoleName) -> Option<PathBuf> {
    let own = context
        .state_dir
        .join(ROLES_DIR)
        .join(format!("{}.md", role.as_str()));
    own.is_file().then_some(own)
}

/// A launch's run folder, its standing brief and its request, touching nothing.
///
/// The brief is the run folder's `brief.md`, which [`start`] writes: a copy of
/// `<state dir>/roles/<role>.md` when present, else the pack's. The runner records the
/// instance's process in the run folder's `pid`.
fn request_for(context: &LaunchContext, planned: &PlannedLaunch) -> (PathBuf, PathBuf, RunRequest) {
    let run_dir = run_dir(context, planned);
    let role = &planned.instance.role;
    let brief = brief_file(context, planned);
    let mut env = context.env.clone();
    env.extend(run_env(&run_dir, role));
    let request = RunRequest {
        role: role.clone(),
        profile: context.profile,
        prompt: prompt(planned, &context.project, &brief),
        dir: run_dir.clone(),
        env,
        holder_file: Some(run_dir.join(runs::HOLDER_FILE)),
    };
    (run_dir, brief, request)
}

/// The size a launch of `role` carries in [`SIZE_VAR`]: `XS` for a planning or challenger
/// instance; none for any other role.
pub fn launch_size(role: &RoleName) -> Option<TaskSize> {
    match role.as_str() {
        PLANNING_ROLE | CHALLENGER_ROLE => Some(TaskSize::XS),
        _ => None,
    }
}

/// What marks a launch's process as a zaf instance for the machine read: [`RUN_VAR`], the
/// absolute path of its run folder, and [`SIZE_VAR`] when its role has a size.
fn run_env(run_dir: &Path, role: &RoleName) -> BTreeMap<String, String> {
    let absolute = std::path::absolute(run_dir).unwrap_or_else(|_| run_dir.to_owned());
    let mut env = BTreeMap::from([(RUN_VAR.to_owned(), absolute.display().to_string())]);
    if let Some(size) = launch_size(role) {
        env.insert(SIZE_VAR.to_owned(), size.name().to_owned());
    }
    env
}

/// Plans one tick the way [`prepare`] does, changing nothing: launches that ended with
/// nobody to record it are returned as lost, not recorded, and nothing is reserved. `rulings` are
/// read as [`prepare_ruled`] reads them.
pub fn plan_only(
    board: &dyn Board,
    state_dir: &Path,
    manifest: &Manifest,
    alive: &dyn Fn(&Holder) -> bool,
    rulings: Vec<RuledQuestion>,
) -> Result<Prepared, SpawnError> {
    let (state, found) = state::derive(state_dir, alive)?;
    let lost = found
        .iter()
        .filter(|run| run.lost(alive))
        .filter_map(Run::instance)
        .map(|instance| instance.to_string())
        .collect();
    let (mut snapshot, questions) = read_snapshot(board, &found)?;
    snapshot.rulings = escalations::with_answered_replans(rulings);
    let level = read_guard(state_dir)?;
    let owed = owed(state_dir);
    let mut plan = tick::plan_owing(
        &snapshot,
        &state,
        level,
        Settings::from(manifest),
        owed.is_some(),
    );
    plan.phases_running = phases_running(state_dir, alive)?;
    Ok(Prepared {
        done: done_epics(&snapshot),
        closed: Vec::new(),
        replans: planned_replans(&snapshot, &plan, &state.running_instances()),
        marks: replans::planned_marks(&snapshot.epics, &plan.launches, &snapshot.launched),
        plan,
        lost,
        released: Vec::new(),
        questions,
        owed,
        escalated: escalations::ReplanEscalations::default(),
        login_held: false,
        papers_waiting: BTreeMap::new(),
        unnumbered: BTreeMap::new(),
        failed_challenges: escalations::ChallengeEscalations::default(),
        failed_planning: escalations::PlanningEscalations::default(),
        replan_caps: escalations::ReplanCapEscalations::default(),
    })
}

/// What a runner would run for an instance's request: the command line and the environment it
/// sets. The instance names the brief folder its line grants.
pub type DescribeFn<'a> =
    dyn Fn(&Instance, &RunRequest) -> Result<(String, BTreeMap<String, String>), PortError> + 'a;

/// One launch a dry run would make.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DryLaunch {
    /// The instance.
    pub instance: String,
    /// Its epic.
    pub epic: u64,
    /// The profile it would run in.
    pub profile_dir: PathBuf,
    /// The environment its process would get, every layer applied.
    pub env: BTreeMap<String, String>,
    /// The full command line.
    pub command: String,
}

impl DryLaunch {
    /// The launch as indented lines under a heading.
    pub fn render_text(&self) -> String {
        let mut lines = vec![
            format!("would launch {}", self.instance),
            format!("  epic #{}", self.epic),
            format!("  profile {}", self.profile_dir.display()),
        ];
        lines.extend(
            self.env
                .iter()
                .map(|(name, value)| format!("  env {name}={value}")),
        );
        lines.push(format!("  command {}", self.command));
        let mut out = lines.join("\n");
        out.push('\n');
        out
    }
}

/// Describes each planned launch with `describe`, launching nothing and writing nothing.
pub fn dry_run(
    jobs: &[(&PlannedLaunch, LaunchContext)],
    profile_dir: &dyn Fn(Profile) -> PathBuf,
    describe: &DescribeFn<'_>,
) -> Result<Vec<DryLaunch>, PortError> {
    jobs.iter()
        .map(|(planned, context)| {
            let (_, _, request) = request_for(context, planned);
            let (command, env) = describe(&planned.instance, &request)?;
            Ok(DryLaunch {
                instance: planned.instance.to_string(),
                epic: planned.instance.epic.get(),
                profile_dir: profile_dir(context.profile),
                env,
                command,
            })
        })
        .collect()
}

/// A role's profile from the manifest; the pack's `build` when the role is absent.
pub fn role_profile(manifest: &Manifest, role: &RoleName) -> Profile {
    manifest
        .roles
        .get(role)
        .map_or(Profile::Build, |section| section.profile)
}

impl Plan {
    /// The plan as text: the slots, the branches not built, every skip.
    pub fn render_text(&self) -> String {
        let slots = &self.slots;
        // The decision used `slots.free`; the line counts the phases too, so it is truthful.
        let running = slots.running.saturating_add(self.phases_running);
        let mut lines = vec![format!(
            "slots {} of {} (guard {}), {running} running, {} free",
            slots.allowed,
            slots.total,
            slots.level,
            slots.allowed.saturating_sub(running)
        )];
        lines.extend(
            NOT_BUILT
                .iter()
                .map(|branch| format!("{branch}: skipped: not built")),
        );
        for (epic, skip) in &self.epics {
            lines.push(format!("{epic} skipped: {}", epic_reason(*skip)));
        }
        for cycle in &self.cycles {
            lines.push(format!("blocker cycle: {}", blockers::render_cycle(cycle)));
        }
        lines.extend(self.dead.iter().map(ToString::to_string));
        for launch in &self.launches {
            lines.push(format!("launching {}", launch.instance));
        }
        let mut out = lines.join("\n");
        out.push('\n');
        out
    }

    /// What the tick passed over, one line each as the dry run words it, for the tick's block: the
    /// epics that launched nothing (an unsigned one is left to the block's `waiting on you`
    /// line), every blocker cycle and every dead blocker.
    pub fn skipped_lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .epics
            .iter()
            .filter(|(_, skip)| *skip != EpicSkip::Unsigned)
            .map(|(epic, skip)| format!("{epic} skipped: {}", epic_reason(*skip)))
            .collect();
        lines.extend(
            self.cycles
                .iter()
                .map(|cycle| format!("blocker cycle: {}", blockers::render_cycle(cycle))),
        );
        lines.extend(self.dead.iter().map(ToString::to_string));
        lines
    }

    /// The plan as JSON, with the finished launches and the lost instances.
    pub fn to_json(&self, launched: &[Detached], lost: &[String]) -> serde_json::Value {
        let launched: Vec<serde_json::Value> = launched
            .iter()
            .map(|launch| {
                serde_json::json!({
                    "instance": launch.instance.to_string(),
                    "epic": launch.instance.epic.get(),
                    "run": launch.run_dir,
                    "report": launch.run_dir.join(REPORT_FILE),
                })
            })
            .collect();
        let epics: Vec<serde_json::Value> = self
            .epics
            .iter()
            .map(|(epic, skip)| {
                serde_json::json!({ "epic": epic.get(), "reason": <&'static str>::from(*skip) })
            })
            .collect();
        let branches: Vec<serde_json::Value> = NOT_BUILT
            .iter()
            .map(|branch| serde_json::json!({ "branch": branch, "reason": "not built" }))
            .collect();
        let cycles: Vec<Vec<u64>> = self
            .cycles
            .iter()
            .map(|cycle| blockers::cycle_numbers(cycle))
            .collect();
        let dead: Vec<blockers::DeadLine> =
            self.dead.iter().map(blockers::DeadLine::from).collect();
        let slots = &self.slots;
        serde_json::json!({
            "slots": {
                "total": slots.total,
                "guard": slots.level.to_string(),
                "allowed": slots.allowed,
                "running": slots.running,
                "free": slots.free,
            },
            "launched": launched,
            "lost": lost,
            "skipped": { "epics": epics, "branches": branches },
            "cycles": cycles,
            "dead_blockers": dead,
        })
    }
}

fn epic_reason(skip: EpicSkip) -> &'static str {
    match skip {
        EpicSkip::Unsigned => "not signed (zaf epic sign is the Engineer's)",
        EpicSkip::Questioned => "a question is open on it",
        EpicSkip::PlanningRuns => "a planning instance runs on it",
        EpicSkip::VersionHeld => "a vocabulary refusal holds its release's planning",
        EpicSkip::NoNumber => "its release has no number yet",
        EpicSkip::PapersNotPlaced => {
            "its release's signed papers are not on the integration branch"
        }
        EpicSkip::PlannedNothing => "planning ran since the signature and filed no task",
        EpicSkip::PlanningFailed => "planning failed twice and filed no task",
        EpicSkip::ReplanCap => "planning from rulings filed no task three times",
        EpicSkip::ChallengerRuns => "the challenger runs on it",
        EpicSkip::ChallengerEnded => "the challenger ran and left no report",
        EpicSkip::Done => "every task is finished",
        EpicSkip::BuiltByPhases => "challenged: its tasks are built by their phases",
        EpicSkip::NoFreeSlot => "no free slot",
        EpicSkip::PhaseOwed => {
            "the free slot is held for an implement phase passed over three ticks"
        }
        EpicSkip::GuardRed => "guard red",
        EpicSkip::LoginFailed => crate::app::schedule::tick::LOGIN_FAILED,
    }
}

#[cfg(test)]
mod tests;
