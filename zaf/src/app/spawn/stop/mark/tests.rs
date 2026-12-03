use std::time::Duration;

use super::*;

fn at() -> Stopped {
    Stopped {
        version: "0.6.1".to_owned(),
        at: UNIX_EPOCH + Duration::from_secs(1_800_000_000),
    }
}

#[test]
fn no_mark_reads_none() {
    let dir = tempfile::tempdir().expect("dir");
    assert_eq!(stopped(dir.path()), None);
}

#[test]
fn a_written_mark_reads_back_and_clears() {
    let dir = tempfile::tempdir().expect("dir");
    let state = dir.path().join(".zaf");
    mark_stopped(&state, &at()).expect("marked");
    assert_eq!(stopped(&state), Some(at()));
    clear_stopped(&state).expect("cleared");
    assert_eq!(stopped(&state), None);
    // Clearing what is not there is no error.
    clear_stopped(&state).expect("cleared again");
}

#[test]
fn a_mark_that_cannot_be_parsed_still_reads_as_stopped() {
    let dir = tempfile::tempdir().expect("dir");
    fs::write(dir.path().join(MARK_FILE), "not a mark at all [").expect("mark");
    let read = stopped(dir.path()).expect("still stopped");
    assert_eq!(read.version, "");
    assert!(read.why(dir.path()).contains("zaf spawn start"));
}

#[test]
fn why_names_the_mark_and_the_way_on() {
    let dir = tempfile::tempdir().expect("dir");
    let line = at().why(dir.path());
    assert!(line.contains("build.stopped"), "{line}");
    assert!(line.contains("zaf 0.6.1"), "{line}");
    assert!(line.contains("zaf spawn start"), "{line}");
    assert!(!line.contains('\n'), "{line}");
}
