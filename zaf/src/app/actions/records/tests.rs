use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use super::*;
use crate::app::actions::{Caller, MINUTE, Nesting, Terminal, run_action};

const TASK: u64 = 140;

/// A project and a zaf home in one temp folder, with a directory a body can name.
struct Place {
    _dir: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
    workspace: PathBuf,
}

impl Place {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let base = fs::canonicalize(dir.path()).expect("real path");
        let (root, home, workspace) = (
            base.join("project"),
            base.join("home"),
            base.join("a workspace"),
        );
        for folder in [root.join(".zaf/actions"), home.clone(), workspace.clone()] {
            fs::create_dir_all(folder).expect("mkdir");
        }
        Self {
            _dir: dir,
            root,
            home,
            workspace,
        }
    }

    /// An action of `name` whose body is `body`.
    fn action(&self, name: &str, body: &str) {
        let file = self.root.join(".zaf/actions").join(name);
        let text = format!("#!/bin/sh\n# zaf description: d\n# zaf 1: failed\n{body}\n");
        fs::write(&file, text).expect("write action");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("chmod");
    }

    /// Runs `name` in the project with `args`.
    fn run(&self, name: &str, args: &[&str]) -> RunOutcome {
        self.run_at(Some(&self.root), name, args)
    }

    fn run_at(&self, project_root: Option<&Path>, name: &str, args: &[&str]) -> RunOutcome {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        run_action(&RunRequest {
            name,
            args: &args,
            cwd: &self.root,
            project_root,
            places: None,
            home: &self.home,
            timeout_minutes: 1,
            minute: MINUTE,
            nesting: Nesting::default(),
            caller: Caller::Engineer,
            only: None,
            slice: None,
            env: Default::default(),
            manifest: None,
            terminal: Terminal::Absent,
            run: None,
            phase: None,
            vcs: None,
            settings: std::collections::BTreeMap::new(),
        })
    }

    fn slices(&self) -> PathBuf {
        self.root.join(".zaf/slices")
    }

    fn records(&self) -> SliceRecords {
        SliceRecords::new(&self.root)
    }

    /// The names in the records' folder, sorted; none when it does not exist.
    fn written(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.slices()) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|entry| entry.expect("entry").file_name().to_string_lossy().into())
            .collect();
        names.sort();
        names
    }
}

fn task() -> TicketId {
    TicketId::from(TASK)
}

/// A body that writes `value` as its last line, single-quoted for the shell.
fn hands_back(value: &str) -> String {
    format!("echo working\nprintf '%s\\n' '{value}'")
}

/// `outcome` is `FAIL`, exit 2, its headline naming the log.
fn assert_refused(outcome: &RunOutcome) {
    assert_eq!(outcome.result, RunResult::Fail, "{outcome:?}");
    assert_eq!(outcome.exit, 2, "{outcome:?}");
    let log = outcome.log.as_deref().expect("the body ran, so a log");
    let headline = outcome.headline().expect("a FAIL prints");
    assert!(
        headline.contains(&log.display().to_string()),
        "{headline} names no log"
    );
}

#[test]
fn slice_open_writes_the_workspace_record() {
    let place = Place::new();
    let path = place.workspace.display().to_string();
    place.action(SLICE_OPEN, &hands_back(&path));

    let outcome = place.run(SLICE_OPEN, &["140"]);

    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    assert_eq!(outcome.exit, 0);
    assert_eq!(
        fs::read_to_string(place.slices().join("140")).expect("the record"),
        path
    );
    assert_eq!(place.written(), ["140"], "no temp file left behind");
    assert_eq!(
        place.records().workspace(task()).as_ref(),
        Some(&place.workspace)
    );
    assert_eq!(place.records().pr(task()), Ok(None));
}

