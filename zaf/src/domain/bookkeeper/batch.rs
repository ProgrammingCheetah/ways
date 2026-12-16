//! When a Bookkeeper batch is due (design 0.6.2, D2): the vocabulary's `batch.due`.

use std::num::NonZeroU32;
use std::time::{Duration, SystemTime};

/// How many waiting questions start a batch (`[bookkeeper] start_at`, D22): one at least.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, derive_more::From)]
pub struct StartAt(NonZeroU32);

impl StartAt {
    /// The count itself.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0.get()
    }
}

/// The settings the batch rule reads, from `[bookkeeper]` (D22).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchRule {
    /// How many waiting questions start a batch once the newest has had its quiet.
    pub start_at: StartAt,
    /// Once `start_at` questions wait, how long with no new question before the batch starts.
    pub quiet: Duration,
    /// The longest a question waits before a batch takes it.
    pub longest_wait: Duration,
}

/// What the batch rule says at a moment (D2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BatchDue {
    /// A batch is due: the tick launches it.
    Now,
    /// No batch is due yet; the next one is due at this time, when the scheduler's timer wakes.
    At(SystemTime),
    /// Nothing is due and nothing will be until something changes: no question waits, or a
    /// Bookkeeper runs.
    Nothing,
}

/// Whether a batch is due at `now`, given when each waiting question opened, whether a
/// Bookkeeper runs on the project, and the rule's settings (D2).
///
/// Nothing is due while a Bookkeeper runs or when no question waits. A batch is due once the
/// oldest question has waited `longest_wait`, or once at least `start_at` questions wait and the
/// newest has waited `quiet`. Otherwise the rule names the earlier of those two deadlines, the
/// second only once `start_at` is reached. A deadline past what a [`SystemTime`] can hold never
/// comes.
#[must_use]
pub fn due(waiting: &[SystemTime], running: bool, rule: &BatchRule, now: SystemTime) -> BatchDue {
    if running {
        return BatchDue::Nothing;
    }
    let (Some(&oldest), Some(&newest)) = (waiting.iter().min(), waiting.iter().max()) else {
        return BatchDue::Nothing;
    };
    let longest = oldest.checked_add(rule.longest_wait);
    let full = u32::try_from(waiting.len()).map_or(true, |count| count >= rule.start_at.get());
    let quiet = full.then(|| newest.checked_add(rule.quiet)).flatten();
    match [longest, quiet].into_iter().flatten().min() {
        Some(deadline) if deadline <= now => BatchDue::Now,
        Some(deadline) => BatchDue::At(deadline),
        None => BatchDue::Nothing,
    }
}
