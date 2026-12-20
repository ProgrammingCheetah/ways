//! A release whose `release.toml` does not read is unknown, so nothing of it starts (0.6.6 design
//! D4): the doctor names each such file and why, and fails, since only the file's own fix lets the
//! release start again.

use std::path::Path;

use super::paint::{bold, piece};
use crate::app::release::{ReleaseFolder, release_versions};
use crate::app::releases::read_release_file;
use crate::domain::screen::{Line, Meaning};
use crate::manifest::Manifest;

/// A release's `release.toml` that does not read.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UnreadReleaseFile {
    /// The release's key: its folder's name.
    pub release: String,
    /// Why it does not read, naming the file.
    pub why: String,
}

/// Every release folder of the project at `root` whose `release.toml` does not read, in the
/// folders' order; a folder with no file is none.
pub fn check(root: &Path, manifest: &Manifest) -> Vec<UnreadReleaseFile> {
    release_versions(root, manifest)
        .into_iter()
        .filter_map(|release| {
            let folder = ReleaseFolder::of(root, manifest, &release);
            read_release_file(folder.path())
                .err()
                .map(|why| UnreadReleaseFile { release, why })
        })
        .collect()
}

impl UnreadReleaseFile {
    /// The one line a failing check prints.
    pub fn painted(&self) -> Line {
        vec![
            bold("release file: "),
            piece(Meaning::Failed, &self.why),
            piece(
                Meaning::Dim,
                format!(
                    ": release {} reads as unknown, so nothing of it starts until the file reads",
                    self.release
                ),
            ),
        ]
    }
}
