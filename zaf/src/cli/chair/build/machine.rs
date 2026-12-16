//! The build controls on this machine: the scheduler started detached, its lock read, SIGTERM
//! sent, a tick asked for, a task stopped through `zaf spawn stop`'s own path.
//!
//! The scheduler the chair starts is the verb, `zaf spawn --watch --version <v>`, run as the
//! binary a phase's launcher would start ([`binary::path_to_start`]) with the project's root as
//! its folder. What starts it, its command line, its log and the variables it does not inherit
//! (every `ZAF_` one but `ZAF_HOME`, every `CLAUDE*` one) are the app layer's
//! ([`crate::app::spawn::scheduler`]); [`detach`] is this machine's: the scheduler leads a
//! session of its own (`setsid` before it runs), so neither a closed terminal nor the chair's
//! end reaches it, and it reads nothing (stdin is `/dev/null`). One that ends at once (refused,
//! or broken) is said with its log's last line; one that keeps running is waited for on a
//! thread of its own, so it never lingers as a zombie while the chair is open.
//!
//! [`Processes`] is what touches the machine, so the controls' logic runs against a fake in the
//! tests.

use std::fs::{self, OpenOptions};
use std::io;
use std::num::NonZeroU32;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant, SystemTime};

use super::Controls;
use crate::adapters::process::{self, Signal};
use crate::app::chair::ReleaseVersion;
use crate::app::hub::controls::Failure;
use crate::app::schedule::lock::{self, Holding};
use crate::app::schedule::{binary, request};
use crate::app::settings::{LocalSetting, set_local};
pub use crate::app::spawn::scheduler::{Launch, Processes, dropped};
use crate::app::spawn::scheduler::{Start, start};
use crate::app::spawn::stop::mark;
use crate::composition::state_dir_of;
use crate::domain::TicketId;
use crate::ports::Holder;

/// How often it is looked at meanwhile.
const LOOK: Duration = Duration::from_millis(50);

/// Who asks for a tick, as the scheduler's tick block names it.
const WHO: &str = "zaf chair";

/// The process `B` sends SIGTERM to: the scheduler `holding` names, when it is still the one the
/// Engineer was asked about (`pid`). Another, or none, is refused and nothing is sent, and so is a
/// hub's watch, since the process it names is the hub itself.
pub fn signal_target(holding: Option<&Holding>, pid: u32) -> Result<Holder, Failure> {
    match holding {
        None => Err(Failure::Refused("no scheduler runs now".to_owned())),
        Some(holding) if holding.pid != pid => Err(Failure::Refused(format!(
            "another scheduler holds the lock now ({}); read again first",
            holding.whereabouts()
        ))),
        Some(holding) if holding.hub => Err(Failure::Refused(format!(
            "the scheduler is a hub's watch ({}): stop it from the hub, which a signal would end",
            holding.whereabouts()
        ))),
        Some(holding) => Ok(holding.holder()),
    }
}

/// `path` as it reads from `root`: relative when it is inside.
fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// The controls over `P`'s processes, stopping tasks as the zaf home `home`.
#[derive(Debug, Clone)]
pub struct Machine<P = Real> {
    home: Option<PathBuf>,
    processes: P,
}

impl Machine<Real> {
    /// The controls on this machine, as the zaf home `home`.
    pub fn new(home: Option<PathBuf>) -> Self {
        Self::with(home, Real)
    }
}

impl<P: Processes> Machine<P> {
    /// The controls over `processes`.
    pub fn with(home: Option<PathBuf>, processes: P) -> Self {
        Self { home, processes }
    }

    /// Writes `slots` through `write`, the settings writer, then asks the running scheduler for a
    /// tick. With none running the setting is still written; a tick that could not be asked for
    /// is said beside it, since the change stands.
    fn set_slots_through(
        &self,
        root: &Path,
        slots: NonZeroU32,
        write: impl FnOnce(LocalSetting) -> Result<(), Failure>,
    ) -> Result<String, Failure> {
        write(LocalSetting::Slots(slots))?;
        let set = format!("slots set to {slots} for this machine");
        Ok(match self.processes.ask_tick(&state_dir_of(root)) {
            Ok(Some(_)) => format!("{set}; asked for a tick"),
            Ok(None) => set,
            Err(why) => format!("{set}; {why}"),
        })
    }
}

/// Writes `setting` to the local layer of the project at `root`.
fn write_local(root: &Path, setting: LocalSetting) -> Result<(), Failure> {
    let composition = crate::composition::Composition::load(root)
        .map_err(|error| Failure::Failed(format!("the manifest does not read: {error}")))?;
    set_local(&composition, setting).map_err(|error| Failure::Failed(error.to_string()))
}

