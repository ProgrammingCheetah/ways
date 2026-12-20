//! The chair's window run (0.6.4 E4): the pane takes the session back when no window opens or
//! claims it, and says why; at start the chair takes up the version's window records.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{ACTION, Phases, VERSION, chair_on, drive, ports_with, project, shim};
use crate::app::actions::PhaseEnv;
use crate::app::begin::window::{self, WindowEnd, WindowRecord, WindowState};
use crate::app::release::Phase;
use crate::cli::chair::keys::Key;
use crate::cli::chair::model::{Chair, Command};
use crate::cli::chair::panes::phase::{Ask, PhaseCommand, QUIET_FOR};
use crate::cli::chair::session::window::WindowOf;
use crate::domain::{DocumentSignature, SignatureState};

/// The records of `VERSION` under the project at `root`.
fn records(root: &Path) -> Vec<(PathBuf, WindowRecord)> {
    window::records(&crate::composition::state_dir_of(root), VERSION)
}

/// Whether the chair asks to sign.
fn asks_to_sign(chair: &Chair) -> bool {
    chair
        .phase
        .session
        .as_ref()
        .is_some_and(|session| matches!(session.ask, Some(Ask::Sign(_))))
}

/// A `window-open` that answers `answer` and starts nothing.
fn window_open(answer: Result<(), String>) -> Arc<WindowOf> {
    Arc::new(move |_: &Path, _: &str, _: &[OsString]| answer.clone())
}

/// A chair on a new project with a home and the `zaf` shim: the folder that holds them, the
/// root, the chair, and its sessions through `window` with `claim_wait` to claim.
fn chair_with(
    window: Arc<WindowOf>,
    claim_wait: Duration,
) -> (tempfile::TempDir, PathBuf, Chair, Phases) {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).expect("home");
    let root = project(dir.path());
    let bin = shim(dir.path());
    let chair = chair_on(&root);
    let ports = ports_with(home.clone(), &bin, window, claim_wait);
    (dir, root, chair, Phases::new(Some(home), ports))
}

/// Presses `o` on a new project and drives the chair until the sign question comes, the window
/// being `window` and its claim waited for `claim_wait`: the folder, the root, what was seen, and
/// whether the question came.
fn run_objectives(
    window: Arc<WindowOf>,
    claim_wait: Duration,
) -> (tempfile::TempDir, PathBuf, Vec<String>, bool) {
    let (dir, root, mut chair, mut phases) = chair_with(window, claim_wait);
    // The session starts a moment late, so the status line's first words are seen before the
    // session's own.
    std::fs::write(
        root.join(".zaf/actions/objectives"),
        ACTION.replacen("mkdir -p", "sleep 1\nmkdir -p", 1),
    )
    .expect("a slower action");
    let mut seen = Vec::new();
    for command in chair.key(Key::Char('o'), Instant::now()) {
        let Command::Phase(command) = command else {
            panic!("only the phase is started: {command:?}");
        };
        phases.carry(command);
    }
    let limit = Duration::from_secs(30);
    let asked = drive(&mut chair, &mut phases, &mut seen, asks_to_sign, limit);
    (dir, root, seen, asked)
}

#[test]
fn chair_runs_in_the_pane_when_no_window_opens() {
    let sentence = "no window can open here: neither WAYLAND_DISPLAY nor DISPLAY is set";
    let (_dir, root, seen, asked) = run_objectives(
        window_open(Err(sentence.to_owned())),
        Duration::from_secs(10),
    );

    assert!(asked, "the sign question came: {seen:#?}");
    assert_eq!(
        std::fs::read_to_string(root.join("typed")).expect("the pane's session read a line"),
        "/exit",
        "the session ran in the pane"
    );
    assert!(records(&root).is_empty(), "no record is left behind");
}

#[test]
fn chair_runs_in_the_pane_when_the_window_does_not_claim() {
    let (_dir, root, seen, asked) = run_objectives(window_open(Ok(())), Duration::from_millis(300));

    assert!(asked, "the sign question came: {seen:#?}");
    assert_eq!(
        std::fs::read_to_string(root.join("typed")).expect("the pane's session read a line"),
        "/exit",
        "the session ran in the pane"
    );
    assert!(
        records(&root).is_empty(),
        "the chair took the record back, so no window can claim it"
    );
    assert!(
        seen.iter()
            .any(|seen| seen.contains("no window took the session")),
        "the status line said the window did not claim: {seen:#?}"
    );
}

