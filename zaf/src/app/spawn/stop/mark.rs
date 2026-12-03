//! The build's stop mark, `<state>/build.stopped` (design 0.6.1, D14 and I10): while it is there,
//! nothing new starts.
//!
//! This module alone knows the mark's layout (ruling #1457): two TOML lines, `version`, the zaf
//! that wrote it, and `at`, when, in RFC 3339. Every caller asks [`stopped`]; none reads the file
//! itself. [`mark_stopped`] writes it and [`clear_stopped`] removes it.
//!
//! A mark that is there but cannot be read as that layout still reads as stopped: the build stays
//! stopped until `zaf spawn start` removes it, with an empty version and the file's own time.
//!
//! The interface `mark.honoured` (#1561): the working mark, with its writer and remover, which the
//! build stop and the start wait for.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// The mark's file name under the state folder.
pub const MARK_FILE: &str = "build.stopped";

/// What the mark holds: which zaf stopped the build, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    /// The version of the zaf that wrote the mark; empty when the mark could not be read.
    pub version: String,
    /// When the build was stopped.
    pub at: SystemTime,
}

impl Stopped {
    /// The one line a path that starts nothing because of the mark under `state_dir` prints: what
    /// stopped it, and the way on.
    pub fn why(&self, state_dir: &Path) -> String {
        let at = humantime::format_rfc3339_seconds(self.at);
        let by = if self.version.is_empty() {
            String::new()
        } else {
            format!(" by zaf {}", self.version)
        };
        format!(
            "the build is stopped ({} written{by} at {at}): nothing starts; zaf spawn start starts it again",
            path(state_dir).display()
        )
    }
}

/// The mark as it is stored.
#[derive(Serialize, Deserialize)]
struct Stored {
    version: String,
    at: String,
}

fn path(state_dir: &Path) -> PathBuf {
    state_dir.join(MARK_FILE)
}

/// The mark under the state folder `state_dir`, when the build is stopped. None while it runs.
pub fn stopped(state_dir: &Path) -> Option<Stopped> {
    let path = path(state_dir);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        // There but unreadable: still a mark.
        Err(_) => return Some(unparsed(&path)),
    };
    let parsed = toml::from_str::<Stored>(&text).ok().and_then(|stored| {
        let at = humantime::parse_rfc3339(&stored.at).ok()?;
        Some(Stopped {
            version: stored.version,
            at,
        })
    });
    Some(parsed.unwrap_or_else(|| unparsed(&path)))
}

/// A mark that is there and could not be read: no version, the file's own time.
fn unparsed(path: &Path) -> Stopped {
    let at = fs::metadata(path)
        .and_then(|meta| meta.modified())
        .unwrap_or(UNIX_EPOCH);
    Stopped {
        version: String::new(),
        at,
    }
}

/// Writes the mark `at` under `state_dir`, replacing one that is there; the state folder is made
/// when it is missing. The file is written beside and renamed into place, so a reader never sees
/// half a mark.
pub fn mark_stopped(state_dir: &Path, at: &Stopped) -> io::Result<()> {
    fs::create_dir_all(state_dir)?;
    let stored = Stored {
        version: at.version.clone(),
        at: humantime::format_rfc3339_seconds(at.at).to_string(),
    };
    let text = toml::to_string(&stored).map_err(io::Error::other)?;
    let target = path(state_dir);
    let partial = state_dir.join(format!("{MARK_FILE}.{}", std::process::id()));
    fs::write(&partial, text)?;
    fs::rename(&partial, &target).inspect_err(|_| {
        let _ = fs::remove_file(&partial);
    })
}

/// Removes the mark under `state_dir`; no mark is no error.
pub fn clear_stopped(state_dir: &Path) -> io::Result<()> {
    match fs::remove_file(path(state_dir)) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
