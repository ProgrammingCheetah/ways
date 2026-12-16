//! What the chair needs to set the Bookkeeper's questions apart (design 0.6.2, D19): who each open
//! question waits on, whether a Bookkeeper runs, and when the next batch is due. The facts are
//! data: [`build_with`](super::build_with) stays pure, and the board is read here, in the app
//! layer. The split and the due time are the domain's own rules, [`waits_on`](crate::domain::waits_on)
//! through [`Waits`] and [`due`](crate::domain::due); nothing here decides them again.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::SystemTime;

use super::ReleaseVersion;
use crate::app::bookkeeper::bookkeeper_runs_ruled;
use crate::app::bookkeeper::rulings::{read_cached, version_questions};
use crate::app::bookkeeper::runs::failure_of;
use crate::app::bookkeeper::waits::Waits;
use crate::domain::{BatchDue, BatchRule, TicketId, VersionState, WaitsOn, due};
use crate::manifest::BookkeeperSection;
use crate::ports::{Board, Holder};

/// The open and answered questions of every archived version among `releases`, as `state` reads
/// each one (design D36): the questions Waiting on You leaves out.
///
/// # Errors
///
/// A board that cannot list a version's questions, in plain words.
pub fn archived_questions(
    board: &dyn Board,
    releases: &[ReleaseVersion],
    state: &dyn Fn(&ReleaseVersion) -> VersionState,
) -> Result<BTreeSet<TicketId>, String> {
    let mut archived = BTreeSet::new();
    for release in releases {
        if matches!(state(release), VersionState::Archived(_)) {
            let questions = version_questions(board, release).map_err(|error| error.to_string())?;
            archived.extend(questions);
        }
    }
    Ok(archived)
}

/// Who each question waits on, whether a Bookkeeper runs, and what the batch rule says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookkeeperFacts {
    /// Whom each question waits on.
    pub waits: Waits,
    /// What the batch rule says at the read.
    pub due: BatchDue,
    /// Whether a Bookkeeper runs now.
    pub running: bool,
    /// Whether `[bookkeeper] enabled` is on and a version is known.
    pub enabled: bool,
    /// Whether the Bookkeeper's last run failed (read when its record is, later).
    pub failed: bool,
}

impl BookkeeperFacts {
    /// The Bookkeeper off, or its facts unread: every question waits on the Engineer, so none is
    /// hidden from them.
    #[must_use]
    pub fn off() -> Self {
        Self {
            waits: Waits::off(),
            due: BatchDue::Nothing,
            running: false,
            enabled: false,
            failed: false,
        }
    }

    /// The facts as `board` and the run folders under `state_dir` hold them for `version`, at
    /// `now`. With the Bookkeeper off, or no version known, nothing is read; a failed Bookkeeper
    /// reads as off (design 0.6.3, D10).
    ///
    /// # Errors
    ///
    /// A board or a run folder that cannot be read, in plain words. The caller shows the Engineer
    /// every question then, as [`BookkeeperFacts::off`] does.
    pub fn read(
        board: &dyn Board,
        section: &BookkeeperSection,
        version: Option<&ReleaseVersion>,
        state_dir: &Path,
        alive: &dyn Fn(&Holder) -> bool,
        now: SystemTime,
    ) -> Result<Self, String> {
        let Some(version) = version.filter(|_| section.enabled) else {
            return Ok(Self::off());
        };
        let waits = Waits::read(board, true, version).map_err(|error| error.to_string())?;
        let runs = bookkeeper_runs_ruled(state_dir, board, alive, &|| {
            read_cached(board, state_dir, version)
        })?;
        if failure_of(state_dir, &runs)?.is_some() {
            return Ok(Self::off());
        }
        let running = runs.iter().any(|read| !read.run.ended);
        let open: Vec<TicketId> = board
            .questions()
            .map_err(|error| error.to_string())?
            .iter()
            .map(|question| question.id)
            .collect();
        let rule = BatchRule {
            start_at: section.start_at,
            quiet: section.quiet,
            longest_wait: section.longest_wait,
        };
        let waiting: Vec<SystemTime> = waits
            .split(&open)
            .bookkeeper
            .into_iter()
            .map(|question| {
                // A board that does not say when a question opened counts it as new.
                Ok(board
                    .opened_at(question)
                    .map_err(|error| error.to_string())?
                    .unwrap_or(now))
            })
            .collect::<Result<_, String>>()?;
        Ok(Self {
            waits,
            due: due(&waiting, running, &rule, now),
            running,
            enabled: true,
            failed: false,
        })
    }

    /// Whom `question` waits on.
    #[must_use]
    pub fn of(&self, question: TicketId) -> WaitsOn {
        self.waits.of(question)
    }
}