#[test]
fn chair_says_why_it_used_the_pane() {
    let sentence = "no window can open here: no terminal is installed (set TERMINAL to one)";
    let (_dir, _root, seen, asked) = run_objectives(
        window_open(Err(sentence.to_owned())),
        Duration::from_secs(10),
    );

    assert!(asked, "the sign question came: {seen:#?}");
    assert!(
        seen.iter().any(|seen| seen.contains(sentence)),
        "the status line gave the action's own sentence: {seen:#?}"
    );
}

/// An objectives document waiting for its signature, and a record of its window session in
/// `state`.
fn leave_record(root: &Path, state: WindowState) -> PathBuf {
    let folder = root.join(format!(".teams/releases/{VERSION}"));
    std::fs::write(
        folder.join("objectives.md"),
        "Objectives of the fake release.\n",
    )
    .expect("objectives");
    let state_dir = crate::composition::state_dir_of(root);
    let ready = state_dir
        .join("begin")
        .join(VERSION)
        .join("objectives.0123456789abcdef.ready");
    let record = WindowRecord {
        root: root.to_owned(),
        version: VERSION.to_owned(),
        phase: Phase::Objectives,
        env: PhaseEnv {
            release: crate::app::actions::RunRelease::bare(VERSION, folder.clone()),
            phase: "objectives".to_owned(),
            input: Some(folder.join("understanding.md")),
            ready: Some(ready),
            deliverable: None,
            lock: None,
            header: None,
        },
        state: WindowState::Handed,
    };
    let path = window::hand(&state_dir, &record).expect("handed");
    window::update(&path, state).expect("state");
    path
}

/// A session that ended with code 0.
fn ended() -> WindowState {
    WindowState::Ended {
        end: WindowEnd::Code(0),
    }
}

/// A session running as `pid`, with the start the OS reports for it (a pid that is not there has
/// a start no process has).
fn running(pid: u32) -> WindowState {
    WindowState::Running {
        process: crate::adapters::process::holder_of(pid).unwrap_or(crate::ports::Holder {
            pid,
            start: "no such process".to_owned(),
        }),
    }
}

#[test]
fn chair_asks_to_sign_an_ended_window_session_at_start() {
    let (_dir, root, mut chair, mut phases) =
        chair_with(window_open(Err("no window".to_owned())), Duration::ZERO);
    let path = leave_record(&root, ended());
    let mut seen = Vec::new();
    let limit = Duration::from_secs(30);

    let asked = drive(&mut chair, &mut phases, &mut seen, asks_to_sign, limit);

    assert!(
        asked,
        "the sign question came with no key pressed: {seen:#?}"
    );
    let session = chair.phase.session.as_ref().expect("a session");
    let Some(Ask::Sign(signed)) = session.ask.clone() else {
        panic!("a sign question");
    };
    assert!(signed.ends_with("objectives.md"), "{signed:?}");
    assert!(
        path.exists(),
        "the record stays until the question is answered"
    );

    let later = Instant::now() + QUIET_FOR;
    for command in chair.key(Key::Enter, later) {
        if let Command::Phase(command @ PhaseCommand::Answer(_)) = command {
            phases.carry(command);
        }
    }
    let done = |chair: &Chair| chair.phase.session.is_none();
    let settled = drive(&mut chair, &mut phases, &mut seen, done, limit);
    assert!(settled, "the question settled: {seen:#?}");
    let objectives = root.join(format!(".teams/releases/{VERSION}/objectives.md"));
    let text = std::fs::read_to_string(objectives).expect("objectives");
    assert!(matches!(
        DocumentSignature::read(&text),
        SignatureState::Signed { .. }
    ));
    assert!(!path.exists(), "the record is removed once it is answered");
}

#[test]
fn chair_adopts_a_running_window_session() {
    let (_dir, root, mut chair, mut phases) =
        chair_with(window_open(Err("no window".to_owned())), Duration::ZERO);
    let pid = std::process::id();
    let path = leave_record(&root, running(pid));
    let mut seen = Vec::new();
    let limit = Duration::from_secs(30);

    let shown = drive(
        &mut chair,
        &mut phases,
        &mut seen,
        |chair| {
            let words = format!("in its own window, pid {pid}");
            chair
                .note
                .as_ref()
                .is_some_and(|note| note.words.contains(&words))
        },
        limit,
    );
    assert!(shown, "the chair shows the session running: {seen:#?}");
    assert!(!asks_to_sign(&chair), "nothing is asked while it runs");

    // The window's session ends: the chair, watching, asks to sign.
    window::update(&path, ended()).expect("ended");
    let asked = drive(&mut chair, &mut phases, &mut seen, asks_to_sign, limit);
    assert!(
        asked,
        "the sign question came once the record ended: {seen:#?}"
    );
}