#[test]
fn bad_workspace_value_exits_2() {
    let place = Place::new();
    let file = place.root.join("a-file");
    fs::write(&file, "").expect("write");
    let missing = place.root.join("not-there");
    for value in [
        missing.display().to_string(),
        file.display().to_string(),
        // Exists from where the body runs, and names some other place from where it is read.
        ".".to_owned(),
        ".zaf".to_owned(),
    ] {
        place.action(SLICE_OPEN, &hands_back(&value));
        let outcome = place.run(SLICE_OPEN, &["140"]);
        assert_refused(&outcome);
        assert!(
            outcome.meaning.as_deref().unwrap_or("").contains(&value),
            "{outcome:?}"
        );
        assert_eq!(place.written(), Vec::<String>::new(), "{value}");
    }
}

#[test]
fn slice_pr_writes_the_pr_record() {
    let place = Place::new();
    place.action(SLICE_PR, &hands_back("271"));

    let outcome = place.run(SLICE_PR, &["140"]);

    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    assert_eq!(
        fs::read_to_string(place.slices().join("140.pr")).expect("the record"),
        "271"
    );
    assert_eq!(place.written(), ["140.pr"], "no temp file left behind");
    assert_eq!(place.records().pr(task()), Ok(Some(PrNumber::from(271))));
    assert_eq!(place.records().workspace(task()), None);
}

#[test]
fn bad_pr_value_exits_2() {
    let place = Place::new();
    for value in [
        "twelve",
        "#12",
        "-1",
        "+1",
        "1.5",
        "12 ",
        " 12",
        "12 34",
        "0x10",
        "0",
        "99999999999999999999999",
        "١٢",
    ] {
        place.action(SLICE_PR, &hands_back(value));
        assert_refused(&place.run(SLICE_PR, &["140"]));
        assert_eq!(place.written(), Vec::<String>::new(), "{value}");
    }
}

#[test]
fn a_bad_value_leaves_the_last_record_as_it_was() {
    let place = Place::new();
    place.action(SLICE_PR, &hands_back("271"));
    assert_eq!(place.run(SLICE_PR, &["140"]).exit, 0);

    place.action(SLICE_PR, &hands_back("nope"));
    assert_refused(&place.run(SLICE_PR, &["140"]));
    assert_eq!(place.records().pr(task()), Ok(Some(PrNumber::from(271))));

    place.action(SLICE_PR, &hands_back("272"));
    assert_eq!(place.run(SLICE_PR, &["140"]).exit, 0);
    assert_eq!(place.records().pr(task()), Ok(Some(PrNumber::from(272))));
}

#[test]
fn a_body_that_fails_writes_nothing_and_keeps_its_code() {
    let place = Place::new();
    let path = place.workspace.display().to_string();
    place.action(SLICE_OPEN, &format!("{}\nexit 1", hands_back(&path)));

    let outcome = place.run(SLICE_OPEN, &["140"]);

    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert_eq!(outcome.meaning.as_deref(), Some("failed"));
    assert_eq!(place.written(), Vec::<String>::new());
}

#[test]
fn no_value_at_all_exits_2() {
    let place = Place::new();
    place.action(SLICE_OPEN, "true");
    assert_refused(&place.run(SLICE_OPEN, &["140"]));
    assert_eq!(place.written(), Vec::<String>::new());
}

#[test]
fn another_name_keeps_nothing() {
    let place = Place::new();
    place.action("slice-opener", &hands_back("not checked"));
    let outcome = place.run("slice-opener", &["140"]);
    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    assert_eq!(place.written(), Vec::<String>::new());
}

#[test]
fn a_task_that_is_no_number_writes_nowhere() {
    let place = Place::new();
    let path = place.workspace.display().to_string();
    place.action(SLICE_OPEN, &hands_back(&path));
    place.action(SLICE_PR, &hands_back("271"));

    let args: [&[&str]; 4] = [&[], &["../../escaped"], &["/tmp/escaped"], &["140/.."]];
    for args in args {
        for name in [SLICE_OPEN, SLICE_PR] {
            assert_refused(&place.run(name, args));
        }
    }

    assert_eq!(place.written(), Vec::<String>::new());
    assert!(!place.root.join("escaped").exists());
    assert!(!place.root.join("escaped.pr").exists());
}

