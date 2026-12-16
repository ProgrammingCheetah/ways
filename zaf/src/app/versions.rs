//! The versions of a project: the state of each, and the one the Engineer selected last
//! (0.6.5 design D29, D31).

pub mod archive;

use std::io;
use std::path::Path;

use crate::app::chair::VersionView;
use crate::app::release::{
    is_released, read_versions_file, release_versions, tag_versions, versions_file,
};
use crate::app::schedule::gather::integration_branch;
use crate::domain::{ArchivedBy, ReleaseVersion, StateAnswers, VersionState};
use crate::manifest::Manifest;
use crate::ports::{Forge, Vcs};

#[cfg(test)]
mod tests;

/// The versions of one project, as one read found them.
#[derive(Debug, Clone)]
pub struct Versions {
    /// What each version's release says of it.
    releases: Vec<(String, Release)>,
    /// States given outright, which win over what a release says; none from a read.
    known: Vec<(String, VersionState)>,
    /// The entries of the versions file, read.
    entries: Vec<(String, VersionState)>,
    /// Why nothing can be told of a version with no entry: the versions file or the version
    /// control could not be read. Such a version reads as unknown and starts nothing (D29).
    blind: Option<String>,
}

/// What a version's release says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Release {
    /// Tagged, or its release pull request has merged.
    Released,
    /// The release could not be read, and why.
    Unreadable(String),
    /// Not released, as far as the release says.
    Open,
}

impl Versions {
    /// Reads the versions of the project at `root`: those with a release folder and those with a
    /// release tag.
    ///
    /// A version is released when `vcs` holds its tag; in a project that names no tag, when the
    /// merged pull request from its integration branch into the forge's default branch is found
    /// (D29). Nothing is written: a release needs no entry.
    pub fn read(
        root: &Path,
        manifest: &Manifest,
        vcs: Option<&dyn Vcs>,
        forge: Option<&dyn Forge>,
    ) -> Self {
        let mut names = release_versions(root, manifest);
        names.extend(tag_versions(root, manifest, vcs));
        let mut blind = None;
        if let (Some(_), Some(vcs)) = (&manifest.release.tag, vcs)
            && let Err(error) = vcs.tags(root)
        {
            blind = Some(format!("the version control did not answer: {error}"));
        }
        let entries = match read_versions_file(&versions_file(root, manifest)) {
            Ok(entries) => entries,
            Err(reason) => {
                blind = Some(reason);
                Vec::new()
            }
        };
        names.sort();
        names.dedup();
        let releases = names
            .into_iter()
            .map(|name| {
                let release = release_of(root, manifest, vcs, forge, &name);
                (name, release)
            })
            .collect();
        Self {
            releases,
            known: Vec::new(),
            entries,
            blind,
        }
    }

    /// Versions that read as `states`, whatever their release says: what a test hands the
    /// functions that read a state while `version.state` is not built.
    #[cfg(test)]
    pub(crate) fn of_states(states: &[(&str, VersionState)]) -> Self {
        Self {
            releases: Vec::new(),
            entries: Vec::new(),
            blind: None,
            known: states
                .iter()
                .map(|(name, state)| ((*name).to_owned(), state.clone()))
                .collect(),
        }
    }

    /// The state of `version`.
    ///
    /// A released version is archived by its release; one whose release cannot be read is
    /// unknown, with the reason. Else an entry in the versions file says what it says; else, when
    /// the versions file or the version control could not be read, it is unknown with that reason
    /// and nothing starts. Any other is active (D29).
    pub fn state(&self, version: &ReleaseVersion) -> VersionState {
        if let Some((_, state)) = self.known.iter().find(|(name, _)| name == version.as_str()) {
            return state.clone();
        }
        match self
            .releases
            .iter()
            .find(|(name, _)| name == version.as_str())
            .map(|(_, release)| release)
        {
            Some(Release::Released) => return VersionState::Archived(ArchivedBy::Release),
            Some(Release::Unreadable(why)) => return VersionState::Unknown(why.clone()),
            Some(Release::Open) | None => {}
        }
        if let Some((_, state)) = self
            .entries
            .iter()
            .find(|(name, _)| name == version.as_str())
        {
            return state.clone();
        }
        match &self.blind {
            Some(why) => VersionState::Unknown(why.clone()),
            None => VersionState::Active,
        }
    }
}

fn release_of(
    root: &Path,
    manifest: &Manifest,
    vcs: Option<&dyn Vcs>,
    forge: Option<&dyn Forge>,
    version: &str,
) -> Release {
    if is_released(root, manifest, vcs, version) {
        return Release::Released;
    }
    if manifest.release.tag.is_some() {
        return Release::Open;
    }
    let (Some(forge), Some(head)) = (forge, integration_branch(&manifest.branches, Some(version)))
    else {
        return Release::Open;
    };
    let merged = forge
        .default_branch()
        .and_then(|base| forge.merged_from(&head, &base));
    match merged {
        Ok(Some(_)) => Release::Released,
        Ok(None) => Release::Open,
        Err(error) => Release::Unreadable(format!(
            "the release of {version} could not be read from the forge: {error}"
        )),
    }
}

/// The refusal of a start of `version`, whose state answers `answers`: the one check every start
/// makes (0.6.5 design D36), asking `may_start_work` and never which state it is (D28). `None` when
/// work may start.
pub fn start_refusal(answers: StateAnswers, version: &ReleaseVersion) -> Option<String> {
    // A state zaf cannot read starts nothing too, but it is not archived: only a final one is
    // refused with this line.
    (!answers.may_start_work && answers.is_final)
        .then(|| format!("version {version} is archived: no work starts on it"))
}

/// [`start_refusal`] for the state `versions` holds for `version`.
pub fn refuse_start(versions: &Versions, version: &ReleaseVersion) -> Option<String> {
    start_refusal(versions.state(version).answers(), version)
}

/// The file in the state folder that keeps the version selected last.
const SELECTED_FILE: &str = "current-version";

/// The current version among `versions`, from the selection kept in `state_dir`.
///
/// The version selected last while it is still active; otherwise (none selected, or the selected
/// one archived or gone) the lowest active one; none when no version is active.
pub fn current_version(state_dir: &Path, versions: &[VersionView]) -> Option<ReleaseVersion> {
    let active = active_versions(versions);
    let selected = std::fs::read_to_string(state_dir.join(SELECTED_FILE)).unwrap_or_default();
    let selected = selected.trim();
    active
        .iter()
        .find(|version| version.as_str() == selected)
        .or_else(|| active.first())
        .cloned()
}

/// The active versions among `versions`, lowest first: what the select lists.
pub fn active_versions(versions: &[VersionView]) -> Vec<ReleaseVersion> {
    let mut active: Vec<ReleaseVersion> = versions
        .iter()
        .filter(|view| view.state == VersionState::Active)
        .map(|view| view.version.clone())
        .collect();
    active.sort_by_key(|version| version_order(version.as_str()));
    active
}

/// A version's order: its dotted parts, numbers by value and words after them.
pub fn version_order(version: &str) -> Vec<(u64, String)> {
    version
        .split(['.', '-', '+'])
        .map(|part| {
            part.parse::<u64>()
                .map_or_else(|_| (u64::MAX, part.to_owned()), |n| (n, String::new()))
        })
        .collect()
}

/// Keeps `version` in `state_dir` as the one selected last.
///
/// # Errors
///
/// The file could not be written.
pub fn select_current(state_dir: &Path, version: &ReleaseVersion) -> io::Result<()> {
    std::fs::create_dir_all(state_dir)?;
    std::fs::write(state_dir.join(SELECTED_FILE), format!("{version}\n"))
}
