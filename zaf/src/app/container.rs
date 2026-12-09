//! What a build's container holds (0.6.1 D13): its name, its image and caches from
//! `[container]`, and only the mounts the instances work in. The vocabulary's `container.spec`,
//! which provides `spec.mounts`.
//!
//! Least privilege decides the list (QA C5): each path is read from the module that owns it,
//! never derived here, and nothing else of the state folder is mounted. The runtime's own
//! socket never is, even where a path of the list would hold it: a mount that would is left out.
//!
//! A profile's folder is never mounted (0.6.3 D69): at the build's start each profile the build
//! uses is copied, without its login, into `<state>/container/profiles/<p>/`, and the copy is
//! what the container mounts, at the profile's own path: the instance's `CLAUDE_CONFIG_DIR` and
//! own HOME name that path, and the copy is what it finds there. Every bind source exists before
//! the runtime is asked (D71):
//! [`prepared_spec`] makes what is missing.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::app::brief::BRIEFS_DIR;
use crate::app::broker::BROKER_DIR;
use crate::app::isolate::copied_instructions;
use crate::app::local_ci::checkouts_dir;
use crate::app::profile::CREDENTIALS_FILE;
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

/// The folder under the state folder that holds what only the container uses.
const CONTAINER_DIR: &str = "container";

/// The folder, under [`CONTAINER_DIR`], that holds the copies of the profiles.
const PROFILE_COPIES_DIR: &str = "profiles";

/// What of a profile's copy code in the container may read but never write.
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
/// folder (read-only: the socket in it still takes calls, and nothing in the container can put
/// another in its place), the briefs folder (read-only; `runs/` never), the zaf binary (read-only) and the copies of the profile folders
/// ([`profile_copy_dir`]; `settings.json` and `CLAUDE.md` read-only), each at its profile's own
/// path, never the real folders nor the login; nothing else of `.zaf/`, and never the runtime's
/// own socket.
///
/// A project without `[container]` has no image, so its spec names an empty one, which the
/// runtime refuses before it runs anything.
pub fn container_spec(composition: &Composition, version: &str) -> ContainerSpec {
    spec_on(composition, version, &Host::current())
}

/// [`container_spec`] made ready to ensure: the profiles copied, and every bind source there (D71).
/// A folder is made as a folder; any other source that is missing is made as an empty file, in a
/// folder made for it.
pub fn prepared_spec(composition: &Composition, version: &str) -> io::Result<ContainerSpec> {
    prepared_on(composition, version, &Host::current())
}

/// [`prepared_spec`] on `host`.
fn prepared_on(composition: &Composition, version: &str, host: &Host) -> io::Result<ContainerSpec> {
    for profile in profiles(composition) {
        copy_profile(
            &composition.profile_dir(profile),
            &profile_copy_dir(composition, profile),
        )?;
    }
    let spec = spec_on(composition, version, host);
    let folders = mounts(composition, host).folders;
    for mount in &spec.mounts {
        make_source(&mount.host, folders.contains(&mount.host))?;
    }
    Ok(spec)
}

/// Where the container's copy of `profile` lies: `<state>/container/profiles/<profile>`.
pub fn profile_copy_dir(composition: &Composition, profile: Profile) -> PathBuf {
    composition
        .state_dir()
        .join(CONTAINER_DIR)
        .join(PROFILE_COPIES_DIR)
        .join(profile.to_string())
}

/// Brings the copy at `copy` up to the profile at `home`, in place: the folder is never removed,
/// since a running container holds it. Nothing is copied that links elsewhere, and never a login
/// (a link to the host's Claude home, or a file of that name): credentials do not reach the
/// container (D69). A login the copy holds already is taken out.
///
/// The copy is mounted writable, so zaf never follows a link in it: a link, or anything that is not
/// a folder, where a folder goes is taken out first, and so is anything that is not a plain file
/// where a file goes (a link to a host file planted by code in the container is removed, never
/// written through). A file is opened without following a link.
fn copy_profile(home: &Path, copy: &Path) -> io::Result<()> {
    folder_in_place(copy)?;
    match fs::remove_file(copy.join(CREDENTIALS_FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let entries = match fs::read_dir(home) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if name == CREDENTIALS_FILE {
            continue;
        }
        let (from, to) = (entry.path(), copy.join(&name));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_profile(&from, &to)?;
        } else if kind.is_file() {
            copy_file(&from, &to)?;
        }
    }
    Ok(())
}