#[test]
fn a_task_written_with_its_hash_is_the_same_record() {
    let place = Place::new();
    place.action(SLICE_PR, &hands_back("271"));
    assert_eq!(place.run(SLICE_PR, &["#140"]).exit, 0);
    assert_eq!(place.written(), ["140.pr"]);
}

#[test]
fn outside_a_project_nothing_is_kept() {
    let place = Place::new();
    let actions = place.home.join("actions");
    fs::create_dir_all(&actions).expect("mkdir");
    let file = actions.join(SLICE_PR);
    let body = hands_back("271");
    fs::write(
        &file,
        format!("#!/bin/sh\n# zaf description: d\n# zaf 1: failed\n{body}\n"),
    )
    .expect("write");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("chmod");

    assert_refused(&place.run_at(None, SLICE_PR, &["140"]));
    assert_eq!(place.written(), Vec::<String>::new());
}

#[test]
fn a_link_at_the_record_is_replaced_not_written_through() {
    let place = Place::new();
    let elsewhere = place.root.join("elsewhere");
    fs::write(&elsewhere, "untouched").expect("write");
    fs::create_dir_all(place.slices()).expect("mkdir");
    symlink(&elsewhere, place.slices().join("140.pr")).expect("link");
    place.action(SLICE_PR, &hands_back("271"));

    assert_eq!(place.run(SLICE_PR, &["140"]).exit, 0);

    assert_eq!(fs::read_to_string(&elsewhere).expect("read"), "untouched");
    let record = place.slices().join("140.pr");
    assert!(
        fs::symlink_metadata(&record)
            .expect("record")
            .file_type()
            .is_file()
    );
    assert_eq!(fs::read_to_string(record).expect("read"), "271");
}

#[test]
fn a_refused_value_is_quoted_and_cut_short() {
    let place = Place::new();
    let long = "x".repeat(SHOWN_CHARS * 2);
    place.action(SLICE_PR, &format!("printf '\\033[2J{long}\\n'"));

    let outcome = place.run(SLICE_PR, &["140"]);

    assert_refused(&outcome);
    let meaning = outcome.meaning.expect("a meaning");
    assert!(!meaning.contains('\u{1b}'), "{meaning}");
    assert!(meaning.len() < SHOWN_CHARS + 100, "{meaning}");
}

#[test]
fn hand_back_is_the_last_non_empty_line() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("log");
    for (text, value) in [
        ("", None),
        ("\n\n", None),
        ("  \n\t\n", None),
        ("one", Some("one")),
        ("one\n", Some("one")),
        ("one\r\n", Some("one")),
        ("one\ntwo\n", Some("two")),
        ("one\ntwo\n\n  \n", Some("two")),
        ("one\n  two \n", Some("  two ")),
    ] {
        fs::write(&log, text).expect("write");
        assert_eq!(hand_back(&log).expect("read").as_deref(), value, "{text:?}");
    }
    assert!(hand_back(&dir.path().join("none")).is_err());
}

#[test]
fn records_that_do_not_hold_read_as_none() {
    let place = Place::new();
    let records = place.records();
    assert_eq!(records.workspace(task()), None);
    assert_eq!(records.pr(task()), Ok(None), "no record is no pull request");

    fs::create_dir_all(place.slices()).expect("mkdir");
    fs::write(place.slices().join("140"), "relative/path").expect("write");
    assert_eq!(records.workspace(task()), None);

    // A workspace that has gone is no workspace.
    let gone = place.root.join("gone");
    fs::write(place.slices().join("140"), gone.display().to_string()).expect("write");
    assert_eq!(records.workspace(task()), None);
}

