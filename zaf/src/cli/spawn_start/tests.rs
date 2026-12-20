use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::*;
use crate::app::schedule::lock::Holding;
use crate::app::spawn::scheduler::Launch;
use crate::app::spawn::start_record::StartStep;
use crate::composition::STATE_DIR;
use crate::ports::Holder;

/// A machine that records what it was asked to start, with `running` holding the lock.
#[derive(Default)]
struct Fake {
    running: Option<Holding>,
    refuses: bool,
    launched: Mutex<Vec<Launch>>,
}

impl Processes for Fake {
    fn program(&self) -> Result<PathBuf, String> {
        Ok(PathBuf::from("/usr/local/bin/zaf"))
    }

    fn scheduler(&self, _state_dir: &Path) -> Option<Holding> {
        self.running.clone()
    }

    fn terminate(&self, _holder: &Holder) {}

    fn detach(&self, launch: &Launch) -> Result<u32, String> {
        self.launched
            .lock()
            .expect("not poisoned")
            .push(launch.clone());
        if self.refuses {
            return Err("it exited 1".to_owned());
        }
        Ok(5150)
    }

    fn ask_tick(&self, _state_dir: &Path) -> Result<Option<Holding>, String> {
        Ok(self.running.clone())
    }
}

fn holding() -> Holding {
    Holding {
        pid: 4242,
        start: "12345".to_owned(),
        since: "2026-11-19T03:00:00Z".to_owned(),
        zaf: "0.5.5".to_owned(),
        version: "0.5.5".to_owned(),
        hub: false,
        end: None,
        ended: None,
    }
}

const ROOT: &str = "/srv/ways";

#[test]
fn spawn_start_verb_prints_pid() {
    let fake = Fake::default();

    let said = start_said(Path::new(ROOT), "0.5.5", &fake, false);

    assert_eq!(said.code, OK);
    let out = said.out.expect("a line");
    assert!(out.contains("pid 5150"), "{out}");
    assert!(out.contains(".zaf/logs/"), "{out}");
    assert_eq!(fake.launched.lock().expect("not poisoned").len(), 1);

    let json = start_said(Path::new(ROOT), "0.5.5", &Fake::default(), true);
    let value: serde_json::Value =
        serde_json::from_str(&json.out.expect("json")).expect("valid json");
    assert_eq!(value["pid"], 5150);
    assert_eq!(value["started"], true);
    assert!(
        value["log"]
            .as_str()
            .expect("a log")
            .starts_with(".zaf/logs/")
    );
}

#[test]
fn spawn_start_verb_hands_back_running_pid() {
    let fake = Fake {
        running: Some(holding()),
        ..Fake::default()
    };

    let said = start_said(Path::new(ROOT), "0.5.5", &fake, false);

    assert_eq!(said.code, OK);
    let out = said.out.expect("a line");
    assert!(out.contains("already running"), "{out}");
    assert!(out.contains("pid 4242"), "{out}");
    assert!(fake.launched.lock().expect("not poisoned").is_empty());

    let json = start_said(Path::new(ROOT), "0.5.5", &fake, true);
    let value: serde_json::Value =
        serde_json::from_str(&json.out.expect("json")).expect("valid json");
    assert_eq!(value["pid"], 4242);
    assert_eq!(value["started"], false);
    assert!(value["log"].is_null());
}

#[test]
fn spawn_start_verb_refuses_bad_version() {
    for bad in ["", "-x", "0.5 5", "a/b"] {
        let fake = Fake::default();

        let said = start_said(Path::new(ROOT), bad, &fake, false);

        assert_eq!(said.code, REFUSED, "{bad:?}");
        assert!(said.out.is_none());
        assert!(fake.launched.lock().expect("not poisoned").is_empty());
    }
}

#[test]
fn spawn_start_verb_fails_when_the_process_does_not_stay() {
    let fake = Fake {
        refuses: true,
        ..Fake::default()
    };

    let said = start_said(Path::new(ROOT), "0.5.5", &fake, false);

    assert_eq!(said.code, BACKEND);
    assert!(said.err.expect("a reason").contains("exited 1"));
}

/// A project under a new folder whose build is marked stopped; the folder and its state folder.
fn stopped_project() -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().expect("root");
    let state_dir = root.path().join(STATE_DIR);
    std::fs::create_dir_all(&state_dir).expect("state");
    let at = mark::Stopped {
        version: "0.6.1".to_owned(),
        at: std::time::SystemTime::now(),
    };
    mark::mark_stopped(&state_dir, &at).expect("marked");
    (root, state_dir)
}

#[test]
fn spawn_start_verb_lifts_the_stop_mark_and_starts() {
    let (root, state_dir) = stopped_project();
    let fake = Fake::default();

    let said = start_said(root.path(), "0.6.1", &fake, false);

    assert_eq!(said.code, OK, "{said:?}");
    assert!(mark::stopped(&state_dir).is_none(), "the mark is gone");
    assert_eq!(fake.launched.lock().expect("not poisoned").len(), 1);
}

#[test]
fn spawn_start_verb_with_a_bad_version_keeps_the_stop_mark() {
    let (root, state_dir) = stopped_project();

    let said = start_said(root.path(), "-x", &Fake::default(), false);

    assert_eq!(said.code, REFUSED);
    assert!(mark::stopped(&state_dir).is_some(), "nothing was lifted");
}

#[test]
fn spawn_start_refuses_a_red_base() {
    let why = red_base_refusal(&Ok(CheckState::Failed), "0.6.3", "0.6.3").expect("refused");

    assert!(why.starts_with("red base"), "{why}");
    assert!(why.contains("0.6.3"), "{why}");
    assert_eq!(
        red_base_refusal(&Ok(CheckState::Passed), "0.6.3", "0.6.3"),
        None
    );
}

