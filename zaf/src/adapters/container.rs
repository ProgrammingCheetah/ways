//! CliRuntime: the [`ContainerRuntime`] port over podman's or docker's command line, which
//! speak the same words for all zaf asks of them (0.6.1 D13). With
//! [`crate::fakes::FakeContainerRuntime`] it is the vocabulary's `runtime.adapter`.
//!
//! - `ensure` reads the container of the spec's name with `container inspect`. One that runs
//!   from the spec's image with exactly its mounts is returned as it is. Any other (stopped,
//!   from another image, or mounting anything else) is removed and a new one is run: a container
//!   a crashed build left is never reused with wider mounts (ruling #1663, least privilege).
//! - The image a container was run from is read from the `zaf.image` label zaf sets on it, since
//!   a runtime reports the image it resolved (podman names `alpine` `docker.io/library/alpine`).
//!   Code inside the container cannot change its labels: it never gets the runtime's socket.
//! - A bind mount sits at its host path inside, or where the spec names (a profile's copy sits
//!   at the profile's own path, 0.6.3 D69), and then a container is reused only when it binds
//!   that very host path there; a cache volume sits at `/caches/<name>` ([`CACHE_ROOT`]).
//! - `exec` names each variable with a bare `--env NAME` and sets its value in the client's own
//!   environment, so no value is on a command line. Inside, every other variable is unset before
//!   argv runs, so argv sees exactly the given environment and neither the image's nor the
//!   runtime's own.
//! - `signal` runs the shell's `kill` on the group through `exec`.
//! - Every value from the spec is checked before it reaches argv: a name or image that reads as
//!   an option, a mount path with a comma (which would add a `--mount` field) or a relative one,
//!   and a volume name the runtimes would not accept are refused.
//! - It is also doctor's [`crate::ports::ContainerProbe`] (the vocabulary's `container.probe`),
//!   asked with the same command line; see `probe`.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::domain::{ContainerId, ContainerSpec, ProcessGroup, RuntimeKind, StopSignal};
use crate::ports::{ContainerRuntime, PortError, passable, refuse_group, with_only};

/// Where a cache volume sits inside the container: `/caches/<name>`.
pub const CACHE_ROOT: &str = "/caches";

/// The label that records the image zaf ran a container from.
const IMAGE_LABEL: &str = "zaf.image";

/// The words both runtimes print for a container they do not have.
const NO_SUCH_CONTAINER: &str = "no such container";

/// What `kill` prints for a group with no process left.
const NO_SUCH_PROCESS: &str = "no such process";

/// The container runtime over the podman or docker command line.
#[derive(Debug, Clone)]
pub struct CliRuntime {
    program: PathBuf,
    /// The zaf binary a probe mounts into the image, as a build's container mounts it; none
    /// probes the `zaf` on the image's own PATH.
    zaf: Option<PathBuf>,
}

impl CliRuntime {
    /// The runtime `kind` names, run as its program from PATH (`podman` or `docker`).
    pub fn new(kind: RuntimeKind) -> Self {
        Self {
            program: PathBuf::from(kind.to_string()),
            zaf: None,
        }
    }

    /// The runtime run as the program at `program`, which speaks podman's and docker's words: a
    /// fake one in tests.
    pub fn with_program(program: &Path) -> Self {
        Self {
            program: program.to_owned(),
            zaf: None,
        }
    }

    /// This runtime, its probe mounting the zaf binary at `zaf` (read-only, at its host path)
    /// and running that inside the image.
    #[must_use]
    pub fn probing_zaf(mut self, zaf: &Path) -> Self {
        self.zaf = Some(zaf.to_owned());
        self
    }

    /// Runs the program with `args` to its end: its stdout on success, else its stderr.
    fn run(&self, args: &[OsString]) -> Result<Result<String, String>, PortError> {
        let mut command = Command::new(&self.program);
        command.args(args);
        self.finish(command)
    }

    /// Runs `command`, a call of the program, to its end, as [`Self::run`] does.
    fn finish(&self, mut command: Command) -> Result<Result<String, String>, PortError> {
        // A process group of its own, so a Ctrl-C meant for zaf does not cut a call short.
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let output = command.output().map_err(|error| {
            PortError::Unavailable(format!("{}: {error}", self.program.display()))
        })?;
        if output.status.success() {
            Ok(Ok(String::from_utf8_lossy(&output.stdout).into_owned()))
        } else {
            Ok(Err(String::from_utf8_lossy(&output.stderr)
                .trim()
                .to_owned()))
        }
    }

    /// The program as zaf's own PATH finds it: `exec`'s command carries the container's
    /// variables, and a `PATH` among them must not choose which runtime runs.
    fn resolved_program(&self) -> PathBuf {
        if self.program.components().count() > 1 {
            return self.program.clone();
        }
        std::env::var_os("PATH")
            .and_then(|path| {
                std::env::split_paths(&path)
                    .map(|folder| folder.join(&self.program))
                    .find(|candidate| candidate.is_file())
            })
            .unwrap_or_else(|| self.program.clone())
    }

