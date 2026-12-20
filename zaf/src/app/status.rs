//! `zaf status`: the board, running instances, slots, guard and open questions on one screen.
//!
//! Everything on it is read live. The board gives the ready tasks, the claims and the open
//! questions. The run folders and the process table give what is running: an instance runs
//! while the process recorded in its run folder does, so one that died frees its slot at
//! once, with no tick in between. A claim held by an instance that no longer runs is shown
//! as orphaned, not claimed: the next tick releases it, unless its task has a recorded pull request
//! or a running phase, which hold it ([`spawn::held`]). The guard line is whatever
//! `zaf guard` last wrote. The machine line counts every live zaf instance on the machine,
//! from any project, as the process table reads it when asked ([`Status::with_machine`]);
//! the budget line sets that use against the zaf home's `[spawn] budget`
//! ([`Status::with_budget`]).
//!
//! In a project with `[phases]`, where each ticket sits is the core's placement, not its label
//! (R5, [`Status::with_placement`]): `ready` then counts the tickets in the lane (each with its
//! next action under `--more`), and a `waiting` line counts the tickets that wait, each with what
//! it waits on under `--more` (`waiting(question #45)`, `waiting(ticket #5)`). A ticket the core
//! does not place keeps its label's word.
//!
//! Each ready phase the last tick passed over because its slot went to a launch is one line after
//! the waiting ones, as the tick's own output named it, read from the trace's last line (D21).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

mod bookkeeper;
pub mod stuck;
pub mod versions;

use super::epic::EpicLine;
use super::guard::{self, GuardError, GuardState};
use super::hub::next::{Inbox, InboxEpic, InboxTask, NextItem, NextKind, items};
use super::hub::state::{
    HoldState, Problem, ProblemKind, QuestionState, ReleaseDueState, WaitState, WatchState,
};
use super::profile::{StaleProfile, stale_line};
use super::release::{self, DueRelease};
use super::schedule::gather::Gathered;
use super::schedule::lock::{SchedulerEnd, SchedulerLife, scheduler_life};
use super::schedule::shadow;
use super::schedule::ticks;
use super::schedule::trace::ShortPlace;
use super::spawn::{self, blockers, blockers::DeadLine, start_record};
use super::workspaces::UnknownWorkspace;
pub use bookkeeper::{BookkeeperInstance, BookkeeperLine};
pub use versions::VersionLine;

use crate::domain::schedule::{Place, WaitingOn, last_ticks};
use crate::domain::screen::{Line, Meaning, Text, clean};
use crate::domain::spawn::hold::EpicHold;
use crate::domain::{
    Budget, DEFAULT_RESERVE, Epic, EpicStage, Mebibytes, SLOTS_DIR, SizeTable, SlotRecord,
    TaskBody, Ticket, TicketId, TicketSummary, Units,
};
use crate::ports::{Board, ClaimRecord, Holder, MachineInstance, NewQuestion, PortError, live_use};

/// The spawner's state file under the state folder.
pub const SPAWN_STATE_FILE: &str = "spawn.state";

/// Why the status could not be read.
#[derive(Debug, thiserror::Error)]
pub enum StatusError {
    /// The board failed.
    #[error(transparent)]
    Board(#[from] PortError),
    /// `.zaf/spawn.state` is there but unreadable.
    #[error("cannot read {path}: {reason}")]
    SpawnState {
        /// The file.
        path: PathBuf,
        /// Why.
        reason: String,
    },
    /// `.zaf/guard.json` is there but unreadable.
    #[error(transparent)]
    Guard(#[from] GuardError),
    /// The Bookkeeper's runs could not be read.
    #[error("{0}")]
    Bookkeeper(String),
}

/// A ready task whose body does not follow the template, and what is wrong with it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UnparsedLine {
    /// Its issue number.
    pub number: u64,
    /// Its title.
    pub title: String,
    /// One line per problem, as `zaf board lint` prints them.
    pub problems: Vec<String>,
}

/// A live claim.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ClaimLine {
    /// The task.
    pub task: u64,
    /// The instance holding it.
    pub instance: String,
}

/// One task of a launch that runs now, read from its run folder.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Launch {
    /// The task it works on; none for an instance launched with no task (planning, the
    /// challenger), which holds its slot all the same.
    #[serde(default)]
    pub task: Option<u64>,
    /// The instance, as `<role> instance <n> on #<epic>`.
    pub instance: String,
    /// The process holding it, when known: the tick until the instance starts, then the instance.
    #[serde(default)]
    pub pid: Option<u32>,
    /// When it started, RFC 3339, when known.
    #[serde(default)]
    pub started_at: Option<String>,
}

/// A running instance and the tasks it carries.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct InstanceLine {
    /// The instance, as `<role> instance <n> on #<epic>`.
    pub instance: String,
    /// Its tasks.
    pub tasks: Vec<u64>,
}

/// The slots: how many there are and how many are free (a slot is one distinct running instance).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Slots {
    /// The manifest's `[spawn] slots`.
    pub total: u32,
    /// Slots without a launch.
    pub free: u32,
}

/// A build slot a gate run holds now, read from `.zaf/slots/<pid>`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SlotLine {
    /// The instance that runs the gate, or `the Engineer`.
    pub holder: String,
    /// The gate level: `full`, `light` or `tests`.
    pub level: String,
    /// When the run took the slot, RFC 3339.
    pub since: String,
}

/// An open question in full: what `zaf status --more` prints and `--json` carries.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct QuestionDetail {
    /// Its issue number.
    pub number: u64,
    /// The issue it was raised on, when its body says.
    pub raised_on: Option<u64>,
    /// The whole question, without the `Raised on` line.
    pub text: String,
}

impl QuestionDetail {
    fn of(ticket: &Ticket) -> Self {
        Self {
            number: ticket.id.get(),
            raised_on: NewQuestion::raised_on(ticket.body.as_str()).map(TicketId::get),
            text: NewQuestion::text_of(ticket).trim().to_owned(),
        }
    }
}

/// A ticket in the lane, as the core places it, and the action it runs next.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LaneLine {
    /// The ticket.
    pub task: u64,
    /// Its next action.
    pub next: String,
}

/// A ticket that waits, as the core places it, and on what, in short: `waiting(question #45)`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct WaitingLine {
    /// The ticket.
    pub task: u64,
    /// What it waits on, in short ([`ShortPlace`]).
    pub on: String,
    /// It waits only on things that end by themselves: a check, a merge or the base.
    #[serde(skip)]
    pub moves: bool,
}

/// An epic whose planning is held, as the tick reads it ([`spawn::epic_holds`]): the screen never
/// decides a hold.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct HeldLine {
    /// The epic.
    pub epic: u64,
    /// Why it is held.
    pub reason: String,
    /// What clears the hold.
    pub way_out: String,
    /// What the epic's planner said last, when the hold carries it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

/// A task phase that runs now: a slot, like an instance, counted as the tick's budget counts it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PhaseLine {
    /// The task.
    pub task: u64,
    /// The action it runs.
    pub action: String,
    /// The epic the phase's instance names, when it does.
    pub epic: Option<u64>,
    /// When it started, RFC 3339.
    pub started_at: String,
}