#[test]
fn a_pull_request_record_that_does_not_hold_is_an_error_never_none() {
    let place = Place::new();
    let records = place.records();
    fs::create_dir_all(place.slices()).expect("mkdir");
    let file = place.slices().join("140.pr");
    for garbled in ["abc", "12\n", "", "0", "-3"] {
        fs::write(&file, garbled).expect("write");
        let error = records.pr(task()).expect_err(garbled);
        assert_eq!(error.path, file, "{garbled:?}");
        assert!(
            error.reason.contains("not a pull request number"),
            "{garbled:?}: {error}"
        );
    }
    // One that cannot be read at all is an error too.
    fs::remove_file(&file).expect("remove");
    fs::create_dir(&file).expect("a folder in its place");
    let error = records.pr(task()).expect_err("a folder");
    assert!(error.reason.starts_with("cannot be read"), "{error}");
    // Either way it still holds its task: no claim is let go on a read that failed.
    assert!(records.tasks_with_pr().contains(&task()));
}

#[test]
fn check_records_read_back_as_zaf_check_stores_them() {
    let place = Place::new();
    let records = place.records();
    let pr = PrNumber::from(271);
    assert_eq!(records.task_check(task()), None);
    assert_eq!(records.pr_check(pr), None);

    let record = |target: &str, head: Option<&str>| CheckRecord {
        target: target.to_owned(),
        verdict: crate::app::check::Verdict::Clean,
        lines: Vec::new(),
        head: head.map(str::to_owned),
        at: Some("2026-11-04T00:00:00Z".to_owned()),
    };
    let (task_record, pr_record) = (record("#140", None), record("pr:271", Some("abc")));
    fs::create_dir_all(place.runs()).expect("mkdir");
    let json = |record: &CheckRecord| serde_json::to_string_pretty(record).expect("json");
    fs::write(place.runs().join("check-task-140.json"), json(&task_record)).expect("write");
    fs::write(place.runs().join("check-pr-271.json"), json(&pr_record)).expect("write");
    assert_eq!(records.task_check(task()), Some(task_record));
    assert_eq!(records.pr_check(pr), Some(pr_record));
    // Another pull request's record is not this one's.
    assert_eq!(records.pr_check(PrNumber::from(272)), None);
}

#[test]
fn check_records_that_do_not_parse_read_as_none() {
    let place = Place::new();
    let records = place.records();
    fs::create_dir_all(place.runs()).expect("mkdir");
    fs::write(place.runs().join("check-task-140.json"), "{}").expect("write");
    fs::write(place.runs().join("check-pr-271.json"), "not json").expect("write");
    assert_eq!(records.task_check(task()), None);
    assert_eq!(records.pr_check(PrNumber::from(271)), None);
}

#[test]
fn the_pr_record_knows_when_it_was_written() {
    let place = Place::new();
    let records = place.records();
    assert_eq!(records.pr_recorded_at(task()), None);

    fs::create_dir_all(place.slices()).expect("mkdir");
    let file = place.slices().join("140.pr");
    fs::write(&file, "271").expect("write");
    let written = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    fs::File::options()
        .write(true)
        .open(&file)
        .and_then(|open| open.set_modified(written))
        .expect("set the time");
    assert_eq!(records.pr_recorded_at(task()), Some(written));
}

impl Place {
    fn runs(&self) -> PathBuf {
        self.root.join(".zaf/runs")
    }

    /// The records of `task` and of its pull request `pr`, and a check record each.
    fn leave_records(&self, task: u64, pr: u64) {
        fs::create_dir_all(self.slices()).expect("mkdir");
        fs::create_dir_all(self.runs()).expect("mkdir");
        let workspace = self.workspace.display().to_string();
        let files = [
            (self.slices().join(task.to_string()), workspace),
            (self.slices().join(format!("{task}.pr")), pr.to_string()),
            (
                self.runs().join(format!("check-task-{task}.json")),
                "{}".to_owned(),
            ),
            (
                self.runs().join(format!("check-pr-{pr}.json")),
                "{}".to_owned(),
            ),
        ];
        for (file, text) in files {
            fs::write(file, text).expect("write");
        }
    }

