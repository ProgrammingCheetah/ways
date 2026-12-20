use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use super::*;
use crate::app::actions::RunResult;
use crate::app::begin::ready_file;
use crate::app::begin::window::{WindowRecord, hand, read};
use crate::app::release::Phase;
use crate::app::spawn::tick::PlannedLaunch;
use crate::domain::{DeliverableId, Instance, InstanceNumber, RoleName, TicketId};
use crate::ports::Holder;

const VERSION: &str = "0.6.4";

fn holder(pid: u32) -> Holder {
    Holder {
        pid,
        start: "1000".to_owned(),
    }
}

fn all_alive(_: &Holder) -> bool {
    true
}

/// A handed objectives record under `state`, its release folder under `root`.
fn handed(state: &Path, root: &Path) -> (PathBuf, PathBuf) {
    let release = root.join("release");
    std::fs::create_dir_all(&release).unwrap();
    let ready = ready_file(state, VERSION, Phase::Objectives, "feedfacefeedface");
    let record = WindowRecord {
        root: root.to_owned(),
        version: VERSION.to_owned(),
        phase: Phase::Objectives,
        env: PhaseEnv {
            release: crate::app::actions::RunRelease::bare(VERSION, release),
            phase: "objectives".to_owned(),
            input: Some(root.join("release/understanding.md")),
            ready: Some(ready.clone()),
            deliverable: Some(DeliverableId::from("DL2")),
            lock: None,
            header: None,
        },
        state: WindowState::Handed,
    };
    (hand(state, &record).unwrap(), ready)
}

fn outcome(exit: u8) -> RunOutcome {
    RunOutcome {
        result: if exit == 0 {
            RunResult::Ok
        } else {
            RunResult::Fail
        },
        name: "objectives".to_owned(),
        tier: None,
        exit,
        meaning: None,
        seconds: 0.0,
        log: None,
        on_terminal: true,
    }
}

/// Runs the window on `record` with `run`, a terminal, no one above, and a short grace.
fn window(
    state: &Path,
    record: &Path,
    ancestors: &[Holder],
    terminal: Terminal,
    run: &RunSession<'_>,
    hang_up: &(dyn Fn(u32) + Sync),
    closed: &(dyn Fn() -> bool + Sync),
) -> WindowOutcome {
    let guard = SignGuard {
        state_dir: state,
        ancestors,
        alive: &all_alive,
    };
    let request = WindowRequest {
        record,
        terminal,
        guard: &guard,
        holder_of: &|pid| Some(holder(pid)),
        grace: Duration::from_millis(50),
        poll: Duration::from_millis(10),
    };
    run_window(&request, run, hang_up, closed).expect("the window runs")
}

fn never() -> bool {
    false
}

#[test]
fn begin_window_refused_inside_an_instance() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let (record, _) = handed(&state, dir.path());
    runs::reserve(
        &state,
        &PlannedLaunch {
            instance: Instance {
                role: RoleName::from("team"),
                epic: TicketId::from(10),
                number: InstanceNumber::from(3),
            },
        },
        &holder(4242),
        "2026-11-09T08:00:00Z",
    )
    .unwrap();
    let ran = AtomicBool::new(false);
    let run = |_: &str, _: &Path, _: PhaseEnv, _: &dyn Fn(u32)| {
        ran.store(true, Ordering::SeqCst);
        outcome(0)
    };
    let inside = window(
        &state,
        &record,
        &[holder(5000), holder(4242), holder(1)],
        Terminal::Present,
        &run,
        &|_| {},
        &never,
    );
    assert_eq!(
        inside,
        WindowOutcome::Refused(BeginRefusal::InsideInstance {
            instance: "team instance 3 on #10".to_owned()
        })
    );
    let bare = window(
        &state,
        &record,
        &[holder(1)],
        Terminal::Absent,
        &run,
        &|_| {},
        &never,
    );
    assert_eq!(bare, WindowOutcome::Refused(BeginRefusal::NoTerminal));
    assert!(!ran.load(Ordering::SeqCst), "no action ran");
    assert_eq!(
        read(&record).unwrap().state,
        WindowState::Handed,
        "the record was not claimed"
    );
}