/// A release whose objectives or design are due, and the command that runs the phase.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReleaseLine {
    /// The release's key.
    pub version: String,
    /// Its label; none until [`Status::with_versions`] gives the releases.
    pub label: Option<String>,
    /// What the Engineer reads (0.6.6 D9), for the screen's lines; the JSON has the key and the
    /// label.
    #[serde(skip)]
    pub shown: String,
    /// The phase due: `objectives` or `design`.
    pub phase: String,
    /// The command that runs it.
    pub command: String,
    /// The way on to the phase: open zaf's chair in a terminal.
    pub way_on: String,
    /// Each Deliverable its documents flag as unclear; not in the JSON (D1: no new key).
    #[serde(skip)]
    pub unclear: Vec<release::UnclearFlag>,
}

impl From<&DueRelease> for ReleaseLine {
    fn from(due: &DueRelease) -> Self {
        Self {
            version: due.version.clone(),
            label: None,
            shown: due.shown.clone(),
            phase: due.phase.name().to_owned(),
            command: due.command(),
            way_on: due.way_on().to_owned(),
            unclear: due.unclear.clone(),
        }
    }
}

/// The whole screen.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Status {
    /// The open epics, each with its stage; none on a board that cannot list them.
    pub epics: Vec<EpicLine>,
    /// The releases whose objectives or design are due; empty until [`Status::with_releases`].
    pub releases: Vec<ReleaseLine>,
    /// Every release in the one order; empty until [`Status::with_versions`].
    pub versions: Vec<VersionLine>,
    /// Tasks open for a claim whose body follows the template; with the placement read
    /// ([`Status::with_placement`]), the tickets in the lane and those the core does not place
    /// that are labelled `ready`.
    pub ready: Vec<TicketSummary>,
    /// The tickets in the lane, each with its next action; empty until
    /// [`Status::with_placement`].
    pub lane: Vec<LaneLine>,
    /// The epics whose planning is held, each with its reason and way out, as the tick reads them
    /// ([`Status::with_held`]).
    pub held: Vec<HeldLine>,
    /// Nothing can move ([`stuck::nothing_can_move`]); kept current by each `with_` step.
    pub stuck: bool,
    /// Each cause nothing can move, with its way out ([`stuck::why_stuck`]); empty when something
    /// can move, or it gives none.
    pub why_stuck: Vec<stuck::StuckCause>,
    /// How the scheduler ended, in a line: stopped by hand, or died with its last line; none while
    /// one runs, or when none has run.
    pub scheduler_end: Option<String>,
    /// Where the build's start is, or why it was refused or died; none when no start has run or
    /// it is up ([`start_line`]). The release by the name its record holds, its key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// [`start`](Self::start) in its parts, for the screen to name the release as shown (0.6.6
    /// D9) once the versions are read.
    #[serde(skip)]
    start_parts: Option<StartLine>,
    /// The held epics as the tick read them, for [`stuck::why_stuck`].
    #[serde(skip)]
    holds: Vec<(TicketId, EpicHold)>,
    /// What became of the scheduler of this project's lock.
    #[serde(skip)]
    life: SchedulerLife,
    /// The tickets that wait, each with what it waits on; none until [`Status::with_placement`]
    /// reads the placement, and then no `waiting` line is printed.
    pub waiting: Option<Vec<WaitingLine>>,
    /// Ready tasks whose body does not, which the spawner skips.
    pub unparsed: Vec<UnparsedLine>,
    /// Claims held now by an instance that runs, or by one this machine did not launch.
    pub claimed: Vec<ClaimLine>,
    /// Claims held by an instance this machine launched that no longer runs: free, and
    /// released by the next tick.
    pub orphaned: Vec<ClaimLine>,
    /// Running instances, read from the run folders: one slot each, however many tasks.
    pub running_count: usize,
    /// The running instances, each once with the tasks it carries.
    pub instances: Vec<InstanceLine>,
    /// Every running launch, one per task.
    pub running: Vec<Launch>,
    /// The Bookkeepers that run now, each once with its age and batch size. They hold no slot:
    /// neither `running_count`, `instances` nor `slots` counts them (D3).
    pub bookkeepers: Vec<BookkeeperInstance>,
    /// Why the running Bookkeepers could not be read, when they could not: `bookkeepers` is
    /// empty, and the screen says `could not read the running Bookkeepers: <why>` in its place.
    pub bookkeepers_unread: Option<String>,
    /// The `bookkeeper` line; off until [`Status::with_bookkeeper`].
    pub bookkeeper: BookkeeperLine,
    /// The task phases that run now, read from `.zaf/phases/`; each holds one slot and is
    /// counted in `running_count`.
    pub phases: Vec<PhaseLine>,
    /// The slots.
    pub slots: Slots,
    /// The build slots gate runs hold now, one per live record in `.zaf/slots/`.
    pub held_slots: Vec<SlotLine>,
    /// The guard as last computed; none if `zaf guard` never ran.
    pub guard: Option<GuardState>,
    /// Questions still waiting for the Engineer.
    pub questions: Vec<TicketSummary>,
    /// The same questions with their whole text, read from the bodies the board already gave.
    pub question_details: Vec<QuestionDetail>,
    /// Generated profiles older than the manifest or zaf, or with no stamp; `zaf spawn`
    /// refuses them. [`status`] leaves it empty, [`Status::with_stale`] fills it.
    pub stale: Vec<StaleProfile>,
    /// The stale profiles a live run uses: launches on them wait for the tick to regenerate them
    /// (D54). The tick decides the wait; [`Status::with_in_use`] only reports it.
    pub in_use: Vec<String>,
    /// Blocker cycles among the open tasks reached from the ready ones, each from its
    /// lowest task: the first waits for the second, the last for the first.
    pub cycles: Vec<Vec<u64>>,
    /// Blockers those tasks name that never close.
    pub dead_blockers: Vec<DeadLine>,
    /// What the Engineer must look at on the board, as the hub's Problems read it: an open epic
    /// whose every task was dropped (`kind` `every_task_dropped`).
    pub problems: Vec<Problem>,
    /// Every live zaf instance on the machine, from any project; empty until
    /// [`Status::with_machine`] gives the process table's read.
    pub machine: Machine,
    /// The machine budget against the live use; no machine cap until
    /// [`Status::with_budget`] gives the manifest's.
    pub budget: BudgetLine,
    /// The ready phases the last tick passed over because their slot went to a launch, each as
    /// the tick's output named it: `passed over implement #7: its slot went to a launch` (D21).
    pub passed_over: Vec<String>,
    /// The folders under the workspaces folder that no slice record names, warned of as the
    /// tick warns of them and never removed (D15); empty until [`Status::with_unknown_workspaces`].
    pub unknown_workspaces: Vec<UnknownWorkspace>,
    /// What the item rules of the Next for you list read, gathered as the screen is: the epics
    /// with their links, releases and waits, the questions with their doors and links, the
    /// scheduler's state and the releases due. [`Status::needs_you`] builds the items from it.
    #[serde(skip)]
    inbox: Inbox,
}

