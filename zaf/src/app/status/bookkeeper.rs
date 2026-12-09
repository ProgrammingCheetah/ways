//! What `zaf status` shows of the Bookkeeper (design 0.6.2, D3, D21): the instance that runs now,
//! outside the slots, and the `bookkeeper` line saying whether it is on, how many questions wait
//! for it and when the next batch is due.
//!
//! Status renders what the run folders and the rules say and decides none of it: a run's batch
//! comes from the one run-folder reader ([`bookkeeper_runs`]), whom a question waits on from
//! [`Waits`] (the one [`waits_on`](crate::domain::waits_on) rule) and the deadline from
//! [`due`].

use std::path::Path;
use std::time::{Duration, SystemTime};

use super::{Launch, StatusError};
use crate::app::bookkeeper::waits::Waits;
use crate::app::bookkeeper::{RunRead, bookkeeper_runs};
use crate::app::chair::ReleaseVersion;
use crate::app::spawn::digest::{age, clock};
use crate::domain::{BatchDue, BatchRule, Ticket, WaitsOn, due};
use crate::ports::{Board, Holder};

/// A Bookkeeper that runs now: one row of the instances, held by no slot.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BookkeeperInstance {
    /// The instance, as `<role> instance <n> on #<epic>`.
    pub instance: String,
    /// When it started, RFC 3339, when its run folder says.
    pub started_at: Option<String>,
    /// How many whole minutes it has run, when its start is known.
    pub minutes: Option<u64>,
    /// How many questions its batch holds.
    pub questions: usize,
    /// The questions of its batch.
    pub batch: Vec<u64>,
    /// How long it has run, in words, as the row prints it (`6 min`).
    #[serde(skip)]
    age: Option<String>,
}

impl BookkeeperInstance {
    /// The row as `bookkeeper instance 1 on #1850, 6 min, 10 questions`.
    pub fn text(&self) -> String {
        let mut text = self.instance.clone();
        if let Some(age) = &self.age {
            text.push_str(", ");
            text.push_str(age);
        }
        text.push_str(&format!(", {}", questions(self.questions)));
        text
    }
}

/// `1 question`, `10 questions`.
fn questions(count: usize) -> String {
    format!("{count} question{}", if count == 1 { "" } else { "s" })
}

/// The Bookkeepers among `launches`, each once, with its age at `now` and its batch as its run
/// folder tells it. The board is asked only when one runs.
pub(super) fn instances(
    launches: &[Launch],
    state_dir: &Path,
    board: &dyn Board,
    alive: &dyn Fn(&Holder) -> bool,
    now: SystemTime,
) -> Result<Vec<BookkeeperInstance>, StatusError> {
    let mut names: Vec<&Launch> = Vec::new();
    for launch in launches {
        if !names.iter().any(|seen| seen.instance == launch.instance) {
            names.push(launch);
        }
    }
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let read: Vec<RunRead> =
        bookkeeper_runs(state_dir, board, alive).map_err(StatusError::Bookkeeper)?;
    Ok(names
        .into_iter()
        .map(|launch| {
            let batch: Vec<u64> = read
                .iter()
                .find(|one| one.run.name.as_str() == launch.instance)
                .map(|one| {
                    one.run
                        .batch
                        .iter()
                        .map(|question| question.get())
                        .collect()
                })
                .unwrap_or_default();
            let elapsed = launch
                .started_at
                .as_deref()
                .and_then(|at| humantime::parse_rfc3339(at).ok())
                .map(|at| now.duration_since(at).unwrap_or(Duration::ZERO));
            BookkeeperInstance {
                instance: launch.instance.clone(),
                started_at: launch.started_at.clone(),
                minutes: elapsed.map(|elapsed| elapsed.as_secs() / 60),
                questions: batch.len(),
                batch,
                age: elapsed.map(age),
            }
        })
        .collect())
}