    /// The names of the open records and of the runs folder, sorted: the ended folder is not
    /// among them.
    fn left(&self) -> Vec<String> {
        let mut names = self.written();
        names.retain(|name| name != "ended");
        if let Ok(entries) = fs::read_dir(self.runs()) {
            names.extend(
                entries.map(|entry| entry.expect("entry").file_name().to_string_lossy().into()),
            );
        }
        names.sort();
        names
    }

    /// The names in the ended folder, sorted; none when it does not exist.
    fn ended(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.slices().join("ended")) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|entry| entry.expect("entry").file_name().to_string_lossy().into())
            .collect();
        names.sort();
        names
    }
}

/// A time in whole seconds, as the `dropped` record keeps it.
fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds)
}

#[test]
fn end_moves_the_records_aside_and_removes_the_check_records() {
    let place = Place::new();
    place.leave_records(140, 271);
    place.leave_records(141, 272);

    place
        .records()
        .end(task(), Ending::Dropped(at(1_700_000_000)))
        .expect("end");

    assert_eq!(
        place.left(),
        ["141", "141.pr", "check-pr-272.json", "check-task-141.json"]
    );
    assert_eq!(place.ended(), ["140", "140.dropped", "140.pr"]);
    assert_eq!(place.records().workspace(task()), None);
    assert_eq!(place.records().pr(task()), Ok(None));
    assert_eq!(place.records().dropped(task()), Some(at(1_700_000_000)));
    assert_eq!(
        place.records().ended_workspace(task()),
        Some(place.workspace.clone())
    );
    assert_eq!(
        fs::read_to_string(place.slices().join("ended/140.pr")).expect("read"),
        "271"
    );
    // Ending what is not there again keeps no stale record and moves the time on.
    place
        .records()
        .end(task(), Ending::Dropped(at(1_700_000_060)))
        .expect("end again");
    assert_eq!(place.ended(), ["140.dropped"]);
    assert_eq!(place.records().dropped(task()), Some(at(1_700_000_060)));
    SliceRecords::new(&place.root.join("nowhere"))
        .end(task(), Ending::Dropped(at(0)))
        .expect("no folders at all");
}

#[test]
fn a_merge_ends_the_records_with_no_dropped_time() {
    let place = Place::new();
    place.leave_records(140, 271);
    // A drop of an earlier slice of the task left its time.
    place
        .records()
        .end(task(), Ending::Dropped(at(1)))
        .expect("drop");
    place.leave_records(140, 271);

    place.records().end(task(), Ending::Merged).expect("merge");

    assert_eq!(place.left(), Vec::<String>::new());
    assert_eq!(place.ended(), ["140", "140.pr"]);
    assert_eq!(place.records().dropped(task()), None);
    assert_eq!(
        place.records().ended_workspace(task()),
        Some(place.workspace.clone())
    );
}

#[test]
fn an_open_slice_has_no_dropped_time() {
    let place = Place::new();
    place.leave_records(140, 271);
    assert_eq!(place.records().dropped(task()), None);
    assert_eq!(place.records().ended_workspace(task()), None);
    // A time that does not read is no time.
    fs::create_dir_all(place.slices().join("ended")).expect("mkdir");
    fs::write(place.slices().join("ended/140.dropped"), "yesterday").expect("write");
    assert_eq!(place.records().dropped(task()), None);
}

#[test]
fn a_slice_reopened_and_ended_again_replaces_its_ended_records() {
    let place = Place::new();
    place.leave_records(140, 271);
    place
        .records()
        .end(task(), Ending::Dropped(at(1)))
        .expect("end");
    // The task comes back: a new slice with a workspace and no pull request yet.
    let workspace = place.root.join("a second workspace");
    fs::create_dir_all(&workspace).expect("mkdir");
    fs::write(place.slices().join("140"), workspace.display().to_string()).expect("write");

    place
        .records()
        .end(task(), Ending::Dropped(at(2)))
        .expect("end again");

    assert_eq!(place.ended(), ["140", "140.dropped"]);
    assert_eq!(place.records().ended_workspace(task()), Some(workspace));
    assert_eq!(place.records().dropped(task()), Some(at(2)));
}

