//! Every release of a project (D3, D4, D8a, D18): one per release folder, then one per tagged
//! version no folder holds.

use std::path::Path;
use std::time::SystemTime;

use crate::app::release::released::time::{Seen, seen};
use crate::app::release::{ReleaseFolder, release_tag, release_versions, signed_at, tag_versions};
use crate::app::versions::Versions;
use crate::domain::{
    ArchivedBy, Label, Release, ReleaseId, ReleaseNumber, ReleaseOrder, ReleaseVersion,
    VersionState, ordered,
};
use crate::manifest::Manifest;
use crate::ports::{Forge, Vcs};

use super::read_release_file;

#[cfg(test)]
mod tests;

/// A project's releases, as read once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Releases {
    all: Vec<Release>,
    numbers: Vec<ReleaseNumber>,
}

impl Releases {
    /// Reads the releases of the project at `root`.
    ///
    /// Each release folder is one release, with what its `release.toml` gives; a file that does
    /// not read makes its release unknown (D4). A tagged version that is neither a folder's key
    /// nor a number one holds is one more (D8a). Each state is the one [`Versions`] reads; in a
    /// project that names no tag, a release `state_dir` keeps as seen released is released too.
    ///
    /// A released one is dated (D12, D13): by the committer time of its tag, or, in a project
    /// that names no tag, by the time `state_dir` keeps. A time that cannot be read is none.
    ///
    /// A release with an ID was made at the ID's time. One numbered before labels and not out
    /// was made at the earliest signature among its papers; with none, at the oldest file time
    /// among them; with no paper it has no such time (D14).
    pub fn read(
        root: &Path,
        manifest: &Manifest,
        state_dir: &Path,
        vcs: Option<&dyn Vcs>,
        forge: Option<&dyn Forge>,
    ) -> Self {
        let versions = Versions::read(root, manifest, vcs, forge);
        let state_of = |key: &ReleaseVersion| {
            if manifest.release.tag.is_none() && seen(state_dir, key) != Seen::No {
                VersionState::Archived(ArchivedBy::Release)
            } else {
                versions.state(key)
            }
        };
        let released_at = |key: &ReleaseVersion, state: &VersionState| -> Option<SystemTime> {
            if *state != VersionState::Archived(ArchivedBy::Release) {
                return None;
            }
            if manifest.release.tag.is_none() {
                return match seen(state_dir, key) {
                    Seen::At(at) => Some(at),
                    Seen::No | Seen::TimeUnknown => None,
                };
            }
            let tag = release_tag(root, manifest, key.as_str())?;
            vcs?.tag_time(root, &tag).ok().flatten()
        };
        let mut all = Vec::new();
        let mut numbers = Vec::new();
        // An ID starts with a digit, so these are the folders of both kinds (D3).
        for name in release_versions(root, manifest) {
            let id = ReleaseId::parse(&name);
            let key = ReleaseVersion::from(name.as_str());
            let own = ReleaseNumber::parse(&name);
            let folder = ReleaseFolder::of(root, manifest, &name);
            let (file, state) = match read_release_file(folder.path()) {
                Ok(file) => (file.unwrap_or_default(), state_of(&key)),
                Err(why) => (Default::default(), VersionState::Unknown(why)),
            };
            numbers.extend(own.clone());
            numbers.extend(file.number.clone());
            let mut release = Release {
                made: id.as_ref().map(ReleaseId::made),
                id,
                label: file.label,
                number: file.number.or(own),
                released_at: released_at(&key, &state),
                state,
                key,
            };
            if release.id.is_none() && !release.is_out() {
                release.made = made_by_papers(&folder);
            }
            all.push(release);
        }
        held_twice(&mut all);
        for name in tag_versions(root, manifest, vcs) {
            let number = ReleaseNumber::parse(&name);
            numbers.extend(number.clone());
            let held = all.iter().any(|release: &Release| {
                release.key.as_str() == name || (number.is_some() && release.number == number)
            });
            if held {
                continue;
            }
            let key = ReleaseVersion::from(name.as_str());
            let state = state_of(&key);
            all.push(Release {
                released_at: released_at(&key, &state),
                state,
                key,
                id: None,
                label: None,
                number,
                made: None,
            });
        }
        numbers.sort();
        numbers.dedup();
        let all = ordered(all, ReleaseOrder::ReleaseDate);
        Self { all, numbers }
    }

    /// Every release, in the one order (D10).
    pub fn all(&self) -> &[Release] {
        &self.all
    }

    /// Every number given, out or not, lowest first: the folders', the files' and the tags'. A
    /// converted release's `was` is none of them (D40).
    pub fn numbers_given(&self) -> Vec<ReleaseNumber> {
        self.numbers.clone()
    }

    /// Every label in use.
    pub fn labels(&self) -> Vec<Label> {
        self.all
            .iter()
            .filter_map(|release| release.label.clone())
            .collect()
    }
}

/// Makes each release whose number another one also holds unknown, naming them, so neither
/// starts: two builds would share one integration branch and one tag. Giving a number takes a
/// lock (`give_number`); a number held twice was written past it, by hand or by an older zaf.
fn held_twice(all: &mut [Release]) {
    let twice: Vec<(usize, String)> = all
        .iter()
        .enumerate()
        .filter_map(|(at, release)| {
            let number = release.number.as_ref()?;
            let others: Vec<&str> = all
                .iter()
                .enumerate()
                .filter(|(other_at, other)| {
                    *other_at != at && other.number.as_ref() == Some(number)
                })
                .map(|(_, other)| other.key.as_str())
                .collect();
            (!others.is_empty()).then(|| {
                let why = format!(
                    "its number {} is also given to {}, so neither builds until one release.toml \
                     is mended",
                    number.as_str(),
                    others.join(" and ")
                );
                (at, why)
            })
        })
        .collect();
    for (at, why) in twice {
        all[at].state = VersionState::Unknown(why);
    }
}

/// When the release of `folder` was made, as its papers tell it: the earliest signature, else
/// the oldest file time, else none.
fn made_by_papers(folder: &ReleaseFolder) -> Option<SystemTime> {
    let papers: Vec<_> = [
        Some(folder.understanding_document()),
        folder.objectives_document(),
        Some(folder.design_document()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let signed = papers.iter().filter_map(|path| signed_at(path)).min();
    signed.or_else(|| {
        papers
            .iter()
            .filter_map(|path| path.metadata().and_then(|meta| meta.modified()).ok())
            .min()
    })
}
