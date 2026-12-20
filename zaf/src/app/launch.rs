//! The one launcher (D9 of 0.6.1): every instance starts through `zaf launch <role> --dir
//! <workspace> --prompt <text>`.
//!
//! The launcher takes the profile, model, effort and turns from `[roles.<role>]` through the
//! role's runner line (`{model}`, `{effort}`, `{turns}`), with `{root}` set to the workspace, so
//! the line names no project root to add (QA C7). It builds the environment from
//! `[environment.instances]` ([`environment_for`] with [`Consumer::Instances`]), the role's `ZAF_`
//! variables, `ZAF_BROKER` and a new launch key ([`LaunchKey`]); every inherited `ZAF_` variable
//! and every `token_env` name is left out, so an instance holds no token and claims no one
//! else's run.
//!
//! The key reaches the broker through the launch record alone (#1574): the launcher writes
//! `<state>/runs/<run>/launch.toml`, mode 600, in the shape [`LaunchRecord`] defines, and sends
//! nothing to the socket. The record names the phase run folder the launcher inherited as
//! `ZAF_RUN`, when it had one, so the broker runs the instance's verbs in that phase run (#1791).
//! A role with no zaf tools, the keeper, gets no key, no record and no
//! broker, and still the instance environment with every `token_env` name left out (#1510).
//!
//! When zaf has a login ([`token_for_launch`]), the runner alone gets it (0.6.3 E10, D57), the
//! keeper's ([`launch_captured`]) as any other ([`runner_env`]):
//! `CLAUDE_CODE_OAUTH_TOKEN` and `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1`, with the API key variables
//! removed. zaf's own environment never holds the token. A container's runner gets them in the
//! `env` slice of the runtime's `exec`.
//!
//! The runner line starts in a process group of its own, recorded in the launch's run folder and
//! in the phase run folder `ZAF_RUN` names (D14), so a stop reaches it. The launcher then waits
//! for its end, and marks the launch ended beside its record ([`end_launch`]), so its key names
//! nothing once the instance is gone. Who calls it is other tasks'.
//!
//! Before it makes or starts anything, the launcher refuses while the build's stop mark is there
//! (D14 step 1) and, for a role with zaf tools, when no broker answers on its socket (D10, QA C4);
//! either refusal names its cause and `zaf spawn start`. The keeper needs no broker (#1510).
//!
//! With `[container]` set, the runner line runs inside the build's container (D13): the runtime
//! `ensure`s the container [`container_spec`] names for the build's version, idempotent by name
//! (ruling #1530), so every launch of one build enters the same one, and the line runs there
//! through the runtime's `exec`, in the workspace's host path, with exactly the environment above.
//! The launcher reaches the runtime through its port alone. The keeper's captured launch
//! ([`launch_captured`]) takes the same path (#2198).
//!
//! Ending the runtime's client on the host leaves the instance running inside, so the shell that
//! runs the line there first prints its process group on stderr (an exec'd process leads a group
//! of its own), and the launcher records it beside the host group (D74), for a time bound and a
//! task stop to signal through the port ([`signal_inside`]). The rest of stderr is passed on.
//!
//! In 0.6.1's plan this module is `launch.working`, the working launcher (#1672), which its
//! refusals and every task that moves an instance to it wait for.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::adapters::runner::{ERRORS_FILE, REPORT_FILE, single_quote};
use crate::app::actions::{RunVars, run_vars};
use crate::app::ask::KEEPER_ROLE;
use crate::app::broker::{BrokerError, LaunchKey, LaunchRecord, end_launch, socket_in};
use crate::app::chair::ReleaseVersion;
use crate::app::container::container_spec;
use crate::app::environment::{Consumer, Env, environment_for};
use crate::app::login::token_for_launch;
use crate::app::release::ReleaseFolder;
use crate::app::releases::{Releases, ResolveError};
use crate::app::schedule::gather::integration_branch_of;
use crate::app::schedule::record::{
    InsideGroup, TASK_FILE, inside_groups, record_group, record_inside_group, record_led_group,
};
use crate::app::spawn::stop::mark::stopped;
use crate::app::spawn::{launch_size, slug};
use crate::composition::{Composition, CompositionError};
use crate::domain::{
    ContainerId, DocumentSignature, Instance, Pid, ProcessGroup, Profile, Release, ReleaseNumber,
    RepoPath, RoleName, SignatureState, StopSignal, TicketId, VersionState,
};
use crate::manifest::{RoleSection, ToolName};
use crate::ports::{
    ContainerRuntime, GIT_CONFIG_COUNT, INSTANCE_VAR, PortError, RUN_VAR, RunRequest, SIZE_VAR,
    host_git_config_env,
};

/// The variable an instance's `zaf mcp` reads its launch key from (I9).
pub const KEY_VAR: &str = "ZAF_KEY";

/// The variable an instance's `zaf mcp` reads the broker's socket from (I9).
pub const BROKER_VAR: &str = "ZAF_BROKER";

/// The variable the runner reads zaf's model token from.
const TOKEN_VAR: &str = "CLAUDE_CODE_OAUTH_TOKEN";

