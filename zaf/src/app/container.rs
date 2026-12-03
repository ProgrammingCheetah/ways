//! What a build's container holds (0.6.1 D13): its name, its image and caches from
//! `[container]`, and only the mounts the instances work in. The vocabulary's `container.spec`,
//! which provides `spec.mounts`.
//!
//! Least privilege decides the list (QA C5): each path is read from the module that owns it,
//! never derived here, and nothing else of the state folder is mounted. The runtime's own
//! socket never is, even where a path of the list would hold it: a mount that would is left out.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::app::isolate::copied_instructions;
use crate::app::local_ci::checkouts_dir;
use crate::app::profile::CREDENTIALS_FILE;
use crate::app::spawn::scheduler::broker_socket;
use crate::composition::Composition;
use crate::domain::{
    ContainerId, ContainerName, ContainerSpec, ImageRef, Mount, Profile, without_deleted,
};
use crate::ports::{ContainerRuntime, PortError};

/// A repository's VCS folders at its root: jj's, and git's (jj's store when colocated).
const VCS_DIRS: [&str; 2] = [".jj", ".git"];

/// What of git's folder code in the container may read but never write: a planted hook or
/// `core.hooksPath`/`core.fsmonitor` would run on the host.
const GIT_READ_ONLY: [&str; 2] = ["config", "hooks"];

/// What of a profile's folder code in the container may read but never write.
const PROFILE_READ_ONLY: [&str; 2] = ["settings.json", "CLAUDE.md"];

/// Where podman and docker serve their API on a Linux host, rootful.
const RUNTIME_SOCKETS: [&str; 4] = [
    "/run/docker.sock",
    "/var/run/docker.sock",
    "/run/podman/podman.sock",
    "/var/run/podman/podman.sock",
];

/// The same, under the user's runtime folder (`$XDG_RUNTIME_DIR`, `/run/user/<uid>`), rootless.
const USER_RUNTIME_SOCKETS: [&str; 2] = ["podman/podman.sock", "docker.sock"];

/// The variables that may point a client at a runtime's socket, as `unix://<path>`.
const RUNTIME_HOST_VARS: [&str; 2] = ["DOCKER_HOST", "CONTAINER_HOST"];

/// The container of the build toward `version`: named `zaf-<project>-<version>`, from
/// `[container] image` with its caches. It mounts at their host paths the workspaces folder,
/// the CI checkouts, the repository's VCS folder (`.git/config` and `.git/hooks` read-only), an
/// isolated project's copied `CLAUDE.md` and `CLAUDE.local.md` (read-only), the broker's
/// socket, the zaf binary (read-only), the profile folders (`settings.json` and `CLAUDE.md`
/// read-only) and the Claude login file the profile links to; nothing else of `.zaf/`, and
/// never the runtime's own socket.
///
/// A project without `[container]` has no image, so its spec names an empty one, which the
/// runtime refuses before it runs anything.
pub fn container_spec(composition: &Composition, version: &str) -> ContainerSpec {
    spec_on(composition, version, &Host::current())
}

/// What of the host the spec reads besides the composition: where zaf runs from, and where a
/// container runtime may serve its API.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Host {
    /// The zaf binary.
    zaf: PathBuf,
    /// Every path a runtime's socket may be at.
    runtime_sockets: Vec<PathBuf>,
}

impl Host {
    /// The host zaf runs on now.
    fn current() -> Self {
        let zaf = std::env::current_exe()
            .map(without_deleted)
            .unwrap_or_else(|_| PathBuf::from("zaf"));
        // SAFETY: `getuid` takes nothing and cannot fail.
        let uid = unsafe { libc::getuid() };
        Self {
            zaf,
            runtime_sockets: runtime_sockets(uid, |name| std::env::var_os(name)),
        }
    }
}

/// Every path podman or docker may serve its API on, for the user `uid` with the environment
/// `var` reads: both runtimes', since podman also answers on docker's socket where it stands in.
fn runtime_sockets(uid: u32, var: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut sockets: Vec<PathBuf> = RUNTIME_SOCKETS.iter().map(PathBuf::from).collect();
    let mut user_dirs = vec![PathBuf::from(format!("/run/user/{uid}"))];
    user_dirs.extend(var("XDG_RUNTIME_DIR").map(PathBuf::from));
    for dir in user_dirs {
        sockets.extend(USER_RUNTIME_SOCKETS.iter().map(|socket| dir.join(socket)));
    }
    if let Some(home) = var("HOME") {
        sockets.push(PathBuf::from(home).join(".docker/run/docker.sock"));
    }
    for name in RUNTIME_HOST_VARS {
        let value = var(name).and_then(|value| value.into_string().ok());
        if let Some(path) = value.as_deref().and_then(|v| v.strip_prefix("unix://")) {
            sockets.push(PathBuf::from(path));
        }
    }
    sockets
}