#[test]
fn end_without_a_pr_record_removes_the_task_check_record() {
    let place = Place::new();
    place.leave_records(140, 271);
    fs::remove_file(place.slices().join("140.pr")).expect("remove");

    place
        .records()
        .end(task(), Ending::Dropped(at(1)))
        .expect("end");

    // The pull request is unknown, so only its record can be named by the task.
    assert_eq!(place.left(), ["check-pr-271.json"]);
    assert_eq!(place.ended(), ["140", "140.dropped"]);
}

#[test]
fn end_replaces_a_link_rather_than_following_it() {
    let place = Place::new();
    place.leave_records(140, 271);
    let elsewhere = place.root.join("elsewhere");
    fs::write(&elsewhere, "untouched").expect("write");
    let check = place.runs().join("check-task-140.json");
    fs::remove_file(&check).expect("remove");
    symlink(&elsewhere, &check).expect("link");
    fs::create_dir_all(place.slices().join("ended")).expect("mkdir");
    let dropped = place.slices().join("ended/140.dropped");
    symlink(&elsewhere, &dropped).expect("link");

    place
        .records()
        .end(task(), Ending::Dropped(at(1)))
        .expect("end");

    assert_eq!(fs::read_to_string(&elsewhere).expect("read"), "untouched");
    assert!(fs::symlink_metadata(&check).is_err());
    assert!(!fs::symlink_metadata(&dropped).expect("there").is_symlink());
}

/// A body that exits 0 only when task 140's slice has ended as a drop: its records under the
/// ended folder with a `dropped` time, and none left open.
const SEES_THE_DROP: &str = "test -f .zaf/slices/ended/140 && test -f .zaf/slices/ended/140.pr \
     && test -s .zaf/slices/ended/140.dropped && ! test -e .zaf/slices/140 \
     && ! test -e .zaf/slices/140.pr || exit 3";

/// Runs `name` on task 140 beside task 141 with a body that exits 0, and hands back the place.
fn end_by(name: &str) -> Place {
    let place = Place::new();
    place.leave_records(140, 271);
    place.leave_records(141, 272);
    let body = if name == SLICE_DROP {
        SEES_THE_DROP
    } else {
        "echo done"
    };
    place.action(name, body);
    let before = SystemTime::now() - std::time::Duration::from_secs(1);

    let outcome = place.run(name, &["140"]);

    assert_eq!(outcome.result, RunResult::Ok, "{name}: {outcome:?}");
    assert_eq!(
        place.left(),
        ["141", "141.pr", "check-pr-272.json", "check-task-141.json"],
        "{name}"
    );
    if name == SLICE_DROP {
        assert_eq!(place.ended(), ["140", "140.dropped", "140.pr"], "{name}");
        let dropped = place.records().dropped(task()).expect("a dropped time");
        assert!(dropped >= before && dropped <= SystemTime::now(), "{name}");
    } else {
        assert_eq!(place.ended(), ["140", "140.pr"], "{name}");
        assert_eq!(place.records().dropped(task()), None, "{name}");
    }
    assert_eq!(
        place.records().ended_workspace(task()),
        Some(place.workspace.clone()),
        "{name}"
    );
    place
}

#[test]
fn slice_merge_ends_the_record_with_no_dropped_time() {
    end_by(SLICE_MERGE);
}

#[test]
fn slice_drop_records_the_drop_before_its_body_runs() {
    end_by(SLICE_DROP);
}

#[test]
fn slice_drop_whose_body_fails_stays_dropped() {
    let place = Place::new();
    place.leave_records(140, 271);
    place.leave_records(141, 272);
    place.action(SLICE_DROP, "exit 1");

    let outcome = place.run(SLICE_DROP, &["140"]);

    assert_eq!(outcome.result, RunResult::Fail, "{outcome:?}");
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert_eq!(
        place.left(),
        ["141", "141.pr", "check-pr-272.json", "check-task-141.json"]
    );
    assert_eq!(place.ended(), ["140", "140.dropped", "140.pr"]);
    assert!(place.records().dropped(task()).is_some());
    assert_eq!(
        place.records().ended_workspace(task()),
        Some(place.workspace.clone())
    );
}

