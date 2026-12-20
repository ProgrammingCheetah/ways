//! The release `zaf spawn`, the scheduler, `zaf status` and the Bookkeeper's verbs are given: a
//! number, an ID or a label, read here at the command line's edge and resolved by the one finder of
//! releases (0.6.6 design, D8, D25, D27). The epics and papers are read by its key; the build, its
//! branches, lock and `ZAF_VERSION` are named by its number.

use super::exit::{BACKEND, REFUSED};
use crate::app::releases::{ResolveError, releases_of};
use crate::composition::Composition;
use crate::domain::{Release, ReleaseVersion};

/// A release as a build names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BuildRelease {
    /// What its epics and papers are read by.
    pub key: ReleaseVersion,
    /// What its build is named by. One numbered before labels has its key here.
    pub number: String,
}

/// Why a name gives no build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NameError {
    /// No release is found.
    Resolve(ResolveError),
    /// The release, as shown, has no number yet (D22).
    NoNumber(String),
}

/// The release `name` names in `composition`'s project. No forge is asked: a name needs none.
pub(super) fn find(composition: &Composition, name: &str) -> Result<Release, ResolveError> {
    releases_of(composition).resolve(name).cloned()
}

/// The build of the release `name` names.
pub(super) fn build(composition: &Composition, name: &str) -> Result<BuildRelease, NameError> {
    let release = find(composition, name).map_err(NameError::Resolve)?;
    let number = match (&release.number, &release.id) {
        (Some(number), _) => number.as_str().to_owned(),
        (None, None) => release.key.to_string(),
        (None, Some(_)) => return Err(NameError::NoNumber(release.shown())),
    };
    Ok(BuildRelease {
        key: release.key,
        number,
    })
}

impl NameError {
    /// Why the name gives no build, in one sentence.
    pub(super) fn sentence(&self) -> String {
        match self {
            Self::Resolve(ResolveError::NoSuchRelease(name)) => {
                format!("no release is called {name}")
            }
            Self::Resolve(ResolveError::Unreadable(why)) => {
                format!("the releases cannot be read: {why}")
            }
            Self::NoNumber(shown) => {
                format!("{shown} has no number yet: give it one in Waiting on You")
            }
        }
    }

    /// Whether the releases could not be read, a backend's failure; every other is a refusal.
    pub(super) const fn is_unreadable(&self) -> bool {
        matches!(self, Self::Resolve(ResolveError::Unreadable(_)))
    }
}

/// Says why `path` got no release, and gives its exit: 2 for releases that cannot be read, else 1.
pub(super) fn fail(path: &str, error: &NameError) -> u8 {
    crate::eprintln_zaf!("zaf {path}: {}", error.sentence());
    if error.is_unreadable() {
        BACKEND
    } else {
        REFUSED
    }
}
