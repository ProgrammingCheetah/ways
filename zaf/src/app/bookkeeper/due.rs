//! The tick's Bookkeeper step (design 0.6.2, D2 and D3): between the scheduler's questions
//! (step 5) and the model start (step 6), it launches one Bookkeeper on the version's waiting
//! questions when the batch rule says due.
//!
//! [`launch_due`] gathers the waiting set and asks the pure rule ([`due`]); it decides nothing
//! itself. *Waiting* is [`WaitsOn::Bookkeeper`] ([`Waits`], the one rule): an open question of the
//! scheduler's version that is not escalated (zaf's own escalations on sight are made before the
//! tick's steps, so they read as escalated), and not in the batch of a Bookkeeper that still runs.
//! The batch is every waiting question, oldest first by [`Board::opened_at`], ties by number; a
//! question an ended run did not reach keeps its age, so it goes first in the next batch. A board
//! that does not say when a question opened counts it as new, as the chair's reading does.
//!
//! The step holds no slot and is not the tick's one model start: it reads neither the slots nor
//! the guard, so it runs on a red budget. Whether it runs at all is the caller's: the tick gets a
//! [`DueStep`] only from a scheduler that serves the broker, with the Bookkeeper on; a tick from
//! `--once`, the hub or a phase's end gets none, and then nothing here is read.

use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::adapters::process;
use crate::app::bookkeeper::launch::BookkeeperLaunched;
use crate::app::bookkeeper::rulings::read_cached;
use crate::app::bookkeeper::runs::{bookkeeper_runs_ruled, failure_of};
use crate::app::bookkeeper::waits::Waits;
use crate::app::chair::ReleaseVersion;
use crate::app::releases::release_key;
use crate::app::schedule::scheduler::until_batch;
use crate::composition::Composition;
use crate::domain::{BatchDue, BatchRule, TicketId, VersionState, WaitsOn, due};
use crate::manifest::BookkeeperSection;
use crate::ports::{Board, Holder};

/// What the step acts through: the version's questions, the rule's settings, how to tell a live
/// run, and the launch itself ([`super::launch::launch_batch`] on the project).
pub struct DueStep<'a> {
    /// The release the scheduler builds: only its questions are batched.
    pub version: &'a ReleaseVersion,
    /// The version's state: an archived version's questions are never batched (design D36).
    pub state: VersionState,
    /// `[bookkeeper]`'s `start_at`, `quiet_seconds` and `longest_wait_minutes`.
    pub rule: BatchRule,
    /// Whether the holder of a run folder is alive.
    pub alive: &'a dyn Fn(&Holder) -> bool,
    /// Launches the Bookkeeper on the batch, oldest question first, and returns once it is
    /// started.
    pub launch: &'a mut dyn FnMut(&[TicketId]) -> Result<BookkeeperLaunched, String>,
}

impl<'a> DueStep<'a> {
    /// The step a tick runs, or none: only a tick of the scheduler that serves the broker
    /// (`under_broker`) with `[bookkeeper] enabled` runs one (D3). A tick from `--once`, the hub or
    /// a phase's end is not under the broker, so none starts a Bookkeeper, and a project with the
    /// Bookkeeper off gets none, so its tick reads nothing more than it did.
    #[must_use]
    pub fn when_due(
        under_broker: bool,
        section: &BookkeeperSection,
        version: &'a ReleaseVersion,
        alive: &'a dyn Fn(&Holder) -> bool,
        launch: &'a mut dyn FnMut(&[TicketId]) -> Result<BookkeeperLaunched, String>,
    ) -> Option<Self> {
        (under_broker && section.enabled).then(|| Self {
            version,
            state: VersionState::Active,
            rule: section.rule(),
            alive,
            launch,
        })
    }

    /// The step for a version in `state`.
    #[must_use]
    pub fn in_state(mut self, state: VersionState) -> Self {
        self.state = state;
        self
    }
}

/// The questions waiting for the Bookkeeper at `now`, oldest first, each with when it opened, and
/// whether a Bookkeeper runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    /// The waiting questions, oldest first by opening, ties by number.
    pub questions: Vec<(TicketId, SystemTime)>,
    /// Whether a Bookkeeper run has not ended.
    pub running: bool,
}

impl Waiting {
    /// What the batch rule says of this waiting set at `now`.
    #[must_use]
    pub fn due(&self, rule: &BatchRule, now: SystemTime) -> BatchDue {
        let opened: Vec<SystemTime> = self.questions.iter().map(|&(_, opened)| opened).collect();
        due(&opened, self.running, rule, now)
    }
}