/// The variable that makes the runner keep the token from the processes it starts.
const SCRUB_VAR: &str = "CLAUDE_CODE_SUBPROCESS_ENV_SCRUB";

/// The variables that would log the runner in some other way than with zaf's token.
const API_KEY_VARS: [&str; 2] = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"];

/// The release the build builds toward, kept for the instance when zaf runs with one.
const VERSION_VAR: &str = crate::app::actions::VERSION_VAR;

/// What opens the name of every zaf variable: an instance gets the role's alone.
const ZAF_PREFIX: &str = "ZAF_";

/// The folder of the run folders, under the state folder.
const RUNS: &str = "runs";

/// What opens the line the shell inside the container prints its process group on.
const GROUP_MARK: &str = "zaf-inside-group";

/// How long the launcher waits for the last of a containerised instance's stderr once it ended:
/// a process it left behind may hold the pipe open.
const RELAY_WAIT: Duration = Duration::from_secs(2);

/// One instance to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    /// The role it runs, whose `[roles.<role>]` gives the profile, model, effort and turns.
    pub role: RoleName,
    /// The instance it is.
    pub instance: Instance,
    /// The ticket it works on: its task, or its epic for a launch on a whole epic.
    pub task: TicketId,
    /// The workspace it works in.
    pub dir: PathBuf,
    /// The prompt it starts on.
    pub prompt: String,
}

/// A launch that ran to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launched {
    /// The launch's run folder, which holds its record and its `groups`.
    pub run: PathBuf,
    /// The runner's exit code; `-1` for one ended by a signal.
    pub exit: i32,
}

/// Why an instance was not started.
#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    /// No broker answers on the socket, so the instance would have no tools (QA C4).
    #[error(
        "no broker answers on {}: nothing starts; zaf spawn start starts the scheduler, which serves it",
        .socket.display()
    )]
    NoBroker {
        /// The socket asked.
        socket: PathBuf,
    },
    /// The build is stopped (`<state>/build.stopped`); `zaf spawn start` starts it again.
    #[error("{why}")]
    Stopped {
        /// The mark's own line: what stopped it, and the way on ([`Stopped::why`]).
        why: String,
    },
    /// A launch into the build's container with no `ZAF_VERSION`, which names the container.
    #[error("no build version to name the container by: set {VERSION_VAR}")]
    NoVersion,
    /// The container runtime could not run the build's container.
    #[error("the build's container: {0}")]
    Container(#[from] PortError),
    /// The role's runner or profile could not be built from the manifest.
    #[error(transparent)]
    Composition(#[from] CompositionError),
    /// zaf has a login and could not read its token.
    #[error("zaf's login: {0}")]
    Login(PortError),
    /// The run folder, the record or the process could not be made.
    #[error("launch: {0}")]
    Io(#[from] std::io::Error),
}

impl From<BrokerError> for LaunchError {
    fn from(error: BrokerError) -> Self {
        match error {
            BrokerError::Io(error) => Self::Io(error),
            record @ BrokerError::Record { .. } => Self::Io(io::Error::other(record.to_string())),
        }
    }
}

/// Starts the instance `request` names and waits for its end, in the environment zaf itself
/// runs in, inside the build's container when `[container]` is set.
pub fn launch(composition: &Composition, request: &LaunchRequest) -> Result<Launched, LaunchError> {
    launch_from(
        composition,
        request,
        &Env::from(std::env::vars().collect::<BTreeMap<_, _>>()),
    )
}

/// [`launch`] with `inherited` as the environment zaf runs in: what the instance's is built from,
/// and where `ZAF_RUN` and `ZAF_VERSION` are read.
pub fn launch_from(
    composition: &Composition,
    request: &LaunchRequest,
    inherited: &Env,
) -> Result<Launched, LaunchError> {
    let runtime = composition.container_runtime();
    launch_on(composition, request, inherited, runtime.as_deref())
}

/// [`launch_from`] with `runtime` as the container runtime: the runner line runs inside the
/// build's container when there is one, and on the host as before when there is none.
pub fn launch_on(
    composition: &Composition,
    request: &LaunchRequest,
    inherited: &Env,
    runtime: Option<&dyn ContainerRuntime>,
) -> Result<Launched, LaunchError> {
    refuse_to_start(composition, &request.role)?;
    if request.instance.role != request.role {
        // The broker reads a record whose instance is another role's as no record at all.
        return Err(LaunchError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "the instance `{}` is not a `{}` instance",
                request.instance, request.role
            ),
        )));
    }
    if !request.dir.is_dir() {
        // Checked before a key exists: a record whose process never started holds a live key.
        return Err(LaunchError::Io(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no workspace at {}", request.dir.display()),
        )));
    }
    // Before a key exists too: a container that cannot run starts nothing.
    let container = runtime
        .map(|runtime| build_container(composition, inherited, runtime).map(|id| (runtime, id)))
        .transpose()?;
    let token = token_for_launch(composition).map_err(LaunchError::Login)?;
    let key = takes_zaf_tools(&request.role)
        .then(LaunchKey::generate)
        .transpose()?;
    let phase = phase_run(inherited);
    let run = open_run(composition, request, key.as_ref(), phase.as_deref())?;
    // However the launch ends, its key ends with it: a record left live would let anything that
    // kept the key call zaf's tools after the instance is gone.
    let ran = run_instance(
        composition,
        request,
        inherited,
        key.as_ref(),
        &run,
        container,
        token.as_deref(),
    );
    let ended = end_launch(&run);
    let exit = ran?;
    ended?;
    Ok(Launched { run, exit })
}

