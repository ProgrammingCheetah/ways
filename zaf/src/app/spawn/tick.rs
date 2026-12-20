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
//! A planning run that exited non-zero with nothing filed is retried at the next tick; after a
//! second in a row the epic is held as planning failed ([`failed_planning`], 0.6.3 design D9).
//!
//! A signed epic whose planning run filed no task, or whose planning failed, launches planning
//! again for a ruling, the Engineer's or the Bookkeeper's, on a question raised on it or one of its tasks and newer than
//! that run's end ([`plan_again_rulings`], D18, bug #1849); a ruling with a `replan` line is the
//! re-plan launch's alone. The same test as the re-plan's makes it once per ruling.
//!
//! A plan-again mark from a trusted login, newer than the epic's last planning launch, launches
//! planning for it where its stage calls for nothing, past [`EpicSkip::PlannedNothing`]
//! ([`marked_again`], 0.6.3 design D7). That launch is newer than the mark, so each mark launches
//! planning once.
//!
//! An epic whose last plan record has no filing mark is finished from its record, once a tick
//! and only when no planning instance runs on it and no question is open on it ([`half_filed`],
//! [`finish_half_filed`], D9, M14). That step reads and writes the board through `plan file`'s
//! own finish; it comes before the launches are planned, which are pure.
//!
//! An epic read as done has its tasks' recorded workspaces cleaned by [`sweep`], through the
//! `clean` it is handed (D15).
//!
//! Each epic the selection it is handed names as done is closed by [`close_done`] (D25), unless
//! it depends on an open issue (0.6.5 design D7).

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
use crate::domain::schedule::ExitCode;
use crate::domain::spawn::hold::{EpicFacts, EpicHold, PlanningRun, epic_hold};
use crate::domain::{
    CHALLENGER_ROLE, Epic, EpicStage, EpicTasks, Instance, InstanceNumber, ReleaseVersion,
    ReplanState, RoleName, RuledQuestion, RulingBy, Standing, Ticket, TicketId, replan_state,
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
    /// The releases whose planning a vocabulary refusal holds, each with the refusing epic and
    /// the open question that holds it (0.6.3 design D9).
    pub version_holds: BTreeMap<ReleaseVersion, (TicketId, TicketId)>,
    /// The releases whose signed papers are missing from or differ on their integration branch,
    /// each with why (0.6.5 design D5); their planning waits. Read by
    /// [`crate::app::spawn::papers::planning_waits`].
    pub papers_waiting: BTreeMap<ReleaseVersion, String>,
    /// The releases the start check refuses for having no number, each with its sentence (0.6.6
    /// design D22); nothing of them launches.
    pub unnumbered: BTreeMap<ReleaseVersion, String>,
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
    /// How it ended; none while it runs, or when nobody recorded the end. A run that ended with
    /// no code of its own (an error, a timeout, a lost run) reads as [`ExitCode::FAILURE`].
    pub exit: Option<ExitCode>,
    /// A ruling launched this planning run ([`from_ruling`]).
    pub from_ruling: bool,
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
    /// Planning of its release waits on the open question of another epic's vocabulary refusal
    /// (0.6.3 design D9).
    VersionHeld,
    /// The signed papers of its release are missing from or differ on the integration branch
    /// (0.6.5 design D5): planning waits until the branch holds them.
    PapersNotPlaced,
    /// Its release has no number yet, so nothing of it builds (0.6.6 design D22).
    NoNumber,
    /// A planning instance ran on it since it was signed, exited 0 and filed no task, and no
    /// ruling since its end lets it plan again.
    PlannedNothing,
    /// Planning failed twice in a row since it was signed, and no ruling since lets it plan
    /// again.
    PlanningFailed,
    /// Planning from rulings filed no task three times since it was signed: no ruling launches
    /// another (0.6.3 design D7).
    ReplanCap,
    /// The challenger runs on it.
    ChallengerRuns,
    /// The challenger ran on it and left a report, or left none twice: it runs once per graph
    /// hash, or once ever for an epic with no plan record, and again once after a run that
    /// ended with no report (D43).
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
    /// A run failed on the model login and no newer one is saved (0.6.3 D59).
    LoginFailed,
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

impl Plan {
    /// Drops every launch, each epic skipped as [`EpicSkip::LoginFailed`] (0.6.3 D59).
    pub fn hold_for_login(&mut self) {
        let held = self.launches.drain(..);
        self.epics
            .extend(held.map(|planned| (planned.instance.epic, EpicSkip::LoginFailed)));
    }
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

/// The challenger launches on the epic for its graph as it reads now (D22, M14, Q13), oldest
/// first: those whose launch record holds the graph's current hash. An epic with no plan record
/// has no graph to hash, so every challenger launch on it answers.
fn challenger_launches<'a>(
    epic: &Epic,
    epics: &[Epic],
    launched: &'a [PastLaunch],
) -> Vec<&'a PastLaunch> {
    let now = (!epic.records.is_empty()).then(|| PlanGraph::read(epic, epics).hash());
    let mut launches: Vec<&PastLaunch> = launched
        .iter()
        .filter(|past| {
            past.instance.epic == epic.id
                && past.instance.role.as_str() == CHALLENGER_ROLE
                && now
                    .as_ref()
                    .is_none_or(|now| past.graph.as_ref() == Some(now))
        })
        .collect();
    launches.sort_by_key(|past| past.reserved_at);
    launches
}

