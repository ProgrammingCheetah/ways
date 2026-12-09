//! Resuming the Bookkeeper after a failed run (design 0.6.3, D10): the resume record, its writer
//! and its reader. The vocabulary's `bookkeeper.resume`.

use std::path::Path;
use std::time::SystemTime;

use crate::app::actions::write_whole;
use crate::composition::Composition;

/// The record of the last resume, under the state folder: its time, RFC 3339. Its writer keeps
/// the fraction of a second, so a run that ended within the same second is covered.
pub const RESUMED_FILE: &str = "bookkeeper.resumed";

/// When the Bookkeeper was last resumed; none when it never was.
///
/// # Errors
///
/// A record that cannot be read or holds no time: never a guess.
pub fn resumed_at(state_dir: &Path) -> Result<Option<SystemTime>, String> {
    let path = state_dir.join(RESUMED_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    humantime::parse_rfc3339(text.trim())
        .map(Some)
        .map_err(|error| format!("{} holds no time: {error}", path.display()))
}

/// Record that the Bookkeeper resumes, handing back the time recorded. The record is written
/// whole and replaces the last one: the newest resume wins.
///
/// # Errors
/// When the record cannot be written.
pub fn resume(composition: &Composition) -> std::io::Result<SystemTime> {
    let now = SystemTime::now();
    let text = format!("{}\n", humantime::format_rfc3339_nanos(now));
    write_whole(&composition.state_dir(), RESUMED_FILE, &text)?;
    Ok(now)
}

#[cfg(test)]
mod tests;
