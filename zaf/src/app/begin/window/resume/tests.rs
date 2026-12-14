use std::cell::RefCell;
use std::time::{Duration, UNIX_EPOCH};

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
            version: VERSION.to_owned(),
            phase: "understanding".to_owned(),
            release_dir: PathBuf::from("/work"),
            input: None,
            ready: None,
            deliverable: None,
        },
        state,
    }
}

fn ended() -> WindowState {
    WindowState::Ended {
        end: super::super::WindowEnd::Code(0),
        at: UNIX_EPOCH + Duration::from_secs(5),
    }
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
            pid: 1,
            at: UNIX_EPOCH,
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
        &|| None,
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
        &|| None,
        &ask,
    );
    assert!(!resumed[0].removed);
    assert!(path.exists());
}
