//! The releases zaf has seen merged, kept in `<state>/cache/` so the forge is asked once per
//! version (0.6.5 design D29).

use std::io;
use std::path::{Path, PathBuf};

use crate::domain::ReleaseVersion;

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

/// Whether `version`'s release is kept in `state_dir`.
pub fn seen(state_dir: &Path, version: &ReleaseVersion) -> bool {
    file_of(state_dir, version).is_some_and(|file| file.is_file())
}

/// Keeps in `state_dir` that `version` is released.
pub fn keep(state_dir: &Path, version: &ReleaseVersion) -> io::Result<()> {
    let file = file_of(state_dir, version).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the version is not a name a file can hold",
        )
    })?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, b"released\n")
}