impl<P: Processes> Controls for Machine<P> {
    fn start(&self, root: &Path, version: &ReleaseVersion) -> Result<String, Failure> {
        // The same start `zaf spawn start` launches (0.6.5 design D1): the process it launches
        // opens the branch, checks the base and places the papers, and says each step in its
        // record. The chair checks nothing and waits for nothing, so quitting it leaves the start
        // running.
        //
        // A build stopped by hand was asked about before this runs (`confirm_start`), so a yes
        // lifts its mark through the function `zaf spawn start` uses.
        mark::clear_stopped(&state_dir_of(root)).map_err(|error| {
            Failure::Failed(format!("could not lift the build's stop mark: {error}"))
        })?;
        match start(root, version, &self.processes)? {
            Start::Running(holding) => Err(Failure::Refused(format!(
                "a scheduler already runs ({})",
                holding.whereabouts()
            ))),
            Start::Started { pid, log } => {
                let step = crate::app::spawn::start_record::read(&state_dir_of(root))
                    .filter(|record| record.process.pid == pid && &record.version == version)
                    .map_or(String::new(), |record| {
                        format!(" ({})", record.step.label())
                    });
                Ok(format!(
                    "the build of {version} started (pid {pid}){step}; its log is {}",
                    shown(root, &log)
                ))
            }
        }
    }

    fn stop(&self, root: &Path, pid: u32) -> Result<String, Failure> {
        let holding = self.processes.scheduler(&state_dir_of(root));
        let holder = signal_target(holding.as_ref(), pid)?;
        self.processes.terminate(&holder);
        Ok(format!("the scheduler (pid {pid}) stops after its tick"))
    }

    fn stop_task(&self, root: &Path, task: TicketId) -> Result<String, Failure> {
        let stopped = crate::cli::spawn_stop::stop_in(root, self.home.as_deref(), task)?;
        let mut said: Vec<String> = stopped
            .runs
            .iter()
            .map(|run| {
                let how = if run.killed { ", killed" } else { "" };
                format!("stopped {} (pid {}{how})", run.instance, run.pid)
            })
            .collect();
        said.push(if stopped.released.is_empty() {
            format!("{task} held no claim")
        } else {
            format!("released {task}")
        });
        Ok(said.join("; "))
    }

    fn tick(&self, root: &Path) -> Result<String, Failure> {
        match self.processes.ask_tick(&state_dir_of(root)) {
            Ok(Some(holding)) => Ok(format!(
                "asked the running scheduler for a tick: {}",
                holding.whereabouts()
            )),
            Ok(None) => Err(Failure::Refused(
                "no scheduler runs now; b starts one".to_owned(),
            )),
            Err(why) => Err(Failure::Failed(why)),
        }
    }

    fn keep(&self, root: &Path, version: &ReleaseVersion) -> Result<String, Failure> {
        crate::app::versions::select_current(&state_dir_of(root), version)
            .map_err(|error| Failure::Failed(format!("the selection was not kept: {error}")))?;
        Ok(format!("{version} is the current version"))
    }

    fn select(&self, root: &Path, version: &str) -> Result<String, Failure> {
        use crate::app::release::{SelectRefusal, select_version};
        let composition = crate::composition::Composition::load(root)
            .map_err(|error| Failure::Failed(format!("the manifest does not read: {error}")))?;
        let vcs = composition.vcs().ok();
        match select_version(root, composition.manifest(), vcs.as_deref(), version) {
            Ok(folder) => {
                crate::app::versions::select_current(
                    &state_dir_of(root),
                    &ReleaseVersion::from(version),
                )
                .map_err(|error| Failure::Failed(format!("the selection was not kept: {error}")))?;
                Ok(format!(
                    "{version} is the current version ({}): its objectives are due, o starts them",
                    shown(root, &folder)
                ))
            }
            Err(error @ SelectRefusal::Io(..)) => Err(Failure::Failed(error.to_string())),
            Err(refusal) => Err(Failure::Refused(refusal.to_string())),
        }
    }

    fn switch_bookkeeper(&self, root: &Path, on: bool) -> Result<String, Failure> {
        write_local(root, LocalSetting::BookkeeperEnabled(on))?;
        Ok(format!(
            "the Bookkeeper is {} for this machine",
            if on { "on" } else { "off" }
        ))
    }

    fn set_slots(&self, root: &Path, slots: NonZeroU32) -> Result<String, Failure> {
        self.set_slots_through(root, slots, |setting| write_local(root, setting))
    }

    fn resume_bookkeeper(&self, root: &Path) -> Result<String, Failure> {
        let composition = crate::composition::Composition::load(root)
            .map_err(|error| Failure::Failed(format!("the manifest does not read: {error}")))?;
        crate::app::bookkeeper::resume::resume(&composition)
            .map(|_| "the Bookkeeper resumes".to_owned())
            .map_err(|error| Failure::Failed(error.to_string()))
    }