    /// The `exec` that sends `sig` to `group` inside container `id`, with the shell's own `kill`:
    /// an image need not ship a `kill` program.
    fn kill_command(&self, id: &ContainerId, group: ProcessGroup, sig: StopSignal) -> Command {
        let name = match sig {
            StopSignal::Term => "TERM",
            StopSignal::Kill => "KILL",
        };
        let kill = format!("kill -s {name} -- -{}", group.0);
        let argv = ["/bin/sh".to_owned(), "-c".to_owned(), kill];
        self.exec(id, Path::new("/"), &[], &argv)
    }

    /// The failure of `<program> <verb>` with its stderr.
    fn failed(&self, verb: &str, stderr: &str) -> PortError {
        PortError::Backend(format!("{} {verb}: {stderr}", self.program.display()))
    }

    /// The container named `name` as the runtime reports it, or none.
    fn inspect(&self, name: &str) -> Result<Option<Inspected>, PortError> {
        let args = ["container", "inspect", name].map(OsString::from);
        match self.run(&args)? {
            Ok(stdout) => {
                let mut found: Vec<Inspected> = serde_json::from_str(&stdout).map_err(|error| {
                    self.failed("container inspect", &format!("unreadable output: {error}"))
                })?;
                Ok((!found.is_empty()).then(|| found.swap_remove(0)))
            }
            Err(stderr) if is_no_such_container(&stderr) => Ok(None),
            Err(stderr) => Err(self.failed("container inspect", &stderr)),
        }
    }

    /// Runs a new container from `spec`, kept alive until it is ended; its id.
    fn start(&self, spec: &ContainerSpec) -> Result<ContainerId, PortError> {
        let mut args: Vec<OsString> = ["run", "--detach", "--name", spec.name.as_str()]
            .map(OsString::from)
            .into();
        args.push("--label".into());
        args.push(format!("{IMAGE_LABEL}={}", spec.image).into());
        for mount in &spec.mounts {
            let (src, dst) = (mount.host.display(), mount.inside().display());
            let readonly = if mount.read_only { ",readonly" } else { "" };
            args.push("--mount".into());
            args.push(format!("type=bind,src={src},dst={dst}{readonly}").into());
        }
        for cache in &spec.caches {
            args.push("--mount".into());
            args.push(format!("type=volume,src={cache},dst={CACHE_ROOT}/{cache}").into());
        }
        args.extend(["--entrypoint", "sleep", spec.image.as_str(), "infinity"].map(OsString::from));
        match self.run(&args)? {
            Ok(stdout) => stdout
                .lines()
                .map(str::trim)
                .rfind(|line| !line.is_empty())
                .map(ContainerId::from)
                .ok_or_else(|| self.failed("run", "printed no container id")),
            Err(stderr) => Err(self.failed("run", &stderr)),
        }
    }
}

impl ContainerRuntime for CliRuntime {
    fn ensure(&self, spec: &ContainerSpec) -> Result<ContainerId, PortError> {
        refuse_unsafe(spec)?;
        if let Some(found) = self.inspect(spec.name.as_str())? {
            if found.serves(spec) {
                return Ok(ContainerId::from(found.id));
            }
            self.end(&ContainerId::from(found.id))?;
        }
        self.start(spec)
    }

    fn exec(
        &self,
        id: &ContainerId,
        dir: &Path,
        env: &[(String, String)],
        argv: &[String],
    ) -> Command {
        let mut command = Command::new(self.resolved_program());
        command.args(["exec", "--interactive", "--workdir"]);
        command.arg(dir);
        for (name, value) in passable(env) {
            command.args(["--env", name]);
            command.env(name, value);
        }
        command.arg(id.as_str());
        command.args(with_only(env, argv));
        command
    }

    fn signal(
        &self,
        id: &ContainerId,
        group: ProcessGroup,
        sig: StopSignal,
    ) -> Result<(), PortError> {
        refuse_group(group)?;
        match self.finish(self.kill_command(id, group, sig))? {
            Ok(_) => Ok(()),
            Err(stderr) if is_gone(&stderr) => Ok(()),
            Err(stderr) => Err(self.failed("exec kill", &stderr)),
        }
    }

    fn end(&self, id: &ContainerId) -> Result<(), PortError> {
        let args = ["rm", "--force", id.as_str()].map(OsString::from);
        match self.run(&args)? {
            Ok(_) => Ok(()),
            Err(stderr) if is_no_such_container(&stderr) => Ok(()),
            Err(stderr) => Err(self.failed("rm", &stderr)),
        }
    }
}

/// Whether a `kill`'s stderr says there is nothing left to signal.
fn is_gone(stderr: &str) -> bool {
    is_no_such_container(stderr) || stderr.to_lowercase().contains(NO_SUCH_PROCESS)
}

/// Whether a runtime's stderr says the container it was asked about does not exist.
fn is_no_such_container(stderr: &str) -> bool {
    stderr.to_lowercase().contains(NO_SUCH_CONTAINER)
}

