//! The environment of what zaf starts (D12 of 0.6.1): the gate, the actions and the instances.
//!
//! Each consumer has its own table, `[environment.gate]`, `[environment.actions]` and
//! `[environment.instances]`, each with `clean`, `keep`, `unset` and `set`. On top of every
//! table, every `token_env` name is always removed from the gate's environment, the local CI's
//! and every model launch's; that rule is fixed, not a setting (QA C3, C11).
//!
//! [`environment_for`] is the one place that decides what such an environment holds; it is pure,
//! so every caller reads the same rule and a test reads it without a process. It is the plan's
//! `environment.working`, which the gate, the actions, the launcher and `zaf test` wait for.

use std::collections::BTreeMap;

use crate::manifest::{EnvironmentTable, Manifest};
use crate::ports::{GIT_CONFIG_COUNT, host_git_config_env};

/// What zaf starts, by the `[environment.<table>]` that shapes its environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::Display, strum::VariantArray)]
#[strum(serialize_all = "snake_case")]
pub enum Consumer {
    /// The gate, its levels and its named tests, and the local CI's runs: `[environment.gate]`.
    Gate,
    /// An action's body: `[environment.actions]`.
    Actions,
    /// A model launch, an instance: `[environment.instances]`.
    Instances,
}

/// A whole environment, name to value: what a started process gets, nothing inherited beside it.
#[derive(Debug, Clone, Default, PartialEq, Eq, derive_more::From)]
pub struct Env(BTreeMap<String, String>);

impl Env {
    /// The variables, by name.
    pub fn vars(&self) -> &BTreeMap<String, String> {
        &self.0
    }

    /// The variables, by name, owned.
    pub fn into_vars(self) -> BTreeMap<String, String> {
        self.0
    }
}

impl Consumer {
    /// Whether every `token_env` name is removed from what this consumer runs, whatever its
    /// table says: the gate runs code an instance wrote, and an instance reaches its tools
    /// through the broker (QA C3). Fixed, not a setting; an action keeps them (QA C11).
    pub fn drops_tokens(self) -> bool {
        match self {
            Self::Gate | Self::Instances => true,
            Self::Actions => false,
        }
    }

    /// Whether the gits this consumer starts run on the host when `[container]` is set, and so
    /// get [`HOST_GIT_CONFIG`](crate::ports::HOST_GIT_CONFIG): an action's body (D13, QA C5);
    /// the gate and the instances are the container's, and git inside it is not this rule's.
    pub fn runs_git_on_the_host(self) -> bool {
        match self {
            Self::Actions => true,
            Self::Gate | Self::Instances => false,
        }
    }

    /// The manifest's `[environment.<consumer>]` table.
    fn table(self, manifest: &Manifest) -> &EnvironmentTable {
        let section = &manifest.environment;
        match self {
            Self::Gate => &section.gate,
            Self::Actions => &section.actions,
            Self::Instances => &section.instances,
        }
    }
}

/// The environment `who` runs in, from `base` (the environment zaf itself runs in) and the
/// manifest's `[environment.<who>]` table, with every `token_env` name removed where D12 says.
///
/// `base` is a child's environment as today: zaf's own with `[env]` resolved into it, since only
/// the caller knows the root and version `[env]`'s placeholders need. Then, in order:
/// - a `clean` table starts from nothing but its `keep` names and `[env]`'s names, which still
///   reach everything;
/// - the table's `unset` names are removed, and its `set` pairs are set;
/// - for the gate and the instances, every [`Manifest::token_env_names`] name is removed, last,
///   so no table and no `[env]` brings a token back.
///
/// - with `[container]` set, an action's environment gets
///   [`HOST_GIT_CONFIG`](crate::ports::HOST_GIT_CONFIG) through git's
///   `GIT_CONFIG_COUNT` variables, appended to any count it already holds, last, so every git
///   it runs on the host has hooks and the file system monitor off (D13, QA C5, ruling #1545).
///
/// With no table and no container, that is `base` as it is, less the tokens for the gate and the
/// instances.
pub fn environment_for(manifest: &Manifest, who: Consumer, base: &Env) -> Env {
    let table = who.table(manifest);
    let mut vars = if table.clean {
        let everywhere = manifest.env.vars();
        base.vars()
            .iter()
            .filter(|(name, _)| {
                everywhere.contains_key(*name)
                    || table.keep.iter().any(|kept| kept.as_str() == *name)
            })
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect()
    } else {
        base.vars().clone()
    };
    for name in &table.unset {
        vars.remove(name.as_str());
    }
    for (name, value) in table.set.vars() {
        vars.insert(name.clone(), value.clone());
    }
    if who.drops_tokens() {
        for name in manifest.token_env_names() {
            vars.remove(name.as_str());
        }
    }
    if manifest.container.is_some() && who.runs_git_on_the_host() {
        let count = vars.get(GIT_CONFIG_COUNT).map(String::as_str);
        vars.extend(host_git_config_env(count));
    }
    Env::from(vars)
}

#[cfg(test)]
mod tests;
