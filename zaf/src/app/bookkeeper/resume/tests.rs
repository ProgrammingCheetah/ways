use std::fs;

use super::*;
use crate::app::bookkeeper::runs::{bookkeeper_runs, failure_of};
use crate::app::spawn::runs;
use crate::fakes::FakeBoard;

#[test]
fn bookkeeper_resume_clears_the_failure() {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(
        dir.path().join(".zaf.toml"),
        "[project]\nname = \"p\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"o/r\"\n",
    )
    .expect("manifest");
    let composition = Composition::load_with_home(dir.path(), None).expect("loads");
    let state = composition.state_dir();
    let run = state.join("runs/bookkeeper-instance-1-on-1");
    fs::create_dir_all(&run).expect("run folder");
    let record = r#"{"instance":"bookkeeper instance 1 on #1","tasks":[],"reserved_at":"2026-11-29T00:00:00Z"}"#;
    fs::write(run.join(runs::LAUNCH_FILE), record).expect("record");
    fs::write(run.join("exit"), "1\n").expect("exit");
    let board = FakeBoard::default();
    let failure = || {
        let read = bookkeeper_runs(&state, &board, &|_| false).expect("runs");
        failure_of(&state, &read).expect("failure")
    };
    assert!(failure().is_some(), "a run that filed nothing failed");

    let first = resume(&composition).expect("resumes");
    assert_eq!(resumed_at(&state), Ok(Some(first)));
    assert!(failure().is_none());

    let second = resume(&composition).expect("resumes again");
    assert_eq!(resumed_at(&state), Ok(Some(second)), "the newest wins");
}
