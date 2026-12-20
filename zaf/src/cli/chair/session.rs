//! The phase pane's runtime (F8, D10): the pseudo-terminal, the threads, and every call the chair
//! makes into begin, the release folder and the runner, in this one module (D15).
//!
//! `Start` opens a pseudo-terminal with portable-pty, of the phase pane's size, and starts two
//! threads. One reads what the session writes and hands it on; the drawing feeds it to a vt100
//! parser. The other does what `zaf begin` does, through its app path: works out the phase due
//! (`begin::begin`), runs that phase's action on the pseudo-terminal's side (`begin::run_phase`,
//! the runner's `OnPty` plan, `ZAF_READY` set), and, once the ready file or the action's exit 0
//! leads on (`begin::leads_to_sign`), checks and signs the document through
//! `begin::complete_phase`, whose `[Y/n]` question the chair asks on its status line. A signed
//! objectives leads on: the phase due next is said. The loop polls [`Phases`] for what was heard
//! and hands it to the chair, which stays pure.

mod window;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use portable_pty::{MasterPty, PtySize, native_pty_system};
use tui_term::vt100;

use self::window::{Opened, Ran, WindowOf};
use super::model::{Chair, Command};
use super::panes::Tone;
use super::panes::phase::{PhaseCommand, PhaseEvent, first_due};
use crate::adapters::process;
use crate::app::actions::{PhaseEnv, PtySide, RunOutcome, RunResult, Terminal};
use crate::app::begin::window::{WindowEnd, WindowRecord, WindowState};
use crate::app::begin::{
    self, BeginOutcome, BeginRequest, Completion, EndSteps, PhaseRun, phase_word,
};
use crate::app::chair::ReleaseVersion;
use crate::app::epic::SignGuard;
use crate::app::release::{Phase, ReleaseFolder};
use crate::app::releases::Suggested;
use crate::cli::do_action::{run_named_args_in, run_named_phase_in};
use crate::composition::Composition;
use crate::domain::DeliverableId;
use crate::ports::Board;

/// How much the reader takes from the pseudo-terminal at a time.
const READ_CHUNK: usize = 16 * 1024;

/// Makes the board of a project.
pub type BoardOf = dyn Fn(&Composition) -> Result<Box<dyn Board>, String> + Send + Sync;

/// Runs a phase's action, named, in the project at a root, on a terminal, with a phase's
/// environment.
pub type RunOf = dyn Fn(&Path, &str, Terminal, PhaseEnv) -> RunOutcome + Send + Sync;

/// How a session reaches the board and the runner: the composition's board and `zaf begin`'s run
/// for real, fakes in a test.
#[derive(Clone)]
pub struct PhasePorts {
    /// The project's board.
    pub board: Arc<BoardOf>,
    /// The phase's action run.
    pub run: Arc<RunOf>,
    /// The `window-open` action's run: whether a window was asked for (0.6.4 D17, D20).
    pub window: Arc<WindowOf>,
    /// How long a window has to claim its record before the chair takes it back.
    pub claim_wait: Duration,
}

impl PhasePorts {
    /// The ports `zaf begin` uses: the manifest's board and the runner from the project's root.
    pub fn real() -> Self {
        Self {
            board: Arc::new(|composition: &Composition| {
                composition.board().map_err(|error| error.to_string())
            }),
            run: Arc::new(|root: &Path, name: &str, terminal, env| {
                run_named_phase_in(root, name, terminal, env)
            }),
            window: Arc::new(|root: &Path, version: &str, command: &[OsString]| {
                let outcome = run_named_args_in(root, "window-open", command, version);
                match outcome.result {
                    RunResult::Ok => Ok(()),
                    _ => Err(outcome
                        .meaning
                        .clone()
                        .or_else(|| outcome.headline())
                        .unwrap_or_else(|| "window-open failed".to_owned())),
                }
            }),
            claim_wait: window::CLAIM_WAIT,
        }
    }
}

/// What the session's threads say.
enum Heard {
    /// The session wrote this.
    Output(Vec<u8>),
    /// The phase due is `phase`, its action started, and `ready` is its ready file.
    Started { phase: String, ready: PathBuf },
    /// This, for the chair.
    Phase(PhaseEvent),
}