/// Starts the runner line of `request`'s launch, whose run folder is `run`, in a process group of
/// its own recorded there and in the phase run `inherited` names, inside `container` when there is one, and
/// waits for its end: its exit code, `-1` for one ended by a signal.
fn run_instance(
    composition: &Composition,
    request: &LaunchRequest,
    inherited: &Env,
    key: Option<&LaunchKey>,
    run: &Path,
    container: Option<(&dyn ContainerRuntime, ContainerId)>,
    token: Option<&str>,
) -> Result<i32, LaunchError> {
    let env = launch_env(composition, request, inherited, key, run)?;
    let line = launch_line(composition, request)?;
    let inside = container.clone();
    let mut command = line_command(composition, request, &line, env, container, token);
    command.stdin(Stdio::null());
    if inside.is_some() {
        command.stderr(Stdio::piped());
    }
    // Its own group, so a stop ends the model and everything it started.
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn()?;
    let group = Pid::from(child.id());
    let leader = crate::adapters::process::holder_of(child.id());
    if let Err(error) = record_led_group(run, group, leader.as_ref()) {
        // A launch no stop could reach must not run.
        end_group(group);
        let _ = child.wait();
        return Err(error.into());
    }
    let phase = phase_run(inherited);
    if let Some(phase) = phase.as_deref().filter(|phase| *phase != run) {
        // The phase's own record, which the stop reads; one that cannot be written leaves the
        // launch's own record to reach it.
        let _ = record_led_group(phase, group, leader.as_ref());
    }
    let relay = inside
        .map(|inside| {
            let sink = Box::new(io::stderr());
            record_inside(&mut child, inside, run, phase.as_deref(), sink)
        })
        .transpose()?;
    let status = child.wait()?;
    finish_relay(relay);
    Ok(status.code().unwrap_or(-1))
}

/// Reads `child`'s piped stderr up to the group the shell inside `container` prints, records it in
/// `run` and in the phase run `phase`, and passes every other byte on to `sink` from a thread whose
/// end the returned channel tells. A client that ends before it prints one records nothing. A group
/// that cannot be recorded in `run` ends the instance, inside and out: one no stop could reach
/// must not run.
fn record_inside(
    child: &mut Child,
    container: (&dyn ContainerRuntime, ContainerId),
    run: &Path,
    phase: Option<&Path>,
    mut sink: Box<dyn Write + Send>,
) -> Result<mpsc::Receiver<()>, LaunchError> {
    let (runtime, id) = container;
    let pipe: Box<dyn Read + Send> = match child.stderr.take() {
        Some(stderr) => Box::new(stderr),
        None => Box::new(io::empty()),
    };
    let mut reader = BufReader::new(pipe);
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line)? > 0 {
        let Some(group) = marked_group(&line) else {
            // The runtime's own words, such as a warning: passed on.
            let _ = sink.write_all(&line);
            line.clear();
            continue;
        };
        let inside = InsideGroup {
            container: id.clone(),
            group,
        };
        if let Err(error) = record_inside_group(run, &inside) {
            let _ = runtime.signal(&id, group, StopSignal::Kill);
            end_group(Pid::from(child.id()));
            let _ = child.wait();
            return Err(error.into());
        }
        if let Some(phase) = phase.filter(|phase| *phase != run) {
            let _ = record_inside_group(phase, &inside);
        }
        break;
    }
    let (done, ended) = mpsc::channel();
    thread::spawn(move || {
        if io::copy(&mut reader, &mut sink).is_err() {
            // Drained all the same, so the instance never blocks on a full pipe.
            let _ = io::copy(&mut reader, &mut io::sink());
        }
        let _ = done.send(());
    });
    Ok(ended)
}

/// The group a line of stderr names, when it is the shell's own.
fn marked_group(line: &[u8]) -> Option<ProcessGroup> {
    let line = std::str::from_utf8(line).ok()?;
    let group = line.strip_prefix(GROUP_MARK)?.trim().parse().ok()?;
    Some(ProcessGroup(group))
}

/// Waits, no longer than [`RELAY_WAIT`], for the last of the stderr a relay passes on.
fn finish_relay(relay: Option<mpsc::Receiver<()>>) {
    if let Some(ended) = relay {
        let _ = ended.recv_timeout(RELAY_WAIT);
    }
}

