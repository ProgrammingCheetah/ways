//! `release.toml` in a release's folder (D4, I1): `label`, `number` and, on a converted release,
//! `was`.
//!
//! The file is a one-way door: a later zaf may write fields this one does not know, and judge a
//! label by wider rules. So a field this zaf does not know is skipped on read and kept on write,
//! and a label or a `was` that today's rules would refuse still reads ([`Label::stored`]); only a
//! number that is not x.y.z, a value of the wrong kind or text that is not TOML make the file
//! unreadable.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::Path;

use serde::Deserialize;
use toml_edit::DocumentMut;

use crate::domain::{Label, ReleaseNumber, printable};

/// The file's name in a release folder.
const RELEASE_FILE: &str = "release.toml";

/// What `release.toml` holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReleaseFile {
    /// The release's label.
    pub label: Option<Label>,
    /// Its number, once given.
    pub number: Option<ReleaseNumber>,
    /// A converted release's old number, a record only.
    pub was: Option<ReleaseNumber>,
}

/// The file's text, unchecked. A field this zaf does not know is skipped.
#[derive(Deserialize)]
struct Written {
    label: Option<String>,
    number: Option<String>,
    was: Option<String>,
}

/// The `release.toml` of `folder`; none when there is no file. A file that does not read, a
/// number that is not x.y.z and a label that could not be shown ([`Label::stored`]) are an error
/// naming the file, fit for the terminal. A `was` that is not x.y.z reads as none: it is a record
/// only (D40), and the file keeps it.
pub fn read_release_file(folder: &Path) -> Result<Option<ReleaseFile>, String> {
    let path = folder.join(RELEASE_FILE);
    let refused = |why: String| printable(&format!("{}: {why}", path.display()));
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(refused(error.to_string())),
    };
    let written: Written = toml::from_str(&text).map_err(|error| refused(error.to_string()))?;
    let label = written
        .label
        .map(|text| Label::stored(&text))
        .transpose()
        .map_err(|why| refused(format!("its label is refused: {why}")))?;
    let number = written
        .number
        .map(|text| {
            ReleaseNumber::parse(&text)
                .ok_or_else(|| refused(format!("its number {text:?} is not x.y.z")))
        })
        .transpose()?;
    Ok(Some(ReleaseFile {
        label,
        number,
        was: written.was.and_then(|text| ReleaseNumber::parse(&text)),
    }))
}

/// Writes the fields `file` gives into the `release.toml` of `folder`, which must be there:
/// whole, a temporary file renamed over it. Every other field the file holds is kept, one a later
/// zaf wrote included, and so is a field `file` leaves out: no step takes one away (a number is
/// fixed once given, D23; a label is only changed; `was` is a record). A file there that is not
/// TOML is not written over.
pub fn write_release_file(folder: &Path, file: &ReleaseFile) -> io::Result<()> {
    let path = folder.join(RELEASE_FILE);
    let mut document = match fs::read_to_string(&path) {
        Ok(text) => text.parse::<DocumentMut>().map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {error}", path.display()),
            )
        })?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => DocumentMut::new(),
        Err(error) => return Err(error),
    };
    for (field, value) in [
        ("label", file.label.as_ref().map(Label::as_str)),
        ("number", file.number.as_ref().map(ReleaseNumber::as_str)),
        ("was", file.was.as_ref().map(ReleaseNumber::as_str)),
    ] {
        if let Some(value) = value {
            document[field] = toml_edit::value(value);
        }
    }
    let text = document.to_string();
    let temporary = folder.join(format!(".{RELEASE_FILE}.{}", std::process::id()));
    let replaced = File::create(&temporary)
        .and_then(|mut handle| {
            handle.write_all(text.as_bytes())?;
            handle.sync_all()
        })
        .and_then(|()| fs::rename(&temporary, folder.join(RELEASE_FILE)));
    if replaced.is_err() {
        // The write's own error is the one to report.
        let _ = fs::remove_file(&temporary);
    }
    replaced
}

#[cfg(test)]
mod tests;