/// Whether `past` ended with no report (D43): it no longer runs, and no challenger report on the
/// epic answers its graph as it reads now ([`Epic::challenged`]). A report left from before a
/// re-plan answers an older graph, so it does not count.
fn ended_without_report(epic: &Epic, past: &PastLaunch, running: &[Instance]) -> bool {
    !epic.challenged() && !running.contains(&past.instance)
}

/// Whether a challenger was already launched on the epic for its graph as it reads now (D22,
/// M14, Q13, D43): a launch counts only when it runs or ended with a report. A run that ended
/// with no report is launched again once; after a second one the epic is not launched on again
/// ([`failed_challenge`] raises the question).
fn challenger_launched(epic: &Epic, snapshot: &Snapshot, running: &[Instance]) -> bool {
    let launches = challenger_launches(epic, &snapshot.epics, &snapshot.launched);
    let reportless = launches
        .iter()
        .filter(|past| ended_without_report(epic, past, running))
        .count();
    reportless < launches.len() || reportless >= SECOND_RUN
}

/// The number of runs with no report after which the challenge failed (D43).
const SECOND_RUN: usize = 2;

/// The second challenger run on the epic that ended with no report, for its graph as it reads now
/// (D43): the run whose failure the epic's question names. None while fewer ended so, and for an
/// epic whose stage is not planned or that a challenger run is on.
pub fn failed_challenge<'a>(
    epic: &Epic,
    epics: &[Epic],
    launched: &'a [PastLaunch],
    running: &[Instance],
) -> Option<&'a PastLaunch> {
    if epic.stage() != EpicStage::Planned {
        return None;
    }
    let launches = challenger_launches(epic, epics, launched);
    if launches.iter().any(|past| running.contains(&past.instance)) {
        return None;
    }
    let reportless: Vec<&PastLaunch> = launches
        .into_iter()
        .filter(|past| ended_without_report(epic, past, running))
        .collect();
    reportless.get(SECOND_RUN - 1).copied()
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

/// When the plan-again mark on `epic` was posted, while it is due: no planning launch on the
/// epic is as new as it. The board reads the mark from a trusted login alone.
pub fn marked_again(epic: &Epic, launched: &[PastLaunch]) -> Option<SystemTime> {
    let marked_at = epic.plan_again.as_ref()?.at;
    let answered = launched.iter().any(|past| {
        past.instance.epic == epic.id
            && past.instance.role.as_str() == PLANNING_ROLE
            && past.reserved_at >= marked_at
    });
    (!answered).then_some(marked_at)
}

/// The planning launches on `epic` since `signed_at`, oldest first.
fn planning_since<'a>(
    epic: &Epic,
    launched: &'a [PastLaunch],
    signed_at: SystemTime,
) -> Vec<&'a PastLaunch> {
    let mut planning: Vec<&PastLaunch> = launched
        .iter()
        .filter(|past| {
            past.instance.epic == epic.id
                && past.instance.role.as_str() == PLANNING_ROLE
                && past.reserved_at >= signed_at
        })
        .collect();
    planning.sort_by_key(|past| past.reserved_at);
    planning
}

/// Whether the planning run launched at `from`, the next one at `until`, filed: a plan record
/// was posted between them.
fn filed_between(epic: &Epic, from: SystemTime, until: Option<SystemTime>) -> bool {
    epic.records
        .iter()
        .filter_map(|record| record.posted_at)
        .any(|at| at >= from && until.is_none_or(|until| at < until))
}