/// The chair's phase sessions: none, or the one running.
pub struct Phases {
    home: Option<PathBuf>,
    ports: PhasePorts,
    running: Option<Running>,
    queued: Vec<PhaseEvent>,
    /// The projects whose window records were read at start (D21).
    looked: BTreeSet<PathBuf>,
}

/// A session under way.
struct Running {
    master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    parser: vt100::Parser,
    heard: Receiver<Heard>,
    answers: Sender<String>,
    ready: Option<PathBuf>,
    told_ready: bool,
    size: (u16, u16),
    /// The phase's own thread, which a closing chair waits for a while ([`THREAD_WAIT`]).
    thread: Option<JoinHandle<()>>,
    /// Whether the action has ended: then there is no one left to hang up.
    exited: bool,
    /// Whether the session runs in a window of its own: it is no child of this pane, so the chair
    /// never hangs it up, and quitting leaves it running (D19).
    windowed: bool,
}

/// How long a closing chair waits for a session it hung up to end before it kills it.
pub const HANG_UP_WAIT: Duration = Duration::from_millis(500);
/// How long a closing chair waits for the phase's own thread to end, so a signature under way
/// is written whole.
pub const THREAD_WAIT: Duration = Duration::from_secs(2);

impl Phases {
    /// No session yet; sessions run with the zaf home `home` through `ports`.
    pub fn new(home: Option<PathBuf>, ports: PhasePorts) -> Self {
        Self {
            home,
            ports,
            running: None,
            queued: Vec::new(),
            looked: BTreeSet::new(),
        }
    }

    /// Carries out what the chair asked.
    pub fn carry(&mut self, command: PhaseCommand) {
        match command {
            PhaseCommand::Start {
                root,
                version,
                deliverable,
                rows,
                columns,
            } => self.begin_session(root, version, deliverable, (rows, columns), false),
            PhaseCommand::Resume {
                root,
                version,
                rows,
                columns,
            } => self.begin_session(root, version, None, (rows, columns), true),
            PhaseCommand::Type(bytes) => {
                if let Some(running) = self.running.as_mut() {
                    // A session that has gone has closed its side: there is no one to type to.
                    let _ = running
                        .writer
                        .write_all(&bytes)
                        .and_then(|()| running.writer.flush());
                }
            }
            PhaseCommand::HangUp => self.signal(libc::SIGHUP),
            PhaseCommand::Kill => self.signal(libc::SIGKILL),
            PhaseCommand::Answer(line) => {
                if let Some(running) = &self.running {
                    let _ = running.answers.send(line);
                }
            }
        }
    }

    /// Starts the session of `version` (`adopt`: the one its window records hold) unless one runs.
    fn begin_session(
        &mut self,
        root: PathBuf,
        version: ReleaseVersion,
        deliverable: Option<DeliverableId>,
        size: (u16, u16),
        adopt: bool,
    ) {
        if self.running.is_some() {
            return;
        }
        match self.start(root, version, deliverable, size, adopt) {
            Ok(running) => self.running = Some(running),
            Err(error) => self.queued.push(PhaseEvent::Refused(format!(
                "cannot open a terminal for the session: {error}"
            ))),
        }
    }

    /// At start, once for each project the chair reads: when the phase due's version has window
    /// records, the chair is asked to take the session up (D21).
    fn look_for_windows(&mut self, chair: &mut Chair) -> Vec<Command> {
        if self.running.is_some() || chair.phase.session.is_some() {
            return Vec::new();
        }
        let project = &chair.project;
        let Some(state) = project.state.as_ref() else {
            return Vec::new();
        };
        if !self.looked.insert(project.root.clone()) {
            return Vec::new();
        }
        let Some(version) = first_due(state) else {
            return Vec::new();
        };
        let records = begin::window::records(
            &crate::composition::state_dir_of(&project.root),
            version.as_str(),
        );
        if records.is_empty() {
            return Vec::new();
        }
        let root = project.root.clone();
        chair.resume_phase(root, version)
    }

    /// Sends `signal` to the session's process group, while there is a session.
    fn signal(&self, signal: libc::c_int) {
        if let Some(running) = &self.running {
            running.signal(signal);
        }
    }

