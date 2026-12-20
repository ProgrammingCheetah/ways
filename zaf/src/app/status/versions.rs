//! The versions of a project as `zaf status` gives them (0.6.5 design I2, 0.6.6 design D15, I7):
//! every release in the one order, each with its names, dates, state and the phase it is due for.

use std::path::Path;
use std::time::SystemTime;

use crate::app::release::{ReleaseFolder, phase_due};
use crate::app::releases::Releases;
use crate::domain::{ArchivedBy, Release, VersionState, printable};
use crate::manifest::Manifest;
use crate::ports::{Forge, Vcs};

/// One version in the status JSON.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct VersionLine {
    /// The release's key.
    pub version: String,
    /// Its state: `active`, `archived` or `unknown`.
    pub state: String,
    /// What archived it: `release` or `engineer`; none when it is not archived.
    pub archived_by: Option<String>,
    /// The phase it is due for, as the phase's name.
    pub phase: String,
    /// Its ID, when its key is one.
    pub id: Option<String>,
    /// Its label.
    pub label: Option<String>,
    /// Its number, once given.
    pub number: Option<String>,
    /// Its release folder, from the project root; none when it has no folder.
    pub folder: Option<String>,
    /// When it was released, RFC 3339, when known.
    pub released_at: Option<String>,
    /// When it was made, RFC 3339, when known.
    pub made_at: Option<String>,
    /// What the Engineer reads (D9), for the screen's line.
    #[serde(skip)]
    pub shown: String,
}

/// The releases of the project at `root` in the one order ([`Releases::all`]).
pub fn read(
    root: &Path,
    manifest: &Manifest,
    state_dir: &Path,
    vcs: Option<&dyn Vcs>,
    forge: Option<&dyn Forge>,
) -> Vec<VersionLine> {
    Releases::read(root, manifest, state_dir, vcs, forge)
        .all()
        .iter()
        .map(|release| line(root, manifest, release))
        .collect()
}

fn line(root: &Path, manifest: &Manifest, release: &Release) -> VersionLine {
    let key = release.key.as_str();
    let folder = ReleaseFolder::of(root, manifest, key);
    let phase = phase_due(&folder, &[], key).phase;
    let (word, archived_by) = match &release.state {
        VersionState::Active => ("active", None),
        VersionState::Unknown(_) => ("unknown", None),
        VersionState::Archived(ArchivedBy::Release) => ("archived", Some("release")),
        VersionState::Archived(ArchivedBy::Engineer { .. }) => ("archived", Some("engineer")),
    };
    let path = folder.path();
    VersionLine {
        version: printable(key),
        state: word.to_owned(),
        archived_by: archived_by.map(str::to_owned),
        phase: phase.name().to_owned(),
        id: release.id.as_ref().map(|id| id.as_str().to_owned()),
        label: release
            .label
            .as_ref()
            .map(|label| label.as_str().to_owned()),
        number: release
            .number
            .as_ref()
            .map(|number| number.as_str().to_owned()),
        folder: path.is_dir().then(|| {
            let within = path.strip_prefix(root).unwrap_or(path);
            printable(&within.display().to_string())
        }),
        released_at: release.released_at.and_then(stamp),
        made_at: release.made.and_then(stamp),
        shown: printable(&release.shown()),
    }
}

/// `at` as RFC 3339; none before 1970, which the format cannot write.
fn stamp(at: SystemTime) -> Option<String> {
    at.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(humantime::format_rfc3339_seconds(at).to_string())
}
