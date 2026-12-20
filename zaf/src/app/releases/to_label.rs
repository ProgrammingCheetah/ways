//! Turning a release numbered before labels into a label (0.6.6 design, D39, M9): what may not
//! be turned, then each step of the conversion, done once, so a run stopped halfway is finished
//! by the next.

use std::io::{self, Read as _};
use std::path::Path;
use std::time::SystemTime;

use crate::app::epic::{EpicError, SignGuard, instance_above, replace_epic};
use crate::app::release::{ReleaseFolder, versions_file};
use crate::app::schedule::gather::integration_branch_of;
use crate::app::spawn::runs;
use crate::app::versions::archive::rename_entry;
use crate::app::versions::{is_kept_as_current, make_current};
use crate::composition::Composition;
use crate::domain::{
    ArchivedBy, Label, NewEpic, RELEASE_PREFIX, Release, ReleaseId, ReleaseNumber, ReleaseVersion,
    VersionState, all_signed, mint_id, of_version,
};
use crate::manifest::Manifest;
use crate::ports::{Board, BranchName, Forge};

use super::rename::may_take;
use super::{ReleaseFile, Releases, read_release_file, write_release_file};

#[cfg(test)]
mod tests;

/// The release numbered before labels `number`, when its key may still change; else one
/// sentence saying why not.
///
/// Refused: no release numbered before labels has the number; it is out, archived or Selected,
/// or its state cannot be read; one of its open epics is signed; its integration branch is on
/// the remote. What cannot be read refuses too.
///
/// Interface: `release.to-label-check`:
/// `pub fn check_to_label(composition: &Composition, number: &ReleaseNumber) -> Result<Release, String>`.
pub fn check_to_label(
    composition: &Composition,
    number: &ReleaseNumber,
) -> Result<Release, String> {
    let manifest = composition.manifest();
    let vcs = composition.vcs().ok();
    let forge = composition
        .forge()
        .map_err(|error| format!("the remote cannot be read: {error}"))?;
    let board = composition
        .board()
        .map_err(|error| format!("the board cannot be read: {error}"))?;
    let releases = Releases::read(
        composition.root(),
        manifest,
        &composition.state_dir(),
        vcs.as_deref(),
        Some(forge.as_ref()),
    );
    let branch = integration_branch_of(&manifest.branches, number).ok_or_else(|| {
        format!(
            "[branches] integration names no branch for {}",
            number.as_str()
        )
    })?;
    check(
        releases.all(),
        number,
        board.as_ref(),
        forge.as_ref(),
        &branch,
    )
}

/// [`check_to_label`], once the releases are read and the branch is named.
fn check(
    releases: &[Release],
    number: &ReleaseNumber,
    board: &dyn Board,
    forge: &dyn Forge,
    branch: &BranchName,
) -> Result<Release, String> {
    let name = number.as_str();
    // A release made with an ID is not numbered before labels, whatever number it was given.
    let release = releases
        .iter()
        .find(|release| release.id.is_none() && release.key.as_str() == name)
        .ok_or_else(|| format!("no release numbered before labels is {name}"))?;
    match &release.state {
        VersionState::Archived(ArchivedBy::Release) => return Err(format!("{name} is out")),
        _ if release.released_at.is_some() => return Err(format!("{name} is out")),
        VersionState::Archived(ArchivedBy::Engineer { .. }) => {
            return Err(format!("{name} is archived"));
        }
        VersionState::Unknown(why) => {
            return Err(format!("the state of {name} cannot be read: {why}"));
        }
        VersionState::Active => {}
    }
    let epics = board
        .epics()
        .map_err(|error| format!("the epics of {name} cannot be read: {error}"))?;
    if all_signed(&epics, name) {
        return Err(format!("{name} is Selected: all its epics are signed"));
    }
    if let Some(epic) = epics
        .iter()
        .find(|epic| epic.release() == Some(name) && epic.signed())
    {
        return Err(format!("{name} has a signed epic, {}", epic.id));
    }
    let on_remote = forge
        .branch_checks(branch)
        .map_err(|error| format!("whether {branch} is on the remote cannot be read: {error}"))?
        .head
        .is_some();
    if on_remote {
        return Err(format!("the integration branch {branch} is on the remote"));
    }
    Ok(release.clone())
}

/// What to convert, and what it becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToLabel {
    /// The number the release goes by now.
    pub number: ReleaseNumber,
    /// The label it takes.
    pub label: Label,
    /// When it was made: the time its ID is minted at.
    pub made: SystemTime,
}

/// Why a release is not turned into a label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToLabelError {
    /// The release may not be converted.
    Refused(String),
    /// The board cannot be read or written.
    Board(String),
    /// The release's folder or state cannot be read or written.
    Io(String),
}

