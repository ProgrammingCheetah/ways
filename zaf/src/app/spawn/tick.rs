//! The tick as a pure function: a board snapshot, the state, the guard and the
//! settings in, a launch plan out. Nothing here touches a port or a file.
//!
//! Each open epic gets at most one launch a tick, chosen by its stage (ruling 48): a planning
//! instance for a signed epic with no tasks and the challenger for a planned one. A challenged
//! epic launches nothing here: its tasks are built by their phases (docs/zaf-actions.md §5.1),
//! never by a team instance. An unsigned epic, a done one and one with a question open on it
//! launch nothing.
//!
//! An epic whose stage calls for nothing launches planning for a due re-plan: a Bookkeeper's
//! ruling read through `rulings.cached` with a `replan` line naming it, and no planning launch on
//! it newer than the ruling (D18, [`replan_facts`]). Once that launch is made the ruling is no
//! longer due, so each ruling launches planning once.
//!
//! A signed epic whose planning run filed no task launches planning again for a ruling, the
//! Engineer's or the Bookkeeper's, on a question raised on it or one of its tasks and newer than
//! that run's end ([`plan_again_rulings`], D18, bug #1849); a ruling with a `replan` line is the
//! re-plan launch's alone. The same test as the re-plan's makes it once per ruling.
//!
//! An epic whose last plan record has no filing mark is finished from its record, once a tick
//! and only when no planning instance runs on it and no question is open on it ([`half_filed`],
//! [`finish_half_filed`], D9, M14). That step reads and writes the board through `plan file`'s
//! own finish; it comes before the launches are planned, which are pure.
//!
//! An epic read as done has its tasks' recorded workspaces cleaned by [`sweep`], through the
//! `clean` it is handed (D15).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::SystemTime;

use super::blockers::{self, DeadBlocker, DeadReason, Graph};
use super::state::SpawnState;
use crate::app::actions::SliceRecords;
use crate::app::clean::{CleanError, Cleaned};
use crate::app::guard::Level;
use crate::app::plan::file::FileError;
use crate::app::plan::finish::{Finished, finish};
use crate::domain::plan::read::PlanGraph;
use crate::domain::plan::record::GraphHash;
use crate::domain::{
    CHALLENGER_ROLE, Epic, EpicStage, Instance, InstanceNumber, ReplanState, RoleName,
    RuledQuestion, RulingBy, Ticket, TicketId, replan_state,
};
use crate::manifest::Manifest;
use crate::ports::{Board, NewQuestion, PortError, Vcs};

pub use crate::domain::PLANNING_ROLE;

/// The branches of the tick that are not built yet; each is skipped as `not built`.
pub const NOT_BUILT: [&str; 1] = ["release"];

/// What the tick reads from the board.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Tasks labelled `ready`, in issue order; the plan reads their blockers for cycles and
    /// dead ones.
    pub ready: Vec<Ticket>,
    /// The open tasks the blockers lead to that are not ready, with the blockers each names;
    /// the ready tasks' own bodies are read from `ready`.
    pub open: Graph,
    /// What each ready task waits on, read from the wait source (D19); a ready task with no
    /// entry here reads from its own `Blocked by:` line.
    pub ready_waits: Graph,
    /// Blockers that can never be seen closed, and why.
    pub dead: BTreeMap<TicketId, DeadReason>,
    /// The open epics, with everything their stage is derived from.
    pub epics: Vec<Epic>,
    /// The issues an open question is raised on.
    pub questioned: BTreeSet<TicketId>,
    /// Every launch the run folders record, running or ended.
    pub launched: Vec<PastLaunch>,
    /// The ruled questions read through `rulings.cached`, whose re-plan lines the tick's epic
    /// launches read (D18). Only a ruling the board adapters read as the Bookkeeper's, from a
    /// trusted login, counts (D12); any other is passed over.
    pub rulings: Vec<RuledQuestion>,
}

/// A launch as its run folder records it: the instance and when the tick reserved it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastLaunch {
    /// The instance.
    pub instance: Instance,
    /// When the tick reserved it.
    pub reserved_at: SystemTime,
    /// `LaunchRecord.graph`: the epic's graph hash at a challenger's launch (I14); `None` for
    /// any other role's launch and for a record written before the field.
    pub graph: Option<GraphHash>,
}

/// What the tick reads from the manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// `[spawn] slots`.
    pub slots: u32,
    /// `Settings.merge_per_tick: u32`, from `[merge] per_tick`: the merges one tick may land,
    /// at least 1.
    pub merge_per_tick: u32,
}

