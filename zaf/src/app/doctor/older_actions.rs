//! A project action that differs from the pack's (0.6.3 D47): a file in the project's
//! `.zaf/actions/` shadows the action of the same name that the installed pack carries and holds
//! other bytes, so it may be older than the pack's. Doctor warns, once per such action, naming both
//! files. It never fails the report. Machine-tier actions are not read.

use std::fs;
use std::path::{Path, PathBuf};

use super::paint::{bold, piece};
use crate::app::actions::ACTIONS_DIR;
use crate::app::setup::pack_action_files;
use crate::domain::screen::{Line, Meaning};
use crate::manifest::{Manifest, project_dir};

/// One project action that shadows a differing pack action of the same name.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OlderAction {
    /// The action's name.
    pub name: String,
    /// The project's file.
    pub project: PathBuf,
    /// The installed pack's file.
    pub pack: PathBuf,
}

/// The project's actions that shadow a pack action of the same name and differ from it in bytes,
/// sorted by name; none without an installed pack. Changes nothing.
pub fn check(root: &Path, manifest: &Manifest) -> Vec<OlderAction> {
    let Some(files) = pack_action_files(root, manifest) else {
        return Vec::new();
    };
    let folder = project_dir(root).join(ACTIONS_DIR);
    files
        .into_iter()
        .filter_map(|(name, pack)| {
            let project = folder.join(&name);
            let own = fs::symlink_metadata(&project).ok()?.is_file();
            (own && fs::read(&project).ok()? != fs::read(&pack).ok()?).then_some(OlderAction {
                name,
                project,
                pack,
            })
        })
        .collect()
}

impl OlderAction {
    /// `action <name> (project): older than the pack's (warning): <file> differs from the pack's
    /// <file> (fix: the project keeps its own copy: compare the two, then port it to match the
    /// pack's, or delete it)`.
    pub fn painted(&self) -> Line {
        vec![
            bold("action "),
            piece(Meaning::Noun, &self.name),
            bold(" (project): "),
            piece(Meaning::Waiting, "older than the pack's (warning)"),
            piece(
                Meaning::Dim,
                format!(
                    ": {} differs from the pack's {} (fix: the project keeps its own copy: compare \
                     the two, then port it to match the pack's, or delete it)",
                    self.project.display(),
                    self.pack.display()
                ),
            ),
        ]
    }
}