/// The machine budget and how much of it the live instances use, read when asked and never
/// stored.
///
/// The text screen prints it as `budget <used> of <units> units, reserve <n>`, or
/// `budget: no machine cap` when the zaf home sets no `[spawn] budget`; the JSON carries the
/// use in units, the budget, the reserve and the size table.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BudgetLine {
    /// The live use of the machine, the machine line's total, in units.
    #[serde(rename = "in_use_units", serialize_with = "units_as_number")]
    pub in_use: Units,
    /// The machine's `[spawn] budget`, in units; none means no machine cap.
    pub units: Option<u32>,
    /// The machine's `[spawn] reserve`, in units: what an E leaves free of the budget.
    pub reserve: u32,
    /// What each size costs, in units.
    pub sizes: SizeTable,
}

impl Default for BudgetLine {
    /// No machine cap, nothing in use, the default reserve and the default sizes.
    fn default() -> Self {
        Self {
            in_use: Units::default(),
            units: None,
            reserve: DEFAULT_RESERVE,
            sizes: SizeTable::default(),
        }
    }
}

/// Units as a plain number of units, `34.5`, rather than the mebibytes they hold.
fn units_as_number<S: serde::Serializer>(units: &Units, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_f64(units.as_f64())
}

/// The live zaf instances of the whole machine, read from the process table when asked.
///
/// The text screen prints it as `machine: <n> instances in <m> projects, <u> units in use`;
/// the JSON carries the total as `memory_mib`, mebibytes, which a unit is 1024 of.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Machine {
    /// How many projects they come from: their distinct roots.
    pub projects: usize,
    /// The live use of the machine: the memory of every instance, summed.
    #[serde(rename = "memory_mib")]
    pub in_use: Units,
    /// Each instance once.
    pub instances: Vec<MachineLine>,
}

/// One live instance of the machine.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MachineLine {
    /// The root of the project that launched it.
    pub root: PathBuf,
    /// Who it is, as `<role> instance <n> on #<epic>`, when its environment says.
    pub instance: Option<String>,
    /// Its size name; none for a launch that carries none.
    pub size: Option<String>,
    /// The resident memory of its processes, summed, in mebibytes.
    pub memory_mib: Mebibytes,
}

impl Machine {
    /// The screen's view of the machine read.
    pub fn read(instances: &[MachineInstance]) -> Self {
        let roots: BTreeSet<&Path> = instances.iter().map(|one| one.root.as_path()).collect();
        Self {
            projects: roots.len(),
            in_use: live_use(instances),
            instances: instances
                .iter()
                .map(|one| MachineLine {
                    root: one.root.clone(),
                    instance: one.instance.clone(),
                    size: one.size.map(|size| size.name().to_owned()),
                    memory_mib: one.memory,
                })
                .collect(),
        }
    }
}

/// Reads the running launches through the spawner's own reader, so both count alike.
fn read_spawn_state(
    state_dir: &Path,
    alive: &dyn Fn(&Holder) -> bool,
) -> Result<(spawn::SpawnState, Vec<spawn::runs::Run>), StatusError> {
    spawn::derive(state_dir, alive).map_err(spawn_error)
}

/// A spawner read's failure as the screen's.
fn spawn_error(error: spawn::SpawnError) -> StatusError {
    match error {
        spawn::SpawnError::Read { path, reason } => StatusError::SpawnState { path, reason },
        spawn::SpawnError::Write { path, source } => StatusError::SpawnState {
            path,
            reason: source.to_string(),
        },
        spawn::SpawnError::Port(error) => StatusError::Board(error),
    }
}

/// [`status`] over the open epics and questions `board` lists, read here once: what a test that
/// has no verb above it to read them uses.
#[cfg(test)]
pub(crate) fn status_listing(
    board: &dyn Board,
    state_dir: &Path,
    slots: u32,
    alive: &dyn Fn(&Holder) -> bool,
) -> Result<Status, StatusError> {
    let (epics, questions) = super::schedule::gather::read_lists(board)?;
    status(board, state_dir, slots, alive, &epics, &questions)
}

/// Reads the board, the run folders and `guard.json` into one screen; `alive` says whether a
/// recorded process still runs.
pub fn status(
    board: &dyn Board,
    state_dir: &Path,
    slots: u32,
    alive: &dyn Fn(&Holder) -> bool,
    trees: &[Epic],
    open_questions: &[Ticket],
) -> Result<Status, StatusError> {
    let (state, runs) = read_spawn_state(state_dir, alive)?;
    // A Bookkeeper runs outside the slots: its own row lists it and nothing else counts it. Rows
    // that cannot be read are one `could not read` line in their place, as the tick's digest has
    // it, and the rest of the screen stands.
    let bookkeeper_launches = spawn::bookkeeper_launches(&runs, alive);
    let (bookkeepers, bookkeepers_unread) = match bookkeeper::instances(
        &bookkeeper_launches,
        state_dir,
        board,
        alive,
        SystemTime::now(),
    ) {
        Ok(found) => (found, None),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };
    let epics = trees.iter().map(EpicLine::from).collect();
    let problems: Vec<Problem> = trees
        .iter()
        .filter_map(Problem::every_task_dropped)
        .chain(Problem::tick_failed(&last_ticks(&ticks::records(
            state_dir, 1000,
        ))))
        .collect();
    let ready_tickets = board.ready()?;
    let found = blockers::read(board, &ready_tickets, trees)?;
    let cycles = blockers::cycles(&found.graph)
        .iter()
        .map(|cycle| blockers::cycle_numbers(cycle))
        .collect();
    let dead_blockers = blockers::dead(&found.graph, &found.dead)
        .iter()
        .map(blockers::DeadLine::from)
        .collect();
    let mut ready = Vec::new();
    let mut unparsed = Vec::new();
    for ticket in &ready_tickets {
        let problems = TaskBody::problems(ticket.body.as_str());
        if problems.is_empty() {
            ready.push(ticket.summary());
        } else {
            unparsed.push(UnparsedLine {
                number: ticket.id.get(),
                title: ticket.title.to_string(),
                problems: problems.iter().map(ToString::to_string).collect(),
            });
        }
    }
    let claims = board.claims()?;
    let held = spawn::held(state_dir, alive).map_err(spawn_error)?;
    let ended = spawn::ended_phases(state_dir, alive).map_err(spawn_error)?;
    let orphaned_claims = spawn::orphaned(&claims, &runs, &ended, alive, &held);
    let claim_line = |claim: &ClaimRecord| ClaimLine {
        task: claim.task.get(),
        instance: claim.instance.to_string(),
    };
    let claimed = claims
        .iter()
        .filter(|claim| !orphaned_claims.contains(claim))
        .map(claim_line)
        .collect();
    let orphaned = orphaned_claims.into_iter().map(claim_line).collect();
    let questions = open_questions.iter().map(Ticket::summary).collect();
    let question_details = open_questions.iter().map(QuestionDetail::of).collect();
    // A board that cannot tell the doors shows every question as a two-way one.
    let doors = board.open_doors().unwrap_or_default();
    let mut inbox = Inbox {
        epics: trees.iter().map(|tree| inbox_epic(board, tree)).collect(),
        questions: open_questions
            .iter()
            .map(|ticket| QuestionState {
                number: ticket.id.get(),
                raised_on: NewQuestion::raised_on(ticket.body.as_str()).map(TicketId::get),
                text: NewQuestion::text_of(ticket).trim().to_owned(),
                door: doors.contains(&ticket.id),
                url: Some(ticket.url.to_string()).filter(|url| !url.is_empty()),
                escalation: None,
            })
            .collect(),
        watch: Some(WatchState::read(state_dir, alive)),
        ..Inbox::default()
    };
    // The one reading of a hold, the tick's own, so the tick, the chair and this screen agree.
    let holds = spawn::epic_holds(board, &runs, trees, open_questions, alive)?;
    for epic in &mut inbox.epics {
        epic.hold = holds
            .get(&TicketId::from(epic.number))
            .map(|hold| HoldState::of(hold, epic.number));
    }
    // A batch of tasks shares one instance and one slot; the state counts them.
    let phases: Vec<PhaseLine> = spawn::live_phases(state_dir, alive)
        .map_err(spawn_error)?
        .into_iter()
        .map(|phase| PhaseLine {
            task: phase.task.get(),
            epic: phase.epic().map(TicketId::get),
            started_at: humantime::format_rfc3339_seconds(phase.started_at).to_string(),
            action: phase.action.to_string(),
        })
        .collect();
    let in_use = state.running() + phases.len();
    let instances = state
        .running_instances()
        .into_iter()
        .map(|instance| InstanceLine {
            tasks: state.tasks_of(&instance),
            instance: instance.to_string(),
        })
        .collect();
    let start = start_line(start_record::read_with(state_dir, alive));
    let screen = Status {
        epics,
        releases: Vec::new(),
        versions: Vec::new(),
        ready,
        lane: Vec::new(),
        held: Vec::new(),
        stuck: false,
        why_stuck: Vec::new(),
        scheduler_end: None,
        start: start.as_ref().map(|line| line.text(&line.release)),
        start_parts: start,
        holds: Vec::new(),
        life: scheduler_life(state_dir, alive),
        waiting: None,
        unparsed,
        claimed,
        orphaned,
        slots: Slots {
            total: slots,
            free: slots.saturating_sub(u32::try_from(in_use).unwrap_or(u32::MAX)),
        },
        held_slots: read_slots(state_dir, alive),
        running_count: in_use,
        instances,
        running: state.launches,
        bookkeepers,
        bookkeepers_unread,
        bookkeeper: BookkeeperLine::default(),
        phases,
        guard: guard::read(state_dir)?,
        questions,
        question_details,
        stale: Vec::new(),
        in_use: Vec::new(),
        cycles,
        dead_blockers,
        problems,
        machine: Machine::default(),
        budget: BudgetLine::default(),
        passed_over: last_passed_over(state_dir),
        unknown_workspaces: Vec::new(),
        inbox,
    };
    Ok(screen.with_held(holds.into_iter().collect()))
}

