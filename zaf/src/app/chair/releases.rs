//! The releases as the chair's Releases box lists them (0.6.6 design D15).

use std::path::Path;

use super::EpicView;
use crate::app::release::{Phase, ReleaseFolder, phase_due};
use crate::domain::{
    EpicStage, Release, ReleaseVersion, VersionState, printable, unnumbered_refusal,
};
use crate::manifest::Manifest;

/// One release as the box lists it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReleaseRow {
    /// Its key, as `make_current` keeps it.
    pub key: ReleaseVersion,
    /// What the Engineer reads: number and label (D9).
    pub name: String,
    /// Its label alone, which the rename box starts with (D35); none when it has none.
    #[serde(default)]
    pub label: Option<String>,
    /// Whether it has been released.
    pub out: bool,
    /// Whether it can be made current.
    pub active: bool,
    /// When it was released, or the phase it is due for or the stage it is at.
    pub standing: String,
    /// Its folder, from the project's root; none when it has none.
    pub folder: Option<String>,
    /// Whether it is the current release.
    pub current: bool,
    /// Whether it has no number yet, which nothing of it builds without (D22): it has an ID and
    /// no number. A release numbered before labels has one.
    #[serde(default)]
    pub unnumbered: bool,
    /// Its number, once given: a build may be started by it (D8).
    #[serde(default)]
    pub number: Option<String>,
}

/// How a standing ends when a phase is due: `<phase> due`.
const DUE: &str = " due";

/// The standing of a Selected release with no number: its number is due, not a build (D22).
const NUMBER_DUE: &str = "number due";

impl ReleaseRow {
    /// Whether its standing names a phase it is due for.
    pub fn phase_is_due(&self) -> bool {
        self.standing.ends_with(DUE) && self.standing != NUMBER_DUE
    }
}

/// The rows of `releases`, in their order, of the project at `root`; `epics` are its open ones.
pub fn release_rows(
    root: &Path,
    manifest: &Manifest,
    releases: &[Release],
    current: Option<&ReleaseVersion>,
    epics: &[EpicView],
) -> Vec<ReleaseRow> {
    releases
        .iter()
        .map(|release| {
            let folder = ReleaseFolder::of(root, manifest, release.key.as_str());
            let path = folder.path();
            ReleaseRow {
                key: release.key.clone(),
                name: printable(&release.shown()),
                label: release
                    .label
                    .as_ref()
                    .map(|label| printable(label.as_str())),
                out: release.is_out(),
                active: release.state == VersionState::Active,
                standing: standing(release, &folder, epics),
                folder: path.is_dir().then(|| {
                    let shown = path.strip_prefix(root).unwrap_or(path);
                    printable(&shown.display().to_string())
                }),
                current: current == Some(&release.key),
                unnumbered: unnumbered_refusal(release).is_some(),
                number: release
                    .number
                    .as_ref()
                    .map(|number| printable(number.as_str())),
            }
        })
        .collect()
}

/// When a released release went out; else the phase `release` is due for, else the stage its
/// open epics put it at. A Selected release with no number has its number due: it builds nothing
/// without one (D22).
fn standing(release: &Release, folder: &ReleaseFolder, epics: &[EpicView]) -> String {
    if release.is_out() {
        return release.released_at.map_or_else(
            || "released".to_owned(),
            |at| {
                let at = humantime::format_rfc3339_seconds(at).to_string();
                format!("released {}", at.split('T').next().unwrap_or_default())
            },
        );
    }
    match release.state {
        VersionState::Archived(_) => return "archived".to_owned(),
        VersionState::Unknown(_) => return "unknown".to_owned(),
        VersionState::Active => {}
    }
    let phase = phase_due(folder, &[], release.key.as_str()).phase;
    if phase != Phase::Nothing {
        return format!("{}{DUE}", phase.words());
    }
    let mut open = epics
        .iter()
        .filter(|epic| epic.release.as_ref() == Some(&release.key));
    if open.clone().any(|epic| epic.stage == EpicStage::Unsigned) {
        "epics".to_owned()
    } else if unnumbered_refusal(release).is_some() && open.clone().next().is_some() {
        NUMBER_DUE.to_owned()
    } else if open.all(|epic| epic.stage == EpicStage::Done) {
        "built".to_owned()
    } else {
        "build".to_owned()
    }
}

#[cfg(test)]
mod tests;
