//! The hardened rules of each written profile (0.6.1 D11): one failing line for each deny rule of
//! [`profile::hardened_deny`] a profile's `settings.json` lacks, and one for each
//! `Bash(<word> *)` allow rule ([`profile::word_star_allows`]) it still holds.
//!
//! The list is the profile module's; doctor keeps no copy of it, so a rule added there is checked
//! here at once. This zaf writes every rule it checks, so `zaf profile init` closes each gap.
//! Doctor never writes: the fix is named, not run. A profile not generated yet, or
//! whose settings cannot be read, gets no line here; its stale and MCP rows speak for it.

use std::fs;
use std::path::Path;

use serde_json::Value;

use super::paint::{bold, piece, plain};
use crate::app::profile;
use crate::domain::screen::{Line, Meaning};
use crate::manifest::Manifest;

/// A profile's own settings file.
const SETTINGS_FILE: &str = "settings.json";

/// What a written profile gets wrong about one hardened rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GapKind {
    /// A deny rule every profile must hold is not in its deny list.
    MissingDeny,
    /// A `Bash(<word> *)` rule zaf no longer writes is still in its allow list.
    WordStar,
}

/// One rule a written profile lacks or still holds; each fails the report.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ProfileGap {
    /// The profile's name.
    pub profile: String,
    /// The rule, as the settings write it.
    pub rule: String,
    /// Lacked or still held.
    pub kind: GapKind,
}

impl ProfileGap {
    /// `profile <name>: deny <rule> missing`, or `allow <rule> still held`, with the fix.
    pub fn line(&self) -> String {
        plain(&self.painted())
    }

    /// [`ProfileGap::line`] as pieces: the gap red, the fix an aside.
    pub fn painted(&self) -> Line {
        let gap = match self.kind {
            GapKind::MissingDeny => format!("deny {} missing", self.rule),
            GapKind::WordStar => format!("allow {} still held", self.rule),
        };
        vec![
            bold(format!("profile {}: ", self.profile)),
            piece(Meaning::Failed, gap),
            piece(Meaning::Dim, " (fix: "),
            piece(Meaning::Verb, "zaf profile init"),
            piece(Meaning::Dim, ")"),
        ]
    }
}

/// Every gap of every generated profile whose settings can be read, profile by profile, the
/// missing denies in the list's order and then the word rules in the allow list's; reads only.
pub fn check(root: &Path, manifest: &Manifest) -> Vec<ProfileGap> {
    let state_dir = manifest.state.root_in(root);
    let hardened = profile::hardened_deny(root, &state_dir);
    profile::generated(manifest)
        .into_iter()
        .flat_map(|name| {
            let home = profile::home(&state_dir, name);
            gaps(&home, &name.to_string(), manifest, &hardened)
        })
        .collect()
}

/// The gaps of the profile at `home`; none when its settings cannot be read as JSON.
fn gaps(home: &Path, name: &str, manifest: &Manifest, hardened: &[String]) -> Vec<ProfileGap> {
    let Some(settings) = fs::read_to_string(home.join(SETTINGS_FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    else {
        return Vec::new();
    };
    let strings = |pointer: &str| -> Vec<&str> {
        settings
            .pointer(pointer)
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default()
    };
    let (allow, deny) = (strings("/permissions/allow"), strings("/permissions/deny"));
    let gap = |rule: &str, kind| ProfileGap {
        profile: name.to_owned(),
        rule: rule.to_owned(),
        kind,
    };
    let missing = hardened
        .iter()
        .filter(|rule| !deny.contains(&rule.as_str()))
        .map(|rule| gap(rule, GapKind::MissingDeny));
    let word_star = profile::word_star_allows(manifest, &allow)
        .into_iter()
        .map(|rule| gap(rule, GapKind::WordStar));
    missing.chain(word_star).collect()
}