/// The command that runs `line` through `sh -c` in `request.dir` with exactly `env`: exec'd inside
/// `container` when there is one, entered through [`ContainerRuntime`] only, and a process of the
/// host otherwise. With a `token`, zaf's login is added for this process alone ([`runner_env`]).
/// Built and never started.
fn line_command(
    composition: &Composition,
    request: &LaunchRequest,
    line: &str,
    env: Env,
    container: Option<(&dyn ContainerRuntime, ContainerId)>,
    token: Option<&str>,
) -> Command {
    let mut vars = env.into_vars();
    if let Some(token) = token {
        runner_env(&mut vars, token);
    }
    match container {
        Some((runtime, id)) => {
            let env: Vec<(String, String)> = vars.into_iter().collect();
            let argv = inside_argv(line);
            let mut command = runtime.exec(&id, &request.dir, &env, &argv);
            // The runtime's client runs on the host as zaf does; it holds no token either.
            for name in composition.manifest().token_env_names() {
                command.env_remove(name.as_ref());
            }
            command
        }
        None => {
            let mut command = Command::new("sh");
            command
                .arg("-c")
                .arg(line)
                .current_dir(&request.dir)
                .env_clear()
                .envs(vars);
            command
        }
    }
}

/// Logs the runner whose variables are `vars` in with zaf's `token` (D57): the token and the
/// scrub set, the API key variables removed.
pub fn runner_env(vars: &mut BTreeMap<String, String>, token: &str) {
    for name in API_KEY_VARS {
        vars.remove(name);
    }
    vars.insert(TOKEN_VAR.to_owned(), token.to_owned());
    vars.insert(SCRUB_VAR.to_owned(), "1".to_owned());
}

/// The words run inside the container for `line`: a shell that prints its process group, then
/// becomes the shell that runs the line, in that group still.
fn inside_argv(line: &str) -> [String; 5] {
    let script = format!("echo \"{GROUP_MARK} $$\" >&2; exec sh -c \"$1\"");
    [
        "sh".to_owned(),
        "-c".to_owned(),
        script,
        "sh".to_owned(),
        line.to_owned(),
    ]
}

/// The phase run folder `inherited` names in `ZAF_RUN`, made absolute; none when it names none.
fn phase_run(inherited: &Env) -> Option<PathBuf> {
    inherited
        .vars()
        .get(RUN_VAR)
        .filter(|dir| !dir.is_empty())
        .map(|dir| absolute(Path::new(dir)))
}

/// Starts `line` as `request`'s instance and waits for its end, its stdout captured and handed
/// back with the launch: how `zaf ask` starts its keeper on the line of a rung of its ladder,
/// whose answer it parses (ruling #1781).
///
/// The environment is [`launch_env`]'s with no key, since the keeper calls no zaf tool and needs
/// no broker (#1510): `[environment.instances]` over `inherited`, the role's `ZAF_` variables and
/// its profile's `CLAUDE_CONFIG_DIR`, every `token_env` name removed, and zaf's login added as
/// [`launch`] adds it. A role `[roles.<role>]`
/// does not declare runs in the lean profile. The line runs in `request.dir`, in a process group
/// of its own recorded in the launch's run folder and the phase's, as [`launch`]'s does; its
/// stdout goes to `report.md` there and its stderr to `errors.log`.
///
/// Before it makes or starts anything it refuses while the build's stop mark is there, as
/// [`launch`] does (D14 step 1), so an ask that comes after a stop starts no keeper.
pub fn launch_captured(
    composition: &Composition,
    request: &LaunchRequest,
    line: &str,
    inherited: &Env,
) -> Result<(Launched, String), LaunchError> {
    let runtime = composition.container_runtime();
    launch_captured_on(composition, request, line, inherited, runtime.as_deref())
}

/// [`launch_captured`] with `runtime` as the container runtime: with one, the line runs inside the
/// build's container, exec'd through the port as [`launch_on`]'s runner line is, and the runtime's
/// client on the host writes its stdout and stderr to the same two files; with none, it runs on the
/// host as before. A container that cannot run starts nothing.
pub fn launch_captured_on(
    composition: &Composition,
    request: &LaunchRequest,
    line: &str,
    inherited: &Env,
    runtime: Option<&dyn ContainerRuntime>,
) -> Result<(Launched, String), LaunchError> {
    refuse_while_stopped(composition)?;
    if request.instance.role != request.role {
        return Err(LaunchError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "the instance `{}` is not a `{}` instance",
                request.instance, request.role
            ),
        )));
    }
    if !request.dir.is_dir() {
        return Err(LaunchError::Io(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no workspace at {}", request.dir.display()),
        )));
    }
    let container = runtime
        .map(|runtime| build_container(composition, inherited, runtime).map(|id| (runtime, id)))
        .transpose()?;
    let token = token_for_launch(composition).map_err(LaunchError::Login)?;
    let run = open_run(composition, request, None, None)?;
    let profile = composition
        .manifest()
        .roles
        .get(&request.role)
        .map_or(Profile::Lean, |section| section.profile);
    let runner = composition.profile_env(profile);
    let env = instance_env(composition, request, inherited, None, &run, runner)?;
    let report = request.dir.join(REPORT_FILE);
    let inside = container.clone();
    let token = token.as_deref();
    let mut command = line_command(composition, request, line, env, container, token);
    command.stdin(Stdio::null()).stdout(File::create(&report)?);
    let errors = File::create(request.dir.join(ERRORS_FILE))?;
    // Inside a container the launcher reads stderr for the group, and writes the rest itself.
    let inside = match inside {
        Some(inside) => {
            command.stderr(Stdio::piped());
            Some((inside, errors))
        }
        None => {
            command.stderr(errors);
            None
        }
    };
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn()?;
    let group = Pid::from(child.id());
    if let Err(error) = record_group(&run, group) {
        end_group(group);
        let _ = child.wait();
        return Err(error.into());
    }
    let phase = inherited.vars().get(RUN_VAR).filter(|dir| !dir.is_empty());
    if let Some(phase) = phase
        && Path::new(phase) != run
    {
        let _ = record_group(Path::new(phase), group);
    }
    let relay = inside
        .map(|(inside, errors)| {
            let phase = phase.map(Path::new);
            record_inside(&mut child, inside, &run, phase, Box::new(errors))
        })
        .transpose()?;
    let status = child.wait()?;
    finish_relay(relay);
    let transcript = std::fs::read_to_string(&report)?;
    Ok((
        Launched {
            run,
            exit: status.code().unwrap_or(-1),
        },
        transcript,
    ))
}