#[test]
fn begin_window_runs_the_phase_action_with_its_environment() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let (record, ready) = handed(&state, dir.path());
    let seen: Mutex<Option<(String, PhaseEnv)>> = Mutex::new(None);
    let run = |name: &str, root: &Path, env: PhaseEnv, started: &dyn Fn(u32)| {
        started(4321);
        assert_eq!(root, dir.path(), "the action runs in the record's project");
        *seen.lock().unwrap() = Some((name.to_owned(), env));
        outcome(3)
    };
    let done = window(
        &state,
        &record,
        &[holder(1)],
        Terminal::Present,
        &run,
        &|_| {},
        &never,
    );
    let (name, env) = seen.lock().unwrap().take().expect("the action ran");
    assert_eq!(name, "objectives");
    assert_eq!(env.release.key(), VERSION);
    assert_eq!(env.ready, Some(ready));
    assert_eq!(env.deliverable, Some(DeliverableId::from("DL2")));
    assert_eq!(env.release.dir(), dir.path().join("release"));
    let WindowOutcome::Ended { end, outcome, .. } = done else {
        panic!("the window ended: {done:?}");
    };
    assert_eq!(end, WindowEnd::Code(3));
    assert_eq!(outcome.exit, 3, "the window exits with the action's code");
    let WindowState::Ended { end, .. } = read(&record).unwrap().state else {
        panic!("the end is written");
    };
    assert_eq!(end, WindowEnd::Code(3));
    // Claimed once: a second window finds it taken.
    let again = window(
        &state,
        &record,
        &[holder(1)],
        Terminal::Present,
        &run,
        &|_| {},
        &never,
    );
    assert_eq!(again, WindowOutcome::NotClaimed(WindowRefusal::Taken));
}

#[test]
fn begin_window_ends_the_session_once_ready() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let (record, ready) = handed(&state, dir.path());
    let hung = AtomicU32::new(0);
    let hang_up = |pid: u32| hung.store(pid, Ordering::SeqCst);
    let run = |_: &str, _: &Path, _: PhaseEnv, started: &dyn Fn(u32)| {
        started(4321);
        // The pid is written while the session runs.
        assert!(matches!(
            read(&record).unwrap().state,
            WindowState::Running { ref process } if process.pid == 4321
        ));
        std::fs::create_dir_all(ready.parent().unwrap()).unwrap();
        std::fs::write(&ready, "now\n").unwrap();
        let from = Instant::now();
        while hung.load(Ordering::SeqCst) == 0 {
            assert!(from.elapsed() < Duration::from_secs(10), "never hung up");
            std::thread::sleep(Duration::from_millis(5));
        }
        outcome(129)
    };
    let done = window(
        &state,
        &record,
        &[holder(1)],
        Terminal::Present,
        &run,
        &hang_up,
        &never,
    );
    assert_eq!(hung.load(Ordering::SeqCst), 4321);
    let WindowOutcome::Ended { end, outcome, .. } = done else {
        panic!("the window ended: {done:?}");
    };
    assert_eq!(end, WindowEnd::HungUp);
    assert_eq!(outcome.exit, 129);
}

#[test]
fn begin_window_writes_the_end_when_hung_up() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let (record, _) = handed(&state, dir.path());
    let closed = AtomicBool::new(false);
    let hung = AtomicU32::new(0);
    let hang_up = |pid: u32| hung.store(pid, Ordering::SeqCst);
    let run = |_: &str, _: &Path, _: PhaseEnv, started: &dyn Fn(u32)| {
        started(777);
        closed.store(true, Ordering::SeqCst);
        let from = Instant::now();
        while hung.load(Ordering::SeqCst) == 0 {
            assert!(from.elapsed() < Duration::from_secs(10), "never hung up");
            std::thread::sleep(Duration::from_millis(5));
        }
        outcome(129)
    };
    let is_closed = || closed.load(Ordering::SeqCst);
    let done = window(
        &state,
        &record,
        &[holder(1)],
        Terminal::Present,
        &run,
        &hang_up,
        &is_closed,
    );
    assert_eq!(hung.load(Ordering::SeqCst), 777, "the session was hung up");
    assert!(matches!(
        done,
        WindowOutcome::Ended {
            end: WindowEnd::HungUp,
            written: None,
            ..
        }
    ));
    let WindowState::Ended { end, .. } = read(&record).unwrap().state else {
        panic!("the end is written");
    };
    assert_eq!(end, WindowEnd::HungUp);
}

#[test]
fn begin_window_signs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let (record, _) = handed(&state, dir.path());
    let document = dir.path().join("release/objectives.md");
    std::fs::write(&document, "# Objectives\n\nWritten, not signed.\n").unwrap();
    let before = std::fs::read(&document).unwrap();
    let run = |_: &str, _: &Path, _: PhaseEnv, started: &dyn Fn(u32)| {
        started(55);
        outcome(0)
    };
    let done = window(
        &state,
        &record,
        &[holder(1)],
        Terminal::Present,
        &run,
        &|_| {},
        &never,
    );
    assert!(matches!(done, WindowOutcome::Ended { .. }));
    assert_eq!(std::fs::read(&document).unwrap(), before);
    let mut files: Vec<_> = std::fs::read_dir(dir.path().join("release"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    files.sort();
    assert_eq!(files, vec![std::ffi::OsString::from("objectives.md")]);
}