/// What the hold reads of `epic`: its open question in `questioned`, and, when `planned` (the
/// epic is signed with no tasks and no planning instance runs on it), the planning launches since
/// its signature, each as a run that ended. One with no recorded end was lost, so it failed. A
/// signed epic has no task, so none of its runs filed one; past that stage a run filed when a plan
/// record followed it.
fn hold_facts(
    epic: &Epic,
    questioned: &BTreeSet<TicketId>,
    launched: &[PastLaunch],
    planned: bool,
) -> EpicFacts {
    let signed_at = epic.signature.as_ref().map(|signature| signature.at);
    let planning = match signed_at.filter(|_| planned) {
        Some(signed_at) => {
            let since = planning_since(epic, launched, signed_at);
            let taskless = epic.stage() == EpicStage::Signed;
            since
                .iter()
                .enumerate()
                .map(|(index, past)| {
                    let next = since.get(index + 1).map(|next| next.reserved_at);
                    PlanningRun {
                        ended_at: Some(past.reserved_at),
                        exit: Some(past.exit.unwrap_or(ExitCode::FAILURE)),
                        filed: !taskless && filed_between(epic, past.reserved_at, next),
                        vocabulary_refused: false,
                        from_ruling: past.from_ruling,
                    }
                })
                .collect()
        }
        None => Vec::new(),
    };
    EpicFacts {
        epic: epic.id,
        open_questions: if questioned.contains(&epic.id) {
            vec![epic.id]
        } else {
            Vec::new()
        },
        planning,
        newer_trigger: false,
        plan_again: marked_again(epic, launched).is_some(),
        version_held_by: None,
    }
}

/// The newest planning run of an epic whose planning failed ([`EpicHold::PlanningFailed`]): the
/// run the epic's question names. None for an epic that is not signed with no tasks or that a
/// planning instance runs on. A question open on the epic is not read here: the escalation looks
/// for its own.
pub fn failed_planning<'a>(
    epic: &Epic,
    launched: &'a [PastLaunch],
    running: &[Instance],
) -> Option<&'a PastLaunch> {
    let runs = running
        .iter()
        .any(|instance| instance.epic == epic.id && instance.role.as_str() == PLANNING_ROLE);
    if epic.stage() != EpicStage::Signed || runs {
        return None;
    }
    let facts = hold_facts(epic, &BTreeSet::new(), launched, true);
    if !matches!(epic_hold(&facts), Some(EpicHold::PlanningFailed { .. })) {
        return None;
    }
    let signed_at = epic.signature.as_ref()?.at;
    planning_since(epic, launched, signed_at).pop()
}

/// The run that brought `epic` to the re-plan cap ([`EpicHold::ReplanCap`]), the newest a ruling
/// launched, and the runs counted. None for an epic that is unsigned or done, that a planning
/// instance runs on, or that is under the cap. A question open on the epic is not read here.
pub fn replan_capped<'a>(
    epic: &Epic,
    launched: &'a [PastLaunch],
    running: &[Instance],
) -> Option<(&'a PastLaunch, u32)> {
    let runs = running
        .iter()
        .any(|instance| instance.epic == epic.id && instance.role.as_str() == PLANNING_ROLE);
    if matches!(epic.stage(), EpicStage::Unsigned | EpicStage::Done) || runs {
        return None;
    }
    let facts = hold_facts(epic, &BTreeSet::new(), launched, true);
    let Some(EpicHold::ReplanCap { runs }) = epic_hold(&facts) else {
        return None;
    };
    let signed_at = epic.signature.as_ref()?.at;
    let last = planning_since(epic, launched, signed_at)
        .into_iter()
        .rfind(|past| past.from_ruling)?;
    Some((last, runs))
}

