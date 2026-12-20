//! The name a `--version` gives: a number, an ID or a label, read here at the command line's
//! edge and resolved by the one finder of releases (0.6.6 design, D8, D27). What a verb passes
//! on is the release's key.

use super::exit::{BACKEND, REFUSED};
use crate::app::releases::{Releases, ResolveError};
use crate::composition::Composition;
use crate::domain::{Release, ReleaseVersion};

/// The finder over the releases of `composition`'s project, read when a name is asked for.
pub(super) fn finder(
    composition: &Composition,
) -> impl Fn(&str) -> Result<Release, ResolveError> + '_ {
    |name| {
        let vcs = composition.vcs().ok();
        Releases::read(
            composition.root(),
            composition.manifest(),
            &composition.state_dir(),
            vcs.as_deref(),
            None,
        )
        .resolve(name)
        .cloned()
    }
}

/// The key of the release `name` names, as `find` finds it.
pub(super) fn key_of(
    name: &str,
    find: impl FnOnce(&str) -> Result<Release, ResolveError>,
) -> Result<ReleaseVersion, ResolveError> {
    find(name).map(|release| release.key)
}

/// Says why `path` found no release, and gives its exit: 1 for a name no release has, 2 for
/// releases that cannot be read.
pub(super) fn fail(path: &str, error: &ResolveError) -> u8 {
    match error {
        ResolveError::NoSuchRelease(name) => {
            crate::eprintln_zaf!("zaf {path}: no release is called {name}");
            REFUSED
        }
        ResolveError::Unreadable(why) => {
            crate::eprintln_zaf!("zaf {path}: the releases cannot be read: {why}");
            BACKEND
        }
    }
}