/// Refuses a spec any of whose values would not reach the runtime as the value it is.
fn refuse_unsafe(spec: &ContainerSpec) -> Result<(), PortError> {
    let refuse = |what: &str| Err(PortError::Rejected(format!("container spec: {what}")));
    if !is_runtime_name(spec.name.as_str()) {
        return refuse(&format!("the name `{}` is not a container name", spec.name));
    }
    let image = spec.image.as_str();
    if !is_image_ref(image) {
        return refuse(&format!("the image `{image}` is not an image reference"));
    }
    for path in spec
        .mounts
        .iter()
        .flat_map(|mount| [mount.host.as_path(), mount.inside()])
    {
        if !is_mount_path(path) {
            let path = path.display();
            return refuse(&format!(
                "the mount `{path}` is not an absolute UTF-8 path without a comma"
            ));
        }
    }
    if let Some(cache) = spec
        .caches
        .iter()
        .find(|cache| !is_runtime_name(cache.as_str()))
    {
        return refuse(&format!("the cache `{cache}` is not a volume name"));
    }
    Ok(())
}

/// Whether `image` reaches the runtime as an image reference, never as an option or two words.
fn is_image_ref(image: &str) -> bool {
    !image.is_empty() && !image.starts_with('-') && !image.contains(char::is_whitespace)
}

/// Whether `path` can be a `--mount` field's value: absolute UTF-8, with no comma (which would
/// add a field) and no newline.
fn is_mount_path(path: &Path) -> bool {
    path.is_absolute()
        && path
            .to_str()
            .is_some_and(|text| !text.contains([',', '\n']))
}

/// A name both runtimes take for a container or a volume: `[A-Za-z0-9][A-Za-z0-9_.-]*`.
fn is_runtime_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && chars.all(|char| char.is_ascii_alphanumeric() || matches!(char, '_' | '.' | '-'))
}

/// A container as `container inspect` reports it, in the fields podman and docker share.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Inspected {
    id: String,
    state: InspectedState,
    config: InspectedConfig,
    mounts: Option<Vec<InspectedMount>>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectedState {
    running: bool,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectedConfig {
    labels: Option<BTreeMap<String, String>>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct InspectedMount {
    #[serde(rename = "Type")]
    kind: String,
    name: Option<String>,
    source: Option<String>,
    destination: String,
    #[serde(rename = "RW")]
    read_write: bool,
}

/// A mount as compared: its kind, its volume's name, where it sits inside, and whether code
/// there may write it.
type MountKey = (String, Option<String>, String, bool);

impl Inspected {
    /// Whether this container is the one `spec` asks for: running, from its image, with exactly
    /// its mounts and caches.
    fn serves(&self, spec: &ContainerSpec) -> bool {
        let image = self
            .config
            .labels
            .as_ref()
            .and_then(|labels| labels.get(IMAGE_LABEL));
        self.state.running && image.map(String::as_str) == Some(spec.image.as_str()) && {
            let mut found: Vec<MountKey> = self
                .mounts
                .iter()
                .flatten()
                .map(|mount| {
                    let name = (mount.kind == "volume")
                        .then(|| mount.name.clone())
                        .flatten();
                    let at = mount.destination.clone();
                    (mount.kind.clone(), name, at, mount.read_write)
                })
                .collect();
            found.sort();
            found == wanted_mounts(spec) && self.binds_sources_of(spec)
        }
    }

    /// Whether each of `spec`'s mounts that sits elsewhere than its host path is bound from that
    /// host path. Every other mount sits at its source, so where it sits says what it mounts;
    /// one that does not must not be served by another folder at that place, such as a profile's
    /// real folder where its copy belongs (D69).
    fn binds_sources_of(&self, spec: &ContainerSpec) -> bool {
        let found = self.mounts.iter().flatten();
        spec.mounts
            .iter()
            .filter(|mount| mount.at.is_some())
            .all(|mount| {
                let at = mount.inside().display().to_string();
                found.clone().any(|bound| {
                    bound.kind == "bind"
                        && bound.destination == at
                        && bound
                            .source
                            .as_deref()
                            .is_some_and(|source| is_bound_from(source, &mount.host))
                })
            })
    }
}

/// Whether a runtime that reports `source` bound `host`: as written, or as it resolves.
fn is_bound_from(source: &str, host: &Path) -> bool {
    let source = Path::new(source);
    source == host || std::fs::canonicalize(host).is_ok_and(|resolved| resolved == source)
}

/// The mounts `spec` asks for, sorted as [`Inspected::serves`] compares them.
fn wanted_mounts(spec: &ContainerSpec) -> Vec<MountKey> {
    let binds = spec.mounts.iter().map(|mount| {
        let at = mount.inside().display().to_string();
        ("bind".to_owned(), None, at, !mount.read_only)
    });
    let caches = spec.caches.iter().map(|cache| {
        let at = format!("{CACHE_ROOT}/{cache}");
        ("volume".to_owned(), Some(cache.to_string()), at, true)
    });
    let mut wanted: Vec<MountKey> = binds.chain(caches).collect();
    wanted.sort();
    wanted
}

mod probe;

#[cfg(test)]
mod tests;
