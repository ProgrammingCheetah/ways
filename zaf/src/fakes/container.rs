//! The in-memory container runtime: containers by name, replaced when a spec asks for another
//! image or other mounts, and every `ensure`, `exec`, `signal` and `end` recorded. Its `ensure` refuses a
//! bind mount whose host path is missing, as podman does (0.6.3 D71). Its probe answers from
//! what a test arranged: the runtime there and rootless, and only the images added. With
//! `adapters::container::CliRuntime` it is the vocabulary's `runtime.adapter`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::domain::{ContainerId, ContainerSpec, ImageRef, ProcessGroup, StopSignal};
use crate::ports::{
    ContainerProbe, ContainerRuntime, PortError, Probes, passable, refuse_group, with_only,
};

/// One call on the port, as the fake got it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContainerCall {
    /// `ensure` of this spec.
    Ensure(ContainerSpec),
    /// `exec` of argv in a container, in a folder, with an environment.
    Exec {
        /// The container.
        id: ContainerId,
        /// The folder inside.
        dir: PathBuf,
        /// The environment, exactly as given.
        env: Vec<(String, String)>,
        /// The words run.
        argv: Vec<String>,
    },
    /// `signal` of a process group inside a container.
    Signal {
        /// The container.
        id: ContainerId,
        /// The group signalled.
        group: ProcessGroup,
        /// The signal sent.
        sig: StopSignal,
    },
    /// `end` of a container.
    End(ContainerId),
}

/// A container runtime a test arranges and reads: the containers running, and the calls made.
#[derive(Debug, Default)]
pub struct FakeContainerRuntime {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    running: Vec<(ContainerSpec, ContainerId)>,
    made: usize,
    calls: Vec<ContainerCall>,
    /// The runtime is not installed, or does not answer.
    no_runtime: bool,
    /// The runtime runs rootful.
    rootful: bool,
    /// The images there, each with what runs inside it.
    images: Vec<(ImageRef, Inside)>,
}

/// What runs inside an image a test puts on the fake: whether `claude --version` and
/// `zaf --version` exit 0 there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inside {
    /// `claude --version` runs.
    pub claude: bool,
    /// `zaf --version` runs.
    pub zaf: bool,
}

impl Inside {
    /// An image a build can run in: both run.
    pub const BOTH: Self = Self {
        claude: true,
        zaf: true,
    };
}

impl State {
    /// Starts a new container of `spec`, with the next id.
    fn start(&mut self, spec: &ContainerSpec) -> ContainerId {
        self.made += 1;
        let id = ContainerId::from(format!("fake-{}", self.made));
        self.running.push((spec.clone(), id.clone()));
        id
    }
}

impl FakeContainerRuntime {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Leaves a container of `spec` running, as a build that crashed would; its id. Not a call.
    pub fn leave(&self, spec: &ContainerSpec) -> ContainerId {
        self.state().start(spec)
    }

    /// The containers running, each with the spec it was made from, oldest first.
    pub fn running(&self) -> Vec<(ContainerSpec, ContainerId)> {
        self.state().running.clone()
    }

    /// Every call made, in order.
    pub fn calls(&self) -> Vec<ContainerCall> {
        self.state().calls.clone()
    }

    /// Takes the runtime away: not installed, or not answering.
    pub fn remove_runtime(&self) {
        self.state().no_runtime = true;
    }

    /// Makes the runtime run rootful; it runs rootless until then.
    pub fn run_rootful(&self) {
        self.state().rootful = true;
    }

    /// Puts `image` on the runtime, with what runs inside it; until then the image is missing.
    pub fn add_image(&self, image: &ImageRef, inside: Inside) {
        let mut state = self.state();
        state.images.retain(|(there, _)| there != image);
        state.images.push((image.clone(), inside));
    }
}

/// Answers as the CLI adapter does: nothing without a runtime, nothing inside a missing image.
impl ContainerProbe for FakeContainerRuntime {
    fn probe(&self, image: &ImageRef) -> Probes {
        let state = self.state();
        if state.no_runtime {
            return Probes::default();
        }
        let inside = state
            .images
            .iter()
            .find(|(there, _)| there == image)
            .map(|(_, inside)| *inside);
        Probes {
            runtime: true,
            rootless: Some(!state.rootful),
            image: inside.is_some(),
            claude: inside.is_some_and(|inside| inside.claude),
            zaf: inside.is_some_and(|inside| inside.zaf),
        }
    }
}

impl ContainerRuntime for FakeContainerRuntime {
    fn ensure(&self, spec: &ContainerSpec) -> Result<ContainerId, PortError> {
        let mut state = self.state();
        state.calls.push(ContainerCall::Ensure(spec.clone()));
        // As podman does: a bind mount whose host path is not there is refused, nothing run.
        if let Some(missing) = spec.mounts.iter().find(|mount| !mount.host.exists()) {
            return Err(PortError::Backend(format!(
                "invalid mount config for type \"bind\": bind source path does not exist: {}",
                missing.host.display()
            )));
        }
        let found = state
            .running
            .iter()
            .position(|(running, _)| running.name == spec.name);
        if let Some(at) = found {
            let (running, id) = &state.running[at];
            // Least privilege (ruling #1663): one from another image or with other mounts is
            // ended and made again, never reused.
            if running.image == spec.image
                && same_items(&running.mounts, &spec.mounts)
                && same_items(&running.caches, &spec.caches)
            {
                return Ok(id.clone());
            }
            state.running.remove(at);
        }
        Ok(state.start(spec))
    }

    /// Runs argv on the host in `dir` with exactly `env`, as the real runtime does inside: the
    /// values in the command's environment, never on its command line.
    fn exec(
        &self,
        id: &ContainerId,
        dir: &Path,
        env: &[(String, String)],
        argv: &[String],
    ) -> Command {
        self.state().calls.push(ContainerCall::Exec {
            id: id.clone(),
            dir: dir.to_owned(),
            env: env.to_vec(),
            argv: argv.to_vec(),
        });
        let words = with_only(env, argv);
        let mut command = Command::new(&words[0]);
        command.args(&words[1..]).current_dir(dir);
        command.envs(passable(env).map(|(name, value)| (name, value)));
        command
    }

    fn signal(
        &self,
        id: &ContainerId,
        group: ProcessGroup,
        sig: StopSignal,
    ) -> Result<(), PortError> {
        refuse_group(group)?;
        self.state().calls.push(ContainerCall::Signal {
            id: id.clone(),
            group,
            sig,
        });
        Ok(())
    }

    fn end(&self, id: &ContainerId) -> Result<(), PortError> {
        let mut state = self.state();
        state.calls.push(ContainerCall::End(id.clone()));
        // As podman and docker do, a container's name is taken wherever its id is.
        state
            .running
            .retain(|(spec, running)| running != id && spec.name.as_str() != id.as_str());
        Ok(())
    }
}

/// Whether `a` and `b` hold the same items, in any order.
fn same_items<T: PartialEq>(a: &[T], b: &[T]) -> bool {
    a.len() == b.len()
        && a.iter().all(|item| b.contains(item))
        && b.iter().all(|item| a.contains(item))
}
