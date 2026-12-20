//! The `vocabulary-refused` record (0.6.3 design D9): written into a planning run's folder by
//! `plan check` or `plan file` when a release vocabulary refusal goes to a planning caller, read
//! by the scheduler while that run's question is open. Zaf's own: instances may not write it,
//! and it is never a contract.
//!
//! The file is `<run folder>/vocabulary-refused`, one JSON object written whole, with the keys
//! `version`, `at` (an RFC 3339 time) and `refusal` (the refusal's text). It names no question:
//! the question that holds the version is the oldest open question on the run's epic raised at
//! or after `at`.
//!
//! A run's first refusal of a version stays: the question the planner raised after it is dated
//! after its `at`, so a later refusal of the same version replaces nothing.

use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::app::chair::ReleaseVersion;
use crate::app::release::VocabularyLoadError;
use crate::domain::Epic;

/// The record's file name in a run folder.
pub const FILE: &str = "vocabulary-refused";

/// What the record holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VocabularyRefused {
    /// The release whose design the refusal is about.
    pub version: ReleaseVersion,
    /// When the refusal was given.
    pub at: SystemTime,
    /// The refusal's text.
    pub refusal: String,
}

/// The record as the file holds it.
#[derive(Serialize, Deserialize)]
struct Stored {
    version: ReleaseVersion,
    at: String,
    refusal: String,
}

/// Write the record whole into `run_dir`: staged under a name of its own, then renamed into
/// place, so a reader sees no file or the whole of it.
pub fn write_vocabulary_refused(run_dir: &Path, record: &VocabularyRefused) -> std::io::Result<()> {
    let text = serde_json::to_string(&Stored {
        version: record.version.clone(),
        at: humantime::format_rfc3339_seconds(record.at).to_string(),
        refusal: record.refusal.clone(),
    })?;
    let staging = run_dir.join(format!("{FILE}.{}.new", std::process::id()));
    std::fs::write(&staging, text)
        .and_then(|()| std::fs::rename(&staging, run_dir.join(FILE)))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&staging);
        })
}

/// The record in `run_dir`, or none when there is none or it does not read.
pub fn read_vocabulary_refused(run_dir: &Path) -> Option<VocabularyRefused> {
    let text = std::fs::read_to_string(run_dir.join(FILE)).ok()?;
    let stored: Stored = serde_json::from_str(&text).ok()?;
    Some(VocabularyRefused {
        version: stored.version,
        at: humantime::parse_rfc3339(&stored.at).ok()?,
        refusal: stored.refusal,
    })
}

/// Records `error`, the refusal of `epic`'s release vocabulary, in the planning run's folder
/// `run_dir`. A version control that could not answer is a failure and no refusal, and an epic of
/// no release names no version: neither writes. A write that fails says so and leaves the refusal
/// as it is.
pub fn record_refusal(run_dir: &Path, epic: &Epic, error: &VocabularyLoadError) {
    match error {
        VocabularyLoadError::NoRelease { .. }
        | VocabularyLoadError::NoBase(_)
        | VocabularyLoadError::Vcs(_) => return,
        VocabularyLoadError::Unsigned { .. }
        | VocabularyLoadError::ManyBlocks { .. }
        | VocabularyLoadError::Block { .. }
        | VocabularyLoadError::MissingPaths { .. }
        | VocabularyLoadError::IntegrationPattern(_) => {}
    }
    let Some(version) = epic.release().map(ReleaseVersion::from) else {
        return;
    };
    if read_vocabulary_refused(run_dir).is_some_and(|first| first.version == version) {
        return;
    }
    let record = VocabularyRefused {
        version,
        at: SystemTime::now(),
        refusal: error.to_string(),
    };
    if let Err(why) = write_vocabulary_refused(run_dir, &record) {
        crate::eprintln_zaf!("zaf: cannot write {}: {why}", run_dir.join(FILE).display());
    }
}