impl From<&Manifest> for Settings {
    fn from(manifest: &Manifest) -> Self {
        Self {
            slots: manifest.spawn.slots,
            merge_per_tick: manifest.merge.per_tick,
        }
    }
}

/// The slots this tick: the manifest's, what the guard allows, and what is free.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotCount {
    /// `[spawn] slots`.
    pub total: u32,
    /// The guard level read.
    pub level: Level,
    /// What the guard allows of the total.
    pub allowed: u32,
    /// Instances still holding a slot.
    pub running: u32,
    /// What this tick may launch.
    pub free: u32,
}

/// One instance to launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedLaunch {
    /// The instance, numbered from the state's counter.
    pub instance: Instance,
}

/// Why an epic launched nothing this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::Display, strum::IntoStaticStr)]
#[strum(serialize_all = "snake_case")]
pub enum EpicSkip {
    /// The Engineer has not signed it, or edited it since: `zaf epic sign` is theirs to run.
    Unsigned,
    /// A question is open on it: nothing launches until the Engineer rules.
    Questioned,
    /// A planning instance runs on it.
    PlanningRuns,
    /// A planning instance ran on it since it was signed and filed no task, and no ruling since
    /// its end lets it plan again.
    PlannedNothing,
    /// The challenger runs on it.
    ChallengerRuns,
    /// The challenger ran on it and left no report: it runs once per graph hash, or once ever
    /// for an epic with no plan record.
    ChallengerEnded,
    /// Every task is finished.
    Done,
    /// It is challenged: its tasks are built by their phases, so no instance launches on it.
    BuiltByPhases,
    /// Every slot the guard allows is taken.
    NoFreeSlot,
    /// The free slot is held for a ready `implement` phase passed over three ticks in a row,
    /// which goes before any launch (D21).
    PhaseOwed,
    /// The guard is red: the spawner launches nothing.
    GuardRed,
}

/// What one tick decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The slots.
    pub slots: SlotCount,
    /// The instances to launch, one per epic at most, in epic order.
    pub launches: Vec<PlannedLaunch>,
    /// The epics that launched nothing, and why.
    pub epics: Vec<(TicketId, EpicSkip)>,
    /// Every blocker cycle among the open tasks reached, each from its lowest task.
    pub cycles: Vec<Vec<TicketId>>,
    /// Every dead blocker the open tasks reached name.
    pub dead: Vec<DeadBlocker>,
    /// The task phases that run now. The plan decides on [`SlotCount`] alone, so this changes no
    /// launch; the printed slots line counts them, as the tick's budget does. [`plan`] leaves it
    /// `0` and the I/O step fills it in.
    pub phases_running: u32,
}

/// The slots the guard allows: yellow halves them (at least one), orange allows one, red none.
pub fn allowed_slots(total: u32, level: Level) -> u32 {
    match level {
        Level::Green => total,
        Level::Yellow => (total / 2).max(1),
        Level::Orange => 1,
        Level::Red => 0,
    }
}

/// Whether a challenger was already launched on the epic for its graph as it reads now (D22,
/// M14, Q13): an earlier challenger launch record holds the graph's current hash. An epic with
/// no plan record has no graph to hash, so any challenger launch ever answers it.
fn challenger_launched(epic: &Epic, snapshot: &Snapshot) -> bool {
    let mut launches = snapshot.launched.iter().filter(|past| {
        past.instance.epic == epic.id && past.instance.role.as_str() == CHALLENGER_ROLE
    });
    if epic.records.is_empty() {
        return launches.next().is_some();
    }
    let now = PlanGraph::read(epic, &snapshot.epics).hash();
    launches.any(|past| past.graph.as_ref() == Some(&now))
}

/// The facts [`replan_state`] reads for the re-plan one ruling asks of one epic (D18): when it
/// was ruled, the epic's planning launch times, whether the newest planning run launched after the
/// ruling has ended, and the times of the epic's plan records.
///
/// Interface: `replan.facts`, gathered by [`replan_facts`] (the ruling on #1907); the tick's
/// re-plan launch and the escalation of a re-plan not filed both read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplanFacts {
    /// When the ruling was made, by the board's clock; `None` when the board cannot tell.
    pub ruled_at: Option<SystemTime>,
    /// When each planning launch on the epic was reserved, running or ended.
    pub planning_launches: Vec<SystemTime>,
    /// Whether the newest planning launch after the ruling has ended: it no longer runs. `false`
    /// when no planning launch is newer than the ruling.
    pub planning_ended: bool,
    /// When each plan record on the epic was posted; a record the board did not time is left out.
    pub plan_records: Vec<SystemTime>,
}