/// The name of the container of the build toward `version`: `zaf-<project>-<version>`.
pub fn container_name(composition: &Composition, version: &str) -> ContainerName {
    let project = &composition.manifest().project.name;
    ContainerName::from(format!("zaf-{project}-{version}"))
}

/// The build's container as the build's stop and its finish end it (Q6): by its name, which
/// podman and docker take wherever they take an id. So the start records nothing, and the
/// container a crashed build left is ended too: its name is worked out on every read.
pub struct BuildContainer<'a> {
    /// The runtime it runs on.
    pub runtime: &'a dyn ContainerRuntime,
    /// Its name ([`container_name`]).
    pub name: ContainerName,
}

impl BuildContainer<'_> {
    /// Ends it; one already gone is ended quietly.
    pub fn end(&self) -> Result<(), PortError> {
        self.runtime.end(&ContainerId::from(self.name.as_str()))
    }
}

/// [`container_spec`] on `host`.
fn spec_on(composition: &Composition, version: &str, host: &Host) -> ContainerSpec {
    let manifest = composition.manifest();
    let section = manifest.container.as_ref();
    let mounts = mounts(composition, host)
        .into_iter()
        .filter(|mount| !holds_a_socket(&mount.host, &host.runtime_sockets))
        .collect();
    ContainerSpec {
        name: container_name(composition, version),
        image: section.map_or_else(|| ImageRef::from(String::new()), |s| s.image.clone()),
        mounts,
        caches: section.map(|s| s.caches.clone()).unwrap_or_default(),
    }
}

/// Every mount the instances work in, a folder before what is mounted read-only inside it, each
/// host path once.
fn mounts(composition: &Composition, host: &Host) -> Vec<Mount> {
    let mut mounts = Mounts::default();
    mounts.add(composition.workspaces_dir(), false);
    mounts.add(checkouts_dir(composition), false);
    let root = composition.root();
    for dir in VCS_DIRS
        .map(|name| root.join(name))
        .iter()
        .filter(|d| d.is_dir())
    {
        mounts.add(dir.clone(), false);
    }
    let git = root.join(".git");
    for name in GIT_READ_ONLY {
        let path = git.join(name);
        if path.exists() {
            mounts.add(path, true);
        }
    }
    for file in copied_instructions(root) {
        mounts.add(file, true);
    }
    mounts.add(broker_socket(composition), false);
    mounts.add(host.zaf.clone(), true);
    for profile in profiles(composition) {
        let dir = composition.profile_dir(profile);
        mounts.add(dir.clone(), false);
        for name in PROFILE_READ_ONLY {
            mounts.add(dir.join(name), true);
        }
        // The login is shared: the profile's file links to the Claude home's, whose path the
        // link holds and which Claude in the container follows (D13: a named, accepted risk).
        if let Some(login) = login_file(&dir) {
            mounts.add(login, false);
        }
    }
    mounts.0
}

/// The profiles a build's instances run with: each role's from `[roles]`, and `build`, the one
/// a role the manifest does not name runs with.
fn profiles(composition: &Composition) -> BTreeSet<Profile> {
    let roles = composition.manifest().roles.values();
    roles
        .map(|role| role.profile)
        .chain([Profile::Build])
        .collect()
}

/// The Claude login file the profile at `dir` links to, as the link names it: the path Claude
/// follows inside the container. None when the profile has no link to an absolute path.
fn login_file(dir: &Path) -> Option<PathBuf> {
    fs::read_link(dir.join(CREDENTIALS_FILE))
        .ok()
        .filter(|target| target.is_absolute())
}

/// Whether mounting `path` would put any of `sockets` in the container: it is one, or a folder
/// that holds one, as written or as either resolves.
fn holds_a_socket(path: &Path, sockets: &[PathBuf]) -> bool {
    let paths = spellings(path);
    sockets.iter().any(|socket| {
        let sockets = spellings(socket);
        paths
            .iter()
            .any(|path| sockets.iter().any(|socket| socket.starts_with(path)))
    })
}

/// `path` as written and, where it is there, as it resolves.
fn spellings(path: &Path) -> Vec<PathBuf> {
    let mut found = vec![path.to_owned()];
    found.extend(
        fs::canonicalize(path)
            .ok()
            .filter(|resolved| resolved != path),
    );
    found
}

/// The mounts gathered so far, in order, each host path once.
#[derive(Debug, Default)]
struct Mounts(Vec<Mount>);

impl Mounts {
    /// Adds `host`, unless it is there already.
    fn add(&mut self, host: PathBuf, read_only: bool) {
        if !self.0.iter().any(|mount| mount.host == host) {
            self.0.push(Mount { host, read_only });
        }
    }
}

#[cfg(test)]
mod tests;
