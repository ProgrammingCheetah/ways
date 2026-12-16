//! Whether the project's zaf home holds the pack's actions (0.6.1 D8, QA C8): `zaf setup` and
//! `zaf update` install them into that home, the project's own when `[state] home` names one, and
//! doctor names each one missing from it. The fix is `zaf setup`: it copies the actions of the pack
//! installed in the project's profiles, the very pack this row reads, while `zaf update` brings
//! those of the Engineer's own Claude home, which may not hold them (#2848).

use std::path::{Path, PathBuf};

use super::paint::{bold, piece};
use crate::app::actions::ACTIONS_DIR;
use crate::app::setup::missing_pack_actions;
use crate::domain::screen::{Line, Meaning};
use crate::manifest::Manifest;

/// The pack's actions against the project's zaf home.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct HomeActionsCheck {
    /// The home's `actions/` folder.
    pub folder: PathBuf,
    /// The pack's actions the folder holds nothing under, sorted; any fails the report.
    pub missing: Vec<String>,
}

/// The pack installed in the project's profiles, its actions against the zaf `home`'s; none when
/// no profile carries an installed pack, which the pack lines already say.
pub fn check(root: &Path, manifest: &Manifest, home: &Path) -> Option<HomeActionsCheck> {
    missing_pack_actions(root, manifest, home).map(|missing| HomeActionsCheck {
        folder: home.join(ACTIONS_DIR),
        missing,
    })
}

impl HomeActionsCheck {
    /// Whether every pack action is in the home.
    pub fn ok(&self) -> bool {
        self.missing.is_empty()
    }

    /// `pack actions: ok (<folder>)`, or the missing ones named with the fix.
    pub fn painted(&self) -> Line {
        let shown = self.folder.display().to_string();
        if self.ok() {
            return vec![
                bold("pack actions: "),
                piece(Meaning::Done, "ok"),
                bold(format!(" ({shown})")),
            ];
        }
        vec![
            piece(
                Meaning::Failed,
                format!(
                    "pack actions missing from {shown}: {}",
                    self.missing.join(", ")
                ),
            ),
            piece(Meaning::Dim, " (fix: "),
            piece(Meaning::Verb, "zaf setup"),
            piece(Meaning::Dim, " installs them)"),
        ]
    }
}