    /// Hands what the threads said since the last poll to `chair` at `now`, and what it asks back:
    /// the session's screen when it wrote anything, its ready file once it is there, its events.
    /// The pseudo-terminal follows the pane's size. A settled session is let go.
    pub fn poll(&mut self, chair: &mut Chair, now: Instant) -> Vec<Command> {
        let mut commands = Vec::new();
        for event in std::mem::take(&mut self.queued) {
            commands.extend(chair.phase_event(event, now));
        }
        commands.extend(self.look_for_windows(chair));
        let Some(running) = self.running.as_mut() else {
            return commands;
        };
        let (mut wrote, mut over) = (false, false);
        while let Ok(heard) = running.heard.try_recv() {
            match heard {
                Heard::Output(bytes) => {
                    running.parser.process(&bytes);
                    wrote = true;
                }
                Heard::Started { phase, ready } => {
                    running.ready = Some(ready);
                    commands.extend(chair.phase_event(PhaseEvent::Started(phase), now));
                }
                Heard::Phase(event) => {
                    running.windowed |= matches!(event, PhaseEvent::InWindow(_));
                    running.exited |= matches!(event, PhaseEvent::Exited { .. });
                    over |= matches!(
                        event,
                        PhaseEvent::Done { .. } | PhaseEvent::Refused(_) | PhaseEvent::Idle
                    );
                    commands.extend(chair.phase_event(event, now));
                }
            }
        }
        if wrote {
            chair.phase_screen(running.parser.screen().clone());
        }
        if !running.told_ready && running.ready.as_deref().is_some_and(begin::is_ready) {
            running.told_ready = true;
            commands.extend(chair.phase_event(PhaseEvent::Ready, now));
        }
        if let Some(size) = chair.phase_size()
            && size != running.size
        {
            running.resize(size);
            chair.phase_screen(running.parser.screen().clone());
        }
        if over {
            self.running = None;
        }
        commands
    }