type Commands = Arc<std::sync::Mutex<Vec<Vec<OsString>>>>;

/// A `window-open` that starts a window of its own: it takes the record named in the command
/// line, claims it as `pid`, writes the objectives, and after `lasts` ends it with `end`, when
/// that is given. Each command line it was run with is kept.
fn working_window(
    pid: u32,
    lasts: Duration,
    end: Option<WindowState>,
    commands: Commands,
) -> Arc<WindowOf> {
    Arc::new(move |root: &Path, _: &str, command: &[OsString]| {
        let record = PathBuf::from(&command[3]);
        assert!(record.exists(), "the record is written before the window");
        commands.lock().expect("commands").push(command.to_vec());
        let folder = root.join(format!(".teams/releases/{VERSION}"));
        let end = end.clone();
        std::thread::spawn(move || {
            let this = crate::adapters::process::holder_of(pid).unwrap_or(crate::ports::Holder {
                pid,
                start: "no such process".to_owned(),
            });
            window::claim(&record, this).expect("claimed");
            std::fs::write(
                folder.join("objectives.md"),
                "Objectives of the fake release.\n",
            )
            .expect("objectives");
            std::thread::sleep(lasts);
            if let Some(end) = end {
                window::update(&record, end).expect("ended");
            }
        });
        Ok(())
    })
}

/// A `window-open` that opens a window as zaf does: the command line's record is run by the real
/// `run_window`, which claims it, with a session that is a real `sleep` process kept in `session`.
fn zaf_window(session: Arc<std::sync::Mutex<Option<std::process::Child>>>) -> Arc<WindowOf> {
    use crate::app::actions::{RunOutcome, RunResult, Terminal};
    use crate::app::begin::window::session::{WindowRequest, run_window};
    use crate::app::epic::SignGuard;
    Arc::new(move |root: &Path, _: &str, command: &[OsString]| {
        let record = PathBuf::from(&command[3]);
        let session = session.clone();
        let state = crate::composition::state_dir_of(root);
        std::thread::spawn(move || {
            let guard = SignGuard {
                state_dir: &state,
                ancestors: &[],
                alive: &|_| true,
            };
            let request = WindowRequest {
                record: &record,
                terminal: Terminal::Present,
                guard: &guard,
                holder_of: &crate::adapters::process::holder_of,
                grace: Duration::from_secs(3600),
                poll: Duration::from_millis(20),
            };
            let run = |name: &str, _: &Path, _: PhaseEnv, started: &dyn Fn(u32)| {
                let child = std::process::Command::new("sleep")
                    .arg("60")
                    .spawn()
                    .expect("sleep");
                started(child.id());
                *session.lock().expect("session") = Some(child);
                let exit = loop {
                    let code = session
                        .lock()
                        .expect("session")
                        .as_mut()
                        .and_then(|child| child.try_wait().ok().flatten());
                    if let Some(code) = code {
                        break u8::try_from(code.code().unwrap_or(1)).unwrap_or(1);
                    }
                    std::thread::sleep(Duration::from_millis(20));
                };
                RunOutcome {
                    result: RunResult::Ok,
                    name: name.to_owned(),
                    tier: None,
                    exit,
                    meaning: None,
                    seconds: 0.0,
                    log: None,
                    on_terminal: true,
                }
            };
            let _ = run_window(&request, &run, &|_| {}, &|| false);
        });
        Ok(())
    })
}

/// Presses `o`.
fn press_o(chair: &mut Chair, phases: &mut Phases) {
    for command in chair.key(Key::Char('o'), Instant::now()) {
        if let Command::Phase(command) = command {
            phases.carry(command);
        }
    }
}

#[test]
fn working_window_claims_its_record() {
    let pid = std::process::id();
    let window = working_window(pid, Duration::from_secs(60), None, Commands::default());
    let (_dir, root, mut chair, mut phases) = chair_with(window, Duration::from_secs(10));
    press_o(&mut chair, &mut phases);
    let mut seen = Vec::new();
    let words = format!("in its own window, pid {pid}");
    let shown = drive(
        &mut chair,
        &mut phases,
        &mut seen,
        |chair| {
            chair
                .note
                .as_ref()
                .is_some_and(|note| note.words.contains(&words))
        },
        Duration::from_secs(30),
    );
    assert!(shown, "{seen:#?}");

    // The real claim ran: the record is running as this process with the OS's start time, and
    // a second claim is refused as taken.
    let (path, record) = records(&root).remove(0);
    let this = crate::adapters::process::holder_of(pid).expect("this process");
    assert_eq!(
        record.state,
        WindowState::Running {
            process: this.clone()
        }
    );
    assert_eq!(
        window::claim(&path, this),
        Err(window::WindowRefusal::Taken)
    );
}

