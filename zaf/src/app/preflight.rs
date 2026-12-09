//! The preflight a tick and `zaf doctor` share (release 0.6.3, E1 D3): what a tick checks after
//! it has loaded the manifest, so doctor cannot pass a project the tick refuses.
//!
//! Interface `tick.preflight`: `pub enum PreflightCheck { Runner(RoleName), Profile(Profile),
//! Environment } pub struct PreflightFailure { pub check: PreflightCheck, pub detail: TickFailure
//! } pub fn preflight(composition: &Composition) -> Vec<PreflightFailure>`.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;

use crate::app::actions::{parse, resolve};
use crate::app::bookkeeper::runs::BOOKKEEPER_ROLE;
use crate::app::profile;
use crate::composition::Composition;
use crate::domain::schedule::TickFailure;
use crate::domain::{CHALLENGER_ROLE, PLANNING_ROLE, Profile, RoleName};

/// The version `[env]` is resolved with: a tick always has one, and no value of it can make the
/// table unresolvable, so doctor, which has none, stands this in.
const ANY_VERSION: &str = "0";

/// What a preflight looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreflightCheck {
    /// The runner of a role.
    Runner(RoleName),
    /// A profile's folder.
    Profile(Profile),
    /// The environment the tick runs in.
    Environment,
}

/// One thing a preflight found wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightFailure {
    /// What was looked at.
    pub check: PreflightCheck,
    /// The sentence that says what is wrong.
    pub detail: TickFailure,
}

impl fmt::Display for PreflightFailure {
    /// `runner <role>: <sentence>`, `[env]: <sentence>`; a profile's sentence names itself.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.check {
            PreflightCheck::Runner(role) => {
                write!(formatter, "runner {role}: {}", self.detail)
            }
            PreflightCheck::Profile(_) => write!(formatter, "{}", self.detail),
            PreflightCheck::Environment => write!(formatter, "[env]: {}", self.detail),
        }
    }
}

/// Every check that fails for `composition`, in the order the tick meets them: the runner of each
/// role the tick may launch, each profile that is stale or was never generated, then the
/// manifest's `[env]`. It reads only; the tick rebuilds the profiles no run uses before it asks.
pub fn preflight(composition: &Composition) -> Vec<PreflightFailure> {
    let manifest = composition.manifest();
    let mut failures: Vec<PreflightFailure> = launchable(composition)
        .into_iter()
        .filter_map(|role| {
            let error = composition.runner_for_role(&role).err()?;
            Some(PreflightFailure {
                check: PreflightCheck::Runner(role),
                detail: TickFailure::from(error.to_string()),
            })
        })
        .collect();
    let stale = profile::stale(composition.root(), &composition.state_dir(), manifest);
    failures.extend(stale.into_iter().map(|stale| PreflightFailure {
        check: PreflightCheck::Profile(stale.profile),
        detail: TickFailure::from(stale.line()),
    }));
    if let Err(error) = composition.project_env(Some(ANY_VERSION)) {
        failures.push(PreflightFailure {
            check: PreflightCheck::Environment,
            detail: TickFailure::from(error.to_string()),
        });
    }
    failures
}

/// The roles a tick may launch: planning and the challenger always, the Bookkeeper while the
/// manifest turns it on, and each role of the manifest named as an action of a phase list or as
/// such an action's `on-fail`.
fn launchable(composition: &Composition) -> Vec<RoleName> {
    let manifest = composition.manifest();
    let mut roles = vec![
        RoleName::from(PLANNING_ROLE),
        RoleName::from(CHALLENGER_ROLE),
    ];
    if manifest.bookkeeper.enabled {
        roles.push(RoleName::from(BOOKKEEPER_ROLE));
    }
    let versions: Vec<_> = std::iter::once(None)
        .chain(manifest.versions.keys().map(Some))
        .collect();
    let mut actions = BTreeSet::new();
    for task_type in manifest.phases.keys() {
        for version in &versions {
            let list = manifest.phase_list(task_type, *version).unwrap_or_default();
            actions.extend(list.iter().map(|name| name.as_str().to_owned()));
        }
    }
    // An action that cannot be read names no `on-fail`: doctor's phase lines and the tick's own
    // gather say what is wrong with it.
    let home = composition.home_dir();
    let on_fail: Vec<String> = actions
        .iter()
        .filter_map(|name| {
            let found = resolve(composition.root(), &home, name).ok()??;
            let text = fs::read_to_string(&found.path).ok()?;
            let on_fail = parse(&found.path, &text).ok()?.metadata.on_fail?;
            Some(on_fail.as_str().to_owned())
        })
        .collect();
    actions.extend(on_fail);
    for name in actions {
        let role = RoleName::from(name.as_str());
        if manifest.roles.contains_key(&role) && !roles.contains(&role) {
            roles.push(role);
        }
    }
    roles
}
