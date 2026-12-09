//! Guard's settings left in the state folder's old `local.toml`: guard reads `.zaf/local.toml`
//! now, as the layers do, so a key left in the old file no longer applies. Nothing moves it; the
//! check fails and says where each key goes.

use std::fs;
use std::path::{Path, PathBuf};

use super::paint::{bold, piece};
use crate::app::guard::OLD_LOCAL_FILE;
use crate::domain::screen::{Line, Meaning};
use crate::manifest::{LOCAL_FILE, Manifest};

/// The old file and the keys it still holds.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OldGuardFile {
    /// The old file.
    pub path: PathBuf,
    /// Each key it holds, as `[table] key` or `key`.
    pub keys: Vec<String>,
}

/// The state folder's old `local.toml` when it is not `.zaf/local.toml` itself and holds keys.
pub fn check(root: &Path, manifest: &Manifest) -> Option<OldGuardFile> {
    let path = manifest.state.root_in(root).join(OLD_LOCAL_FILE);
    if path == root.join(LOCAL_FILE) {
        return None;
    }
    let table: toml::Table = fs::read_to_string(&path).ok()?.parse().ok()?;
    let mut keys = Vec::new();
    for (name, value) in &table {
        match value.as_table() {
            Some(inner) => {
                keys.extend(inner.keys().map(|key| format!("[{name}] {key}")));
            }
            None => keys.push(name.clone()),
        }
    }
    (!keys.is_empty()).then_some(OldGuardFile { path, keys })
}

impl OldGuardFile {
    /// The one line a failing check prints.
    pub fn painted(&self) -> Line {
        vec![
            bold("guard settings: "),
            piece(
                Meaning::Failed,
                format!(
                    "{} still holds {}",
                    self.path.display(),
                    self.keys.join(", ")
                ),
            ),
            piece(
                Meaning::Dim,
                format!(
                    ": guard reads {LOCAL_FILE} now; put each key there, then delete {} by hand",
                    self.path.display()
                ),
            ),
        ]
    }
}