impl ReplanFacts {
    /// Where the re-plan stands: [`replan_state`] on these facts.
    pub fn state(&self) -> ReplanState {
        replan_state(
            self.ruled_at,
            &self.planning_launches,
            self.planning_ended,
            &self.plan_records,
        )
    }
}

/// Gathers the facts of the re-plan `ruled` asks of `epic` (D18): the planning launches `launched`
/// records on the epic, whether the newest of them after the ruling is still among `running`, and
/// the epic's plan record times. It decides nothing; [`ReplanFacts::state`] does.
pub fn replan_facts(
    epic: &Epic,
    ruled: &RuledQuestion,
    launched: &[PastLaunch],
    running: &[Instance],
) -> ReplanFacts {
    let planning: Vec<&PastLaunch> = launched
        .iter()
        .filter(|past| {
            past.instance.epic == epic.id && past.instance.role.as_str() == PLANNING_ROLE
        })
        .collect();
    let newest_after = ruled.at.and_then(|ruled_at| {
        planning
            .iter()
            .filter(|past| past.reserved_at > ruled_at)
            .max_by_key(|past| past.reserved_at)
    });
    ReplanFacts {
        ruled_at: ruled.at,
        planning_launches: planning.iter().map(|past| past.reserved_at).collect(),
        planning_ended: newest_after.is_some_and(|past| !running.contains(&past.instance)),
        plan_records: epic
            .records
            .iter()
            .filter_map(|record| record.posted_at)
            .collect(),
    }
}

/// Whether `ruled` asks for a re-plan of `epic`: it is a Bookkeeper's ruling, as the board
/// adapters read it from a trusted login (D12), with a `replan` line naming the epic; or the
/// Engineer's answer to the re-plan question zaf raised on the epic (I10), which carries the
/// re-plan of the ruling it names once
/// [`with_answered_replans`](super::escalations::with_answered_replans) gave it that re-plan.
pub fn asks_replan_of(ruled: &RuledQuestion, epic: TicketId) -> bool {
    let answers_zaf = || {
        ruled.raised_on == Some(epic)
            && super::escalations::replan_question_of(ruled.asked.as_str()).is_some()
    };
    let trusted = match ruled.ruling.by {
        RulingBy::Bookkeeper(_) => true,
        RulingBy::Engineer => answers_zaf(),
    };
    trusted
        && ruled
            .ruling
            .replan
            .as_ref()
            .is_some_and(|replan| replan.epic == epic)
}

/// The rulings among `rulings` whose re-plan of `epic` is due (D18): each asks for a re-plan of
/// it ([`asks_replan_of`]) and no planning launch on it is newer, as [`replan_facts`] reads them.
pub fn due_replans<'a>(
    epic: &Epic,
    rulings: &'a [RuledQuestion],
    launched: &[PastLaunch],
    running: &[Instance],
) -> Vec<&'a RuledQuestion> {
    rulings
        .iter()
        .filter(|ruled| asks_replan_of(ruled, epic.id))
        .filter(|ruled| replan_facts(epic, ruled, launched, running).state() == ReplanState::Due)
        .collect()
}

/// Whether a ruling made at `ruled_at` lets an epic whose planning run ended at `run_ended` and
/// filed no task be planned again (D18, bug #1849): the ruling is newer than the run's end, and
/// its re-plan state, as [`replan_facts`] reads it, is due, so no planning launch is newer than
/// the ruling and each ruling launches planning once. A ruling with no time fails closed.
pub fn plans_again(
    run_ended: SystemTime,
    ruled_at: Option<SystemTime>,
    state: ReplanState,
) -> bool {
    state == ReplanState::Due && ruled_at.is_some_and(|ruled_at| ruled_at > run_ended)
}

/// When the planning run on `epic` since `signed_at` ended: the epic's planning exit marker
/// (`Epic::planned_at`) when it is no older than the newest such launch, else that launch's
/// reservation, the earliest the run can have ended. `None` when no planning launched since.
fn planning_run_end(
    epic: &Epic,
    launched: &[PastLaunch],
    signed_at: SystemTime,
) -> Option<SystemTime> {
    let newest = launched
        .iter()
        .filter(|past| {
            past.instance.epic == epic.id
                && past.instance.role.as_str() == PLANNING_ROLE
                && past.reserved_at >= signed_at
        })
        .map(|past| past.reserved_at)
        .max()?;
    Some(
        epic.planned_at
            .filter(|&end| end >= newest)
            .unwrap_or(newest),
    )
}

