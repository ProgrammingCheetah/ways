//! The container runtime: the one container a build runs its instances and local CI in,
//! made, entered and ended over podman's or docker's command line (0.6.1 D13).

use std::path::Path;
use std::process::Command;

use super::PortError;
use crate::domain::{ContainerId, ContainerSpec, ProcessGroup, StopSignal};

/// A container runtime, as far as a build's one container needs it.
pub trait ContainerRuntime {
    /// The running container `spec` names: the one already running under its name, else one
    /// started from its image with exactly its mounts and caches.
    fn ensure(&self, spec: &ContainerSpec) -> Result<ContainerId, PortError>;

    /// The command that runs `argv` inside container `id`, in `dir`, with exactly `env`: built,
    /// never started, so the caller runs it as it runs any other process. No value of `env` is on
    /// the command line: values travel in the command's own environment (0.6.3 D70). A name that
    /// is not a shell name is left out.
    fn exec(
        &self,
        id: &ContainerId,
        dir: &Path,
        env: &[(String, String)],
        argv: &[String],
    ) -> Command;

    /// Sends `sig` to process group `group` inside container `id`. The caller chooses the signal
    /// and keeps its grace between `Term` and `Kill`; the port only delivers it. A group or a
    /// container already gone is signalled quietly. A group of 1 or less is refused, since `kill`
    /// reads it as more than one group.
    fn signal(
        &self,
        id: &ContainerId,
        group: ProcessGroup,
        sig: StopSignal,
    ) -> Result<(), PortError>;

    /// Ends container `id`. A container already gone is ended quietly.
    fn end(&self, id: &ContainerId) -> Result<(), PortError>;
}

/// Run inside by `sh` as `<keep> <argv>...`: unsets every exported variable `keep` does not name,
/// then runs argv. It reads names only, so no value reaches a command line. One line, so a
/// runtime's log of a call stays one line.
const SCRUB: &str = r#"keep=$1; shift; set -f; for word in $(export -p); do name=${word%%=*}; case $name in ''|[0-9]*|*[!A-Za-z0-9_]*) continue;; esac; case $keep in *" $name "*) ;; *) set -- -u "$name" "$@";; esac; done; exec /usr/bin/env "$@""#;

/// The variables of `env` that can be passed by name: those with a shell name. Anything else
/// would be lost by the shell inside, or read by the runtime as a pattern (`NAME*`).
pub(crate) fn passable(env: &[(String, String)]) -> impl Iterator<Item = &(String, String)> {
    env.iter().filter(|(name, _)| {
        name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
            && name
                .chars()
                .all(|char| char.is_ascii_alphanumeric() || char == '_')
    })
}

/// The words run inside so `argv` sees exactly the variables of `env`, once their values are in
/// the environment those words start with.
pub(crate) fn with_only(env: &[(String, String)], argv: &[String]) -> Vec<String> {
    let names: String = passable(env).map(|(name, _)| format!("{name} ")).collect();
    let mut words = ["/bin/sh", "-c", SCRUB, "sh"].map(str::to_owned).to_vec();
    words.push(format!(" {names}"));
    words.extend_from_slice(argv);
    words
}

/// Refuses a process group `kill` would read as more than one group: `-1` is every process.
pub(crate) fn refuse_group(group: ProcessGroup) -> Result<(), PortError> {
    if group.0 > 1 {
        Ok(())
    } else {
        Err(PortError::Rejected(format!(
            "signal: {} is not a process group",
            group.0
        )))
    }
}

#[cfg(test)]
mod tests;