/// The build's container, running: the one `runtime` already runs under its name, else one it
/// starts. Named by the build's version, `ZAF_VERSION` in `inherited`.
fn build_container(
    composition: &Composition,
    inherited: &Env,
    runtime: &dyn ContainerRuntime,
) -> Result<ContainerId, LaunchError> {
    let version = build_version(inherited).ok_or(LaunchError::NoVersion)?;
    Ok(runtime.ensure(&container_spec(composition, version))?)
}

/// The release the build builds toward, as `inherited` names it; none when it names none.
fn build_version(inherited: &Env) -> Option<&str> {
    inherited_var(inherited, VERSION_VAR)
}

/// The variable `name` of `inherited`; none when it is unset or empty.
fn inherited_var<'a>(inherited: &'a Env, name: &str) -> Option<&'a str> {
    inherited
        .vars()
        .get(name)
        .map(String::as_str)
        .filter(|value| !value.is_empty())
}

/// What refuses a launch of `role` before anything is made or started: the build's stop mark
/// first (D14 step 1, ruling #1424), then, for a role with zaf tools, a broker socket nothing
/// answers on (D10, QA C4). The keeper has no tools and no key, so it needs no broker (#1510).
fn refuse_to_start(composition: &Composition, role: &RoleName) -> Result<(), LaunchError> {
    refuse_while_stopped(composition)?;
    let state = composition.state_dir();
    if takes_zaf_tools(role) {
        let socket = absolute(&socket_in(&state));
        // A broker answers when its socket takes a connection; the connection is dropped unused,
        // which the broker reads as a client that went away.
        if UnixStream::connect(&socket).is_err() {
            return Err(LaunchError::NoBroker { socket });
        }
    }
    Ok(())
}

/// The refusal of anything that would start while the build's stop mark is there (D14 step 1,
/// ruling #1424): the mark's own line, which names the way on.
fn refuse_while_stopped(composition: &Composition) -> Result<(), LaunchError> {
    let state = composition.state_dir();
    match stopped(&state) {
        Some(mark) => Err(LaunchError::Stopped {
            why: mark.why(&state),
        }),
        None => Ok(()),
    }
}

/// Whether `role`'s instances call zaf's tools, and so get a launch key: every role but the
/// keeper, which reads design pages with Read, Grep and Glob only (#1510).
pub fn takes_zaf_tools(role: &RoleName) -> bool {
    role.as_str() != KEEPER_ROLE
}

/// The instance's environment, nothing inherited beside it: `[environment.instances]` over
/// `inherited` less every `ZAF_` variable, with `[env]` resolved into it; then the role's `ZAF_`
/// variables (`ZAF_INSTANCE`, `ZAF_RUN` set to `run`, `ZAF_VERSION` when zaf has one,
/// `ZAF_SIZE` when the role has a size), `ZAF_KEY` and `ZAF_BROKER` when there is a `key`, and
/// the profile's `CLAUDE_CONFIG_DIR`. Every `token_env` name is removed last, whatever set it.
pub fn launch_env(
    composition: &Composition,
    request: &LaunchRequest,
    inherited: &Env,
    key: Option<&LaunchKey>,
    run: &Path,
) -> Result<Env, LaunchError> {
    let (_, runner) =
        composition.role_launch_in(&run_request(composition, request)?, &request.dir)?;
    instance_env(composition, request, inherited, key, run, runner)
}