/// The rulings among `rulings` that let `epic`, whose planning run since `signed_at` filed no
/// task, be planned again ([`plans_again`]): each on a question raised on the epic or one of its
/// tasks, whoever ruled it. A ruling with a `replan` line is left to the re-plan launch
/// ([`due_replans`], ruling #1928), so the tick never counts two candidates for one ruling.
pub fn plan_again_rulings<'a>(
    epic: &Epic,
    signed_at: SystemTime,
    rulings: &'a [RuledQuestion],
    launched: &[PastLaunch],
    running: &[Instance],
) -> Vec<&'a RuledQuestion> {
    let Some(run_ended) = planning_run_end(epic, launched, signed_at) else {
        return Vec::new();
    };
    let on_epic =
        |ticket: TicketId| ticket == epic.id || epic.tasks.iter().any(|task| task.number == ticket);
    rulings
        .iter()
        .filter(|ruled| ruled.ruling.replan.is_none())
        .filter(|ruled| ruled.raised_on.is_some_and(on_epic))
        .filter(|ruled| {
            let state = replan_facts(epic, ruled, launched, running).state();
            plans_again(run_ended, ruled.at, state)
        })
        .collect()
}

/// An epic's launch this tick: the role, and since when it has waited.
struct NextLaunch {
    role: &'static str,
    since: SystemTime,
}

/// Which instance an epic's stage calls for, if any, and since when it has waited: planning from
/// its signature, or the challenger from planning's exit (or the signature, with none). A
/// challenged epic calls for none, its tasks being built by their phases.
///
/// When its stage calls for none, a due re-plan ruling on it calls for planning, waiting since its
/// oldest such ruling (D18); one whose planning ran and filed no task also counts the rulings that
/// let it plan again ([`plan_again_rulings`]). The stage's own launches go first and are left as they were; a running
/// challenger holds the re-plan, as a running planning instance holds the challenger.
fn next_launch(
    epic: &Epic,
    snapshot: &Snapshot,
    running: &[Instance],
) -> Result<NextLaunch, EpicSkip> {
    let runs = |role: &str| {
        running
            .iter()
            .any(|instance| instance.epic == epic.id && instance.role.as_str() == role)
    };
    let launched_since = |role: &str, since: Option<SystemTime>| {
        snapshot.launched.iter().any(|past| {
            past.instance.epic == epic.id
                && past.instance.role.as_str() == role
                && since.is_none_or(|since| past.reserved_at >= since)
        })
    };
    let stage = epic.stage();
    match stage {
        EpicStage::Unsigned => return Err(EpicSkip::Unsigned),
        EpicStage::Done => return Err(EpicSkip::Done),
        _ if snapshot.questioned.contains(&epic.id) => return Err(EpicSkip::Questioned),
        // A planning instance may still be filing: the epic waits for it whatever its stage.
        _ if runs(PLANNING_ROLE) => return Err(EpicSkip::PlanningRuns),
        _ => {}
    }
    let Some(signed_at) = epic.signature.as_ref().map(|signature| signature.at) else {
        return Err(EpicSkip::Unsigned);
    };
    let launch = |role, since| Ok(NextLaunch { role, since });
    let staged = match stage {
        EpicStage::Signed if launched_since(PLANNING_ROLE, Some(signed_at)) => {
            Err(EpicSkip::PlannedNothing)
        }
        EpicStage::Signed => launch(PLANNING_ROLE, signed_at),
        EpicStage::Planned if runs(CHALLENGER_ROLE) => Err(EpicSkip::ChallengerRuns),
        EpicStage::Planned if challenger_launched(epic, snapshot) => Err(EpicSkip::ChallengerEnded),
        EpicStage::Planned => launch(CHALLENGER_ROLE, epic.planned_at.unwrap_or(signed_at)),
        _ => Err(EpicSkip::BuiltByPhases),
    };
    match staged {
        Err(
            skip @ (EpicSkip::PlannedNothing | EpicSkip::ChallengerEnded | EpicSkip::BuiltByPhases),
        ) => {
            let replans = due_replans(epic, &snapshot.rulings, &snapshot.launched, running);
            let again = match skip {
                EpicSkip::PlannedNothing => plan_again_rulings(
                    epic,
                    signed_at,
                    &snapshot.rulings,
                    &snapshot.launched,
                    running,
                ),
                _ => Vec::new(),
            };
            replans
                .iter()
                .chain(&again)
                .filter_map(|ruled| ruled.at)
                .min()
                .map_or(Err(skip), |ruled_at| launch(PLANNING_ROLE, ruled_at))
        }
        staged => staged,
    }
}

