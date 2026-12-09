//! Which profiles a live run uses: what the tick reads before it regenerates a stale one.
//!
//! A launch's run folder names its role in its instance, and a phase's run folder names its action;
//! the manifest says which profile a role runs under. A phase whose action is no role of the
//! manifest runs a model whose profile is not recorded, so it is read as using every profile: a
//! stale profile is never rebuilt under a run that might be in it.

use std::collections::BTreeSet;
use std::path::Path;

use super::{SpawnError, runs};
use crate::domain::{Profile, RoleName};
use crate::manifest::Manifest;
use crate::ports::Holder;

/// The profiles of `manifest` that a live launch or phase run in `state_dir` uses.
pub fn in_use(
    state_dir: &Path,
    manifest: &Manifest,
    alive: &dyn Fn(&Holder) -> bool,
) -> Result<BTreeSet<Profile>, SpawnError> {
    let mut used = BTreeSet::new();
    let mut unknown = false;
    let mut note = |role: Option<&str>| match role
        .and_then(|name| manifest.roles.get(&RoleName::from(name)))
    {
        Some(section) => {
            used.insert(section.profile);
        }
        None => unknown = true,
    };
    for run in runs::read_all(state_dir)? {
        if run.running(alive) {
            note(run.instance().as_ref().map(|i| i.role.as_str()));
        }
    }
    for phase in super::live_phases(state_dir, alive)? {
        let role = phase
            .instance
            .as_deref()
            .and_then(|text| text.split_whitespace().next())
            .map(str::to_owned);
        note(role.as_deref().or(Some(phase.action.as_str())));
    }
    if unknown {
        used.extend(crate::app::profile::named(manifest));
    }
    Ok(used)
}