#[test]
fn red_base_names_the_number_and_a_command_taking_the_key() {
    let key = "019b3f2a-7c10-7abc-8def-0123456789ab";

    let why = red_base_refusal(&Ok(CheckState::Failed), "0.6.7", key).expect("refused");

    assert!(why.contains("the base of 0.6.7;"), "{why}");
    assert!(
        why.contains(&format!("zaf check base --version {key} ")),
        "{why}"
    );
}

#[test]
fn spawn_start_refuses_a_missing_existing_path() {
    use crate::domain::DocumentSignature;
    use crate::fakes::FakeVcs;
    use std::time::UNIX_EPOCH;

    let root = tempfile::tempdir().expect("temp dir");
    let manifest: Manifest =
        "[project]\nname = \"b\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n"
            .parse()
            .expect("the manifest loads");
    let folder = root.path().join(".teams/releases/0.6.0");
    std::fs::create_dir_all(&folder).expect("folder");
    let design = "# Design\n\n```toml vocabulary\n[names.\"cli\"]\nno_signature = true\nexisting = \"zaf/src/cli.rs\"\n\n[names.\"app\"]\nno_signature = true\nexisting = \"zaf/src/app.rs\"\n```\n";
    std::fs::write(
        folder.join("design.md"),
        DocumentSignature::sign(design, UNIX_EPOCH),
    )
    .expect("design");
    let vcs = FakeVcs::default();
    vcs.set_paths("feature/0.6.0", &["README.md"]);

    let why = start_refusal(root.path(), &manifest, &vcs, "0.6.0").expect("refused");

    assert!(why.contains("zaf/src/cli.rs"), "{why}");
    assert!(why.contains("zaf/src/app.rs"), "{why}");
    vcs.set_paths("feature/0.6.0", &["zaf/src/cli.rs", "zaf/src/app.rs"]);
    assert_eq!(start_refusal(root.path(), &manifest, &vcs, "0.6.0"), None);
}

#[test]
fn spawn_start_refuses_an_archived_version() {
    let version = ReleaseVersion::from("0.5.5");
    let answers = |may_start_work| crate::domain::StateAnswers {
        shown: crate::domain::Shown::Always,
        may_start_work,
        may_ask: false,
        is_final: true,
    };

    let why = crate::app::versions::start_refusal(answers(false), &version).expect("refused");

    assert_eq!(why, "version 0.5.5 is archived: no work starts on it");
    assert_eq!(
        crate::app::versions::start_refusal(answers(true), &version),
        None
    );
}

fn started(step: StartStep, end: Option<StartEnd>) -> StartRecord {
    StartRecord {
        version: ReleaseVersion::from("0.5.5"),
        process: Holder {
            pid: 5150,
            start: "1".to_owned(),
        },
        step,
        since: std::time::SystemTime::UNIX_EPOCH,
        end,
    }
}

/// Follows `records`, one per poll, and gives the lines said and the exit code.
fn followed(records: Vec<Option<StartRecord>>) -> (Vec<String>, u8) {
    let left = std::cell::Cell::new(records.len());
    let polls = std::cell::RefCell::new(records.into_iter());
    let mut said = Vec::new();
    let code = follow(
        5150,
        &ReleaseVersion::from("0.5.5"),
        &mut || {
            left.set(left.get().saturating_sub(1));
            polls.borrow_mut().next().flatten()
        },
        // Gives up once the records are used up, as a real wait does when no record shows.
        &mut || left.get() > 0,
        &mut |line| said.push(line.to_owned()),
    );
    (said, code)
}

#[test]
fn spawn_start_prints_each_step_until_up_or_refused() {
    use StartStep::{CheckingBase, OpeningBranch, PlacingPapers, Up};
    let (said, code) = followed(vec![
        None,
        Some(started(OpeningBranch, None)),
        Some(started(OpeningBranch, None)),
        Some(started(CheckingBase, None)),
        Some(started(PlacingPapers, None)),
        Some(started(Up, Some(StartEnd::Up))),
    ]);
    assert_eq!(
        said,
        [
            "opening the branch",
            "checking the base",
            "placing the papers",
            "up"
        ]
    );
    assert_eq!(code, OK);

    let refused = StartEnd::Refused {
        why: "red base".to_owned(),
        failing: vec!["a::b".to_owned().into(), "c::d".to_owned().into()],
        output: Some(PathBuf::from("/tmp/gate.log")),
    };
    let (said, code) = followed(vec![
        Some(started(CheckingBase, None)),
        Some(started(CheckingBase, Some(refused))),
    ]);
    assert_eq!(
        said,
        [
            "checking the base",
            "refused: red base",
            "failing: a::b, c::d",
            "output: /tmp/gate.log"
        ]
    );
    assert_eq!(code, REFUSED);

    let died = StartEnd::Refused {
        why: "the start died while placing the papers".to_owned(),
        failing: Vec::new(),
        output: None,
    };
    let (said, code) = followed(vec![Some(started(PlacingPapers, Some(died)))]);
    assert_eq!(
        said,
        [
            "placing the papers",
            "refused: the start died while placing the papers"
        ]
    );
    assert_eq!(code, REFUSED);

    // A record of another process is not this start's.
    let mut other = started(Up, Some(StartEnd::Up));
    other.process.pid = 1;
    let (said, code) = followed(vec![Some(other)]);
    assert_eq!(said, ["the start left no record"]);
    assert_eq!(code, BACKEND);
}
