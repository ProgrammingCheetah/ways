//! Giving a release its number (D20, D36): the facts are gathered here, [`check_number`] decides,
//! and only the release's `release.toml` is written, so every epic's signature holds (D5).

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

use crate::app::epic::{SignGuard, instance_above};
use crate::app::release::{ReleaseFolder, tag_versions};
use crate::app::schedule::gather::integration_branch_of;
use crate::app::spawn::runs;
use crate::composition::Composition;
use crate::domain::{
    NumberFacts, NumberRefusal, Release, ReleaseNumber, all_signed, check_number, next_number,
};
use crate::manifest::Manifest;
use crate::ports::{Board, Forge};

use super::{Releases, ResolveError, read_release_file, write_release_file};

#[cfg(test)]
mod tests;

/// Why a release is not given a number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GiveError {
    /// The number is refused.
    Refused(NumberRefusal),
    /// No release has this name.
    NoSuchRelease(String),
    /// The command runs inside this instance, and giving a number is the Engineer's.
    InsideInstance(String),
    /// The releases cannot be read or written.
    Io(String),
}

/// Gives the release `name` names the number `typed`, or the next number when none is typed,
/// unless an instance runs above this process.
///
/// What cannot be read refuses: the board, the tags and whether the number's integration branch
/// is on the remote. The numbers are read, checked and written under [`NUMBER_LOCK`], so two
/// givings at once never give one number twice: the second waits, then reads the first's.
pub fn give_number(
    composition: &Composition,
    name: &str,
    typed: Option<&str>,
    guard: &SignGuard,
) -> Result<Release, GiveError> {
    let runs = runs::read_all(guard.state_dir).map_err(|error| GiveError::Io(error.to_string()))?;
    if let Some(instance) = instance_above(guard.ancestors, &runs, guard.alive) {
        return Err(GiveError::InsideInstance(instance));
    }
    let _held = number_lock(&composition.state_dir()).map_err(|error| {
        GiveError::Io(format!("the lock {NUMBER_LOCK} cannot be taken: {error}"))
    })?;
    let root = composition.root();
    let manifest = composition.manifest();
    let board = composition
        .board()
        .map_err(|error| GiveError::Io(format!("the board cannot be read: {error}")))?;
    let forge = composition
        .forge()
        .map_err(|error| GiveError::Io(format!("the remote cannot be read: {error}")))?;
    let vcs = composition.vcs();
    // A list of tags that cannot be read would pass a number already tagged.
    if manifest.release.tag.is_some() {
        vcs.as_ref()
            .map_err(ToString::to_string)
            .and_then(|vcs| vcs.tags(root).map_err(|error| error.to_string()))
            .map_err(|error| GiveError::Io(format!("the tags cannot be read: {error}")))?;
    }
    let vcs = vcs.ok();
    let releases = Releases::read(
        root,
        manifest,
        &composition.state_dir(),
        vcs.as_deref(),
        Some(forge.as_ref()),
    );
    let tagged = tag_versions(root, manifest, vcs.as_deref())
        .iter()
        .filter_map(|tag| ReleaseNumber::parse(tag))
        .collect();
    let project = Project {
        root,
        manifest,
        board: board.as_ref(),
        forge: forge.as_ref(),
    };
    give(&project, &releases, tagged, name, typed)
}

/// The lock giving a number holds from its read of the numbers to its write, in the state folder.
pub const NUMBER_LOCK: &str = "release-number.lock";

/// Takes [`NUMBER_LOCK`] in `state_dir`, waiting while another holds it; it is let go when the
/// file handed back drops.
fn number_lock(state_dir: &Path) -> io::Result<File> {
    fs::create_dir_all(state_dir)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(state_dir.join(NUMBER_LOCK))?;
    lock.lock()?;
    Ok(lock)
}

/// What giving a number reads and writes.
struct Project<'a> {
    root: &'a Path,
    manifest: &'a Manifest,
    board: &'a dyn Board,
    forge: &'a dyn Forge,
}

/// The steps of [`give_number`], once the releases and the tagged numbers are read.
fn give(
    project: &Project,
    releases: &Releases,
    tagged: Vec<ReleaseNumber>,
    name: &str,
    typed: Option<&str>,
) -> Result<Release, GiveError> {
    let mut release = releases
        .resolve(name)
        .map_err(|error| match error {
            ResolveError::NoSuchRelease(name) => GiveError::NoSuchRelease(name),
            ResolveError::Unreadable(why) => GiveError::Io(why),
        })?
        .clone();
    let epics = project
        .board
        .epics()
        .map_err(|error| GiveError::Io(format!("the epics cannot be read: {error}")))?;
    let given = releases.numbers_given();
    let typed = match typed {
        Some(typed) => typed.to_owned(),
        None => next_number(&given).as_str().to_owned(),
    };
    let mut taken = tagged;
    // Text that is no number names no branch; the rule refuses it.
    if let Some(number) = ReleaseNumber::parse(&typed)
        && on_remote(project, &number)?
    {
        taken.push(number);
    }
    let facts = NumberFacts {
        given,
        taken,
        selected: all_signed(&epics, release.key.as_str()),
    };
    let number = check_number(&typed, &release, &facts).map_err(GiveError::Refused)?;

    let folder = ReleaseFolder::of(project.root, project.manifest, release.key.as_str());
    let mut file = read_release_file(folder.path())
        .map_err(GiveError::Io)?
        .unwrap_or_default();
    file.number = Some(number.clone());
    write_release_file(folder.path(), &file).map_err(|error| {
        GiveError::Io(format!(
            "the release file of {} cannot be written: {error}",
            release.key
        ))
    })?;
    release.number = Some(number);
    Ok(release)
}

/// Whether the integration branch of `number` is on the remote.
fn on_remote(project: &Project, number: &ReleaseNumber) -> Result<bool, GiveError> {
    let branch = integration_branch_of(&project.manifest.branches, number).ok_or_else(|| {
        GiveError::Io(format!(
            "[branches] integration names no branch for {}",
            number.as_str()
        ))
    })?;
    let checks = project.forge.branch_checks(&branch).map_err(|error| {
        GiveError::Io(format!(
            "whether {branch} is on the remote cannot be read: {error}"
        ))
    })?;
    Ok(checks.head.is_some())
}
