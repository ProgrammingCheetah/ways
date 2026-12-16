//! The versions of a project as `zaf status --json` lists them (0.6.5 design I2): each with its
//! state, what archived it and the phase it is due for. The terse screen does not draw them.

use std::path::Path;

use crate::app::release::{ReleaseFolder, phase_due, release_versions, tag_versions};
use crate::app::versions::Versions;
use crate::domain::{ArchivedBy, ReleaseVersion, VersionState, printable};
use crate::manifest::Manifest;
use crate::ports::{Forge, Vcs};

/// One version in the status JSON.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct VersionLine {
    /// The version.
    pub version: String,
    /// Its state: `active`, `archived` or `unknown`.
    pub state: String,
    /// What archived it: `release` or `engineer`; none when it is not archived.
    pub archived_by: Option<String>,
    /// The phase it is due for, as the phase's name.
    pub phase: String,
}

/// The versions of the project at `root`, lowest name first, each read through
/// [`Versions::read`] and the state table.
pub fn read(
    root: &Path,
    manifest: &Manifest,
    vcs: Option<&dyn Vcs>,
    forge: Option<&dyn Forge>,
) -> Vec<VersionLine> {
    let versions = Versions::read(root, manifest, vcs, forge);
    let mut names = release_versions(root, manifest);
    names.extend(tag_versions(root, manifest, vcs));
    names.sort();
    names.dedup();
    names
        .into_iter()
        .map(|name| {
            let folder = ReleaseFolder::of(root, manifest, &name);
            let phase = phase_due(&folder, &[], &name).phase;
            let state = versions.state(&ReleaseVersion::from(name.as_str()));
            let (word, archived_by) = match &state {
                VersionState::Active => ("active", None),
                VersionState::Unknown(_) => ("unknown", None),
                VersionState::Archived(ArchivedBy::Release) => ("archived", Some("release")),
                VersionState::Archived(ArchivedBy::Engineer { .. }) => {
                    ("archived", Some("engineer"))
                }
            };
            VersionLine {
                version: printable(&name),
                state: word.to_owned(),
                archived_by: archived_by.map(str::to_owned),
                phase: phase.name().to_owned(),
            }
        })
        .collect()
}
