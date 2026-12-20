//! The releases zaf has seen merged, kept in `<state>/cache/` so the forge is asked once per
//! version (0.6.5 design D29), each with the time it was released (0.6.6 design D13).

use std::path::{Path, PathBuf};

use crate::domain::ReleaseVersion;

pub mod time;

/// The folder under the state directory that holds one file per released version.
const FOLDER: &str = "cache/released";

/// The file that remembers `version`, or none for a text that is not safe to name a file by.
fn file_of(state_dir: &Path, version: &ReleaseVersion) -> Option<PathBuf> {
    let text: &str = version.as_ref();
    let safe = !text.is_empty()
        && !text.starts_with('.')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'));
    safe.then(|| state_dir.join(FOLDER).join(text))
}
