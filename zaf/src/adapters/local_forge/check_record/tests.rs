use std::os::unix::process::CommandExt;
use std::process::{Child, Command};

use super::*;

/// A process leading its own group, killed and reaped when dropped.
struct Group(Child);

impl Group {
    fn start() -> Self {
        let child = Command::new("sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .expect("sleep starts");
        Self(child)
    }

    fn id(&self) -> u32 {
        self.0.id()
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The id of a process group that is gone: a group leader that has exited and been reaped.
fn gone_group() -> u32 {
    let mut child = Command::new("true")
        .process_group(0)
        .spawn()
        .expect("true starts");
    let id = child.id();
    child.wait().expect("true ends");
    id
}

/// A state folder with its forge's records folder and a run folder recording `groups`.
fn state_with_run(groups: &[u32]) -> (tempfile::TempDir, PathBuf) {
    let state = tempfile::tempdir().expect("state folder");
    let run = state.path().join("runs").join("ci-1");
    fs::create_dir_all(&run).expect("run folder");
    let lines: String = groups.iter().map(|group| format!("{group}\n")).collect();
    fs::write(run.join(GROUPS_FILE), lines).expect("groups");
    let records = state.path().join("forge");
    (state, records)
}

fn at(seconds: u64, nanos: u32) -> Timestamp {
    Timestamp::new(UNIX_EPOCH + Duration::new(seconds, nanos))
}

fn record(state: CheckState, ended: Option<Timestamp>) -> CheckRecord {
    CheckRecord {
        state,
        output: PathBuf::from("ci/0/output.log"),
        started: at(1_795_000_000, 123_456_789),
        ended,
        run: PathBuf::from("runs/ci-1"),
    }
}

fn commit() -> CommitId {
    CommitId::from("0a1b2c3d4e5f")
}

#[test]
fn check_record_round_trips() {
    let live = Group::start();
    let (_state, records) = state_with_run(&[live.id()]);
    let commit = commit();

    for written in [
        record(CheckState::Pending, None),
        record(CheckState::Passed, Some(at(1_795_000_271, 500_000_000))),
        record(CheckState::Failed, Some(at(1_795_000_300, 0))),
    ] {
        write_check(&records, &commit, &written).expect("written");
        assert_eq!(read_check(&records, &commit), Some(written));
    }

    let text = fs::read_to_string(records.join("checks/0a1b2c3d4e5f.toml")).expect("record");
    assert!(text.contains("state = \"fail\""), "{text}");
    assert!(text.contains("started = 2026-11-18T"), "{text}");
    assert!(text.contains("Z\n"), "{text}");
    assert!(text.contains("run = \"runs/ci-1\""), "{text}");
}

#[test]
fn check_record_with_dead_run_reads_as_none() {
    let (_state, records) = state_with_run(&[gone_group()]);
    let commit = commit();

    write_check(&records, &commit, &record(CheckState::Pending, None)).expect("written");
    assert_eq!(read_check(&records, &commit), None);

    let finished = record(CheckState::Passed, Some(at(1_795_000_271, 0)));
    write_check(&records, &commit, &finished).expect("written");
    assert_eq!(read_check(&records, &commit), Some(finished));
}

#[test]
fn a_pending_record_whose_run_records_no_group_reads_as_none() {
    let (_state, records) = state_with_run(&[]);
    write_check(&records, &commit(), &record(CheckState::Pending, None)).expect("written");
    assert_eq!(read_check(&records, &commit()), None);
}

#[test]
fn a_commit_with_no_record_reads_as_none() {
    let (_state, records) = state_with_run(&[]);
    assert_eq!(read_check(&records, &commit()), None);
}

#[test]
fn an_unknown_key_is_refused_on_read() {
    let (_state, records) = state_with_run(&[]);
    let finished = record(CheckState::Passed, Some(at(1_795_000_271, 0)));
    write_check(&records, &commit(), &finished).expect("written");
    let path = records.join("checks/0a1b2c3d4e5f.toml");
    let text = fs::read_to_string(&path).expect("record");
    fs::write(&path, format!("{text}extra = 1\n")).expect("rewritten");
    assert_eq!(read_check(&records, &commit()), None);
}

#[test]
fn a_time_not_in_utc_is_refused_on_read() {
    let (_state, records) = state_with_run(&[]);
    fs::create_dir_all(records.join("checks")).expect("checks");
    let path = records.join("checks/0a1b2c3d4e5f.toml");
    let text = "state = \"pass\"\noutput = \"o\"\nstarted = 2026-11-19T10:00:00+01:00\nrun = \"runs/ci-1\"\n";
    fs::write(&path, text).expect("written");
    assert_eq!(read_check(&records, &commit()), None);
    fs::write(&path, text.replace("+01:00", "+00:00")).expect("written");
    assert!(read_check(&records, &commit()).is_some());
}

#[test]
fn a_run_outside_the_state_folder_or_a_bad_commit_is_refused_on_write() {
    let (_state, records) = state_with_run(&[]);
    for run in ["/tmp/run", "../run", ""] {
        let mut outside = record(CheckState::Passed, None);
        outside.run = PathBuf::from(run);
        assert!(
            write_check(&records, &commit(), &outside).is_err(),
            "{run:?}"
        );
    }
    let finished = record(CheckState::Passed, None);
    for commit in ["../x", "a/b", ".hidden", ""] {
        assert!(
            write_check(&records, &CommitId::from(commit), &finished).is_err(),
            "{commit:?}"
        );
    }
    assert!(!records.join("checks/0a1b2c3d4e5f.toml").exists());
}

#[test]
fn dates_convert_both_ways() {
    for days in [-719_468, -1, 0, 1, 10_957, 11_016, 20_513, 2_932_896] {
        let (year, month, day) = civil_from_days(days);
        assert_eq!(
            days_from_civil(year, month, day),
            days,
            "{year}-{month}-{day}"
        );
    }
    assert_eq!(civil_from_days(0), (1970, 1, 1));
    assert_eq!(civil_from_days(11_016), (2000, 2, 29));
}