/// Makes `path` a folder of its own: one there is kept, and anything else there (a link to a
/// folder elsewhere, a file) is taken out, never followed.
fn folder_in_place(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => Ok(()),
        Ok(_) => {
            fs::remove_file(path)?;
            fs::create_dir(path)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => fs::create_dir_all(path),
        Err(error) => Err(error),
    }
}

/// Writes the file `from` to `to`: a plain file there is written over in place, so a container
/// that binds it sees the new text; anything else there is taken out first, never followed. The
/// file is opened without following a link, and a new one only when nothing is there, so a link
/// planted in between fails the copy instead of being written through.
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut open = fs::OpenOptions::new();
    open.write(true).custom_flags(libc::O_NOFOLLOW);
    match fs::symlink_metadata(to) {
        Ok(found) if found.is_file() => open.truncate(true),
        Ok(found) if found.is_dir() => {
            fs::remove_dir_all(to)?;
            open.create_new(true)
        }
        Ok(_) => {
            fs::remove_file(to)?;
            open.create_new(true)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => open.create_new(true),
        Err(error) => return Err(error),
    };
    let mut source = fs::File::open(from)?;
    let mut target = open.open(to)?;
    io::copy(&mut source, &mut target)?;
    target.set_permissions(source.metadata()?.permissions())
}

/// Makes the bind source `path` when it is missing: a folder, or an empty file in its folder.
fn make_source(path: &Path, folder: bool) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    if folder {
        return fs::create_dir_all(path);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(drop)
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
        .list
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
fn mounts(composition: &Composition, host: &Host) -> Mounts {
    let mut mounts = Mounts::default();
    mounts.add_folder(composition.workspaces_dir(), false);
    mounts.add_folder(checkouts_dir(composition), false);
    let root = composition.root();
    for dir in VCS_DIRS
        .map(|name| root.join(name))
        .iter()
        .filter(|d| d.is_dir())
    {
        mounts.add_folder(dir.clone(), false);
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
    // The briefs hold no key, so they are read-only in the container; `runs/` holds the launch
    // keys and is never mounted (D72).
    mounts.add_folder(composition.state_dir().join(BRIEFS_DIR), true);
    mounts.add_folder(composition.state_dir().join(BROKER_DIR), true);
    mounts.add(host.zaf.clone(), true);
    for profile in profiles(composition) {
        let home = composition.profile_dir(profile);
        let copy = profile_copy_dir(composition, profile);
        // At the profile's own path: the instance's `CLAUDE_CONFIG_DIR`, its own HOME and every
        // path the profile's files name (a plugin's `installPath`) are the copy inside (D69).
        mounts.add_folder_at(copy.clone(), home.clone(), false);
        // Only what the profile holds: one that was not generated has nothing to mount.
        for name in PROFILE_READ_ONLY {
            if home.join(name).is_file() {
                mounts.add_at(copy.join(name), home.join(name), true);
            }
        }
    }
    mounts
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

/// The mounts gathered so far, in order, each host path once, and which of them are folders.
#[derive(Debug, Default)]
struct Mounts {
    list: Vec<Mount>,
    folders: BTreeSet<PathBuf>,
}

impl Mounts {
    /// Adds `host` at its own path, unless it is there already.
    fn add(&mut self, host: PathBuf, read_only: bool) {
        self.push(host, None, read_only);
    }

    /// Adds `host`, a folder, at its own path, unless it is there already.
    fn add_folder(&mut self, host: PathBuf, read_only: bool) {
        self.folders.insert(host.clone());
        self.add(host, read_only);
    }

    /// Adds `host` at `at` inside, unless it is there already.
    fn add_at(&mut self, host: PathBuf, at: PathBuf, read_only: bool) {
        self.push(host, Some(at), read_only);
    }

    /// Adds `host`, a folder, at `at` inside, unless it is there already.
    fn add_folder_at(&mut self, host: PathBuf, at: PathBuf, read_only: bool) {
        self.folders.insert(host.clone());
        self.add_at(host, at, read_only);
    }

    fn push(&mut self, host: PathBuf, at: Option<PathBuf>, read_only: bool) {
        if !self.list.iter().any(|mount| mount.host == host) {
            self.list.push(Mount {
                host,
                read_only,
                at,
            });
        }
    }
}

#[cfg(test)]
mod tests;
