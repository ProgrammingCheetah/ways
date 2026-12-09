//! The one writer of the machine-private `.zaf/local.toml` (release 0.6.3, D51).

use std::fs::{self, File, OpenOptions};
use std::num::NonZeroU32;
use std::os::fd::AsRawFd;
use std::path::Path;

use toml_edit::{DocumentMut, Item, Table, value};

use crate::composition::Composition;
use crate::manifest::LOCAL_FILE;
use crate::ports::PortError;

/// A setting the chair writes to `.zaf/local.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalSetting {
    /// `[spawn] slots`.
    Slots(NonZeroU32),
    /// `[bookkeeper] enabled`.
    BookkeeperEnabled(bool),
}

impl LocalSetting {
    fn table_key_item(self) -> (&'static str, &'static str, Item) {
        match self {
            Self::Slots(n) => ("spawn", "slots", value(i64::from(n.get()))),
            Self::BookkeeperEnabled(on) => ("bookkeeper", "enabled", value(on)),
        }
    }
}

fn backend(what: &str, error: impl std::fmt::Display) -> PortError {
    PortError::Backend(format!("{what}: {error}"))
}

/// Writes `setting` to the project's `.zaf/local.toml`, leaving its other tables and comments as
/// they were. The write happens under an exclusive lock on `.zaf/local.toml.lock`.
pub fn set_local(composition: &Composition, setting: LocalSetting) -> Result<(), PortError> {
    let path = composition.root().join(LOCAL_FILE);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| backend("creating .zaf", e))?;
    }
    let _lock = lock(&path)?;
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(backend("reading .zaf/local.toml", e)),
    };
    let mut document: DocumentMut = text
        .parse()
        .map_err(|e| PortError::Rejected(format!(".zaf/local.toml is not valid TOML: {e}")))?;
    let (table, key, item) = setting.table_key_item();
    let slot = document
        .entry(table)
        .or_insert_with(|| Item::Table(Table::new()));
    let Some(slot) = slot.as_table_like_mut() else {
        return Err(PortError::Rejected(format!(
            ".zaf/local.toml has `{table}` that is not a table"
        )));
    };
    match slot.get_mut(key) {
        Some(existing) => match (existing.as_value_mut(), item.as_value()) {
            (Some(old), Some(new)) => {
                // Keep the old value's spacing and trailing comment.
                let decor = old.decor().clone();
                *old = new.clone();
                *old.decor_mut() = decor;
            }
            _ => *existing = item,
        },
        None => {
            slot.insert(key, item);
        }
    }
    let scratch = path.with_extension("toml.tmp");
    fs::write(&scratch, document.to_string()).map_err(|e| backend("writing .zaf/local.toml", e))?;
    fs::rename(&scratch, &path).map_err(|e| backend("replacing .zaf/local.toml", e))
}

/// An exclusive advisory lock, released when the returned file closes.
fn lock(file: &Path) -> Result<File, PortError> {
    let lock_path = file.with_extension("toml.lock");
    let handle = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(|e| backend("opening the local.toml lock", e))?;
    // SAFETY: the descriptor stays open for as long as `handle` lives.
    let rc = unsafe { libc::flock(handle.as_raw_fd(), libc::LOCK_EX) };
    if rc != 0 {
        return Err(backend(
            "locking .zaf/local.toml",
            std::io::Error::last_os_error(),
        ));
    }
    Ok(handle)
}

#[cfg(test)]
mod tests;