/// The `bookkeeper` line: off, or on with the questions that wait for it and the next batch.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BookkeeperLine {
    /// `[bookkeeper] enabled`.
    pub enabled: bool,
    /// The version the questions are the questions of; none when no scheduler runs for one and
    /// `ZAF_VERSION` is not set.
    pub version: Option<String>,
    /// How many open questions wait on the Bookkeeper ([`Waits`]).
    pub waiting: usize,
    /// When the next batch is due, RFC 3339 ([`due`]); none when none is: nothing waits or a
    /// Bookkeeper runs.
    pub next_batch: Option<String>,
    /// Why the questions could not be read, when they could not: the line then says so, and
    /// `waiting` counts nothing.
    pub unread: Option<String>,
    /// The open questions escalated to the Engineer (D13), by number: the screen marks each.
    pub escalated: Vec<u64>,
    /// The line's words after `bookkeeper `.
    #[serde(skip)]
    text: String,
}

impl Default for BookkeeperLine {
    /// The Bookkeeper off.
    fn default() -> Self {
        Self {
            enabled: false,
            version: None,
            waiting: 0,
            next_batch: None,
            unread: None,
            escalated: Vec::new(),
            text: "off (switch it on in the chair, or set [bookkeeper] enabled = true)".to_owned(),
        }
    }
}

impl BookkeeperLine {
    /// The line's words: `off (switch it on …)`, `on, 4 questions wait, next batch by 14:52`,
    /// `on, nothing waits`.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The line for a project whose Bookkeeper is `enabled`, over the `open` questions, as the
    /// board holds them for `version`, at `when`: `now` and the zone's `utc_offset` in seconds.
    /// A Bookkeeper that `running` has no batch due.
    ///
    /// A board that cannot list the version's questions, its escalations or a question's opening
    /// gives the line `on, could not read the Bookkeeper's questions: <why>`, as the tick's digest
    /// says it, so the rest of the screen still shows.
    pub fn read(
        board: &dyn Board,
        rule: &BatchRule,
        enabled: bool,
        version: Option<&ReleaseVersion>,
        open: &[Ticket],
        running: bool,
        when: (SystemTime, i64),
    ) -> Self {
        if !enabled {
            return Self::default();
        }
        let Some(version) = version else {
            return Self {
                enabled,
                text: "on, no version known".to_owned(),
                ..Self::default()
            };
        };
        Self::count(board, rule, version, open, running, when).unwrap_or_else(|error| Self {
            enabled,
            version: Some(version.as_str().to_owned()),
            unread: Some(error.to_string()),
            text: format!("on, could not read the Bookkeeper's questions: {error}"),
            ..Self::default()
        })
    }

    /// [`Self::read`] with the Bookkeeper on and `version` known.
    fn count(
        board: &dyn Board,
        rule: &BatchRule,
        version: &ReleaseVersion,
        open: &[Ticket],
        running: bool,
        (now, utc_offset): (SystemTime, i64),
    ) -> Result<Self, StatusError> {
        let waits = Waits::read(board, true, version)?;
        let mut opened = Vec::new();
        let mut waiting = 0;
        for question in open
            .iter()
            .filter(|question| waits.of(question.id) == WaitsOn::Bookkeeper)
        {
            waiting += 1;
            // A board that does not say when a question opened counts it as new, as the tick
            // and the chair do.
            opened.push(board.opened_at(question.id)?.unwrap_or(now));
        }
        let batch = due(&opened, running, rule, now);
        let next_batch = match batch {
            BatchDue::Now => Some(now),
            BatchDue::At(at) => Some(at),
            BatchDue::Nothing => None,
        };
        let mut text = "on".to_owned();
        if waiting == 0 {
            text.push_str(", nothing waits");
        } else {
            let verb = if waiting == 1 { "waits" } else { "wait" };
            text.push_str(&format!(", {} {verb}", questions(waiting)));
            match batch {
                BatchDue::Now => text.push_str(", next batch due now"),
                BatchDue::At(at) => {
                    text.push_str(&format!(", next batch by {}", clock(at, utc_offset)));
                }
                BatchDue::Nothing => {}
            }
        }
        Ok(Self {
            enabled: true,
            version: Some(version.as_str().to_owned()),
            waiting,
            next_batch: next_batch.map(|at| humantime::format_rfc3339_seconds(at).to_string()),
            unread: None,
            escalated: open
                .iter()
                .filter(|question| waits.escalated().contains(&question.id))
                .map(|question| question.id.get())
                .collect(),
            text,
        })
    }
}