/// An epic launch as an item of the one model order (#427): the planning instance for a signed
/// epic with no tasks or a due re-plan, the challenger for a planned one, and how long that stage
/// has waited. It is charged XS, whatever the epic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicCandidate {
    /// The epic.
    pub epic: TicketId,
    /// The role to launch: [`PLANNING_ROLE`] or [`CHALLENGER_ROLE`].
    pub role: RoleName,
    /// When its stage began to wait, the item's weight: the signature of a signed epic, the
    /// planning instance's exit marker of a planned one (the ruling on #459), the oldest due
    /// re-plan ruling of one whose stage calls for nothing (D18). A planned epic with no such
    /// marker on it has waited at most since its signature, which stands in.
    pub since: SystemTime,
}

/// The epic launches the tick may start this tick, each as an [`EpicCandidate`]: the epics
/// `next_launch` gives planning or the challenger, and an epic held by a question, a running
/// instance or a launch already made is none.
pub fn epic_candidates(snapshot: &Snapshot, state: &SpawnState) -> Vec<EpicCandidate> {
    let running = state.running_instances();
    snapshot
        .epics
        .iter()
        .filter_map(|epic| {
            let next = next_launch(epic, snapshot, &running).ok()?;
            Some(EpicCandidate {
                epic: epic.id,
                role: RoleName::from(next.role),
                since: next.since,
            })
        })
        .collect()
}

/// The epics whose last plan record has no filing mark and that nothing holds back: no planning
/// instance of `running` runs on them and no question in `questioned` is open on them. An epic
/// whose finish was refused for a changed design keeps its question, so it is left alone while
/// that question is open.
pub fn half_filed(
    epics: &[Epic],
    questioned: &BTreeSet<TicketId>,
    running: &[Instance],
) -> Vec<TicketId> {
    epics
        .iter()
        .filter(|epic| epic.half_filed())
        .filter(|epic| !questioned.contains(&epic.id))
        .filter(|epic| {
            !running
                .iter()
                .any(|instance| instance.epic == epic.id && instance.role.as_str() == PLANNING_ROLE)
        })
        .map(|epic| epic.id)
        .collect()
}

/// What the tick's finish did for one half-filed epic.
#[derive(Debug)]
pub struct HalfFinished {
    /// The epic.
    pub epic: TicketId,
    /// What the finish did, or why it refused.
    pub outcome: Result<Finished, FileError>,
}

impl HalfFinished {
    /// The line the tick's block says of it.
    pub fn line(&self) -> String {
        match &self.outcome {
            Ok(finished) => format!("epic {}: {}", self.epic, finished.summary()),
            Err(error) => format!("epic {}: plan not finished: {error}", self.epic),
        }
    }
}

/// Finishes, once each, the plans [`half_filed`] names among the board's open epics, with the
/// finish of `plan file` (D9, M14). A refusal is the epic's own result and stops no other epic;
/// a board that cannot be read is the tick's error.
///
/// # Errors
///
/// A [`PortError`] when the epics or the questions cannot be read.
pub fn finish_half_filed(
    root: &Path,
    manifest: &Manifest,
    board: &dyn Board,
    vcs: &dyn Vcs,
    state: &SpawnState,
) -> Result<Vec<HalfFinished>, PortError> {
    let epics = board.epics()?;
    let questioned = board
        .questions()?
        .iter()
        .filter_map(|question| NewQuestion::raised_on(question.body.as_str()))
        .collect();
    Ok(half_filed(&epics, &questioned, &state.running_instances())
        .into_iter()
        .map(|epic| HalfFinished {
            epic,
            outcome: finish(root, manifest, board, vcs, epic),
        })
        .collect())
}

/// What the epic sweep did for one task of a done epic (D15).
#[derive(Debug)]
pub struct Swept {
    /// The done epic.
    pub epic: TicketId,
    /// Its task whose recorded workspace was still there.
    pub task: TicketId,
    /// What `clean` did, or why it did not.
    pub outcome: Result<Cleaned, CleanError>,
}

