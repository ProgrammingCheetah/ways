use std::fs;
use std::time::{Duration, UNIX_EPOCH};

use super::*;

fn record(head: &str) -> PrRecord {
    PrRecord {
        head: BranchName::from(head),
        base: BranchName::from("main"),
        title: PrTitle::from("A title"),
        body: PrBody::from("A body\nover two lines."),
        opened: Timestamp::new(UNIX_EPOCH + Duration::from_secs(1_795_000_000)),
        merged: None,
        handoff: None,
    }
}

#[test]
fn a_record_is_written_as_ruled_and_reads_back() {
    let dir = tempfile::tempdir().expect("a folder");
    let (pr, new) = open(dir.path(), &record("feature/a"), || Ok(None)).expect("it opens");
    assert_eq!((pr, new), (PrNumber::from(1), true));
    let text = fs::read_to_string(path(dir.path(), pr)).expect("the file");
    assert_eq!(
        text,
        "head = \"feature/a\"\nbase = \"main\"\ntitle = \"A title\"\n\
         body = \"\"\"\nA body\nover two lines.\"\"\"\nopened = 2026-11-18T11:06:40Z\n"
    );
    assert_eq!(read(dir.path(), pr), Ok(record("feature/a")));

    let merged = update(dir.path(), pr, |record| {
        record.merged = Some(CommitId::from("abc123"));
        record.handoff = Some("Handed off.".to_owned());
        Ok(7)
    });
    assert_eq!(merged, Ok(7));
    let text = fs::read_to_string(path(dir.path(), pr)).expect("the file");
    assert!(
        text.ends_with("merged = \"abc123\"\nhandoff = \"Handed off.\"\n"),
        "{text}"
    );
}

#[test]
fn a_new_number_follows_the_highest_taken() {
    let dir = tempfile::tempdir().expect("a folder");
    open(dir.path(), &record("a"), || Ok(None)).expect("1 opens");
    fs::write(path(dir.path(), PrNumber::from(3)), "taken").expect("3 taken");
    let (pr, _) = open(dir.path(), &record("b"), || Ok(None)).expect("it opens");
    assert_eq!(pr, PrNumber::from(4), "the next after the highest taken");
    let (again, new) =
        open(dir.path(), &record("b"), || Ok(Some(PrNumber::from(4)))).expect("it opens");
    assert_eq!(
        (again, new),
        (PrNumber::from(4), false),
        "the open one is found"
    );
}

#[test]
fn an_unknown_key_or_a_time_not_in_utc_is_refused() {
    let dir = tempfile::tempdir().expect("a folder");
    fs::create_dir_all(dir.path().join(PRS_DIR)).expect("folder");
    let good = "head = \"a\"\nbase = \"main\"\ntitle = \"t\"\nbody = \"b\"\n";
    for text in [
        format!("{good}opened = 2026-11-19T08:53:20Z\nstate = \"open\"\n"),
        format!("{good}opened = 2026-11-19T08:53:20+01:00\n"),
        format!("{good}opened = 2026-11-19\n"),
        good.to_owned(),
    ] {
        fs::write(path(dir.path(), PrNumber::from(1)), &text).expect("written");
        let read = read(dir.path(), PrNumber::from(1));
        assert!(
            matches!(read, Err(PortError::Backend(_))),
            "{text}: {read:?}"
        );
    }
    assert!(matches!(
        read(dir.path(), PrNumber::from(2)),
        Err(PortError::NotFound(_))
    ));
}

#[test]
fn a_failed_change_writes_nothing() {
    let dir = tempfile::tempdir().expect("a folder");
    let (pr, _) = open(dir.path(), &record("a"), || Ok(None)).expect("it opens");
    let refused: Result<(), _> = update(dir.path(), pr, |record| {
        record.handoff = Some("never".to_owned());
        Err(PortError::Rejected("no".to_owned()))
    });
    assert!(refused.is_err());
    assert_eq!(read(dir.path(), pr).expect("reads").handoff, None);
}
