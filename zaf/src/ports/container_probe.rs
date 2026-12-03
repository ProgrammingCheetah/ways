//! What doctor asks of a container runtime: whether it, its image and the tools a build runs in
//! the image are usable (0.6.1 D13). The vocabulary's `container.probe`.
//!
//! A port of its own, apart from [`super::ContainerRuntime`] (ruling #1536): doctor reads only
//! this, and a build only that (interface segregation).
//!
//! The promise, as task #1620 wrote it:
//! `pub struct Probes { pub runtime: bool, pub rootless: Option<bool>, pub image: bool, pub claude: bool, pub zaf: bool }`
//! and `pub trait ContainerProbe { fn probe(&self, image: &ImageRef) -> Probes; }`.

use crate::domain::ImageRef;

/// What a runtime answered about itself and an image.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Probes {
    /// The runtime runs and answers.
    pub runtime: bool,
    /// Whether the runtime runs rootless; none when the runtime is missing, or does not say.
    pub rootless: Option<bool>,
    /// The image is there, without pulling it.
    pub image: bool,
    /// `claude --version` runs inside the image.
    pub claude: bool,
    /// `zaf --version` runs inside the image, with the zaf binary mounted as a build mounts it.
    pub zaf: bool,
}

/// Reads whether a container runtime and an image are usable.
pub trait ContainerProbe {
    /// Asks the runtime about itself and `image`. An answer that depends on what is missing is
    /// false: no runtime, no image; no image, no `claude` or `zaf` inside it.
    fn probe(&self, image: &ImageRef) -> Probes;
}