/// The line that says where a build's start is, in its parts: the release it starts, and its
/// step while it runs, its refusal, or that it died while at a step.
#[derive(Debug, Clone, PartialEq, Eq)]
struct StartLine {
    /// The release, by the name the start's record holds.
    release: String,
    /// What follows its name: `: <step>` or ` refused: <why>`.
    rest: String,
}

impl StartLine {
    /// The line, the release named `name`.
    fn text(&self, name: &str) -> String {
        format!("start of {name}{}", self.rest)
    }
}

/// The line that says where a build's start is: its step while it runs, its refusal, or that it
/// died while at a step; none when no start ran or it is up.
fn start_line(record: Option<start_record::StartRecord>) -> Option<StartLine> {
    let record = record?;
    let rest = match record.end {
        Some(start_record::StartEnd::Up) => return None,
        Some(start_record::StartEnd::Refused { why, .. }) => format!(" refused: {why}"),
        None => format!(": {}", record.step.label()),
    };
    Some(StartLine {
        release: record.version.to_string(),
        rest,
    })
}

/// The line that says how a scheduler ended; none while one runs or when none has.
fn end_line(life: &SchedulerLife) -> Option<String> {
    match life {
        SchedulerLife::Running | SchedulerLife::Never => None,
        SchedulerLife::Ended { end, .. } => Some(format!(
            "scheduler {}",
            match end {
                SchedulerEnd::StoppedByHand => "stopped by hand",
                SchedulerEnd::Asked => "ended when asked",
                SchedulerEnd::TerminalClosed => "ended: its terminal closed",
                SchedulerEnd::Built => "ended: the version was built",
                SchedulerEnd::Archived => "ended: the version was archived",
            }
        )),
        SchedulerLife::Died { last_line, .. } => Some(match last_line {
            Some(line) => format!("scheduler died, its last line: {line}"),
            None => "scheduler died".to_owned(),
        }),
    }
}

/// The ready phases the last tick in the trace under `state_dir` passed over, each as the tick's
/// output named it ([`spawn::PassedOver::line`]); none when there is no trace, or its last tick passed
/// none over.
fn last_passed_over(state_dir: &Path) -> Vec<String> {
    ticks::last(state_dir, 1)
        .iter()
        .flat_map(|recorded| &recorded.did.passed_over)
        .map(|step| step.passed_over().line())
        .collect()
}

/// An epic as the item rules read it. An unsigned epic carries the link its signer opens, which
/// the board gives for one read of the epic's issue; a read that fails shows none.
fn inbox_epic(board: &dyn Board, tree: &Epic) -> InboxEpic {
    let (done, total) = tree.tally();
    let stage = tree.stage();
    InboxEpic {
        number: tree.id.get(),
        title: tree.title.to_string(),
        stage,
        release: tree.release().map(str::to_owned),
        url: (stage == EpicStage::Unsigned)
            .then(|| {
                board
                    .task(tree.id)
                    .ok()
                    .map(|ticket| ticket.url.to_string())
            })
            .flatten()
            .filter(|url| !url.is_empty()),
        done: u32::try_from(done).unwrap_or(u32::MAX),
        total: u32::try_from(total).unwrap_or(u32::MAX),
        hold: None,
        tasks: tree
            .tasks
            .iter()
            .map(|task| InboxTask {
                number: task.number.get(),
                waits: Vec::new(),
            })
            .collect(),
    }
}

