//! Whether a release's signed papers are on its integration branch (0.6.5 design D5). The papers
//! are read from the folder of the release's key, and the branch is named by its number (0.6.6
//! design, D25): a release with no number has no branch, so it is skipped.
//!
//! [`papers_placed`] compares the signed papers of a release folder with the same files at the
//! branch, reading the branch through the version-control port. [`planning_waits`] asks it for each
//! version the tick may plan and says why planning waits; the tick only reads its answer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::app::build;
use crate::app::release::{ReleaseFolder, document_signed};
use crate::app::releases::read_release_file;
use crate::app::schedule::gather::integration_branch_of;
use crate::composition::Composition;
use crate::domain::{ReleaseNumber, ReleaseVersion};
use crate::manifest::Manifest;
use crate::ports::{PortError, Vcs};

/// What the integration branch holds of a version's signed papers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PapersPlaced {
    /// The branch holds each signed paper as the release folder has it.
    Yes,
    /// The branch does not hold them all as signed.
    No {
        /// The papers the branch lacks.
        missing: Vec<String>,
        /// The papers the branch holds with other content.
        differ: Vec<String>,
    },
    /// The papers are not kept in the repository (the release folder is outside it), so there is
    /// nothing to compare.
    NotKeptThere,
}

/// The signed papers of `folder`: the understanding, the objectives and the design, each only
/// when the folder holds it and it reads as signed.
fn signed_papers(folder: &ReleaseFolder) -> Vec<PathBuf> {
    [
        Some(folder.understanding_document()),
        folder.objectives_document(),
        Some(folder.design_document()),
    ]
    .into_iter()
    .flatten()
    .filter(|path| path.is_file() && document_signed(folder, path))
    .collect()
}

/// Compares the signed papers in `folder` with the same files at `branch` of the repository at
/// `root`.
///
/// # Errors
///
/// A [`PortError`] when the version control cannot read a file at the branch. A branch the
/// repository does not hold is no error: it holds none of the papers, so each is missing.
pub fn papers_placed(
    root: &Path,
    folder: &ReleaseFolder,
    branch: &str,
    vcs: &dyn Vcs,
) -> Result<PapersPlaced, PortError> {
    if folder.path().strip_prefix(root).is_err() {
        return Ok(PapersPlaced::NotKeptThere);
    }
    let mut missing = Vec::new();
    let mut differ = Vec::new();
    for paper in signed_papers(folder) {
        let Ok(relative) = paper.strip_prefix(root) else {
            continue;
        };
        let name = relative.to_string_lossy().replace('\\', "/");
        let Ok(local) = std::fs::read(&paper) else {
            continue;
        };
        match vcs.file_at(root, branch, &name)? {
            None => missing.push(name),
            Some(held) if held != local => differ.push(name),
            Some(_) => {}
        }
    }
    if missing.is_empty() && differ.is_empty() {
        Ok(PapersPlaced::Yes)
    } else {
        Ok(PapersPlaced::No { missing, differ })
    }
}

/// The number of the release stored under `key`: the one its folder's `release.toml` gives, else
/// the key itself when it is a number (a release numbered before labels); none until it is given.
/// A file that does not read is an error naming it (D4).
pub(crate) fn number_of(
    folder: &ReleaseFolder,
    key: &ReleaseVersion,
) -> Result<Option<ReleaseNumber>, String> {
    let given = read_release_file(folder.path())?.and_then(|file| file.number);
    Ok(given.or_else(|| ReleaseNumber::parse(key.as_str())))
}

/// The versions among `versions` whose planning waits for their papers, each with the reason in
/// words. A project with `[isolated]` puts no papers on its branch, so none waits there; the old
/// `[isolation]` section does not turn the check off. A release with no number, with no
/// integration branch to name, or whose papers are not kept in the repository, waits for nothing.
/// A release whose `release.toml` or branch cannot be read waits, and says so.
pub fn planning_waits(
    root: &Path,
    manifest: &Manifest,
    vcs: &dyn Vcs,
    versions: &[ReleaseVersion],
) -> BTreeMap<ReleaseVersion, String> {
    let mut waits = BTreeMap::new();
    if manifest.isolated.is_some() {
        return waits;
    }
    for version in versions {
        let folder = ReleaseFolder::of(root, manifest, version.as_str());
        let number = match number_of(&folder, version) {
            Ok(Some(number)) => number,
            Ok(None) => continue,
            Err(why) => {
                waits.insert(version.clone(), why);
                continue;
            }
        };
        let Some(branch) = integration_branch_of(&manifest.branches, &number) else {
            continue;
        };
        let reason = match papers_placed(root, &folder, branch.as_str(), vcs) {
            Ok(PapersPlaced::Yes | PapersPlaced::NotKeptThere) => continue,
            Ok(PapersPlaced::No { missing, differ }) => reason(branch.as_str(), &missing, &differ),
            Err(error) => format!("the signed papers cannot be read at {branch}: {error}"),
        };
        waits.insert(version.clone(), reason);
    }
    waits
}

/// Puts the branch and the signed papers in place for each numbered release of `versions` whose
/// papers
/// [`papers_placed`] says are not on the integration branch (0.6.5 design D5): the start's own
/// placing ([`build::start`], whose actions leave a branch that holds them as they stand alone), so
/// a start that died half-way, another version's scheduler and papers signed again during a build
/// are all met at the next tick. A project with `[isolated]` keeps no papers on its branch and is
/// left alone. Each version that could not be put in place is a line naming why, for the tick to
/// say; planning still waits for it ([`planning_waits`]), which also says why a `release.toml`
/// does not read. The start takes the release's key and reads its number itself.
pub fn place_missing(composition: &Composition, versions: &[ReleaseVersion]) -> Vec<String> {
    let manifest = composition.manifest();
    let mut failed = Vec::new();
    if manifest.isolated.is_some() {
        return failed;
    }
    let Ok(vcs) = composition.vcs() else {
        return failed;
    };
    for version in versions {
        let folder = ReleaseFolder::of(composition.root(), manifest, version.as_str());
        let Ok(Some(number)) = number_of(&folder, version) else {
            continue;
        };
        let Some(branch) = integration_branch_of(&manifest.branches, &number) else {
            continue;
        };
        let placed = papers_placed(composition.root(), &folder, branch.as_str(), vcs.as_ref());
        if matches!(placed, Ok(PapersPlaced::Yes | PapersPlaced::NotKeptThere)) {
            continue;
        }
        if let Err(error) = build::start(composition, version.as_str()) {
            failed.push(format!(
                "the papers of {version} could not be put on {branch}: {}",
                error.sentence(version.as_str())
            ));
        }
    }
    failed
}

#[cfg(test)]
mod tests;

/// Why planning waits: the papers the branch lacks and the ones it holds changed.
fn reason(branch: &str, missing: &[String], differ: &[String]) -> String {
    let mut parts = Vec::new();
    if !missing.is_empty() {
        parts.push(format!("missing: {}", missing.join(", ")));
    }
    if !differ.is_empty() {
        parts.push(format!("differ: {}", differ.join(", ")));
    }
    format!(
        "the signed papers are not on {branch} ({}); planning waits for them",
        parts.join("; ")
    )
}
