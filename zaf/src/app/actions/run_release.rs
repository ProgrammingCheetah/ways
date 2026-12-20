//! The release a run is for, and the four variables that name it (0.6.6 D26, I4): `ZAF_VERSION`,
//! `ZAF_RELEASE`, `ZAF_RELEASE_LABEL` and `ZAF_RELEASE_DIR`. Read once, where the run is made, and
//! passed down to the environment builders.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::run::{RELEASE_DIR_VAR, RELEASE_LABEL_VAR, RELEASE_VAR};
use super::slice_env::VERSION_VAR;
use crate::app::release::ReleaseFolder;
use crate::app::releases::{Releases, read_release_file};
use crate::manifest::{EnvRelease, Manifest};

/// The release an action or phase run is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRelease {
    /// What zaf stores it under.
    key: String,
    /// Its number; none until it is given.
    number: Option<String>,
    /// Its label, when it has one.
    label: Option<String>,
    /// Its key's folder.
    dir: PathBuf,
}

impl RunRelease {
    /// A release numbered before labels and with no `release.toml`: `version` is its key and its
    /// number, and `dir` its folder.
    pub fn bare(version: &str, dir: impl Into<PathBuf>) -> Self {
        Self {
            key: version.to_owned(),
            number: Some(version.to_owned()),
            label: None,
            dir: dir.into(),
        }
    }

    /// The release stored under `key` in the folder `dir`, with what its `release.toml` gives.
    /// With no number there, a key that is not an ID is the number. A file that does not read
    /// leaves the release with no number and no label.
    pub fn read(dir: &Path, key: &str) -> Self {
        let bare = Self::bare(key, dir);
        match read_release_file(dir) {
            Ok(file) => {
                let file = file.unwrap_or_default();
                let given = file.number.map(|number| number.as_str().to_owned());
                Self {
                    number: given.or_else(|| bare.number.clone().filter(|_| !is_id(key))),
                    label: file.label.map(|label| label.as_str().to_owned()),
                    ..bare
                }
            }
            Err(_) => Self {
                number: None,
                ..bare
            },
        }
    }

    /// The release of a run in the project at `root` given `version`, under a caller whose
    /// `ZAF_RELEASE` is `inherited`. The caller's key stands when `version` is absent or names that
    /// same release, so a `zaf do` in a body stays on its release though `ZAF_VERSION` holds the
    /// number; otherwise `version` is any of a release's names, resolved by the one finder of
    /// releases (0.6.6 design D8), so a brokered verb told only the number reads its release's
    /// folder. A name no release has stands as its own key. None when neither names one.
    pub fn of_run(
        root: &Path,
        manifest: &Manifest,
        version: Option<&str>,
        inherited: Option<&str>,
    ) -> Option<Self> {
        let version = version.filter(|version| !version.is_empty());
        let read = |key: &str| Self::read(ReleaseFolder::of(root, manifest, key).path(), key);
        inherited
            .filter(|key| !key.is_empty())
            .map(read)
            .filter(|release| {
                version.is_none_or(|version| {
                    version == release.key || Some(version) == release.number()
                })
            })
            .or_else(|| version.map(|name| read(&key_of(root, manifest, name))))
    }

    /// The `[env]` patterns' view of it: `{version}` its number, `{release}` its key (D31a).
    pub fn env_release(&self) -> EnvRelease<'_> {
        EnvRelease::new(self.number(), self.key())
    }

    /// What zaf stores it under.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Its number, once given.
    pub fn number(&self) -> Option<&str> {
        self.number.as_deref()
    }

    /// Its label, when it has one.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// Its key's folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The variables that name it (I4), each with its value or none: `ZAF_VERSION` its number,
    /// `ZAF_RELEASE` its key and `ZAF_RELEASE_LABEL` its label. The one place a release becomes
    /// its names, for an action ([`Self::apply`]), an instance and the Bookkeeper
    /// ([`run_vars`]) alike. `ZAF_RELEASE_DIR`, its folder, is an action's alone.
    pub fn names(&self) -> [(&'static str, Option<&str>); 3] {
        [
            (VERSION_VAR, self.number()),
            (RELEASE_VAR, Some(self.key())),
            (RELEASE_LABEL_VAR, self.label()),
        ]
    }

    /// Puts the release's variables on `command`; one it has no value for is removed.
    pub(super) fn apply(&self, command: &mut Command) {
        let dir = std::path::absolute(&self.dir).unwrap_or_else(|_| self.dir.clone());
        command.env(RELEASE_DIR_VAR, dir);
        for (name, value) in self.names() {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
    }
}

/// The key of the release `name` names in the project at `root` (D8): a folder's key is its own,
/// read without the rest; any other name is resolved among the project's releases, and one that
/// finds none stands as its own key.
fn key_of(root: &Path, manifest: &Manifest, name: &str) -> String {
    if ReleaseFolder::of(root, manifest, name).path().is_dir() {
        return name.to_owned();
    }
    // Neither the tags nor the forge is asked: a release's names are in its folder.
    let state_dir = manifest.state.root_in(root);
    Releases::read(root, manifest, &state_dir, None, None)
        .key_of(name)
        .to_string()
}

/// A run's release as an environment takes it: the manifest's `[env]` resolved for it, and the
/// variables that name it ([`RunRelease::names`]), those with a value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunVars {
    /// `[env]`, `{version}` the release's number, unset without one, and `{release}` its key.
    pub env: BTreeMap<String, String>,
    /// `ZAF_VERSION`, `ZAF_RELEASE` and `ZAF_RELEASE_LABEL`, each only when it has a value.
    pub names: BTreeMap<String, String>,
}

/// [`RunVars`] for a run told `version` (its `ZAF_VERSION`, any of a release's names) under a
/// caller whose `ZAF_RELEASE` is `inherited`, both resolved to one release
/// ([`RunRelease::of_run`]), so a variable the caller holds never disagrees with the rest. With
/// neither, no variable names a release and a value of `[env]` that names one is left unset.
pub fn run_vars(
    root: &Path,
    manifest: &Manifest,
    version: Option<&str>,
    inherited: Option<&str>,
) -> RunVars {
    let release = RunRelease::of_run(root, manifest, version, inherited);
    let Some(release) = release else {
        return RunVars {
            env: manifest.env.resolve(root, EnvRelease::default()),
            names: BTreeMap::new(),
        };
    };
    let names = release
        .names()
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?.to_owned())))
        .collect();
    RunVars {
        env: manifest.env.resolve(root, release.env_release()),
        names,
    }
}

/// The `[env]` of [`run_vars`] alone.
pub fn run_env(
    root: &Path,
    manifest: &Manifest,
    version: Option<&str>,
    inherited: Option<&str>,
) -> BTreeMap<String, String> {
    run_vars(root, manifest, version, inherited).env
}

/// Whether `key` has an ID's shape, a UUID's: such a key is never a number.
fn is_id(key: &str) -> bool {
    let groups: Vec<&str> = key.split('-').collect();
    groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests;