/// The live records of `.zaf/slots/`, oldest first. A record whose process is gone is
/// dropped: its file is removed, best effort, so it never shows again.
fn read_slots(state_dir: &Path, alive: &dyn Fn(&Holder) -> bool) -> Vec<SlotLine> {
    let Ok(entries) = std::fs::read_dir(state_dir.join(SLOTS_DIR)) else {
        return Vec::new();
    };
    let mut live = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let pid = entry.file_name().to_string_lossy().parse::<u32>().ok();
        let record = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<SlotRecord>(&text).ok());
        // Not a record (or one still being written): shown nowhere, removed never.
        if let (Some(pid), Some(record)) = (pid, record) {
            let holder = Holder {
                pid,
                start: record.start.clone(),
            };
            if alive(&holder) {
                live.push(SlotLine {
                    holder: record.holder,
                    level: record.level,
                    since: record.since,
                });
            } else {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    live.sort_by(|a, b| a.since.cmp(&b.since).then_with(|| a.holder.cmp(&b.holder)));
    live
}

/// A piece of a line: `text`, meaning `meaning`.
fn piece(meaning: Meaning, text: impl Into<Text>) -> (Meaning, Text) {
    (meaning, text.into())
}

/// The word that opens a line, with the spaces that align what follows.
fn label(text: &str) -> (Meaning, Text) {
    piece(Meaning::Bold, text)
}

/// A count: dim when it is zero.
fn count(number: impl std::fmt::Display) -> (Meaning, Text) {
    let text = number.to_string();
    let meaning = if text == "0" {
        Meaning::Dim
    } else {
        Meaning::Noun
    };
    piece(meaning, text)
}

/// A task's id, `#12`.
fn task_id(number: u64) -> (Meaning, Text) {
    piece(Meaning::Noun, format!("#{number}"))
}

/// ` (#1 #2)` as pieces, or none for no number.
fn numbers(lines: impl Iterator<Item = u64>) -> Vec<(Meaning, Text)> {
    let mut out = Vec::new();
    for (index, number) in lines.enumerate() {
        out.push(piece(Meaning::Dim, if index == 0 { " (" } else { " " }));
        out.push(task_id(number));
    }
    if !out.is_empty() {
        out.push(piece(Meaning::Dim, ")"));
    }
    out
}

impl Status {
    /// The screen with the machine's live instances, as the process table reads them now.
    #[must_use]
    pub fn with_machine(mut self, instances: &[MachineInstance]) -> Self {
        self.machine = Machine::read(instances);
        self.budget.in_use = self.machine.in_use;
        self
    }

    /// The screen with the machine budget and size table, measured against the machine's
    /// live use.
    #[must_use]
    pub fn with_budget(mut self, budget: Budget) -> Self {
        self.budget = BudgetLine {
            in_use: self.machine.in_use,
            units: budget.units,
            reserve: budget.reserve,
            sizes: budget.sizes,
        };
        self
    }

    /// The screen with where the core places each open ticket with a phase list at `now`, from
    /// `gathered`: `ready` is then the tickets in the lane, beside those the core does not place
    /// that are labelled `ready`; `lane` gives each lane ticket's next action and `waiting` each
    /// waiting ticket and what it waits on.
    #[must_use]
    pub fn with_placement(mut self, gathered: &Gathered, now: SystemTime) -> Self {
        let tickets: BTreeMap<TicketId, &Ticket> = gathered
            .open
            .iter()
            .map(|ticket| (ticket.id, ticket))
            .collect();
        let placed_here: BTreeSet<u64> = gathered
            .tickets
            .iter()
            .map(|facts| facts.ticket.get())
            .collect();
        self.ready
            .retain(|summary| !placed_here.contains(&summary.number.get()));
        let mut waiting = Vec::new();
        for placed in shadow::places(gathered, now) {
            match &placed.place {
                Place::InLane { next, .. } => {
                    self.lane.push(LaneLine {
                        task: placed.ticket.get(),
                        next: next.to_string(),
                    });
                    if let Some(ticket) = tickets.get(&placed.ticket) {
                        self.ready.push(ticket.summary());
                    }
                }
                Place::Waiting(waits) => {
                    waiting.push(WaitingLine {
                        task: placed.ticket.get(),
                        on: ShortPlace::of(&placed.place).to_string(),
                        moves: waits.iter().all(|wait| {
                            matches!(
                                wait,
                                WaitingOn::Check(..) | WaitingOn::Merge(_) | WaitingOn::Base(_)
                            )
                        }),
                    });
                    let waits: Vec<WaitState> = waits.iter().map(WaitState::from).collect();
                    for task in self
                        .inbox
                        .epics
                        .iter_mut()
                        .flat_map(|epic| &mut epic.tasks)
                        .filter(|task| task.number == placed.ticket.get())
                    {
                        task.waits.clone_from(&waits);
                    }
                }
                Place::Running(_) | Place::Done => {}
            }
        }
        self.ready.sort_by_key(|summary| summary.number);
        self.waiting = Some(waiting);
        self.refresh_stuck();
        self
    }

    /// The screen with these holds, each epic's reading already made ([`spawn::epic_holds`]);
    /// the screen renders the reading and never decides a hold itself.
    #[must_use]
    pub fn with_held(mut self, held: Vec<(TicketId, EpicHold)>) -> Self {
        self.holds.clone_from(&held);
        self.held = held
            .into_iter()
            .map(|(epic, hold)| HeldLine {
                epic: epic.get(),
                reason: hold.reason(),
                way_out: hold.way_out(epic),
                said: match &hold {
                    EpicHold::PlannedNothing { said, .. } => said.clone(),
                    _ => None,
                },
            })
            .collect();
        self.refresh_stuck();
        self
    }

    /// Reads [`stuck::nothing_can_move`] from what the screen holds now. A waiting list not yet
    /// read counts as no waits; the version is built when it has epics and every one is done.
    fn refresh_stuck(&mut self) {
        let outside = self
            .waiting
            .iter()
            .flatten()
            .filter(|wait| wait.moves)
            .count();
        let built =
            !self.epics.is_empty() && self.epics.iter().all(|epic| epic.stage == EpicStage::Done);
        self.stuck = stuck::nothing_can_move(self.running_count, self.ready.len(), outside, built);
        self.scheduler_end = end_line(&self.life);
        // What the screen cannot read (a failed login, the budget, the papers) stays unsaid.
        let facts = stuck::StuckFacts {
            running: self.running_count,
            ready: self.ready.len(),
            waiting_on_outside: outside,
            open_epics: self
                .epics
                .iter()
                .filter(|epic| epic.stage != EpicStage::Done)
                .count(),
            version_built: built,
            open_questions: self
                .questions
                .iter()
                .map(|question| question.number)
                .collect(),
            held_epics: self.holds.clone(),
            waiting_tasks: self
                .waiting
                .iter()
                .flatten()
                .filter(|wait| !wait.moves)
                .map(|wait| TicketId::from(wait.task))
                .collect(),
            login_failed: false,
            budget_stopped: false,
            papers: None,
            scheduler_runs: matches!(self.life, SchedulerLife::Running),
        };
        self.why_stuck = stuck::why_stuck(&facts)
            .map(|stuck| stuck.causes)
            .unwrap_or_default();
    }

    /// `stuck: nothing can move`, then each held epic with its reason and way out.
    fn held_lines(&self, out: &mut Vec<Line>) {
        if self.stuck {
            out.push(vec![piece(Meaning::Failed, stuck::LINE)]);
        }
        for held in &self.held {
            out.push(vec![
                label("held      "),
                task_id(held.epic),
                piece(Meaning::Dim, " "),
                piece(Meaning::Waiting, clean(&held.reason)),
            ]);
            if let Some(said) = &held.said {
                out.push(vec![
                    piece(Meaning::Dim, "  planner said: "),
                    piece(Meaning::Waiting, clean(said)),
                ]);
            }
            out.push(vec![
                piece(Meaning::Dim, "  way out: "),
                piece(Meaning::Verb, clean(&held.way_out)),
            ]);
        }
        for cause in &self.why_stuck {
            out.push(vec![
                piece(Meaning::Dim, "  because "),
                piece(Meaning::Waiting, clean(&cause.what)),
            ]);
            out.push(vec![
                piece(Meaning::Dim, "  way out: "),
                piece(Meaning::Verb, clean(&cause.way_out)),
            ]);
        }
        if let Some(end) = &self.scheduler_end {
            out.push(vec![piece(Meaning::Failed, clean(end))]);
        }
        if let Some(start) = &self.start_parts {
            let line = start.text(&self.release_shown(&start.release));
            out.push(vec![piece(Meaning::Waiting, clean(&line))]);
        }
    }

    /// The screen with the `bookkeeper` line.
    #[must_use]
    pub fn with_bookkeeper(mut self, line: BookkeeperLine) -> Self {
        self.bookkeeper = line;
        self
    }

    /// The `--version` the scheduler of this project runs for, when one runs
    /// ([`WatchState::building`]).
    #[must_use]
    pub fn scheduler_version(&self) -> Option<&str> {
        self.inbox.watch.as_ref()?.building()
    }

    /// The screen with the releases whose objectives or design are due.
    #[must_use]
    pub fn with_releases(mut self, due: &[DueRelease]) -> Self {
        self.releases = due.iter().map(ReleaseLine::from).collect();
        self.inbox.releases_due = due.iter().map(ReleaseDueState::from).collect();
        self.label_releases();
        self
    }

    /// The screen with the versions of the project and their state.
    #[must_use]
    pub fn with_versions(mut self, versions: Vec<VersionLine>) -> Self {
        self.versions = versions;
        self.label_releases();
        self
    }

    /// The release `name` names (its key, its number or its ID) as the Engineer reads it
    /// (0.6.6 D9), from the versions read; `name` itself when none is.
    fn release_shown(&self, name: &str) -> String {
        self.versions
            .iter()
            .find(|version| {
                version.version == name
                    || version.number.as_deref() == Some(name)
                    || version.id.as_deref() == Some(name)
            })
            .map_or_else(|| name.to_owned(), |version| version.shown.clone())
    }

    /// Gives each release due the label its version carries.
    fn label_releases(&mut self) {
        for release in &mut self.releases {
            release.label = self
                .versions
                .iter()
                .find(|version| version.version == release.version)
                .and_then(|version| version.label.clone());
        }
    }

    /// `releases: a, b · not out: c`: every release in the one order, each as it is shown; none
    /// with no release.
    fn releases_line(&self) -> Option<Line> {
        let (out, not_out): (Vec<&VersionLine>, Vec<&VersionLine>) = self
            .versions
            .iter()
            .partition(|version| version.archived_by.as_deref() == Some("release"));
        if out.is_empty() && not_out.is_empty() {
            return None;
        }
        let listed = |versions: &[&VersionLine]| {
            let shown: Vec<String> = versions.iter().map(|one| clean(&one.shown)).collect();
            shown.join(", ")
        };
        let mut line = vec![label("releases: ")];
        if !out.is_empty() {
            line.push(piece(Meaning::Noun, listed(&out)));
        }
        if !not_out.is_empty() {
            let lead = if out.is_empty() {
                "not out: "
            } else {
                " · not out: "
            };
            line.push(piece(Meaning::Dim, lead));
            line.push(piece(Meaning::Noun, listed(&not_out)));
        }
        Some(line)
    }

    /// The screen with the project's name and root, which the items' titles and commands name.
    #[must_use]
    pub fn with_project(mut self, name: &str, root: &Path) -> Self {
        name.clone_into(&mut self.inbox.project);
        root.clone_into(&mut self.inbox.root);
        self
    }

    /// What waits on the Engineer, from what the screen already read and nothing more: the same
    /// items, in the same order, as the chair's inbox gives for the project
    /// ([`next_for_project`](crate::app::hub::next::next_for_project)). The ready queue is the
    /// screen's `ready` (the tickets in the lane once the placement is read, else the labelled
    /// ones that parse or not); the problems stay empty, `zaf status` shows them in its own block.
    pub fn needs_you(&self) -> Vec<NextItem> {
        let mut inbox = self.inbox.clone();
        inbox.ready = self.ready.iter().map(|task| task.number.get()).collect();
        if self.waiting.is_none() {
            inbox
                .ready
                .extend(self.unparsed.iter().map(|task| task.number));
            inbox.ready.sort_unstable();
        }
        items(&inbox)
    }

    /// The screen with the profiles `profile::stale` names.
    #[must_use]
    pub fn with_stale(mut self, stale: Vec<StaleProfile>) -> Self {
        self.stale = stale;
        self
    }

    /// The screen with the profiles a live run uses; the stale ones among them are what
    /// launches wait on.
    #[must_use]
    pub fn with_in_use(mut self, used: &[String]) -> Self {
        self.in_use = self
            .stale
            .iter()
            .map(|stale| stale.profile.to_string())
            .filter(|name| used.contains(name))
            .collect();
        self
    }

    /// The screen with the folders [`crate::app::workspaces::unknown`] finds.
    #[must_use]
    pub fn with_unknown_workspaces(mut self, unknown: Vec<UnknownWorkspace>) -> Self {
        self.unknown_workspaces = unknown;
        self
    }

    /// The screen as text: [`Self::lines`] with no colour.
    pub fn render_text(&self) -> String {
        self.render(false)
    }

    /// The screen as text; with `more`, each open question in full, where it was raised and the
    /// command that rules it. It is [`Self::lines`] drawn with no colour: each line's pieces
    /// joined and ended by a newline.
    pub fn render(&self, more: bool) -> String {
        let mut out = String::new();
        for line in self.lines(more) {
            for (_, text) in &line {
                out.push_str(text.as_str());
            }
            out.push('\n');
        }
        out
    }

    /// The screen as lines, each piece with what it means: ids and paths are nouns, commands
    /// verbs, zero counts dim, questions, a due release and unsigned epics waiting, problems
    /// failed and done epics done. Every piece holds its own spaces, so a plain line is its
    /// pieces joined. Text the board wrote goes through [`clean`].
    ///
    /// The blocks come in D23's order: what needs the Engineer (the lines of
    /// [`Self::needs_you`]'s items, in its order), the problems, what is running, the ready,
    /// waiting and claimed tasks, then the epics, releases, slots, machine, budget and guard.
    pub fn lines(&self, more: bool) -> Vec<Line> {
        let mut out: Vec<Line> = Vec::new();
        let placed = self.needs_you_lines(more, &mut out);
        self.held_lines(&mut out);
        self.orphaned_lines(&mut out);
        self.unparsed_lines(&mut out);
        self.trouble_lines(&mut out);
        self.running_lines(&mut out);
        self.ready_lines(more, &mut out);
        self.waiting_lines(more, &mut out);
        out.extend(
            self.passed_over
                .iter()
                .map(|line| vec![piece(Meaning::Waiting, line.clone())]),
        );
        self.claimed_lines(&mut out);
        for epic in self
            .epics
            .iter()
            .filter(|epic| !placed.contains(&epic.number.get()))
        {
            out.push(Self::epic_line(epic));
        }
        out.extend(self.releases_line());
        self.board_lines(&mut out);
        out
    }

    /// The first block: the open questions' count, then the line of each of
    /// [`Self::needs_you`]'s items in its order (an epic to sign, a question or a door, a release
    /// phase due), each line as it always read. A question or a release no item names follows, so
    /// no line is lost. It returns the epics it drew.
    fn needs_you_lines(&self, more: bool, out: &mut Vec<Line>) -> BTreeSet<u64> {
        let asked = if self.questions.is_empty() {
            Meaning::Bold
        } else {
            Meaning::Waiting
        };
        let mut line = vec![piece(asked, "questions "), count(self.questions.len())];
        line.extend(numbers(self.questions.iter().map(|q| q.number.get())));
        out.push(line);
        let mut epics = BTreeSet::new();
        let mut questions = BTreeSet::new();
        let mut releases = BTreeSet::new();
        for item in self.needs_you() {
            match item.kind {
                NextKind::Sign => {
                    let epic = self
                        .epics
                        .iter()
                        .find(|epic| Some(epic.number.get()) == item.number);
                    if let Some(epic) = epic.filter(|epic| epics.insert(epic.number.get())) {
                        out.push(Self::epic_line(epic));
                    }
                }
                NextKind::Question | NextKind::Door | NextKind::Failed => {
                    let question = self
                        .questions
                        .iter()
                        .find(|question| Some(question.number.get()) == item.number);
                    if let Some(question) =
                        question.filter(|question| questions.insert(question.number.get()))
                    {
                        self.question_lines(question, more, out);
                    }
                }
                // By the key the item carries: its title names the release as shown (0.6.6 D9).
                NextKind::Phase => {
                    let release = self.releases.iter().enumerate().find(|(index, release)| {
                        !releases.contains(index)
                            && item.release.as_deref() == Some(release.version.as_str())
                    });
                    if let Some((index, release)) = release {
                        releases.insert(index);
                        out.extend(Self::release_lines(release));
                    }
                }
                NextKind::Unticked
                | NextKind::Broken
                | NextKind::Held
                | NextKind::Number
                | NextKind::NewRelease => {}
            }
        }
        for question in &self.questions {
            if questions.insert(question.number.get()) {
                self.question_lines(question, more, out);
            }
        }
        for (index, release) in self.releases.iter().enumerate() {
            if releases.insert(index) {
                out.extend(Self::release_lines(release));
            }
        }
        epics
    }

    /// An epic's line: its number, stage and progress, its title.
    fn epic_line(epic: &EpicLine) -> Line {
        let stage = match epic.stage {
            EpicStage::Unsigned => Meaning::Waiting,
            EpicStage::Done => Meaning::Done,
            _ => Meaning::Dim,
        };
        let mut line = vec![
            label("epic      "),
            piece(Meaning::Noun, epic.number.to_string()),
            piece(Meaning::Dim, " "),
            piece(stage, epic.stage.to_string()),
        ];
        if epic.signature_void {
            line.push(piece(Meaning::Waiting, " (edited since signed)"));
        }
        line.extend([
            piece(Meaning::Dim, " "),
            count(epic.done),
            piece(Meaning::Dim, " of "),
            count(epic.total),
            piece(Meaning::Dim, "  "),
            piece(Meaning::Noun, clean(epic.title.as_str())),
        ]);
        line
    }

    /// A due release's lines: `release <shown>: <phase> due`, then the way on.
    fn release_lines(release: &ReleaseLine) -> Vec<Line> {
        let mut lines = release::due_lines(&release.shown, &release.phase);
        lines.extend(release::unclear_lines(
            &release.shown,
            &release.version,
            &release.unclear,
        ));
        lines
    }

    /// The ready tasks, and with `more` what each does next.
    fn ready_lines(&self, more: bool, out: &mut Vec<Line>) {
        let mut line = vec![label("ready     "), count(self.ready.len())];
        line.extend(numbers(self.ready.iter().map(|t| t.number.get())));
        out.push(line);
        if more {
            for lane in &self.lane {
                out.push(vec![
                    piece(Meaning::Dim, "  "),
                    task_id(lane.task),
                    piece(Meaning::Dim, " "),
                    piece(Meaning::Verb, lane.next.clone()),
                ]);
            }
        }
    }

    /// The ready tasks that do not parse, each with what is wrong.
    fn unparsed_lines(&self, out: &mut Vec<Line>) {
        if !self.unparsed.is_empty() {
            out.push(vec![piece(Meaning::Failed, "Ready, does not parse:")]);
            for task in &self.unparsed {
                out.push(vec![
                    piece(Meaning::Dim, "  "),
                    task_id(task.number),
                    piece(Meaning::Dim, " "),
                    piece(Meaning::Noun, clean(&task.title)),
                ]);
                for problem in &task.problems {
                    out.push(vec![
                        piece(Meaning::Dim, "    "),
                        piece(Meaning::Failed, clean(problem)),
                    ]);
                }
            }
        }
    }

    /// The waiting tasks, and with `more` what each waits on.
    fn waiting_lines(&self, more: bool, out: &mut Vec<Line>) {
        if let Some(waiting) = &self.waiting {
            let mut line = vec![label("waiting   "), count(waiting.len())];
            line.extend(numbers(waiting.iter().map(|w| w.task)));
            out.push(line);
            if more {
                for wait in waiting {
                    out.push(vec![
                        piece(Meaning::Dim, "  "),
                        task_id(wait.task),
                        piece(Meaning::Dim, " "),
                        piece(Meaning::Dim, wait.on.clone()),
                    ]);
                }
            }
        }
    }

    /// The claimed tasks.
    fn claimed_lines(&self, out: &mut Vec<Line>) {
        let mut line = vec![label("claimed   "), count(self.claimed.len())];
        line.extend(numbers(self.claimed.iter().map(|c| c.task)));
        out.push(line);
    }

    /// The claims whose instance is gone.
    fn orphaned_lines(&self, out: &mut Vec<Line>) {
        if !self.orphaned.is_empty() {
            let mut line = vec![
                piece(Meaning::Failed, "orphaned  "),
                count(self.orphaned.len()),
            ];
            line.extend(numbers(self.orphaned.iter().map(|c| c.task)));
            out.push(line);
        }
    }

    /// What runs now: the count, each phase and each instance.
    fn running_lines(&self, out: &mut Vec<Line>) {
        out.push(vec![label("running   "), count(self.running_count)]);
        for phase in &self.phases {
            let mut line = vec![
                piece(Meaning::Dim, "  "),
                piece(Meaning::Verb, phase.action.to_string()),
                piece(Meaning::Dim, " "),
                task_id(phase.task),
            ];
            if let Some(epic) = phase.epic {
                line.push(piece(Meaning::Dim, " (epic "));
                line.push(task_id(epic));
                line.push(piece(Meaning::Dim, ")"));
            }
            out.push(line);
        }
        for bookkeeper in &self.bookkeepers {
            out.push(vec![
                piece(Meaning::Dim, "  "),
                piece(Meaning::Noun, bookkeeper.text()),
            ]);
        }
        if let Some(why) = &self.bookkeepers_unread {
            out.push(vec![
                piece(Meaning::Dim, "  "),
                piece(
                    Meaning::Failed,
                    format!("could not read the running Bookkeepers: {}", clean(why)),
                ),
            ]);
        }
        for instance in &self.instances {
            let mut line = vec![
                piece(Meaning::Dim, "  "),
                piece(Meaning::Noun, instance.instance.to_string()),
            ];
            for (index, task) in instance.tasks.iter().enumerate() {
                line.push(piece(Meaning::Dim, if index == 0 { ": " } else { " " }));
                line.push(task_id(*task));
            }
            out.push(line);
        }
    }

    /// The slots, the machine, the budget and the guard (a red guard went with the problems).
    fn board_lines(&self, out: &mut Vec<Line>) {
        out.push(vec![
            label("bookkeeper "),
            piece(Meaning::Dim, self.bookkeeper.text().to_owned()),
        ]);
        out.push(vec![
            label("slots     "),
            count(self.slots.free),
            piece(Meaning::Dim, " free of "),
            count(self.slots.total),
        ]);
        for held in &self.held_slots {
            out.push(vec![
                label("slot: "),
                piece(Meaning::Noun, held.holder.to_string()),
                piece(Meaning::Dim, " "),
                piece(Meaning::Dim, held.level.to_string()),
                piece(Meaning::Dim, " since "),
                piece(Meaning::Noun, held.since.to_string()),
            ]);
        }
        out.push(vec![
            label("machine: "),
            count(self.machine.instances.len()),
            piece(Meaning::Dim, " instances in "),
            count(self.machine.projects),
            piece(Meaning::Dim, " projects, "),
            count(self.machine.in_use),
            piece(Meaning::Dim, " units in use"),
        ]);
        out.push(match self.budget.units {
            Some(units) => vec![
                label("budget "),
                count(self.budget.in_use),
                piece(Meaning::Dim, " of "),
                piece(Meaning::Noun, units.to_string()),
                piece(Meaning::Dim, " units, reserve "),
                count(self.budget.reserve),
            ],
            None => vec![label("budget: "), piece(Meaning::Dim, "no machine cap")],
        });
        if !self.guard_stopped() {
            out.push(self.guard_line());
        }
    }

    /// Whether the guard is red: its line is a problem and goes with them.
    fn guard_stopped(&self) -> bool {
        self.guard
            .as_ref()
            .is_some_and(|guard| guard.level == guard::Level::Red)
    }

    /// The guard's line.
    fn guard_line(&self) -> Line {
        let mut line = vec![label("guard     ")];
        match &self.guard {
            Some(guard) => {
                let meaning = if guard.level == guard::Level::Red {
                    Meaning::Failed
                } else {
                    Meaning::Noun
                };
                line.push(piece(meaning, guard.line()));
            }
            None => line.extend([
                piece(Meaning::Dim, "not computed (run "),
                piece(Meaning::Verb, "`zaf guard`"),
                piece(Meaning::Dim, ")"),
            ]),
        }
        line
    }

    /// The problems that are not an orphan or a ready task that does not parse: stale profiles,
    /// cycles, dead blockers, the board's problems, the guard's stop and the unknown workspaces.
    fn trouble_lines(&self, out: &mut Vec<Line>) {
        if let Some(stale) = stale_line(&self.stale) {
            out.push(vec![piece(Meaning::Failed, stale)]);
        }
        if !self.in_use.is_empty() {
            out.push(vec![piece(
                Meaning::Waiting,
                format!(
                    "launches wait: a live run uses stale {}; the tick regenerates it when the run ends",
                    self.in_use.join(" and ")
                ),
            )]);
        }
        for cycle in &self.cycles {
            let tasks: Vec<TicketId> = cycle.iter().copied().map(TicketId::from).collect();
            out.push(vec![
                piece(Meaning::Failed, "blocker cycle: "),
                piece(Meaning::Failed, blockers::render_cycle(&tasks)),
            ]);
        }
        for dead in &self.dead_blockers {
            out.push(vec![
                piece(Meaning::Failed, "dead blocker "),
                task_id(dead.blocker),
                piece(Meaning::Failed, " on "),
                task_id(dead.on),
                piece(Meaning::Failed, ": "),
                piece(Meaning::Failed, clean(&dead.reason)),
            ]);
        }
        for problem in &self.problems {
            // A failed tick's line is the sentence alone, as the record words it.
            let head = if problem.kind == ProblemKind::TickFailed {
                ""
            } else {
                "problem   "
            };
            out.push(vec![
                piece(Meaning::Failed, head),
                piece(Meaning::Failed, clean(&problem.detail)),
            ]);
        }
        if self.guard_stopped() {
            out.push(self.guard_line());
        }
        // The tick's own warning, word for word.
        out.extend(
            self.unknown_workspaces
                .iter()
                .map(|unknown| vec![piece(Meaning::Waiting, unknown.line())]),
        );
    }

    /// One open question: its line, or with `more` its whole text, where it was raised and the
    /// command that rules it.
    fn question_lines(&self, question: &TicketSummary, more: bool, out: &mut Vec<Line>) {
        let detail = self
            .question_details
            .iter()
            .find(|detail| detail.number == question.number.get());
        let cut = detail.is_some_and(|detail| detail.text != question.title.as_str());
        // An escalated question is marked, as the chair sets it first (D19).
        let mut head = vec![
            piece(Meaning::Waiting, "question  "),
            piece(Meaning::Noun, question.number.to_string()),
        ];
        if self.bookkeeper.escalated.contains(&question.number.get()) {
            head.push(piece(Meaning::Waiting, " (escalated)"));
        }
        if !more {
            let mut line = head;
            line.extend([
                piece(Meaning::Dim, " "),
                piece(Meaning::Waiting, clean(question.title.as_str())),
            ]);
            if cut {
                line.push(piece(Meaning::Dim, " …"));
            }
            out.push(line);
            return;
        }
        out.push(head);
        let text = detail.map_or(question.title.as_str(), |detail| detail.text.as_str());
        for text_line in text.lines() {
            out.push(if text_line.is_empty() {
                Vec::new()
            } else {
                vec![
                    piece(Meaning::Dim, "  "),
                    piece(Meaning::Waiting, clean(text_line)),
                ]
            });
        }
        if let Some(on) = detail.and_then(|detail| detail.raised_on) {
            out.push(vec![piece(Meaning::Dim, "  raised on "), task_id(on)]);
        }
        out.push(vec![
            piece(Meaning::Dim, "  rule it: "),
            piece(
                Meaning::Verb,
                format!("zaf board ruling {} '<answer>'", question.number.get()),
            ),
        ]);
    }

    /// The whole screen as JSON for the spawner.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned())
    }
}

#[cfg(test)]
mod tests;
