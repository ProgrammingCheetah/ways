//! When a release was seen released (D13): its file holds that time in RFC 3339 (I10).

use std::fmt::Write as _;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use crate::domain::ReleaseVersion;

/// What is kept of a release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// Not kept as released.
    No,
    /// Released at this time.
    At(SystemTime),
    /// Released, at a time not known.
    TimeUnknown,
}

/// What `state_dir` keeps of the release `key`. A file with no time, as an older zaf wrote it, or
/// one that does not read, is [`Seen::TimeUnknown`].
pub fn seen(state_dir: &Path, key: &ReleaseVersion) -> Seen {
    let Some(file) = super::file_of(state_dir, key).filter(|file| file.is_file()) else {
        return Seen::No;
    };
    std::fs::read_to_string(file)
        .ok()
        .and_then(|text| humantime::parse_rfc3339(text.trim()).ok())
        .map_or(Seen::TimeUnknown, Seen::At)
}

/// Keeps in `state_dir` that the release `key` was released at `at`.
///
/// # Errors
///
/// `key` cannot name a file, `at` has no RFC 3339 form, or the file could not be written.
pub fn keep(state_dir: &Path, key: &ReleaseVersion, at: SystemTime) -> io::Result<()> {
    let no_form = || io::Error::new(io::ErrorKind::InvalidInput, "the time has no RFC 3339 form");
    // `format_rfc3339` panics on a time before 1970.
    if at < SystemTime::UNIX_EPOCH {
        return Err(no_form());
    }
    let mut text = String::new();
    write!(text, "{}", humantime::format_rfc3339(at)).map_err(|_| no_form())?;
    write_file(state_dir, key, &text)
}

/// Keeps in `state_dir` that the release `key` is released, at a time not known.
pub(in crate::app::release) fn keep_without_time(
    state_dir: &Path,
    key: &ReleaseVersion,
) -> io::Result<()> {
    write_file(state_dir, key, "released")
}

fn write_file(state_dir: &Path, key: &ReleaseVersion, text: &str) -> io::Result<()> {
    let file = super::file_of(state_dir, key).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "the version is not a name a file can hold",
        )
    })?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, format!("{text}\n"))
}
