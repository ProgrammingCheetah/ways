use std::cell::RefCell;
use std::time::UNIX_EPOCH;

use super::*;
use crate::app::actions::PhaseEnv;
use crate::app::begin::window::{WindowRecord, hand};
use crate::app::release::Phase;
use crate::fakes::FakeBoard;
use crate::manifest::Manifest;

const VERSION: &str = "0.6.4";
const MANIFEST: &str =
    "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

fn record(state: WindowState) -> WindowRecord {
    WindowRecord {
        root: PathBuf::from("/work"),
        version: VERSION.to_owned(),
        phase: Phase::Understanding,
        env: PhaseEnv {
            release: crate::app::actions::RunRelease::bare(VERSION, "/work"),
            phase: "understanding".to_owned(),
            input: None,
            ready: None,
            deliverable: None,
            lock: None,
            header: None,
        },
        state,
    }
}

fn ended() -> WindowState {
    WindowState::Ended {
        end: super::super::WindowEnd::Code(0),
    }
}

#[test]
fn begin_opens_no_second_session_while_one_runs() {
    let state = tempfile::tempdir().unwrap();
    let holder = Holder {
        pid: 4242,
        start: "100".to_owned(),
    };
    let path = hand(state.path(), &record(WindowState::Handed)).unwrap();
    assert!(running_session(state.path(), VERSION, &|_| true).is_none());

    crate::app::begin::window::update(&path, WindowState::Running { process: holder }).unwrap();

    let found = running_session(state.path(), VERSION, &|_| true).expect("a running session");
    assert_eq!(found.0, path);
    assert!(
        running_session(state.path(), VERSION, &|_| false).is_none(),
        "a record whose process is gone is no running session"
    );
    assert!(running_session(state.path(), "0.6.5", &|_| true).is_none());
}

#[test]
fn begin_asks_to_sign_an_ended_window_session_first() {
    let dir = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let manifest: Manifest = MANIFEST.parse().unwrap();
    let folder = ReleaseFolder::of(dir.path(), &manifest, VERSION);
    folder.ensure().unwrap();
    std::fs::write(
        folder.understanding_document(),
        "What we understood.\n\n## Deliverables\n- **DL1.** One.\n",
    )
    .unwrap();
    let done = hand(state.path(), &record(ended())).unwrap();
    let running = hand(
        state.path(),
        &record(WindowState::Running {
            process: crate::ports::Holder {
                pid: 1,
                start: "1970-01-01T00:00:00Z".to_owned(),
            },
        }),
    )
    .unwrap();

    let prompts = RefCell::new(Vec::new());
    let ask = |prompt: &str| -> io::Result<String> {
        prompts.borrow_mut().push(prompt.to_owned());
        Ok("y\n".to_owned())
    };
    let resumed = resume_ended(
        &FakeBoard::default(),
        &folder,
        state.path(),
        VERSION,
        UNIX_EPOCH,
        &EndSteps::none(),
        &ask,
    );

    let expected = format!("Sign {}? [Y/n] ", folder.understanding_document().display());
    assert_eq!(*prompts.borrow(), vec![expected]);
    assert_eq!(resumed.len(), 1);
    assert!(resumed[0].removed);
    assert!(!done.exists(), "the answered record is removed");
    assert!(running.exists(), "a running record is left alone");
    let text = std::fs::read_to_string(folder.understanding_document()).unwrap();
    assert!(text.contains("What we understood."));
    assert!(
        text.len() > "What we understood.\n\n## Deliverables\n- **DL1.** One.\n".len(),
        "signed: {text}"
    );
}

#[test]
fn begin_does_not_ask_to_sign_a_session_closed_half_way() {
    let dir = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let manifest: Manifest = MANIFEST.parse().unwrap();
    let folder = ReleaseFolder::of(dir.path(), &manifest, VERSION);
    folder.ensure().unwrap();
    std::fs::write(
        folder.understanding_document(),
        "Half done.\n\n## Deliverables\n- **DL1.** One.\n",
    )
    .unwrap();
    let half = hand(
        state.path(),
        &record(WindowState::Ended {
            end: super::super::WindowEnd::HungUp,
        }),
    )
    .unwrap();

    let ask = |_: &str| -> io::Result<String> { panic!("no prompt") };
    let resumed = resume_ended(
        &FakeBoard::default(),
        &folder,
        state.path(),
        VERSION,
        UNIX_EPOCH,
        &EndSteps::none(),
        &ask,
    );
    assert!(resumed.is_empty());
    assert!(half.exists());

    // Hung up, but it wrote its ready file: it said it was ready, so it is asked.
    let ready = state.path().join("begin").join(VERSION).join("x.ready");
    std::fs::write(&ready, "now").unwrap();
    let mut said = record(WindowState::Ended {
        end: super::super::WindowEnd::HungUp,
    });
    said.env.ready = Some(ready);
    let said_path = hand(state.path(), &said).unwrap();
    let asked = RefCell::new(0);
    let ask = |_: &str| -> io::Result<String> {
        *asked.borrow_mut() += 1;
        Ok("n\n".to_owned())
    };
    let resumed = resume_ended(
        &FakeBoard::default(),
        &folder,
        state.path(),
        VERSION,
        UNIX_EPOCH,
        &EndSteps::none(),
        &ask,
    );
    assert_eq!(resumed.len(), 1);
    assert_eq!(*asked.borrow(), 1);
    assert!(!said_path.exists());
    assert!(half.exists());
}

#[test]
fn begin_keeps_an_ended_record_whose_document_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let manifest: Manifest = MANIFEST.parse().unwrap();
    let folder = ReleaseFolder::of(dir.path(), &manifest, VERSION);
    let path = hand(state.path(), &record(ended())).unwrap();

    let ask = |_: &str| -> io::Result<String> { panic!("no prompt") };
    let resumed = resume_ended(
        &FakeBoard::default(),
        &folder,
        state.path(),
        VERSION,
        UNIX_EPOCH,
        &EndSteps::none(),
        &ask,
    );
    assert!(!resumed[0].removed);
    assert!(path.exists());
}