#[test]
fn slice_drop_whose_records_cannot_end_never_starts() {
    let place = Place::new();
    place.leave_records(140, 271);
    let all = place.left();
    // A body that would leave a mark, were it to run.
    let mark = place.root.join("ran");
    place.action(SLICE_DROP, &format!("touch '{}'", mark.display()));

    for args in [&[][..], &["../../escaped"][..], &["140/.."][..]] {
        let outcome = place.run(SLICE_DROP, args);
        assert_eq!(outcome.result, RunResult::NotRun, "{args:?}: {outcome:?}");
        assert!(outcome.log.is_none(), "{args:?}: {outcome:?}");
        assert_eq!(place.left(), all, "{args:?}");
    }
    let outcome = place.run_at(None, SLICE_DROP, &["140"]);
    assert_eq!(outcome.result, RunResult::NotRun, "{outcome:?}");
    assert!(!mark.exists(), "the body ran");
    assert_eq!(place.ended(), Vec::<String>::new());
}

#[test]
fn open_slice_readers_do_not_see_an_ended_record() {
    for name in [SLICE_MERGE, SLICE_DROP] {
        let place = end_by(name);
        let records = place.records();
        // The workspace is still there, and so are both ended records: no reader of an open
        // slice sees them.
        assert!(place.workspace.is_dir());
        assert_eq!(records.workspace(task()), None, "{name}");
        assert_eq!(records.pr(task()), Ok(None), "{name}");
        assert_eq!(records.pr_recorded_at(task()), None, "{name}");
        assert_eq!(
            records.tasks_with_pr().into_iter().collect::<Vec<_>>(),
            [TicketId::from(141)],
            "{name}"
        );
        assert_eq!(records.task_check(task()), None, "{name}");
    }
}

#[test]
fn a_task_written_with_its_hash_is_ended_too() {
    let place = Place::new();
    place.leave_records(140, 271);
    place.action(SLICE_DROP, "true");
    assert_eq!(place.run(SLICE_DROP, &["#140"]).exit, 0);
    assert_eq!(place.left(), Vec::<String>::new());
    assert_eq!(place.ended(), ["140", "140.dropped", "140.pr"]);
}

#[test]
fn failed_run_keeps_the_records() {
    let place = Place::new();
    place.leave_records(140, 271);
    let all = place.left();
    assert_eq!(all.len(), 4);

    // A failed merge body keeps everything.
    place.action(SLICE_MERGE, "exit 1");
    let outcome = place.run(SLICE_MERGE, &["140"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert_eq!(place.left(), all);

    // A body refused before it starts keeps everything, a drop's too.
    for name in [SLICE_MERGE, SLICE_DROP] {
        place.action(name, "true");
        let file = place.root.join(".zaf/actions").join(name);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).expect("chmod");
        let outcome = place.run(name, &["140"]);
        assert_eq!(outcome.result, RunResult::NotRun, "{name}: {outcome:?}");
        assert_eq!(place.left(), all, "{name}");
    }

    // A merge body exits 0 but names no task: it is a failure and keeps everything.
    place.action(SLICE_MERGE, "true");
    for args in [&[][..], &["../../escaped"][..], &["140/.."][..]] {
        assert_refused(&place.run(SLICE_MERGE, args));
        assert_eq!(place.left(), all, "{args:?}");
    }
    assert_eq!(place.ended(), Vec::<String>::new());
}

#[test]
fn another_name_ends_nothing() {
    let place = Place::new();
    place.leave_records(140, 271);
    let all = place.left();
    place.action("slice-merger", "true");
    assert_eq!(place.run("slice-merger", &["140"]).exit, 0);
    assert_eq!(place.left(), all);
    assert_eq!(place.ended(), Vec::<String>::new());
}
