//! `[profiles] home = "own"` (0.6.1 D12): a profile's own HOME, `<state>/profiles/<profile>/home`.
//!
//! The one module that knows the own HOME's layout. `init` builds it: a `.gitconfig` holding the
//! user's git name and email and nothing else, so no credential helper, include or alias of the
//! user's reaches an instance, and a symlink for each `[profiles] home_links` path to the same
//! path under the user's home. The runner reads [`home_env`] and sets what it gives, never
//! building the path itself. Under `home = "user"`, the default, nothing is built and
//! [`home_env`] is empty, so an instance keeps the user's HOME.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use super::{ProfileError, Report, home, io_error, record, single_quote, template_for};
use crate::composition::HOME_VAR;
use crate::domain::Profile;
use crate::manifest::{CommandLine, HomeKind, Manifest};
use crate::ports::{GateVerdict, Shell};

/// The own HOME's folder under a profile's folder.
pub const OWN_HOME_DIR: &str = "home";

/// The git config file an own HOME holds.
pub const GITCONFIG_FILE: &str = ".gitconfig";

/// The variable naming git's global config file. Set to the own `.gitconfig`, git reads it in
/// place of both `~/.gitconfig` and `$XDG_CONFIG_HOME/git/config`, so an inherited
/// `XDG_CONFIG_HOME` cannot bring the user's credential helper back.
pub const GIT_CONFIG_GLOBAL_VAR: &str = "GIT_CONFIG_GLOBAL";

/// The git identity keys the own `.gitconfig` copies from the user's, in the order written.
const IDENTITY_KEYS: [&str; 2] = ["name", "email"];

/// The own HOME of `profile` under `manifest`: `<state>/profiles/<profile>/home` with
/// `home = "own"` for a profile `init` generates; `None` under `home = "user"`, and for a
/// profile with no generated folder (design, review), which runs on its own settings.
pub fn own_home(state_dir: &Path, profile: Profile, manifest: &Manifest) -> Option<PathBuf> {
    (manifest.profiles.home == HomeKind::Own && template_for(profile).is_some())
        .then(|| home(state_dir, profile).join(OWN_HOME_DIR))
}

/// What an instance of `profile` runs with for its HOME: `HOME` and `GIT_CONFIG_GLOBAL` at its
/// [`own_home`]; empty when it keeps the user's.
pub fn home_env(
    state_dir: &Path,
    profile: Profile,
    manifest: &Manifest,
) -> BTreeMap<String, String> {
    own_home(state_dir, profile, manifest)
        .map(|own| {
            BTreeMap::from([
                (HOME_VAR.to_owned(), own.display().to_string()),
                (
                    GIT_CONFIG_GLOBAL_VAR.to_owned(),
                    own.join(GITCONFIG_FILE).display().to_string(),
                ),
            ])
        })
        .unwrap_or_default()
}

/// Builds `profile`'s own HOME when the manifest asks for one; nothing otherwise.
///
/// `user_home` is the user's home, which the links point into; without one, no link is made.
/// The identity is read with `git config --global --get` through `shell`; a key the user has not
/// set is left out.
pub(super) fn build(
    state_dir: &Path,
    profile: Profile,
    manifest: &Manifest,
    shell: &dyn Shell,
    user_home: Option<&Path>,
    report: &mut Report,
) -> Result<(), ProfileError> {
    let Some(own) = own_home(state_dir, profile, manifest) else {
        return Ok(());
    };
    fs::create_dir_all(&own).map_err(io_error(&own))?;
    let gitconfig = gitconfig(&identity(shell)?);
    record(state_dir, &own.join(GITCONFIG_FILE), &gitconfig, report)?;
    if let Some(user_home) = user_home {
        for link in &manifest.profiles.home_links {
            let path = own.join(link.as_path());
            link_to(&user_home.join(link.as_path()), &path).map_err(io_error(&path))?;
        }
    }
    Ok(())
}

/// The user's git name and email, each when set.
fn identity(shell: &dyn Shell) -> Result<Vec<(&'static str, String)>, ProfileError> {
    let mut found = Vec::new();
    for key in IDENTITY_KEYS {
        let line = format!(
            "git config --global --get {}",
            single_quote(&format!("user.{key}"))
        );
        let ran = shell
            .run(&CommandLine::from(line.clone()))
            .map_err(|error| ProfileError::Install {
                line,
                output: error.to_string(),
            })?;
        // `git config --get` fails on a key that is not set: that key is left out.
        let value = ran.output.trim();
        if ran.verdict == GateVerdict::Passed && !value.is_empty() {
            found.push((key, value.to_owned()));
        }
    }
    Ok(found)
}

/// The own `.gitconfig`: a `[user]` section with the identity, each value quoted; empty bytes
/// when there is none.
fn gitconfig(identity: &[(&str, String)]) -> Vec<u8> {
    if identity.is_empty() {
        return Vec::new();
    }
    let mut text = String::from("[user]\n");
    for (key, value) in identity {
        text.push_str(&format!("\t{key} = {}\n", quoted(value)));
    }
    text.into_bytes()
}

/// A git config value in double quotes, its `\` and `"` escaped and any line break dropped.
fn quoted(value: &str) -> String {
    let escaped: String = value
        .chars()
        .filter(|ch| !matches!(ch, '\n' | '\r'))
        .flat_map(|ch| match ch {
            '\\' | '"' => vec!['\\', ch],
            _ => vec![ch],
        })
        .collect();
    format!("\"{escaped}\"")
}

/// Makes `path` a symlink to `target`, its parent folders made: a link already there to another
/// target is replaced, and a real file or folder at `path` is left alone.
fn link_to(target: &Path, path: &Path) -> io::Result<()> {
    if let Ok(existing) = fs::read_link(path) {
        if existing == target {
            return Ok(());
        }
        fs::remove_file(path)?;
    } else if fs::symlink_metadata(path).is_ok() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    symlink(target, path)
}