#[test]
fn chair_opens_a_phase_in_a_window() {
    let pid = std::process::id();
    let window = working_window(pid, Duration::from_secs(60), None, Commands::default());
    let (_dir, root, mut chair, mut phases) = chair_with(window, Duration::from_secs(10));
    press_o(&mut chair, &mut phases);
    let mut seen = Vec::new();
    let words = format!("in its own window, pid {pid}");

    let shown = drive(
        &mut chair,
        &mut phases,
        &mut seen,
        |chair| {
            chair
                .note
                .as_ref()
                .is_some_and(|note| note.words.contains(&words))
        },
        Duration::from_secs(30),
    );

    assert!(shown, "the chair said the window runs it: {seen:#?}");
    assert_eq!(records(&root).len(), 1, "the record is there while it runs");
    assert!(!asks_to_sign(&chair));
    assert!(!root.join("typed").exists(), "no pane session ran");
    let session = chair.phase.session.as_ref().expect("a session");
    assert_eq!(session.window, Some(Some(pid)));
}

#[test]
fn chair_hands_its_own_binary_to_the_window() {
    let commands = Commands::default();
    let window = working_window(
        std::process::id(),
        Duration::from_secs(60),
        None,
        commands.clone(),
    );
    let (_dir, root, mut chair, mut phases) = chair_with(window, Duration::from_secs(10));
    press_o(&mut chair, &mut phases);
    let mut seen = Vec::new();
    let run = drive(
        &mut chair,
        &mut phases,
        &mut seen,
        |_| !commands.lock().expect("commands").is_empty(),
        Duration::from_secs(30),
    );

    assert!(run, "window-open was run: {seen:#?}");
    let command = commands.lock().expect("commands")[0].clone();
    let own = std::env::current_exe().expect("this binary");
    assert_eq!(command[0], own.as_os_str());
    assert_eq!(command[1], "begin");
    assert_eq!(command[2], "window");
    let record = PathBuf::from(&command[3]);
    assert!(record.starts_with(crate::composition::state_dir_of(&root)));
}

#[test]
fn chair_asks_to_sign_when_the_window_session_ends() {
    let window = working_window(
        std::process::id(),
        Duration::from_millis(500),
        Some(ended()),
        Commands::default(),
    );
    let (_dir, _root, mut chair, mut phases) = chair_with(window, Duration::from_secs(10));
    press_o(&mut chair, &mut phases);
    let mut seen = Vec::new();

    let asked = drive(
        &mut chair,
        &mut phases,
        &mut seen,
        asks_to_sign,
        Duration::from_secs(30),
    );

    assert!(asked, "the sign question came: {seen:#?}");
}

#[test]
fn chair_reads_a_dead_window_as_ended() {
    let mut child = std::process::Command::new("true").spawn().expect("true");
    let pid = child.id();
    child.wait().expect("ended");
    let window = working_window(pid, Duration::ZERO, None, Commands::default());
    let (_dir, _root, mut chair, mut phases) = chair_with(window, Duration::from_secs(10));
    press_o(&mut chair, &mut phases);
    let mut seen = Vec::new();

    let ended = drive(
        &mut chair,
        &mut phases,
        &mut seen,
        |chair| {
            chair
                .note
                .as_ref()
                .is_some_and(|note| note.words.contains("was hung up"))
        },
        Duration::from_secs(30),
    );

    assert!(ended, "the dead window ended the run: {seen:#?}");
    assert!(!asks_to_sign(&chair), "a hung-up session is not signed");
}

#[test]
fn quitting_the_chair_leaves_a_session_it_opened_running() {
    let session = Arc::new(std::sync::Mutex::new(None));
    let window = zaf_window(session.clone());
    let (_dir, root, mut chair, mut phases) = chair_with(window, Duration::from_secs(10));
    press_o(&mut chair, &mut phases);
    let mut seen = Vec::new();
    let shown = drive(
        &mut chair,
        &mut phases,
        &mut seen,
        |chair| {
            chair
                .phase
                .session
                .as_ref()
                .is_some_and(|session| session.window.is_some())
        },
        Duration::from_secs(30),
    );
    assert!(shown, "{seen:#?}");

    let started = Instant::now();
    phases.carry(PhaseCommand::HangUp);
    phases.end();

    assert!(started.elapsed() < Duration::from_secs(1), "no wait for it");
    let mut held = session.lock().expect("session");
    let child = held.as_mut().expect("the window ran a session");
    assert!(
        child.try_wait().expect("wait").is_none(),
        "the window's session still runs"
    );
    assert_eq!(records(&root).len(), 1, "its record stays");
    child.kill().expect("kill");
}

