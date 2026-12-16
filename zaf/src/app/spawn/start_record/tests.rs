use std::time::{Duration, UNIX_EPOCH};

use super::*;

fn record(step: StartStep, end: Option<StartEnd>) -> StartRecord {
    StartRecord {
        version: ReleaseVersion::from("0.6.5"),
        process: Holder {
            pid: 4242,
            start: "991".to_owned(),
        },
        step,
        since: UNIX_EPOCH + Duration::from_millis(1_700_000_000_123),
        end,
    }
}

fn alive(_: &Holder) -> bool {
    true
}

fn gone(_: &Holder) -> bool {
    false
}

#[test]
fn start_record_names_each_step() {
    let folder = tempfile::tempdir().expect("folder");
    for step in [
        StartStep::OpeningBranch,
        StartStep::CheckingBase,
        StartStep::PlacingPapers,
        StartStep::Up,
    ] {
        let written = record(step, None);
        write(folder.path(), &written).expect("written");
        assert_eq!(read_with(folder.path(), &alive), Some(written));
    }
    let refused = record(
        StartStep::CheckingBase,
        Some(StartEnd::Refused {
            why: "red base".to_owned(),
            failing: vec![TestName::from("a::b".to_owned())],
            output: Some(PathBuf::from("/tmp/gate.log")),
        }),
    );
    write(folder.path(), &refused).expect("written");
    assert_eq!(read_with(folder.path(), &gone), Some(refused));
    let up = record(StartStep::Up, Some(StartEnd::Up));
    write(folder.path(), &up).expect("written");
    assert_eq!(read_with(folder.path(), &gone), Some(up));
}

#[test]
fn start_record_is_written_whole() {
    let folder = tempfile::tempdir().expect("folder");
    let old = record(StartStep::OpeningBranch, None);
    write(folder.path(), &old).expect("written");
    // A write cut before its rename leaves a temporary file only: the old record still reads.
    std::fs::write(folder.path().join(".tmpcut"), "{\"version\": \"0.6").expect("cut");
    assert_eq!(read_with(folder.path(), &alive), Some(old));
    // A new write replaces the file whole and leaves no temporary of its own behind.
    let new = record(StartStep::PlacingPapers, None);
    write(folder.path(), &new).expect("written");
    assert_eq!(read_with(folder.path(), &alive), Some(new));
    let left = std::fs::read_dir(folder.path()).expect("dir").count();
    assert_eq!(left, 2, "start.json and the cut file only");
    // A half record reads as none, never as a partial one.
    std::fs::write(folder.path().join(FILE), "{\"version\": \"0.6").expect("cut");
    assert_eq!(read_with(folder.path(), &alive), None);
}

#[test]
fn start_with_a_dead_process_reads_as_died_at_its_step() {
    let folder = tempfile::tempdir().expect("folder");
    write(folder.path(), &record(StartStep::CheckingBase, None)).expect("written");
    let read = read_with(folder.path(), &gone).expect("read");
    assert_eq!(
        read.end,
        Some(StartEnd::Refused {
            why: "the start died while checking the base".to_owned(),
            failing: Vec::new(),
            output: None,
        })
    );
    assert_eq!(read_with(folder.path(), &alive).expect("read").end, None);
}