impl Swept {
    /// The line the tick's block says of it.
    pub fn line(&self) -> String {
        let Self { epic, task, .. } = self;
        match &self.outcome {
            Ok(cleaned) => {
                let mut line = format!("epic {epic}: cleaned {task}'s workspace");
                if !cleaned.ended.is_empty() {
                    line.push_str(&format!(", ended {} process(es)", cleaned.ended.len()));
                }
                if !cleaned.left.is_empty() {
                    line.push_str(&format!(
                        ", left {} with a terminal running",
                        cleaned.left.len()
                    ));
                }
                if !cleaned.unowned.is_empty() {
                    line.push_str(&format!(
                        ", left {} no run of {task} started running",
                        cleaned.unowned.len()
                    ));
                }
                line
            }
            Err(error) => format!("epic {epic}: {task}'s workspace not cleaned: {error}"),
        }
    }
}

/// The epic sweep (D15): for each task of the done epics whose slice record, open or ended, names
/// a workspace still there, runs `clean` and keeps what it did. `clean` alone decides whether the
/// task is merged or dropped, and ends and removes; this step touches no process and no folder.
/// A folder no record names is never handed to `clean`. A task `clean` finds neither merged nor
/// dropped is not the sweep's and is left out; any other failure is kept, and the sweep goes on.
pub fn sweep(
    done: &[Epic],
    records: &SliceRecords,
    clean: &dyn Fn(TicketId) -> Result<Cleaned, CleanError>,
) -> Vec<Swept> {
    let recorded = |task: TicketId| {
        records.workspace(task).is_some()
            || records
                .ended_workspace(task)
                .is_some_and(|workspace| workspace.is_dir())
    };
    done.iter()
        .flat_map(|epic| epic.tasks.iter().map(move |task| (epic.id, task.number)))
        .filter(|&(_, task)| recorded(task))
        .map(|(epic, task)| Swept {
            epic,
            task,
            outcome: clean(task),
        })
        .filter(|swept| !matches!(swept.outcome, Err(CleanError::Open(_))))
        .collect()
}

/// Plans one tick: at most one launch per open epic, by its stage.
pub fn plan(snapshot: &Snapshot, state: &SpawnState, level: Level, settings: Settings) -> Plan {
    plan_owing(snapshot, state, level, settings, false)
}

/// [`plan`], holding one free slot back from the launches when `owed`: a ready `implement` phase
/// passed over three ticks in a row takes it before any launch (D21). An epic the held slot
/// leaves without one is skipped as [`EpicSkip::PhaseOwed`].
pub fn plan_owing(
    snapshot: &Snapshot,
    state: &SpawnState,
    level: Level,
    settings: Settings,
    owed: bool,
) -> Plan {
    let allowed = allowed_slots(settings.slots, level);
    let running = u32::try_from(state.running()).unwrap_or(u32::MAX);
    let slots = SlotCount {
        total: settings.slots,
        level,
        allowed,
        running,
        free: allowed.saturating_sub(running),
    };
    let mut graph = snapshot.open.clone();
    for ticket in &snapshot.ready {
        graph.insert(ticket.id, blockers::named_by(&snapshot.ready_waits, ticket));
    }
    let cycles = blockers::cycles(&graph);
    let dead = blockers::dead(&graph, &snapshot.dead);

    let open_epics: BTreeMap<TicketId, &Epic> =
        snapshot.epics.iter().map(|epic| (epic.id, epic)).collect();

    let running = state.running_instances();
    let held = u32::from(owed && slots.free > 0);
    let mut free = slots.free - held;
    let mut next = state.next_instance;
    let mut launches = Vec::new();
    let mut skipped = Vec::new();
    for (id, epic) in open_epics {
        match next_launch(epic, snapshot, &running) {
            Err(skip) => skipped.push((id, skip)),
            Ok(_) if level == Level::Red => skipped.push((id, EpicSkip::GuardRed)),
            Ok(_) if free == 0 && held > 0 => skipped.push((id, EpicSkip::PhaseOwed)),
            Ok(_) if free == 0 => skipped.push((id, EpicSkip::NoFreeSlot)),
            Ok(launch) => {
                launches.push(PlannedLaunch {
                    instance: Instance {
                        role: RoleName::from(launch.role),
                        epic: id,
                        number: InstanceNumber::from(next),
                    },
                });
                next = next.saturating_add(1);
                free -= 1;
            }
        }
    }
    Plan {
        slots,
        launches,
        epics: skipped,
        cycles,
        dead,
        phases_running: 0,
    }
}

#[cfg(test)]
mod tests;
