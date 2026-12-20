//! The label an Understanding suggests (0.6.6 D34, I11): its `Label: <label>` line, a line of its
//! own under its title. Once the Engineer signs the Understanding, a release still labelled New
//! Release takes it, through `release.toml` alone and by the rules a rename keeps (D6); a label
//! those rules refuse, or no line, leaves it New Release and says why. After that the label is the
//! Engineer's: a later Understanding does not change it.

use std::path::Path;

use super::{Releases, rename};
use crate::app::release::ReleaseFolder;
use crate::domain::{
    DocumentSignature, Label, PLACEHOLDER_LABEL, ReleaseVersion, SignatureState, printable,
};
use crate::manifest::Manifest;

/// What begins the line.
const LINE: &str = "Label:";

/// What became of a suggested label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suggested {
    /// The release now has this label.
    Given(Label),
    /// The release keeps New Release, for this reason.
    Kept(String),
    /// The release was already named, so no label is taken.
    NotAsked,
}

impl Suggested {
    /// What a status line says of it: the label given, or why the release stays New Release.
    /// Nothing when no label was asked.
    pub fn said(&self) -> Option<String> {
        match self {
            Self::Given(label) => Some(format!("labelled {}", label.as_str())),
            Self::Kept(why) => Some(format!("it stays New Release: {why}")),
            Self::NotAsked => None,
        }
    }
}

/// The text of the `Label:` line of `understanding`, trimmed: the first line that starts with
/// `Label:` among those under its title (its first `# ` line) and above whatever comes next, a
/// heading or a comment. The text a signature block covers is read, never the block. None when
/// there is no title, no such line, or nothing after `Label:`.
pub fn suggested_label(understanding: &str) -> Option<&str> {
    DocumentSignature::body(understanding)
        .lines()
        .skip_while(|line| !line.starts_with("# "))
        .skip(1)
        .take_while(|line| !line.starts_with('#') && !line.trim_start().starts_with("<!--"))
        .find_map(|line| line.strip_prefix(LINE))
        .map(str::trim)
        .filter(|label| !label.is_empty())
}

/// Gives the release `key` the label its signed Understanding suggests, while it is still New
/// Release: written to its `release.toml` only when [`rename`] takes it, so D6 and uniqueness are
/// the rename's own. A release already named is [`Suggested::NotAsked`]; one that keeps New
/// Release says why: its Understanding unread or unsigned, no `Label:` line, or the label refused.
pub fn apply_suggested_label(
    root: &Path,
    manifest: &Manifest,
    releases: &Releases,
    key: &ReleaseVersion,
) -> Suggested {
    let Some(release) = releases.all().iter().find(|release| &release.key == key) else {
        return Suggested::Kept(format!("no release is called {key}"));
    };
    let new = Label::parse(PLACEHOLDER_LABEL).ok();
    let still_new = matches!((&release.label, &new), (Some(label), Some(new)) if label.same(new));
    if !still_new {
        return Suggested::NotAsked;
    }
    let path = ReleaseFolder::of(root, manifest, key.as_str()).understanding_document();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) => {
            return Suggested::Kept(format!("its Understanding cannot be read: {error}"));
        }
    };
    // Only a label inside text the Engineer signed is taken.
    if !matches!(
        DocumentSignature::read(&text),
        SignatureState::Signed { .. }
    ) {
        return Suggested::Kept("its Understanding is not signed".to_owned());
    }
    let Some(suggested) = suggested_label(&text) else {
        return Suggested::Kept("its Understanding has no Label: line under its title".to_owned());
    };
    match rename(root, manifest, releases, key.as_str(), suggested) {
        Ok(renamed) => renamed.label.map_or(Suggested::NotAsked, Suggested::Given),
        Err(why) => Suggested::Kept(format!(
            "its suggested label {} is refused: {why}",
            echoed(suggested)
        )),
    }
}

/// The most characters of a refused label the reason repeats: as many as a label may have.
const ECHOED: usize = 48;

/// `suggested` as a reason may repeat it. The line is the session's words, so nothing that acts
/// on a terminal or draws nothing (a bidi override, a zero-width or tag character) is kept, and
/// no more than [`ECHOED`] characters, a longer one ended with `…`.
fn echoed(suggested: &str) -> String {
    let shown = printable(suggested);
    let mut echoed: String = shown.chars().take(ECHOED).collect();
    if shown.chars().nth(ECHOED).is_some() {
        echoed.push('…');
    }
    echoed
}

#[cfg(test)]
mod tests;
