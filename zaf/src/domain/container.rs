//! The container a build runs its instances and its local CI in: one per build, made from
//! `[container]` and ended when the build stops or finishes (0.6.1 D13).
//!
//! Pure shapes (the vocabulary's `container.shapes`): the runtime that makes and ends a
//! container is a port ([`crate::ports::ContainerRuntime`]), and what a build's container holds
//! is the app's (`app::container::container_spec`).

use std::path::PathBuf;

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
/// workspaces point at their repository by path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Mount {
    /// The path on the host, and inside the container.
    pub host: PathBuf,
    /// Code in the container may read it but never write it.
    pub read_only: bool,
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
