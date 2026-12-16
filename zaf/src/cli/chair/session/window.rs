//! The chair's window run beside its pane run (0.6.4 E4, D19 to D21): a session handed to a
//! window through a record, taken back into the pane when no window opens or claims it, and taken
//! up again from the records when the chair opens.
//!
//! The action says whether a window opened (`window-open`, exit 0 or its sentence); the chair
//! decides what runs (D20).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::adapters::process;
use crate::app::begin::window::{self, WindowEnd, WindowRecord, WindowState};
use crate::app::begin::{self, PhaseRun};
use crate::app::release::{self, Phase, ReleaseFolder};
use crate::domain::{DocumentSignature, SignatureState};
use crate::ports::Holder;

/// Asks `window-open` for a window in the project at `root`, for `version`, running this command
/// line: `Ok` once a window was asked for, else the action's own sentence.
pub type WindowOf = dyn Fn(&Path, &str, &[OsString]) -> Result<(), String> + Send + Sync;

/// How long a window has to claim its record (D20).
pub const CLAIM_WAIT: Duration = Duration::from_secs(10);

/// How often a record is read while the chair waits on it.
const POLL: Duration = Duration::from_millis(50);

/// How long a session whose pid is gone is given to write how it ended.
const SETTLE: Duration = Duration::from_millis(500);

/// How a phase session ran.
pub enum Ran {
    /// In the pane: the action's run.
    Pane(PhaseRun),
    /// In a window: how it ended.
    Window(WindowEnd),
}

impl Ran {
    /// Whether the signature follows: the session's own end, or the ready file `ready`.
    pub fn leads(&self, ready: bool) -> bool {
        match self {
            Self::Pane(run) => begin::leads_to_sign(ready, run),
            Self::Window(end) => ready || *end == WindowEnd::Code(0),
        }
    }
}

/// What came of handing a session to a window.
pub enum Opened {
    /// The window claimed the record at `path`, as `pid` once it runs.
    Claimed {
        /// The record.
        path: PathBuf,
        /// The window's session, when the record says.
        pid: Option<u32>,
    },
    /// No window took it, and the record is taken back: why, in the action's own sentence.
    Pane(String),
}

/// Whether `phase`'s session may run in a window.
pub fn runs_in_window(phase: Phase) -> bool {
    matches!(
        phase,
        Phase::Understanding | Phase::Objectives | Phase::Design
    )
}

/// Hands `record` to a window: writes it, asks `ask` for the window and waits up to `wait` for
/// the claim. A window that does not open, or does not claim in time, leaves no record behind: the
/// chair takes it back first (D20).
pub fn open(ask: &WindowOf, state_dir: &Path, record: &WindowRecord, wait: Duration) -> Opened {
    let path = match window::hand(state_dir, record) {
        Ok(path) => path,
        Err(error) => return Opened::Pane(format!("cannot write the hand-off record: {error}")),
    };
    let zaf = match std::env::current_exe() {
        Ok(zaf) => zaf,
        Err(error) => {
            window::withdraw(&path);
            return Opened::Pane(format!("cannot tell which zaf this is: {error}"));
        }
    };
    let command = window::command_line(&zaf, &path);
    if let Err(sentence) = ask(&record.root, &record.version, &command) {
        // A window may have been started before the action failed: it is refused the record.
        window::withdraw(&path);
        return Opened::Pane(sentence);
    }
    let until = Instant::now() + wait;
    loop {
        if let Some(pid) = claimed(&path) {
            return Opened::Claimed { path, pid };
        }
        if Instant::now() >= until {
            break;
        }
        std::thread::sleep(POLL.min(wait));
    }
    if window::withdraw(&path) {
        Opened::Pane(format!(
            "no window took the session within {} seconds",
            wait.as_secs()
        ))
    } else {
        // It was claimed in the last moment.
        let pid = claimed(&path).flatten();
        Opened::Claimed { path, pid }
    }
}

/// The record at `path` once a window claimed it: its pid, when it is running. None while it
/// is still handed or cannot be read.
fn claimed(path: &Path) -> Option<Option<u32>> {
    match window::read(path).ok()?.state {
        WindowState::Handed => None,
        WindowState::Running { process } => Some(Some(process.pid)),
        WindowState::Ended { .. } => Some(None),
    }
}

/// Waits for the session of the record at `path` to end: the record says so, or its pid is no
/// longer there, or the record is gone (D19). A window closed without a word is a hang-up.
///
/// A session's pid goes a moment before its window writes how it ended, so a pid found gone is
/// read once more after [`SETTLE`] before it counts as a hang-up.
pub fn wait_end(path: &Path) -> WindowEnd {
    let alive = |holder: &Holder| process::window_alive(holder);
    loop {
        match ended(path, &alive) {
            Some(WindowEnd::HungUp) => {
                std::thread::sleep(SETTLE);
                return ended(path, &alive).unwrap_or(WindowEnd::HungUp);
            }
            Some(end) => return end,
            None => std::thread::sleep(POLL),
        }
    }
}

/// How the session of the record at `path` ended, none while it goes on.
fn ended(path: &Path, alive: &dyn Fn(&Holder) -> bool) -> Option<WindowEnd> {
    match window::read(path).map(|record| record.state) {
        Ok(WindowState::Ended { end, .. }) => Some(end),
        Ok(WindowState::Running { process }) if !alive(&process) => Some(WindowEnd::HungUp),
        Ok(_) => None,
        Err(_) => Some(WindowEnd::HungUp),
    }
}

/// A session to take up at start.
pub struct Adopted {
    /// Its record.
    pub path: PathBuf,
    /// The record's content.
    pub record: WindowRecord,
}

/// The session the records of `version` leave to take up first (D21): an ended one whose document
/// is unsigned, then a running one. A record whose question has no use is removed on the way: an
/// ended one whose document is signed, or none, and a running one whose pid is gone with its
/// document signed. A record still handed waits for its window.
pub fn adopt(state_dir: &Path, version: &str, folder: &ReleaseFolder) -> Option<Adopted> {
    let mut running = None;
    for (path, record) in window::records(state_dir, version) {
        match record.state {
            WindowState::Handed => {}
            WindowState::Running {
                process: ref holder,
            } if process::window_alive(holder) => {
                running.get_or_insert(Adopted { path, record });
            }
            WindowState::Running { .. } | WindowState::Ended { .. } => {
                if unsigned(folder, record.phase) || release::stale(folder, record.phase) {
                    return Some(Adopted { path, record });
                }
                let _ = window::remove(&path);
            }
        }
    }
    running
}

/// Whether `phase`'s document waits for a signature: it is there and not signed.
fn unsigned(folder: &ReleaseFolder, phase: Phase) -> bool {
    let path = match phase {
        Phase::Understanding => Some(folder.understanding_document()),
        Phase::Objectives => folder.objectives_document(),
        Phase::Design => Some(folder.design_document()),
        Phase::Nothing => None,
    };
    path.and_then(|path| std::fs::read_to_string(path).ok())
        .is_some_and(|text| {
            !matches!(
                DocumentSignature::read(&text),
                SignatureState::Signed { .. }
            )
        })
}
