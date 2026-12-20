//! Finding a release by any of its names (D8): the one place a name from outside becomes a
//! release.

use super::Releases;
use crate::composition::Composition;
use crate::domain::{Release, ReleaseVersion, VersionState};

#[cfg(test)]
mod tests;

/// Why a name finds no release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    /// No release has this name.
    NoSuchRelease(String),
    /// The releases cannot be read.
    Unreadable(String),
}

impl Releases {
    /// The release `name` names: first by its key, then by its number, then by its label,
    /// trimmed, in NFC and ignoring case.
    ///
    /// A number a `release.toml` gives comes before a tagged version no file holds: reading the
    /// releases makes no second release for a tag whose number one holds (D8a).
    pub fn resolve(&self, name: &str) -> Result<&Release, ResolveError> {
        let by_key = self.all().iter().find(|one| one.key.as_str() == name);
        let by_number = || {
            self.all()
                .iter()
                .find(|one| one.number.as_ref().is_some_and(|n| n.as_str() == name))
        };
        // The typed name is matched as it is, not judged as a label: a stored label D6 would
        // refuse is still named by its text.
        let by_label = || {
            self.all()
                .iter()
                .find(|one| one.label.as_ref().is_some_and(|label| label.is_named(name)))
        };
        let found = by_key
            .or_else(by_number)
            .or_else(by_label)
            .ok_or_else(|| ResolveError::NoSuchRelease(name.to_owned()))?;
        match &found.state {
            VersionState::Unknown(why) => Err(ResolveError::Unreadable(why.clone())),
            _ => Ok(found),
        }
    }

    /// The key the epics of the release `name` names carry (D25). A name that resolves to no
    /// release stands as its own key: one with no folder and no tag yet is known by that text
    /// alone.
    #[must_use]
    pub fn key_of(&self, name: &str) -> ReleaseVersion {
        self.resolve(name).map_or_else(
            |_| ReleaseVersion::from(name),
            |release| release.key.clone(),
        )
    }
}

/// The releases of `composition`'s project, read now.
#[must_use]
pub fn releases_of(composition: &Composition) -> Releases {
    Releases::read(
        composition.root(),
        composition.manifest(),
        &composition.state_dir(),
        composition.vcs().ok().as_deref(),
        None,
    )
}

/// [`Releases::key_of`] over [`releases_of`].
#[must_use]
pub fn release_key(composition: &Composition, name: &str) -> ReleaseVersion {
    releases_of(composition).key_of(name)
}
