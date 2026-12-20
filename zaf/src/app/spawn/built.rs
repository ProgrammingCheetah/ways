//! A version built, and its release pull request (design 0.5.2, M17 and M27): the two reads the
//! scheduler's loop asks of its host after a tick ([`crate::app::schedule::scheduler::Host`]).
//!
//! Built is worked out on every read from the board's epics and stored nowhere: the epics whose
//! `Release:` line is the version are all done, and there is at least one. The pull request is
//! opened by the pack action `release-open`, run through the one action runner
//! ([`build::open_release`]) with `ZAF_VERSION` and `ZAF_BASE` set; in isolated mode that one
//! step delivers the integration branch in its place (0.6.1 D7).
//!
//! The key names the papers and the number names the build (0.6.6 D25): the epics are read by the
//! release's key, and the pull request and tag are opened for its number.

use std::path::Path;

use crate::app::build::{self, BuildError};
use crate::app::deliver;
use crate::app::releases::Releases;
use crate::app::schedule::scheduler::Opened;
use crate::composition::Composition;
use crate::domain::{
    Epic, EpicStage, Release, ReleaseNumber, ReleaseVersion, all_signed, of_version, waits_to_ship,
};
use crate::ports::Forge;

/// Whether every epic of the release `key` is done, and at least one epic is of it. An epic is done
/// by [`Epic::finished_done`] (through its stage, which also asks it signed, planned and
/// challenged): no task open and at least one done, so an epic whose every task was dropped keeps
/// the release unbuilt.
pub fn is_built(epics: &[Epic], key: &ReleaseVersion) -> bool {
    of_version(epics, key.as_str()).next().is_some()
        && of_version(epics, key.as_str()).all(|epic| epic.stage() == EpicStage::Done)
}

/// Whether the release `key` is built on the board of `composition` as it stands now; a board that
/// cannot be read says it is not.
pub fn version_built(composition: &Composition, key: &ReleaseVersion) -> bool {
    composition
        .board()
        .ok()
        .and_then(|board| board.epics().ok())
        .is_some_and(|epics| is_built(&epics, key))
}

/// Whether a refused delivery of the release `key` has its question open on the board of
/// `composition` (0.6.3 D48); a board that cannot be read says none does.
pub fn delivery_waits(composition: &Composition, key: &ReleaseVersion) -> bool {
    composition
        .board()
        .is_ok_and(|board| deliver::waits(board.as_ref(), key.as_str()))
}

/// Whether the Bookkeeper is on in the project of `composition` (`[bookkeeper] enabled`), so the
/// end screen names its report (design 0.6.2, D20): the value [`Composition::bookkeeper_on`]
/// hands out, the one every view reads.
pub const fn bookkeeper_on(composition: &Composition) -> bool {
    composition.bookkeeper_on()
}

/// Refuses while the release `version` names, by its key or its number, waits for a lower-numbered
/// one to ship or be archived (D24), in the one sentence every end screen prints. A name no release
/// has waits for none. Epics the board does not give are a backend's failure.
pub fn ship_order(composition: &Composition, version: &str) -> Result<(), BuildError> {
    let root = composition.root();
    let manifest = composition.manifest();
    let state_dir = composition.state_dir();
    let vcs = composition.vcs().ok();
    let read = |forge: Option<&dyn Forge>| {
        Releases::read(root, manifest, &state_dir, vcs.as_deref(), forge)
    };
    let named = |releases: &Releases| {
        let all = releases.all();
        let by_key = all.iter().find(|one| one.key.as_str() == version);
        let by_number = || {
            all.iter()
                .find(|one| one.number.as_ref().is_some_and(|n| n.as_str() == version))
        };
        by_key.or_else(by_number).cloned()
    };
    let held = |releases: &Releases, selected: &dyn Fn(&ReleaseVersion) -> bool| {
        named(releases)
            .and_then(|one| waits_to_ship(&one, releases.all(), selected).map(Release::shown))
    };
    // Without the forge, and with every release taken as Selected, no fewer releases hold: a
    // release nothing can hold asks the forge and the board nothing.
    if held(&read(None), &|_| true).is_none() {
        return Ok(());
    }
    let forge = composition.forge().ok();
    let releases = read(forge.as_deref());
    let mut holder = held(&releases, &|_| true);
    // The board is read only when which releases are Selected decides it.
    if holder != held(&releases, &|_| false) {
        let epics = composition
            .board()
            .map_err(|error| error.to_string())
            .and_then(|board| board.epics().map_err(|error| error.to_string()))
            .map_err(|error| BuildError::Backend(format!("the epics cannot be read: {error}")))?;
        holder = held(&releases, &|key| all_signed(&epics, key.as_str()));
    }
    let Some(shown) = holder else {
        return Ok(());
    };
    let number = named(&releases)
        .and_then(|one| one.number)
        .map_or_else(|| version.to_owned(), |number| number.as_str().to_owned());
    Err(BuildError::Refused(format!(
        "{number} waits for {shown} to ship or be archived"
    )))
}

/// Releases the release numbered `number`, stored under `key`, through the one
/// [`build::open_release`], with the zaf home `home` when given: the release pull request, or in
/// isolated mode the branch delivered. Both names are handed on (0.6.6 D25): the build takes the
/// number, the papers the key; a release numbered before labels has its number for its key. A
/// refusal or a failure is its sentence, [`ship_order`]'s first among them.
pub fn open_release(
    composition: &Composition,
    key: &ReleaseVersion,
    number: &ReleaseNumber,
    home: Option<&Path>,
) -> Result<Opened, String> {
    ship_order(composition, number.as_str()).map_err(|error| error.to_string())?;
    let released = match home {
        Some(home) => {
            let home = std::path::absolute(home).map_err(|error| error.to_string())?;
            build::open_release_with_home(composition, key, number, &home)
        }
        None => build::open_release(composition, key, number),
    }
    .map_err(|error| error.to_string())?;
    Ok(Opened {
        version: number.version().clone(),
        released,
    })
}

#[cfg(test)]
mod tests;