/// Whether a ruling launches `planned`: a planning launch with a due re-plan ruling, or, on an
/// epic with no task, a ruling that lets it plan again. A due plan-again mark is the Engineer's
/// own launch, never a ruling's.
pub fn from_ruling(snapshot: &Snapshot, planned: &PlannedLaunch, running: &[Instance]) -> bool {
    let epic = snapshot
        .epics
        .iter()
        .find(|epic| epic.id == planned.instance.epic);
    let Some(epic) = epic.filter(|_| planned.instance.role.as_str() == PLANNING_ROLE) else {
        return false;
    };
    if marked_again(epic, &snapshot.launched).is_some() {
        return false;
    }
    let again = || {
        epic.signature.as_ref().is_some_and(|signature| {
            epic.stage() == EpicStage::Signed
                && !plan_again_rulings(
                    epic,
                    signature.at,
                    &snapshot.rulings,
                    &snapshot.launched,
                    running,
                )
                .is_empty()
        })
    };
    !due_replans(epic, &snapshot.rulings, &snapshot.launched, running).is_empty() || again()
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
/// When its stage calls for none, a due plan-again mark ([`marked_again`]) calls for planning, as
/// a due re-plan ruling on it calls for planning, waiting since its
/// oldest such ruling (D18); one whose planning ran and filed no task also counts the rulings that
/// let it plan again ([`plan_again_rulings`]). The stage's own launches go first and are left as they were; a running
/// challenger holds the re-plan, as a running planning instance holds the challenger.
fn next_launch(
    epic: &Epic,
    snapshot: &Snapshot,
    running: &[Instance],
) -> Result<NextLaunch, EpicSkip> {
    let next = staged_launch(epic, snapshot, running)?;
    // Every role: the challenger is build work as planning is (D22).
    if epic.release().is_some_and(|release| {
        snapshot
            .unnumbered
            .contains_key(&ReleaseVersion::from(release))
    }) {
        return Err(EpicSkip::NoNumber);
    }
    if next.role != PLANNING_ROLE {
        return Ok(next);
    }
    let held = epic
        .release()
        .and_then(|release| snapshot.version_holds.get(&ReleaseVersion::from(release)));
    let facts = EpicFacts {
        version_held_by: held.copied(),
        ..hold_facts(epic, &snapshot.questioned, &snapshot.launched, false)
    };
    match epic_hold(&facts) {
        Some(EpicHold::VersionHeld { .. }) => Err(EpicSkip::VersionHeld),
        _ if epic.release().is_some_and(|release| {
            snapshot
                .papers_waiting
                .contains_key(&ReleaseVersion::from(release))
        }) =>
        {
            Err(EpicSkip::PapersNotPlaced)
        }
        _ => Ok(next),
    }
}

/// [`next_launch`] before the version's hold is read.
fn staged_launch(
    epic: &Epic,
    snapshot: &Snapshot,
    running: &[Instance],
) -> Result<NextLaunch, EpicSkip> {
    let runs = |role: &str| {
        running
            .iter()
            .any(|instance| instance.epic == epic.id && instance.role.as_str() == role)
    };
    let stage = epic.stage();
    match stage {
        EpicStage::Unsigned => return Err(EpicSkip::Unsigned),
        EpicStage::Done => return Err(EpicSkip::Done),
        _ if matches!(
            epic_hold(&hold_facts(
                epic,
                &snapshot.questioned,
                &snapshot.launched,
                false
            )),
            Some(EpicHold::Questioned(_))
        ) =>
        {
            return Err(EpicSkip::Questioned);
        }
        // A planning instance may still be filing: the epic waits for it whatever its stage.
        _ if runs(PLANNING_ROLE) => return Err(EpicSkip::PlanningRuns),
        _ => {}
    }
    let Some(signed_at) = epic.signature.as_ref().map(|signature| signature.at) else {
        return Err(EpicSkip::Unsigned);
    };
    let launch = |role, since| Ok(NextLaunch { role, since });
    let staged = match stage {
        EpicStage::Signed => {
            let facts = hold_facts(epic, &snapshot.questioned, &snapshot.launched, true);
            match epic_hold(&facts) {
                Some(EpicHold::PlannedNothing { .. }) => Err(EpicSkip::PlannedNothing),
                Some(EpicHold::PlanningFailed { .. }) => Err(EpicSkip::PlanningFailed),
                Some(EpicHold::ReplanCap { .. }) => Err(EpicSkip::ReplanCap),
                _ => launch(PLANNING_ROLE, signed_at),
            }
        }
        EpicStage::Planned if runs(CHALLENGER_ROLE) => Err(EpicSkip::ChallengerRuns),
        EpicStage::Planned if challenger_launched(epic, snapshot, running) => {
            Err(EpicSkip::ChallengerEnded)
        }
        EpicStage::Planned => launch(CHALLENGER_ROLE, epic.planned_at.unwrap_or(signed_at)),
        _ => Err(EpicSkip::BuiltByPhases),
    };
    match staged {
        Err(
            skip @ (EpicSkip::PlannedNothing
            | EpicSkip::PlanningFailed
            | EpicSkip::ReplanCap
            | EpicSkip::ChallengerEnded
            | EpicSkip::BuiltByPhases),
        ) => {
            let mut replans = due_replans(epic, &snapshot.rulings, &snapshot.launched, running);
            let mut again = match skip {
                EpicSkip::PlannedNothing | EpicSkip::PlanningFailed => plan_again_rulings(
                    epic,
                    signed_at,
                    &snapshot.rulings,
                    &snapshot.launched,
                    running,
                ),
                _ => Vec::new(),
            };
            // Past the cap no ruling launches planning; the plan-again mark still does.
            let mut skip = skip;
            if replan_capped(epic, &snapshot.launched, running).is_some() {
                if !replans.is_empty() {
                    skip = EpicSkip::ReplanCap;
                }
                replans.clear();
                again.clear();
            }
            replans
                .iter()
                .chain(&again)
                .filter_map(|ruled| ruled.at)
                .chain(marked_again(epic, &snapshot.launched))
                .min()
                .map_or(Err(skip), |since| launch(PLANNING_ROLE, since))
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
            outcome: finish(root, manifest, board, vcs, epic, None),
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

/// What the tick's close did for one done epic (D25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closing {
    /// The epic.
    pub epic: TicketId,
    /// Whether it closed, or why it did not.
    pub outcome: Result<(), Unclosed>,
}

/// Why a done epic was not closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unclosed {
    /// It depends on these issues, still open, so no close was asked (0.6.5 design D7).
    HeldOpen(Vec<TicketId>),
    /// The board did not say what it depends on, or refused the close.
    Failed(String),
}

impl Closing {
    /// The line the tick's block says of it.
    pub fn line(&self) -> String {
        match &self.outcome {
            Ok(()) => format!("closed epic {}: every task done", self.epic),
            Err(Unclosed::HeldOpen(open)) => {
                let named: Vec<String> = open.iter().map(ToString::to_string).collect();
                format!(
                    "epic {} is not closed: it depends on {}, still open",
                    self.epic,
                    named.join(", ")
                )
            }
            Err(Unclosed::Failed(error)) => format!("could not close epic {}: {error}", self.epic),
        }
    }
}

/// Counts each epic's tasks by standing, and whether a question in `questioned` is open on it or
/// on one of them.
fn epic_tasks(epics: &[Epic], questioned: &BTreeSet<TicketId>) -> Vec<EpicTasks> {
    epics
        .iter()
        .map(|epic| {
            let mut counted = EpicTasks {
                epic: epic.id,
                done: 0,
                dropped: 0,
                open: 0,
                questions_open: questioned.contains(&epic.id),
            };
            for task in &epic.tasks {
                match task.standing {
                    Standing::Done => counted.done += 1,
                    Standing::Open => counted.open += 1,
                    Standing::ClosedNotPlanned | Standing::Missing => counted.dropped += 1,
                }
                counted.questions_open |= questioned.contains(&task.number);
            }
            counted
        })
        .collect()
}

/// Closes, through `close`, each epic of `epics` that `select` names as done (D25) and that has no
/// open dependency, as `open_dependencies` reads it: no close is asked while one is open
/// (0.6.5 design D7). A failure is that epic's own result and stops no other; the epic stays open,
/// so the next tick tries it again.
///
/// The tick passes `done_epics` as `select`, `Board::open_dependencies` as `open_dependencies` and
/// `Board::close_epic` as `close`.
pub fn close_done(
    epics: &[Epic],
    questioned: &BTreeSet<TicketId>,
    select: &dyn Fn(&[EpicTasks]) -> Vec<TicketId>,
    open_dependencies: &dyn Fn(TicketId) -> Result<Vec<TicketId>, PortError>,
    close: &dyn Fn(TicketId) -> Result<(), PortError>,
) -> Vec<Closing> {
    let failed = |error: PortError| Unclosed::Failed(error.to_string());
    select(&epic_tasks(epics, questioned))
        .into_iter()
        .map(|epic| Closing {
            epic,
            outcome: match open_dependencies(epic) {
                Ok(open) if open.is_empty() => close(epic).map_err(failed),
                Ok(open) => Err(Unclosed::HeldOpen(open)),
                Err(error) => Err(failed(error)),
            },
        })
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

pub mod held;

#[cfg(test)]
mod tests;
