//! The line for a version whose release zaf cannot tell (0.6.5 design D29, E7 part 3).
//!
//! A release is told by its tag when `[release] tag` is set; without a tag, by the merged pull
//! request of the version's integration branch, which needs a forge and an integration branch
//! of the version's own. The doctor only reports; it never changes how a release is told.

use super::paint::{bold, piece};
use crate::domain::screen::{Line, Meaning};
use crate::manifest::Manifest;

/// Why a version's release cannot be told: each case of D29 that holds.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReleaseUntold {
    /// The reasons, in order: `no tag pattern`, `no forge`, `one integration branch for all
    /// versions`.
    pub because: Vec<&'static str>,
}

/// The line's content when no tag pattern is set and the forge cannot answer for a merged pull
/// request; `None` when a release can be told.
pub fn check(manifest: &Manifest) -> Option<ReleaseUntold> {
    if manifest.release.tag.is_some() {
        return None;
    }
    let mut because = vec!["no tag pattern"];
    if manifest.forge.is_none() {
        because.push("no forge");
    }
    if !manifest.branches.integration.as_ref().contains("{version}") {
        because.push("one integration branch for all versions");
    }
    (because.len() > 1).then_some(ReleaseUntold { because })
}

impl ReleaseUntold {
    /// One line that never fails the report.
    pub fn painted(&self) -> Line {
        vec![
            bold("release: "),
            piece(Meaning::Waiting, "cannot be told (warning)"),
            piece(
                Meaning::Dim,
                format!(
                    ": {}; set `[release] tag = \"<name>-v{{version}}\"` to tell a release by its tag",
                    self.because.join(", ")
                ),
            ),
        ]
    }
}