#[test]
fn chair_hands_a_reopen_s_deliverable_to_the_window() {
    use crate::domain::DeliverableId;

    let pid = std::process::id();
    let window = working_window(pid, Duration::from_secs(60), None, Commands::default());
    let (_dir, root, mut chair, mut phases) = chair_with(window, Duration::from_secs(10));
    let folder = root.join(format!(".teams/releases/{VERSION}"));
    std::fs::create_dir_all(&folder).expect("the release folder");
    std::fs::write(
        folder.join("understanding.md"),
        "# Understanding\n\n## Deliverables\n\n- **DL1.** See the build.\n- **DL2.** Stop it.\n",
    )
    .expect("an understanding");
    phases.carry(PhaseCommand::Start {
        root: root.clone(),
        version: crate::domain::ReleaseVersion::from(VERSION),
        deliverable: Some(DeliverableId::from("DL2")),
        rows: 24,
        columns: 80,
    });
    let mut seen = Vec::new();

    let handed = drive(
        &mut chair,
        &mut phases,
        &mut seen,
        |_| !records(&root).is_empty(),
        Duration::from_secs(30),
    );

    assert!(handed, "the window got a record: {seen:#?}");
    let (_, record) = records(&root).remove(0);
    assert_eq!(record.phase, Phase::Understanding);
    assert_eq!(record.env.deliverable, Some(DeliverableId::from("DL2")));
}

#[test]
fn chair_asks_to_sign_an_ended_understanding_at_start() {
    let (_dir, root, mut chair, mut phases) =
        chair_with(window_open(Err("no window".to_owned())), Duration::ZERO);
    let folder = root.join(format!(".teams/releases/{VERSION}"));
    std::fs::write(
        folder.join("understanding.md"),
        "# Understanding\n\n## Deliverables\n\n- **DL1.** See the build.\n",
    )
    .expect("an understanding");
    let state_dir = crate::composition::state_dir_of(&root);
    let record = WindowRecord {
        root: root.clone(),
        version: VERSION.to_owned(),
        phase: Phase::Understanding,
        env: PhaseEnv {
            release: crate::app::actions::RunRelease::bare(VERSION, folder),
            phase: "understanding".to_owned(),
            input: None,
            ready: None,
            deliverable: None,
            lock: None,
            header: None,
        },
        state: WindowState::Handed,
    };
    let path = window::hand(&state_dir, &record).expect("handed");
    window::update(&path, ended()).expect("ended");
    let mut seen = Vec::new();

    let asked = drive(
        &mut chair,
        &mut phases,
        &mut seen,
        asks_to_sign,
        Duration::from_secs(30),
    );

    assert!(asked, "the sign question came: {seen:#?}");
    let session = chair.phase.session.as_ref().expect("a session");
    let Some(Ask::Sign(signed)) = session.ask.clone() else {
        panic!("a sign question");
    };
    assert!(signed.ends_with("understanding.md"), "{signed:?}");
    assert!(path.exists(), "the record stays until it is answered");
}

#[test]
fn a_session_whose_pid_went_just_before_its_end_was_written_is_not_hung_up() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = project(dir.path());
    // No process has this pid: the session is gone, and its window has yet to write the end.
    let path = leave_record(&root, running(u32::MAX - 1));
    let late = path.clone();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        window::update(&late, ended()).expect("ended");
    });

    let end = crate::cli::chair::session::window::wait_end(&path);

    writer.join().expect("the writer");
    assert_eq!(end, WindowEnd::Code(0));
}

#[test]
fn reused_process_number_is_not_a_running_window() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = project(dir.path());
    // This process runs, but not as the one the record names: its number was handed out again.
    let mut reused = crate::adapters::process::holder_of(std::process::id()).expect("this process");
    reused.start.push_str(" earlier");
    let path = leave_record(
        &root,
        WindowState::Running {
            process: reused.clone(),
        },
    );

    assert!(!crate::adapters::process::window_alive(&reused));
    let end = crate::cli::chair::session::window::wait_end(&path);

    assert_eq!(end, WindowEnd::HungUp);
}

#[test]
fn old_window_record_counts_as_running_only_while_its_process_is_a_zaf() {
    // No start time: this test process is running, but is no zaf.
    let old = crate::ports::Holder {
        pid: std::process::id(),
        start: String::new(),
    };
    assert!(!crate::adapters::process::window_alive(&old));
    let gone = crate::ports::Holder {
        pid: u32::MAX - 1,
        start: String::new(),
    };
    assert!(!crate::adapters::process::window_alive(&gone));
}