    /// The chair closes: a session still under way is hung up, as its terminal closing would, and
    /// killed when it has not ended within [`HANG_UP_WAIT`]; a question it asks is let go
    /// unanswered (the document stays unsigned); the phase's own thread is waited for at most
    /// [`THREAD_WAIT`], so a signature being written is written whole.
    pub fn end(mut self) {
        let Some(mut running) = self.running.take() else {
            return;
        };
        if running.windowed {
            // The window's session is its own: no hang-up, and the thread that watches it goes
            // with the chair.
            running.thread = None;
            return;
        }
        if !running.exited {
            running.signal(libc::SIGHUP);
            if !running.ended_within(HANG_UP_WAIT) {
                running.signal(libc::SIGKILL);
            }
        }
        let thread = running.thread.take();
        drop(running);
        let until = Instant::now() + THREAD_WAIT;
        if let Some(thread) = thread {
            while !thread.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    /// Opens the pseudo-terminal and starts the reader and the phase's own thread.
    fn start(
        &self,
        root: PathBuf,
        version: ReleaseVersion,
        deliverable: Option<DeliverableId>,
        (rows, columns): (u16, u16),
        adopt: bool,
    ) -> Result<Running, String> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols: columns,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| error.to_string())?;
        // The side the action runs on, as a plain file descriptor the runner takes (`PtySide`).
        let name = pair
            .master
            .tty_name()
            .ok_or("the pseudo-terminal has no name")?;
        let side = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOCTTY)
            .open(&name)
            .map_err(|error| format!("{}: {error}", name.display()))?;
        drop(pair.slave);
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|error| error.to_string())?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|error| error.to_string())?;
        let (said, heard) = mpsc::channel();
        let (answers, asked) = mpsc::channel();
        let output = said.clone();
        std::thread::Builder::new()
            .name("chair-phase-read".to_owned())
            .spawn(move || {
                let mut chunk = vec![0; READ_CHUNK];
                // Ends once every copy of the side is closed: the action has ended and the phase's
                // thread has let its copy go.
                while let Ok(read @ 1..) = reader.read(&mut chunk) {
                    if output.send(Heard::Output(chunk[..read].to_vec())).is_err() {
                        return;
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        let home = self.home.clone();
        let ports = self.ports.clone();
        let thread = std::thread::Builder::new()
            .name("chair-phase".to_owned())
            .spawn(move || {
                let work = Work {
                    root: &root,
                    version: version.as_str(),
                    deliverable,
                    home: home.as_deref(),
                    ports: &ports,
                    adopt,
                    said: &said,
                    asked: &asked,
                };
                work.run(side);
            })
            .map_err(|error| error.to_string())?;
        Ok(Running {
            master: pair.master,
            writer,
            parser: vt100::Parser::new(rows, columns, 0),
            heard,
            answers,
            ready: None,
            told_ready: false,
            size: (rows, columns),
            thread: Some(thread),
            exited: false,
            windowed: false,
        })
    }
}

impl Running {
    /// Sends `signal` to the session's process group: the terminal's foreground group, which is
    /// the action's own, since it leads a session of its own. Never zaf's own group.
    fn signal(&self, signal: libc::c_int) {
        if self.windowed {
            return;
        }
        let Some(group) = self.master.process_group_leader() else {
            return;
        };
        // SAFETY: getpgrp and kill take and return plain numbers; the group is checked to be
        // neither zaf's own nor one of the special ones before the signal is sent.
        unsafe {
            if group > 1 && group != libc::getpgrp() {
                libc::kill(-group, signal);
            }
        }
    }

    /// Whether the action ends within `wait`: the phase's thread says so, or has gone.
    fn ended_within(&self, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.heard.recv_timeout(left) {
                Ok(Heard::Phase(
                    PhaseEvent::Exited { .. }
                    | PhaseEvent::Done { .. }
                    | PhaseEvent::Refused(_)
                    | PhaseEvent::Idle,
                ))
                | Err(RecvTimeoutError::Disconnected) => return true,
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => return false,
            }
        }
    }

    /// The pseudo-terminal and the parser to `rows` by `columns`; the session hears of it as from
    /// a terminal resized.
    fn resize(&mut self, (rows, columns): (u16, u16)) {
        self.size = (rows, columns);
        let _ = self.master.resize(PtySize {
            rows,
            cols: columns,
            pixel_width: 0,
            pixel_height: 0,
        });
        self.parser.screen_mut().set_size(rows, columns);
    }
}

/// The phase's own thread: what `zaf begin` does for one phase, its question asked through the
/// chair.
struct Work<'a> {
    root: &'a Path,
    version: &'a str,
    /// The Deliverable an Understanding reopened from the palette changes (D12).
    deliverable: Option<DeliverableId>,
    home: Option<&'a Path>,
    ports: &'a PhasePorts,
    /// Whether the session is the one a window record holds, not the phase due's.
    adopt: bool,
    said: &'a Sender<Heard>,
    asked: &'a Receiver<String>,
}