/// Turns the release `request` names into its label, under a new ID, which is returned, unless
/// an instance runs above this process.
///
/// [`check_to_label`] refuses first. A run after one that stopped with the folder already moved
/// finishes what is left under the ID that run minted.
///
/// Interface: `release.to-label`:
/// `pub fn to_label(composition: &Composition, request: &ToLabel, guard: &SignGuard) -> Result<ReleaseVersion, ToLabelError>`.
pub fn to_label(
    composition: &Composition,
    request: &ToLabel,
    guard: &SignGuard,
) -> Result<ReleaseVersion, ToLabelError> {
    let runs =
        runs::read_all(guard.state_dir).map_err(|error| ToLabelError::Io(error.to_string()))?;
    if let Some(instance) = instance_above(guard.ancestors, &runs, guard.alive) {
        return Err(ToLabelError::Refused(format!(
            "{instance} runs above this process; only the Engineer turns a release into a label"
        )));
    }
    let board = composition
        .board()
        .map_err(|error| ToLabelError::Board(error.to_string()))?;
    let vcs = composition.vcs().ok();
    let forge = composition.forge().ok();
    let state_dir = composition.state_dir();
    let releases = Releases::read(
        composition.root(),
        composition.manifest(),
        &state_dir,
        vcs.as_deref(),
        forge.as_deref(),
    );
    let project = Project {
        root: composition.root(),
        manifest: composition.manifest(),
        state_dir: &state_dir,
        board: board.as_ref(),
    };
    let mut random = [0; 10];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut random))
        .map_err(|error| ToLabelError::Io(format!("no random bytes for the ID: {error}")))?;
    convert(&project, releases.all(), request, random, || {
        check_to_label(composition, &request.number).map(drop)
    })
}

/// What the conversion reads and writes.
struct Project<'a> {
    root: &'a Path,
    manifest: &'a Manifest,
    state_dir: &'a Path,
    board: &'a dyn Board,
}

/// The steps of [`to_label`], once the releases are read. `check` is asked only while the folder
/// is still the number's: once moved, no release goes by the number to be checked.
fn convert(
    project: &Project,
    releases: &[Release],
    request: &ToLabel,
    random: [u8; 10],
    check: impl FnOnce() -> Result<(), String>,
) -> Result<ReleaseVersion, ToLabelError> {
    let id = match moved(project, releases, &request.number) {
        Some(id) => id,
        None => {
            check().map_err(ToLabelError::Refused)?;
            // Judged as a rename judges it: not New Release's, not another's (D35).
            let key = ReleaseVersion::from(request.number.as_str());
            may_take(releases, &key, &request.label)
                .map_err(|why| ToLabelError::Refused(why.to_string()))?;
            let taken: Vec<ReleaseId> = releases
                .iter()
                .filter_map(|release| release.id.clone())
                .collect();
            let id = mint_id(request.made, random, &taken);
            move_folder(project, request, &id).map_err(|error| {
                ToLabelError::Io(format!(
                    "the folder of {} cannot be moved: {error}",
                    request.number.as_str()
                ))
            })?;
            id
        }
    };
    let number = ReleaseVersion::from(request.number.as_str());
    let key = ReleaseVersion::from(id.as_str());

    let entries = versions_file(project.root, project.manifest);
    rename_entry(&entries, &number, &key).map_err(ToLabelError::Io)?;
    if is_kept_as_current(project.state_dir, &number) {
        make_current(project.state_dir, &key).map_err(|error| {
            ToLabelError::Io(format!("the current release cannot be kept: {error}"))
        })?;
    }
    rewrite_epics(project.board, &number, &key)?;
    Ok(key)
}

/// The ID an earlier run moved the folder of `number` to: the release with an ID whose
/// `release.toml` says it was `number`.
fn moved(project: &Project, releases: &[Release], number: &ReleaseNumber) -> Option<ReleaseId> {
    releases.iter().find_map(|release| {
        let id = release.id.as_ref()?;
        let folder = ReleaseFolder::of(project.root, project.manifest, id.as_str());
        // A file that does not read is not one this conversion wrote whole.
        let file = read_release_file(folder.path()).ok().flatten()?;
        (file.was.as_ref() == Some(number)).then(|| id.clone())
    })
}

/// Writes `release.toml` in the number's folder, then moves the folder to `id`. In that order a
/// folder named by an ID always says what it was, and a stop between the two leaves the release
/// as its number, which the next run converts.
fn move_folder(project: &Project, request: &ToLabel, id: &ReleaseId) -> io::Result<()> {
    let folder = |key: &str| ReleaseFolder::of(project.root, project.manifest, key);
    let from = folder(request.number.as_str());
    let to = folder(id.as_str());
    let file = ReleaseFile {
        label: Some(request.label.clone()),
        number: None,
        was: Some(request.number.clone()),
    };
    write_release_file(from.path(), &file)?;
    if let Some(parent) = to.path().parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(from.path(), to.path())
}

/// Rewrites the release line of each open epic of `number` to name `key`, leaving the rest of
/// its text as it was.
fn rewrite_epics(
    board: &dyn Board,
    number: &ReleaseVersion,
    key: &ReleaseVersion,
) -> Result<(), ToLabelError> {
    let epics = board
        .epics()
        .map_err(|error| ToLabelError::Board(error.to_string()))?;
    let line = format!("{RELEASE_PREFIX}{number}");
    for epic in of_version(&epics, number.as_str()) {
        let Some(rest) = epic.body.as_ref().strip_prefix(&line) else {
            continue;
        };
        let new = NewEpic {
            title: epic.title.clone(),
            body: format!("{RELEASE_PREFIX}{key}{rest}").into(),
        };
        replace_epic(board, epic.id, &new).map_err(|error| match error {
            EpicError::NotReplaceable { .. } => ToLabelError::Refused(error.to_string()),
            other => ToLabelError::Board(other.to_string()),
        })?;
    }
    Ok(())
}