/// [`launch_env`] with `runner` as the environment the role's runner sets (its profile's
/// `CLAUDE_CONFIG_DIR`), so a launch whose line is not the role's own still gets the rest.
fn instance_env(
    composition: &Composition,
    request: &LaunchRequest,
    inherited: &Env,
    key: Option<&LaunchKey>,
    run: &Path,
    runner: BTreeMap<String, String>,
) -> Result<Env, LaunchError> {
    let version = build_version(inherited);
    let mut base: BTreeMap<String, String> = inherited
        .vars()
        .iter()
        .filter(|(name, _)| !name.starts_with(ZAF_PREFIX))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    // The release the launcher was told, by its number or its key, resolved once: `[env]` is
    // filled for it (D31a) and the instance is told its names as the release reads now (D26).
    let release = inherited_var(inherited, crate::app::actions::RELEASE_VAR);
    let manifest = composition.manifest();
    let RunVars { env, names } = run_vars(composition.root(), manifest, version, release);
    base.extend(env);
    let mut vars = environment_for(manifest, Consumer::Instances, &Env::from(base)).into_vars();
    let mut own = BTreeMap::from([
        (INSTANCE_VAR.to_owned(), request.instance.to_string()),
        (RUN_VAR.to_owned(), run.display().to_string()),
    ]);
    own.extend(names);
    if let Some(size) = launch_size(&request.role) {
        own.insert(SIZE_VAR.to_owned(), size.name().to_owned());
    }
    if let Some(key) = key {
        own.insert(KEY_VAR.to_owned(), key.to_string());
        let socket = socket_in(&composition.state_dir());
        own.insert(
            BROKER_VAR.to_owned(),
            absolute(&socket).display().to_string(),
        );
    }
    vars.extend(own);
    vars.extend(runner);
    for token in manifest.token_env_names() {
        vars.remove(token.as_ref());
    }
    Ok(Env::from(vars))
}

/// The runner line the instance starts on: `[runners.claude]` for the role, `{root}` the
/// workspace, `{prompt}` and `{dir}` filled, and a read grant for each brief zaf wrote the
/// instance ([`own_readable`]).
pub fn launch_line(
    composition: &Composition,
    request: &LaunchRequest,
) -> Result<String, LaunchError> {
    let (line, _) = composition.role_launch_granted(
        &run_request(composition, request)?,
        &request.dir,
        &own_readable(composition, &request.instance),
    )?;
    Ok(line)
}

/// What `instance`'s launch may read beyond its workspace, each only where zaf wrote it: its own
/// brief folder ([`own_brief_folder`]), and for the Bookkeeper the briefs in its own run folder
/// ([`crate::app::bookkeeper::launch::readable_in`]), never that folder's launch records.
fn own_readable(composition: &Composition, instance: &Instance) -> Vec<PathBuf> {
    let mut readable: Vec<PathBuf> = Some(own_brief_folder(composition, instance))
        .filter(|folder| folder.is_dir())
        .into_iter()
        .collect();
    if instance.role.as_str() == crate::app::bookkeeper::runs::BOOKKEEPER_ROLE {
        let run = absolute(&composition.state_dir().join(RUNS)).join(slug(instance));
        readable.extend(crate::app::bookkeeper::launch::readable_in(&run));
    }
    readable
}

/// The folder zaf writes `instance`'s briefs in, `<state dir>/briefs/<slug>`, absolute: the
/// tick's standing brief ([`crate::app::spawn::brief_file`]) and `zaf brief`'s packs alike. Its
/// own and no other launch's, since the slug is the instance's.
pub fn own_brief_folder(composition: &Composition, instance: &Instance) -> PathBuf {
    let state = absolute(&composition.state_dir());
    crate::app::brief::brief_dir(&state, &instance.to_string())
}

/// The runner's request for `request`, with the role's profile.
fn run_request(
    composition: &Composition,
    request: &LaunchRequest,
) -> Result<RunRequest, LaunchError> {
    let section = composition
        .manifest()
        .roles
        .get(&request.role)
        .ok_or_else(|| CompositionError::NoRole(request.role.clone()))?;
    Ok(RunRequest {
        role: request.role.clone(),
        profile: section.profile,
        prompt: request.prompt.clone(),
        dir: request.dir.clone(),
        env: BTreeMap::new(),
        holder_file: None,
    })
}