    fn archive(&self, root: &Path, version: &ReleaseVersion) -> Result<String, Failure> {
        use crate::app::versions::Versions;
        use crate::app::versions::archive::{Archived, StopVersion, archive};

        /// What stops a version's runs. No implementation of [`StopVersion`] is built yet; this
        /// one stops nothing, and is to be replaced by it when `version.archive` lands. Until
        /// then the verb itself refuses, so nothing is archived.
        struct Stops;
        impl StopVersion for Stops {
            fn stop_version(&self, _version: &ReleaseVersion) -> Archived {
                Archived {
                    stopped: Vec::new(),
                    released: Vec::new(),
                    failures: Vec::new(),
                }
            }
        }

        let composition = crate::composition::Composition::load(root)
            .map_err(|error| Failure::Failed(format!("the manifest does not read: {error}")))?;
        let vcs = composition.vcs().ok();
        let versions = Versions::read(root, composition.manifest(), vcs.as_deref(), None);
        // The versions file's place is not ruled yet (#2706); `state` reads Unknown until it is,
        // so the verb refuses before it writes here.
        let entries = composition.state_dir().join("versions.toml");
        archive(&versions, version, &Stops, &entries, SystemTime::now())
            .map(|done| {
                format!(
                    "{version} is archived; {} stopped, {} not",
                    done.stopped.len(),
                    done.failures.len()
                )
            })
            .map_err(|refusal| Failure::Refused(refusal.to_string()))
    }
}

/// This machine's processes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Real;

impl Processes for Real {
    fn program(&self) -> Result<PathBuf, String> {
        binary::path_to_start()
    }

    fn scheduler(&self, state_dir: &Path) -> Option<Holding> {
        lock::running(state_dir, &process::alive)
    }

    fn terminate(&self, holder: &Holder) {
        process::signal(holder, None, Signal::Terminate);
    }

    fn detach(&self, launch: &Launch) -> Result<u32, String> {
        // No settle time: the start's record says how the start went, not a watch of the process.
        detach(launch, Duration::ZERO)
    }

    fn ask_tick(&self, state_dir: &Path) -> Result<Option<Holding>, String> {
        request::ask(state_dir, WHO, SystemTime::now(), &process::alive)
            .map_err(|not_asked| not_asked.to_string())
    }
}

/// Starts `launch` in a session of its own and watches it for `settle`: its pid while it runs,
/// or why it did not start or ended within that time.
pub fn detach(launch: &Launch, settle: Duration) -> Result<u32, String> {
    let failed = |what: &str, error: &io::Error| format!("{what}: {error}");
    if let Some(folder) = launch.log.parent() {
        fs::create_dir_all(folder)
            .map_err(|error| failed(&format!("cannot make {}", folder.display()), &error))?;
    }
    let log = OpenOptions::new()
        .append(true)
        .create_new(true)
        .mode(0o600)
        .open(&launch.log)
        .map_err(|error| failed(&format!("cannot make {}", launch.log.display()), &error))?;
    let errors = log
        .try_clone()
        .map_err(|error| failed("cannot share the log", &error))?;
    let mut command = Command::new(&launch.program);
    command
        .args(&launch.args)
        .current_dir(&launch.folder)
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(errors);
    for name in &launch.dropped {
        command.env_remove(name);
    }
    let limit = process::descriptor_limit();
    // SAFETY: the hook runs in the child between fork and exec, and calls only `setsid` and
    // `close_above_stdio`'s plain system calls, which are async-signal-safe and touch no memory
    // of the parent's. The chair's terminal and its log are no business of a detached process.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            process::close_above_stdio(limit);
            Ok(())
        });
    }
    let mut child = command.spawn().map_err(|error| {
        failed(
            &format!("{} did not start", launch.program.display()),
            &error,
        )
    })?;
    let pid = child.id();
    let until = Instant::now() + settle;
    while Instant::now() < until {
        match child.try_wait() {
            Ok(Some(status)) => return Err(ended(status, &launch.log)),
            Ok(None) => std::thread::sleep(LOOK),
            Err(_) => break,
        }
    }
    let _ = std::thread::Builder::new()
        .name("chair-reap".to_owned())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(pid)
}

/// Why a process that ended at once ended: its log's last line, else its exit.
fn ended(status: ExitStatus, log: &Path) -> String {
    let said = fs::read_to_string(log).unwrap_or_default();
    let last = said
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map(crate::domain::printable);
    let exit = status.code().map_or_else(
        || "it was killed".to_owned(),
        |code| format!("it exited {code}"),
    );
    match last {
        Some(line) => format!("{exit}: {line}"),
        None => exit,
    }
}

#[cfg(test)]
mod tests;