impl Work<'_> {
    fn say(&self, event: PhaseEvent) {
        let _ = self.said.send(Heard::Phase(event));
    }

    fn done(&self, tone: Tone, words: String, next: Option<String>) {
        self.say(PhaseEvent::Done { tone, words, next });
    }

    /// The session's own name: a file or a link left by anyone earlier can never end it.
    fn ready_file(&self, state: &Path, phase: Phase) -> PathBuf {
        begin::ready_file(state, self.version, phase, &begin::session_token())
    }

    /// Says the phase and its ready file, as the session starts.
    fn started(&self, phase: Phase, ready: &Path) {
        let _ = self.said.send(Heard::Started {
            phase: phase_word(phase).to_owned(),
            ready: ready.to_owned(),
        });
    }

    /// Hands the session to a window (D19): the record's path once a window claimed it. None when
    /// no window opens or claims it, and why is said in the action's own sentence, the record
    /// taken back; the session then runs in the pane.
    fn hand_to_window(
        &self,
        root: &Path,
        folder: &ReleaseFolder,
        phase: Phase,
        ready: &Path,
        state: &Path,
    ) -> Option<PathBuf> {
        if !window::runs_in_window(phase) {
            return None;
        }
        // A reopen's Deliverable goes to the window as it goes to the pane (D12).
        let mut env = begin::phase_env(folder, self.version, phase).with_ready(ready.to_owned());
        if let Some(id) = &self.deliverable {
            env = env.with_deliverable(id.clone());
        }
        let record = WindowRecord {
            root: root.to_owned(),
            version: self.version.to_owned(),
            phase,
            env,
            state: WindowState::Handed,
        };
        let word = phase_word(phase);
        match window::open(&*self.ports.window, state, &record, self.ports.claim_wait) {
            Opened::Claimed { path, pid } => {
                self.say(PhaseEvent::InWindow(pid));
                Some(path)
            }
            Opened::Pane(why) => {
                self.say(PhaseEvent::Said(format!(
                    "{why}; the {word} runs in this pane"
                )));
                None
            }
        }
    }

    /// Works out the phase due, runs it on `side` and settles its signature; every way it ends is
    /// said, the last thing said being `Refused` or `Done`.
    fn run(&self, side: std::fs::File) {
        let composition = match Composition::discover_with_home(self.root, self.home) {
            Ok(composition) => composition,
            Err(error) => return self.say(PhaseEvent::Refused(error.to_string())),
        };
        let board = match (self.ports.board)(&composition) {
            Ok(board) => board,
            Err(error) => return self.say(PhaseEvent::Refused(error)),
        };
        let root = composition.root();
        let folder = ReleaseFolder::of(root, composition.manifest(), self.version);
        let ancestors = process::ancestors();
        let state_dir = composition.state_dir();
        let guard = SignGuard {
            state_dir: &state_dir,
            ancestors: &ancestors,
            alive: &process::alive,
        };
        let terminal = Terminal::Pty(PtySide::new(side.as_raw_fd()));
        let request = BeginRequest {
            version: self.version,
            folder: &folder,
            terminal,
            guard: &guard,
            phase: self.deliverable.as_ref().map(|_| Phase::Understanding),
            deliverable: self.deliverable.clone(),
        };
        let state = crate::composition::state_dir_of(root);
        let (phase, ready, ran, record) = if self.adopt {
            let Some(adopted) = window::adopt(&state, self.version, &folder) else {
                drop(side);
                return self.say(PhaseEvent::Idle);
            };
            let phase = adopted.record.phase;
            let ready = adopted
                .record
                .env
                .ready
                .clone()
                .unwrap_or_else(|| self.ready_file(&state, phase));
            self.started(phase, &ready);
            let end = match adopted.record.state {
                WindowState::Ended { end, .. } => end,
                WindowState::Running { process } => {
                    self.say(PhaseEvent::InWindow(Some(process.pid)));
                    window::wait_end(&adopted.path)
                }
                WindowState::Handed => WindowEnd::HungUp,
            };
            (phase, ready, Ok(Ran::Window(end)), Some(adopted.path))
        } else {
            let phase = match begin::begin(board.as_ref(), &request) {
                Ok(BeginOutcome::Due { phase, .. }) => phase,
                Ok(BeginOutcome::NothingDue(_)) => {
                    return self.say(PhaseEvent::Refused(format!(
                        "no phase of {} is due: its epics wait to be signed",
                        self.version
                    )));
                }
                Ok(BeginOutcome::Refused(refusal)) => {
                    return self.say(PhaseEvent::Refused(refusal.to_string()));
                }
                Err(error) => return self.say(PhaseEvent::Refused(error.to_string())),
            };
            let ready = self.ready_file(&state, phase);
            self.started(phase, &ready);
            // The window takes the session when one opens and claims it; else the pane runs it
            // (D20), and the status line says why.
            let (ran, record) = match self.hand_to_window(root, &folder, phase, &ready, &state) {
                Some(path) => (Ok(Ran::Window(window::wait_end(&path))), Some(path)),
                None => {
                    let run = |name: &str, env: PhaseEnv| {
                        (self.ports.run)(root, name, terminal, env.with_ready(ready.clone()))
                    };
                    let deliverable = self.deliverable.as_ref();
                    let ran = begin::run_phase(&folder, self.version, phase, deliverable, &run);
                    (ran.map(Ran::Pane), None)
                }
            };
            (phase, ready, ran, record)
        };
        let word = phase_word(phase);
        // The reader's end comes once this copy of the side is gone too.
        drop(side);
        let ran = match ran {
            Ok(ran) => ran,
            Err(error) => {
                self.say(PhaseEvent::Exited {
                    ready: false,
                    leads: false,
                });
                let folder = folder.path().display();
                return self.done(Tone::Failed, format!("cannot make {folder}: {error}"), None);
            }
        };
        let is_ready = begin::is_ready(&ready);
        let leads = ran.leads(is_ready);
        self.say(PhaseEvent::Exited {
            ready: is_ready,
            leads,
        });
        if !leads {
            let _ = std::fs::remove_file(&ready);
            if let Some(path) = &record {
                let _ = begin::window::remove(path);
            }
            let words = match &ran {
                Ran::Pane(PhaseRun::Undone { outcome }) => {
                    format!(
                        "the {word} ended with code {}: the phase is not done",
                        outcome.exit
                    )
                }
                Ran::Pane(PhaseRun::NotRun { outcome }) => outcome
                    .headline()
                    .unwrap_or_else(|| format!("the {word} did not run")),
                Ran::Pane(PhaseRun::Done) => format!("the {word} ended"),
                Ran::Window(WindowEnd::Code(code)) => {
                    format!("the {word} ended with code {code}: the phase is not done")
                }
                Ran::Window(WindowEnd::HungUp) => {
                    format!("the {word} was hung up: the phase is not done")
                }
            };
            return self.done(Tone::Failed, words, None);
        }
        // Dropping typed-ahead input is the asker's job: the chair's is any answer already queued
        // for the session, dropped before each question, so only an answer given to it can sign.
        let unanswered = std::cell::Cell::new(false);
        let ask = |prompt: &str| {
            while self.asked.try_recv().is_ok() {}
            let _ = self
                .said
                .send(Heard::Phase(PhaseEvent::Asked(prompt.to_owned())));
            self.asked.recv().map_err(|_| {
                unanswered.set(true);
                io::Error::other("the chair closed before it was answered")
            })
        };
        let steps = EndSteps {
            refusal: &|| crate::cli::begin::design_refusal(&composition, self.version),
            label: &|| crate::cli::begin::suggest_label(&composition, self.version),
        };
        let completion = begin::complete_phase_checked(
            board.as_ref(),
            &folder,
            self.version,
            phase,
            SystemTime::now(),
            &steps,
            &ask,
        );
        // The question is answered: its record has done its work (D21). One left unanswered (the
        // chair closed on it) keeps its record and ready file, so the next chair asks again.
        if !unanswered.get() || record.is_none() {
            let _ = std::fs::remove_file(&ready);
            if let Some(path) = &record {
                let _ = begin::window::remove(path);
            }
        }
        let shown = |path: &Path| {
            path.strip_prefix(root)
                .unwrap_or(path)
                .display()
                .to_string()
        };
        match completion {
            Ok(Completion::Signed(path, label)) => {
                // What is due now, not the phase a reopen asked for by name (D22).
                let now = BeginRequest {
                    phase: None,
                    deliverable: None,
                    ..request
                };
                let next = match begin::begin(board.as_ref(), &now) {
                    Ok(BeginOutcome::Due { phase: next, .. }) if next != phase => {
                        Some(next.words().to_owned())
                    }
                    _ => None,
                };
                self.done(
                    Tone::Done,
                    signed_words(&shown(&path), label.as_ref()),
                    next,
                );
            }
            Ok(Completion::NotSigned(path)) => {
                self.done(Tone::Plain, format!("{} is not signed", shown(&path)), None);
            }
            Ok(Completion::Changed(path)) => self.done(
                Tone::Failed,
                format!("{} changed while it asked; o asks again", shown(&path)),
                None,
            ),
            Ok(Completion::Missing(missing)) => {
                let words = if missing.is_empty() {
                    format!("the {word} left nothing to sign")
                } else {
                    missing.join("; ")
                };
                self.done(Tone::Failed, words, None);
            }
            Err(error) => self.done(Tone::Failed, error.to_string(), None),
        }
    }
}

/// What the status line says once `shown` is signed: with the label a signed Understanding gave a
/// New Release, or why it stays New Release (0.6.6 D34). The chair adds no word of its own.
fn signed_words(shown: &str, label: Option<&Suggested>) -> String {
    match label.and_then(Suggested::said) {
        Some(said) => format!("signed {shown} · {said}"),
        None => format!("signed {shown}"),
    }
}

#[cfg(test)]
mod tests;
