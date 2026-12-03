//! The workspaces folder read against the slice records: the folders in it that no record, open
//! or ended, names (0.6.1 D15, ruling #1570). The tick and `zaf status` both warn of each in the
//! one line [`UnknownWorkspace::line`] gives; nothing here, nor in either reader, removes one.
//!
//! A slice's workspace may sit some folders down (`feature/0.6.1-1412-1442`), so the folder is
//! walked: a folder a record names is known, one that holds a named workspace below it is gone
//! into, and any other is unknown, its insides left unread. A folder whose name starts with a dot
//! is passed over, since a slice is a branch, no part of whose name may start with one, so no
//! workspace can be there (the workspaces folder's own `.cargo`, for one).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::app::actions::SliceRecords;

/// A folder under the workspaces folder that no slice record names.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct UnknownWorkspace {
    /// The folder, absolute.
    pub path: PathBuf,
}

impl UnknownWorkspace {
    /// The warning the tick and `zaf status` both print of it.
    pub fn line(&self) -> String {
        format!(
            "unknown workspace {}: no slice record names it, and zaf leaves it",
            self.path.display()
        )
    }
}

/// The folders under `workspaces` that no record of `records` names, in name order; none when
/// the folder is not there. A folder that cannot be read is passed over.
pub fn unknown(workspaces: &Path, records: &SliceRecords) -> Vec<UnknownWorkspace> {
    let Ok(base) = workspaces.canonicalize() else {
        return Vec::new();
    };
    // A record written through another spelling of the same folder still names it.
    let named: BTreeSet<PathBuf> = records
        .named_workspaces()
        .into_iter()
        .map(|path| path.canonicalize().unwrap_or(path))
        .collect();
    let mut found = Vec::new();
    walk(&base, &named, &mut found);
    found
}

/// Each folder in `dir` that `named` neither holds nor holds one below.
fn walk(dir: &Path, named: &BTreeSet<PathBuf>, found: &mut Vec<UnknownWorkspace>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut folders: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        // A link is not followed, so the walk never leaves the folder.
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path())
        .collect();
    folders.sort();
    for folder in folders {
        if named.contains(&folder) {
            continue;
        }
        if named.iter().any(|path| path.starts_with(&folder)) {
            walk(&folder, named, found);
        } else {
            found.push(UnknownWorkspace { path: folder });
        }
    }
}

#[cfg(test)]
mod tests;