/// Makes the launch's run folder and writes its record there, and hands the folder back:
/// `<state>/runs/<instance slug>`, or for a launch whose folder already holds a record, the first
/// `<slug>-<k>` from `k` = 2 that holds none, since a record is never overwritten. A launch with
/// no key writes no record and takes `<slug>`. The record names `phase`, the phase run the launch
/// was made inside, for the broker to run its verbs with (#1791).
fn open_run(
    composition: &Composition,
    request: &LaunchRequest,
    key: Option<&LaunchKey>,
    phase: Option<&Path>,
) -> Result<PathBuf, LaunchError> {
    let runs = absolute(&composition.state_dir().join(RUNS));
    let name = slug(&request.instance);
    let Some(key) = key else {
        let run = runs.join(&name);
        std::fs::create_dir_all(&run)?;
        return Ok(run);
    };
    let record = LaunchRecord {
        key: key.clone(),
        instance: request.instance.clone(),
        role: request.role.clone(),
        task: request.task,
        workspace: absolute(&request.dir),
        phase_run: phase.map(Path::to_path_buf),
        planning: None,
    };
    for k in 1.. {
        let run = if k == 1 {
            runs.join(&name)
        } else {
            runs.join(format!("{name}-{k}"))
        };
        std::fs::create_dir_all(&run)?;
        match record.write(&run) {
            Ok(_) => return Ok(run),
            Err(BrokerError::Io(error)) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    }
    unreachable!("an unbounded range ends only by returning")
}

/// The ticket a launch inside the phase run folder `run` works on: the task its `task` file
/// names, when it names one.
pub fn phase_task(run: &Path) -> Option<TicketId> {
    std::fs::read_to_string(run.join(TASK_FILE))
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// `path` made absolute against the current folder, as it stands when it cannot be.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// Best effort: marks the launch in the run folder `run` ended, so its key names nothing, and
/// kills every process group the folder records, so an instance whose `zaf launch` was ended from
/// outside (a time bound passed) does not run on alone.
pub fn end_recorded(run: &Path) {
    end_recorded_on(run, None);
}

/// [`end_recorded`] with `runtime` as the container runtime: an instance the folder records inside
/// a container is killed there too, through the port.
pub fn end_recorded_on(run: &Path, runtime: Option<&dyn ContainerRuntime>) {
    // First, so nothing of the instance calls a tool while its groups are ended.
    let _ = end_launch(run);
    if let Some(runtime) = runtime {
        signal_inside(runtime, run, StopSignal::Kill);
    }
    for group in crate::app::schedule::record::groups(run) {
        end_group(group);
    }
}

/// Best effort: sends `sig` to every group the run folder `run` records inside a container; a
/// host run records none, so nothing is sent.
pub fn signal_inside(runtime: &dyn ContainerRuntime, run: &Path, sig: StopSignal) {
    for inside in inside_groups(run) {
        let _ = runtime.signal(&inside.container, inside.group, sig);
    }
}

/// Best effort: kills the process group `group`.
fn end_group(group: Pid) {
    let mut kill = Command::new("kill");
    std::os::unix::process::CommandExt::process_group(&mut kill, 0);
    let _ = kill
        .arg("-KILL")
        .arg("--")
        .arg(format!("-{group}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// The two lines a launch of a role is described by (release 0.6.3, E5 D19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchLines {
    /// The launch command line.
    pub launch: String,
    /// The runner's command line.
    pub runner: String,
}

/// Describes how `role` would be launched, without launching it: the `zaf launch` line the tick
/// runs ([`Composition::launch_line`]) and the runner line `zaf launch` then runs
/// ([`Composition::role_launch_in`], `{root}` the run folder), built by the same launcher. The
/// prompt is left as `<prompt>`, which the tick fills per run.
///
/// Interface `launch.describe`: `pub struct LaunchLines { pub launch: String, pub runner: String
/// } pub fn describe_launch(composition: &Composition, role: &RoleName, run_dir: &Path) ->
/// Result<LaunchLines, PortError>`.
pub fn describe_launch(
    composition: &Composition,
    role: &RoleName,
    run_dir: &Path,
) -> Result<LaunchLines, PortError> {
    describe_granted(composition, role, run_dir, &[])
}

/// [`describe_launch`] for `instance`, the launch the tick would make: its runner line carries
/// the read grant for the instance's own brief folder, which the tick writes its brief into
/// before it starts it.
pub fn describe_launch_of(
    composition: &Composition,
    instance: &Instance,
    run_dir: &Path,
) -> Result<LaunchLines, PortError> {
    let brief = own_brief_folder(composition, instance);
    describe_granted(composition, &instance.role, run_dir, &[brief])
}

fn describe_granted(
    composition: &Composition,
    role: &RoleName,
    run_dir: &Path,
    readable: &[PathBuf],
) -> Result<LaunchLines, PortError> {
    let unavailable = |why: String| PortError::Unavailable(why);
    let zaf = crate::app::schedule::binary::path_to_start().map_err(unavailable)?;
    let prompt = "<prompt>";
    let launch = composition
        .launch_line(role, &zaf)
        .map_err(|error| unavailable(error.to_string()))?
        .replace("{dir}", &single_quote(&run_dir.to_string_lossy()))
        .replace("{prompt}", &single_quote(prompt));
    let section = composition
        .manifest()
        .roles
        .get(role)
        .ok_or_else(|| unavailable(CompositionError::NoRole(role.clone()).to_string()))?;
    let request = RunRequest {
        role: role.clone(),
        profile: section.profile,
        prompt: prompt.to_owned(),
        dir: run_dir.to_path_buf(),
        env: BTreeMap::new(),
        holder_file: None,
    };
    let (runner, _) = composition
        .role_launch_granted(&request, run_dir, readable)
        .map_err(|error| unavailable(error.to_string()))?;
    Ok(LaunchLines { launch, runner })
}

/// The list a launch of `role` passes as `--disallowedTools`: the pack's list and the manifest's
/// together (release 0.6.3, E5 D20), so a project may tighten a role and never loosen it.
///
/// Interface `role.tool-limits`: `pub fn tool_limits(composition: &Composition, role: &RoleName)
/// -> Vec<ToolName>`.
pub fn tool_limits(composition: &Composition, role: &RoleName) -> Vec<ToolName> {
    let added = composition
        .manifest()
        .roles
        .get(role)
        .map_or(&[][..], |section| section.disallowed_tools.as_slice());
    RoleSection::tool_limits(role.as_str(), added)
}

/// The folder of a run folder the version's signed papers are staged in.
pub const PAPERS_DIR: &str = "papers";

/// The papers of a version's release folder.
const PAPERS: [&str; 2] = ["objectives.md", "design.md"];

/// A paper a version's instances read (release 0.6.3, E5 D21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paper {
    /// Where the paper lives in the repository; a brief that copies the paper itself names the
    /// file it reads from.
    pub name: RepoPath,
    /// Whether its signature verified.
    pub signed: bool,
}

/// The release whose papers are staged for `name`, a `ZAF_VERSION` or a `ZAF_RELEASE`
/// ([`Releases::resolve`], 0.6.6 D8). A name no release has here is one from before labels, whose
/// key it is (D1): its folder may be on the integration branch alone. It has a number only when
/// the name is one.
///
/// # Errors
///
/// [`PortError::Backend`] when the release cannot be read.
pub fn papers_release(composition: &Composition, name: &str) -> Result<Release, PortError> {
    // Neither git's tags nor the forge is asked: they say whether a release is out, which its
    // papers do not turn on, and a forge that cannot say would leave the run without them.
    let releases = Releases::read(
        composition.root(),
        composition.manifest(),
        &composition.state_dir(),
        None,
        None,
    );
    match releases.resolve(name) {
        Ok(release) => Ok(release.clone()),
        Err(ResolveError::Unreadable(why)) => Err(PortError::Backend(format!(
            "cannot read the release {name}: {why}"
        ))),
        Err(ResolveError::NoSuchRelease(_)) => Ok(Release {
            key: ReleaseVersion::from(name),
            id: None,
            label: None,
            number: ReleaseNumber::parse(name),
            made: None,
            released_at: None,
            state: VersionState::Active,
        }),
    }
}

/// Stages the release's papers, from its key's folder as the head of the integration branch of its
/// number holds it (0.6.6 D25), into
/// `run_dir`'s `papers/`, and returns every one of them. Only a paper whose signature verifies is
/// copied; one the head does not hold, or that cannot be read, is unsigned. `papers/` is written
/// afresh, so no copy of an earlier staging outlives it.
///
/// Interface `papers.stage`: `pub struct Paper { pub name: RepoPath, pub signed: bool } pub fn
/// stage_papers(composition: &Composition, release: &Release, run_dir: &Path) ->
/// Result<Vec<Paper>, PortError>`.
///
/// # Errors
///
/// [`PortError::Backend`] when `papers/` cannot be cleared or a signed paper cannot be copied.
pub fn stage_papers(
    composition: &Composition,
    release: &Release,
    run_dir: &Path,
) -> Result<Vec<Paper>, PortError> {
    let manifest = composition.manifest();
    let folder = ReleaseFolder::of(Path::new(""), manifest, release.key.as_str());
    let branch = release
        .number
        .as_ref()
        .and_then(|number| integration_branch_of(&manifest.branches, number));
    let staged = run_dir.join(PAPERS_DIR);
    let unstaged = |error: io::Error| {
        PortError::Backend(format!("cannot stage {}: {error}", staged.display()))
    };
    match fs::remove_dir_all(&staged) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(unstaged(error)),
        _ => {}
    }
    PAPERS
        .iter()
        .map(|file| {
            let relative = folder.path().join(file);
            let verified = branch
                .as_ref()
                .and_then(|branch| paper_at_head(composition.root(), branch.as_str(), &relative))
                .filter(|text| {
                    matches!(DocumentSignature::read(text), SignatureState::Signed { .. })
                });
            if let Some(text) = &verified {
                fs::create_dir_all(&staged)
                    .and_then(|()| fs::write(staged.join(file), text))
                    .map_err(unstaged)?;
            }
            Ok(Paper {
                name: RepoPath::from(relative.display().to_string()),
                signed: verified.is_some(),
            })
        })
        .collect()
}

/// A paper's text at `branch`'s head, read where the remote has the branch first, with git's hooks
/// and file system monitor off; `None` when neither head holds it.
fn paper_at_head(root: &Path, branch: &str, relative: &Path) -> Option<String> {
    let path = relative.to_str()?;
    let count = std::env::var(GIT_CONFIG_COUNT).ok();
    [format!("origin/{branch}"), branch.to_owned()]
        .iter()
        .find_map(|reference| {
            let output = Command::new("git")
                .current_dir(root)
                .args(["show", &format!("{reference}:{path}")])
                .envs(host_git_config_env(count.as_deref()))
                .output()
                .ok()?;
            output
                .status
                .success()
                .then(|| String::from_utf8(output.stdout).ok())
                .flatten()
        })
}

#[cfg(test)]
mod tests;
