//! The container runtime: the one container a build runs its instances and local CI in,
//! made, entered and ended over podman's or docker's command line (0.6.1 D13).

use std::path::Path;
use std::process::Command;

use super::PortError;
use crate::domain::{ContainerId, ContainerSpec};

/// A container runtime, as far as a build's one container needs it.
pub trait ContainerRuntime {
    /// The running container `spec` names: the one already running under its name, else one
    /// started from its image with exactly its mounts and caches.
    fn ensure(&self, spec: &ContainerSpec) -> Result<ContainerId, PortError>;

    /// The command that runs `argv` inside container `id`, in `dir`, with exactly `env`: built,
    /// never started, so the caller runs it as it runs any other process.
    fn exec(
        &self,
        id: &ContainerId,
        dir: &Path,
        env: &[(String, String)],
        argv: &[String],
    ) -> Command;

    /// Ends container `id`. A container already gone is ended quietly.
    fn end(&self, id: &ContainerId) -> Result<(), PortError>;
}

#[cfg(test)]
mod tests;
