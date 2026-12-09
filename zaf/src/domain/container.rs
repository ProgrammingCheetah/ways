//! The container a build runs its instances and its local CI in: one per build, made from
//! `[container]` and ended when the build stops or finishes (0.6.1 D13).
//!
//! Pure shapes (the vocabulary's `container.shapes`): the runtime that makes and ends a
//! container is a port ([`crate::ports::ContainerRuntime`]), and what a build's container holds
//! is the app's (`app::container::container_spec`).

use std::path::{Path, PathBuf};

use crate::newtype::text_newtype;

text_newtype! {
    /// The id a container runtime gave a running container.
    ContainerId
}

text_newtype! {
    /// A container's name, `zaf-<project>-<version>` for a build's.
    ContainerName
}

text_newtype! {
    /// The image a container runs from, as the runtime names it (`[container] image`).
    ImageRef
}

text_newtype! {
    /// A named volume the runtime keeps between containers, such as a package cache
    /// (`[container] caches`).
    VolumeName
}

/// A process group's number, inside a container or on the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcessGroup(pub i32);

/// The signal a stop sends a process group: the caller chooses, and keeps its own grace between
/// [`StopSignal::Term`] and [`StopSignal::Kill`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopSignal {
    /// SIGTERM: asks the group to end.
    Term,
    /// SIGKILL: ends the group.
    Kill,
}

/// The container runtimes zaf knows; podman when `[container] runtime` names none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Deserialize, strum::Display)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub enum RuntimeKind {
    /// Podman, rootless where the host allows it.
    #[default]
    Podman,
    /// Docker.
    Docker,
}

/// A host folder or file mounted into the container at the same path, since jj and git
/// workspaces point at their repository by path, unless `at` names another.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Mount {
    /// The path on the host, and inside the container unless `at` names another.
    pub host: PathBuf,
    /// Code in the container may read it but never write it.
    pub read_only: bool,
    /// Where it sits inside the container when that is not `host`: a profile's copy sits at the
    /// profile's own path, so every path the profile and its files name holds there (0.6.3 D69).
    pub at: Option<PathBuf>,
}

impl Mount {
    /// Where it sits inside the container: `at`, else its host path.
    pub fn inside(&self) -> &Path {
        self.at.as_deref().unwrap_or(&self.host)
    }
}

/// What a container is made from: its name, its image, and exactly what it mounts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerSpec {
    /// Its name; a running container of this name is the one a build reuses.
    pub name: ContainerName,
    /// The image it runs from.
    pub image: ImageRef,
    /// The host paths it mounts, and nothing else of the host.
    pub mounts: Vec<Mount>,
    /// The named volumes it mounts.
    pub caches: Vec<VolumeName>,
}