/// How long from now until the batch rule's next deadline in `composition`'s project, for a
/// scheduler's host whose last tick of `version` began at `ticked_at`.
///
/// The rule is asked at `ticked_at`, so a deadline that passed while the tick ran wakes at once,
/// and one already due when the tick began names no time: no host ticks over and over on a batch
/// that does not start. None with the Bookkeeper off, which reads nothing, and none when the
/// waiting set cannot be read: the timer is then `tick_minutes` alone.
#[must_use]
pub fn next_batch(
    composition: &Composition,
    version: &str,
    ticked_at: SystemTime,
) -> Option<Duration> {
    let section = &composition.manifest().bookkeeper;
    if !section.enabled {
        return None;
    }
    let board = composition.board().ok()?;
    let version = release_key(composition, version);
    let vcs = composition.vcs().ok();
    let state = crate::app::versions::Versions::read(
        composition.root(),
        composition.manifest(),
        vcs.as_deref(),
        None,
    )
    .state(&version);
    let waiting = waiting(
        board.as_ref(),
        &composition.state_dir(),
        &version,
        &state,
        &process::alive,
        ticked_at,
    )
    .ok()?;
    until_batch(waiting.due(&section.rule(), ticked_at), SystemTime::now())
}

/// Reads the waiting set for `version` (D2): the open questions that wait on the Bookkeeper and
/// are in no running Bookkeeper's batch. While the Bookkeeper has failed none waits for it
/// (design 0.6.3, D10), so no batch starts.
///
/// # Errors
///
/// A board that cannot list the questions, the version's questions, the escalations or a
/// question's opening, or a run folder that cannot be read: never a guess.
pub fn waiting(
    board: &dyn Board,
    state_dir: &Path,
    version: &ReleaseVersion,
    state: &VersionState,
    alive: &dyn Fn(&Holder) -> bool,
    now: SystemTime,
) -> Result<Waiting, String> {
    // An archived version's questions are left out of the batch (design D36, E8 part 4).
    if matches!(state, VersionState::Archived(_)) {
        return Ok(Waiting {
            questions: Vec::new(),
            running: false,
        });
    }
    let waits = Waits::read(board, true, version).map_err(|error| error.to_string())?;
    // The runs' rulings through the cache, never every ruling on the board each tick.
    let runs = bookkeeper_runs_ruled(state_dir, board, alive, &|| {
        read_cached(board, state_dir, version)
    })?;
    let running = runs.iter().any(|read| !read.run.ended);
    if failure_of(state_dir, &runs)?.is_some() {
        return Ok(Waiting {
            questions: Vec::new(),
            running,
        });
    }
    let taken: Vec<TicketId> = runs
        .iter()
        .filter(|read| !read.run.ended)
        .flat_map(|read| read.run.batch.iter().copied())
        .collect();
    let open: Vec<TicketId> = board
        .questions()
        .map_err(|error| error.to_string())?
        .iter()
        .map(|question| question.id)
        .collect();
    let mut questions = Vec::new();
    for question in open {
        if waits.of(question) != WaitsOn::Bookkeeper || taken.contains(&question) {
            continue;
        }
        let opened = board
            .opened_at(question)
            .map_err(|error| error.to_string())?
            .unwrap_or(now);
        questions.push((question, opened));
    }
    questions.sort_by_key(|&(question, opened)| (opened, question));
    questions.dedup_by_key(|&mut (question, _)| question);
    Ok(Waiting { questions, running })
}

/// A Bookkeeper the step launched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchLaunched {
    /// The instance, `bookkeeper instance <n> on #<q>`.
    pub instance: String,
    /// The batch's questions, oldest first.
    pub batch: Vec<TicketId>,
}

impl BatchLaunched {
    /// The line the tick's block says of it: `launched bookkeeper instance 1 on #30: 3 questions`.
    #[must_use]
    pub fn line(&self) -> String {
        let count = self.batch.len();
        format!(
            "launched {}: {count} question{}",
            self.instance,
            if count == 1 { "" } else { "s" }
        )
    }
}

/// Launches one Bookkeeper on the waiting questions when the rule says a batch is due at `now`
/// (D2, D3): none when none is due, one Bookkeeper runs, or nothing waits.
///
/// # Errors
///
/// The reason the waiting set could not be read, or the launch failed; nothing is left started,
/// and the next tick asks again.
pub fn launch_due(
    board: &dyn Board,
    state_dir: &Path,
    step: &mut DueStep<'_>,
    now: SystemTime,
) -> Result<Option<BatchLaunched>, String> {
    let waiting = waiting(board, state_dir, step.version, &step.state, step.alive, now)?;
    if waiting.due(&step.rule, now) != BatchDue::Now {
        return Ok(None);
    }
    let batch: Vec<TicketId> = waiting
        .questions
        .iter()
        .map(|&(question, _)| question)
        .collect();
    let launched = (step.launch)(&batch)?;
    Ok(Some(BatchLaunched {
        instance: launched.instance.to_string(),
        batch,
    }))
}
