//! A version built, and its release pull request (design 0.5.2, M17 and M27): the two reads the
//! scheduler's loop asks of its host after a tick ([`crate::app::schedule::scheduler::Host`]).
//!
//! Built is worked out on every read from the board's epics and stored nowhere: the epics whose
//! `Release:` line is the version are all done, and there is at least one. The pull request is
//! opened by the pack action `release-open`, run through the one action runner
//! ([`build::open_release`]) with `ZAF_VERSION` and `ZAF_BASE` set; in isolated mode that one
//! step delivers the integration branch in its place (0.6.1 D7).

use std::path::Path;

use semver::Version;

use crate::app::build;
use crate::app::deliver;
use crate::app::schedule::scheduler::Opened;
use crate::composition::Composition;
use crate::domain::{Epic, EpicStage, of_version};

/// Whether every epic of `version` is done, and at least one epic is of it. An epic is done by
/// [`Epic::finished_done`] (through its stage, which also asks it signed, planned and challenged):
/// no task open and at least one done, so an epic whose every task was dropped keeps the version
/// unbuilt.
pub fn is_built(epics: &[Epic], version: &str) -> bool {
    of_version(epics, version).next().is_some()
        && of_version(epics, version).all(|epic| epic.stage() == EpicStage::Done)
}

/// Whether `version` is built on the board of `composition` as it stands now; a board that cannot
/// be read says it is not.
pub fn version_built(composition: &Composition, version: &str) -> bool {
    composition
        .board()
        .ok()
        .and_then(|board| board.epics().ok())
        .is_some_and(|epics| is_built(&epics, version))
}

/// Whether a refused delivery of `version` has its question open on the board of `composition`
/// (0.6.3 D48); a board that cannot be read says none does.
pub fn delivery_waits(composition: &Composition, version: &str) -> bool {
    composition
        .board()
        .is_ok_and(|board| deliver::waits(board.as_ref(), version))
}

/// Whether the Bookkeeper is on in the project of `composition` (`[bookkeeper] enabled`), so the
/// end screen names its report (design 0.6.2, D20): the value [`Composition::bookkeeper_on`]
/// hands out, the one every view reads.
pub const fn bookkeeper_on(composition: &Composition) -> bool {
    composition.bookkeeper_on()
}

/// Releases `version` through the one [`build::open_release`], with the zaf home `home` when given:
/// the release pull request, or in isolated mode the branch delivered. A refusal or a failure is
/// its sentence.
pub fn open_release(
    composition: &Composition,
    version: &str,
    home: Option<&Path>,
) -> Result<Opened, String> {
    let built = Version::parse(version)
        .map_err(|error| format!("`{version}` is not a version: {error}"))?;
    let released = match home {
        Some(home) => {
            let home = std::path::absolute(home).map_err(|error| error.to_string())?;
            build::open_release_with_home(composition, version, &home)
        }
        None => build::open_release(composition, version),
    }
    .map_err(|error| error.to_string())?;
    Ok(Opened {
        version: built,
        released,
    })
}

#[cfg(test)]
mod tests;
