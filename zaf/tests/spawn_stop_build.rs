//! `zaf spawn stop` with no task, through the binary, over real runs (design 0.6.1, D14): the
//! build is marked stopped, every group a live phase run records is ended and so is the scheduler,
//! and each run folder it ended gains `stopped`; the open questions, the workspaces and every other
//! file of the run records are left as they were.

mod common;

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::{Project, Running, outcome};
use zaf::adapters::process;
use zaf::app::actions::PHASES_DIR;
use zaf::app::schedule::record::groups;
use zaf::app::spawn::stop::mark::stopped;
use zaf::app::spawn::stop::run_stopped;
use zaf::domain::Pid;

const MANIFEST: &str = "[project]\nname = \"example\"\n\n\
    [board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n\
    [forge]\nkind = \"github\"\nrepo = \"example/tracker\"\n\n\
    [phases]\nTask = [\"implement\", \"review\"]\n";

const TASK_BODY: &str = "Goal: Members export their reading list as CSV.\n\
    Owned paths: src/export/**\n\
    Interfaces: none\n\
    Design pages: none\n\
    Architecture: app over ports\n\
    Acceptance:\n  - an empty list exports the header row only\n\
    Tests: beside the use case\n\
    Security trigger: no\n\
    Model: sonnet\n\
    Size: S\n\
    Blocked by: none\n";

/// The open question on the board, raised during the run.
const QUESTION: u64 = 9;

/// A project whose task 4 (of epic 1) stands at `implement`, with question 9 open. Its body starts
/// a `sleep` in its own group, says `started`, and waits for a `release` that never comes.
fn project() -> Project {
    let mut project = Project::new(MANIFEST);
    let ticket = serde_json::json!({
        "number": 4,
        "title": "A task",
        "body": TASK_BODY,
        "labels": [{"name": "task"}, {"name": "ready"}],
        "parent": {"number": 1},
        "state": "OPEN",
        "comments": [],
        "issueType": {"name": "Task"},
    });
    let question = serde_json::json!({
        "number": QUESTION,
        "title": "Which format?",
        "body": "Question on #4",
        "labels": [{"name": "question"}],
        "state": "OPEN",
        "comments": [],
    });
    project.on("issue view 4 *", &ticket.to_string());
    project.on(
        "issue list --label task --state open *",
        &format!("[{ticket}]"),
    );
    project.on("issue list --label epic *", "[]");
    project.on("issue list --label task --state all *", "[]");
    project.on("issue list --label claimed *", "[]");
    project.on("issue list --label question *", &format!("[{question}]"));
    project.provide_slice_actions();
    let root = project.root.display().to_string();
    action(
        &project,
        "implement",
        "# zaf kind: model\n# zaf ends: exit\n",
        &format!(
            "cd '{root}'\n\
             sleep 600 &\n\
             touch started\n\
             while [ ! -f release ]; do sleep 0.05; done\n\
             touch ended\n"
        ),
    );
    action(
        &project,
        "review",
        "# zaf kind: wait\n# zaf ends: review-posted\n",
        "true\n",
    );
    project
}

/// Writes `.zaf/actions/<name>` with `metadata` under its description, then `body`.
fn action(project: &Project, name: &str, metadata: &str, body: &str) {
    let dir = project.root.join(".zaf/actions");
    fs::create_dir_all(&dir).expect("actions");
    let file = dir.join(name);
    fs::write(
        &file,
        format!("#!/bin/sh\n# zaf description: {name}\n# zaf 1: failed\n{metadata}{body}"),
    )
    .expect("action");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("mode");
}

/// A scheduler as the stop finds one: a process of its own group that holds the project's
/// scheduler lock, named by the lock's line, and goes on until it is signalled.
fn scheduler(project: &Project) -> Child {
    let state = project.root.join(".zaf");
    fs::create_dir_all(&state).expect("state");
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(state.join("scheduler.lock"))
        .expect("the lock file");
    file.lock().expect("the lock");
    let fd = file.as_raw_fd();
    let mut command = Command::new("sleep");
    command
        .arg("600")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    // SAFETY: `dup2` is async-signal-safe; the copy is not closed on exec, so the child holds the
    // lock once this test's own handle is gone.
    unsafe {
        command.pre_exec(move || {
            if libc::dup2(fd, 9) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn().expect("the scheduler");
    let me = process::holder_of(child.id()).expect("the scheduler runs");
    let line = serde_json::json!({
        "pid": me.pid,
        "start": me.start,
        "since": "2027-01-15T08:00:00Z",
        "zaf": "0.6.1",
        "version": "0.6.1",
    });
    file.write_all(format!("{line}\n").as_bytes())
        .expect("the lock line");
    child
}

/// Starts task 4's `implement` and waits until its launcher's group and its body's are both
/// recorded; the run folder and the groups.
fn start(project: &Project) -> (PathBuf, Vec<u32>) {
    let (code, stdout, stderr) = outcome(&project.zaf(&["spawn", "phase", "4", "implement"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    await_file(&project.root.join("started"));
    let phases = project.root.join(".zaf").join(PHASES_DIR);
    let run = fs::read_dir(&phases)
        .expect("phases")
        .map(|entry| entry.expect("entry").path())
        .find(|path| path.is_dir())
        .expect("a run folder");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let recorded: Vec<u32> = groups(&run).into_iter().map(Pid::get).collect();
        if recorded.len() >= 2 {
            return (run, recorded);
        }
        assert!(
            Instant::now() < deadline,
            "groups never named two: {recorded:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Waits until `file` exists; a test that waits for nothing would hide a hang.
fn await_file(file: &Path) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !file.exists() {
        assert!(
            Instant::now() < deadline,
            "{} never appeared",
            file.display()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Whether a process of `group` lives (a zombie does not).
fn group_lives(group: u32) -> bool {
    let output = Command::new("ps")
        .args(["-A", "-o", "pgid=,stat="])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&output.stdout).lines().any(|line| {
        let mut fields = line.split_whitespace();
        fields.next().and_then(|id| id.parse::<u32>().ok()) == Some(group)
            && fields.next().is_some_and(|stat| !stat.starts_with('Z'))
    })
}

/// Waits for the child to be reaped; a hang fails the test.
fn reaped(child: &mut Child) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while child.try_wait().expect("wait").is_none() {
        assert!(Instant::now() < deadline, "the scheduler never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Every file under `dir`, by its path from `dir`, with what it holds.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut todo = vec![dir.to_owned()];
    while let Some(next) = todo.pop() {
        for entry in fs::read_dir(&next).expect("read") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                todo.push(path);
            } else {
                let held = fs::read(&path).expect("file");
                found.insert(path.strip_prefix(dir).expect("inside").to_owned(), held);
            }
        }
    }
    found
}

#[test]
fn build_stop_ends_scheduler_and_every_phase_group() {
    let project = project();
    let mut scheduler = scheduler(&project);
    let (run, recorded) = start(&project);
    assert!(
        recorded.iter().all(|group| group_lives(*group)),
        "{recorded:?}"
    );

    let (code, stdout, stderr) = outcome(&project.zaf(&["spawn", "stop"]));

    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("stopped implement instance"), "{stdout}");
    assert!(
        stdout.contains(&format!("stopped the scheduler (pid {})", scheduler.id())),
        "{stdout}"
    );
    reaped(&mut scheduler);
    let deadline = Instant::now() + Duration::from_secs(20);
    while let Some(group) = recorded.iter().find(|group| group_lives(**group)) {
        assert!(Instant::now() < deadline, "group {group} outlived the stop");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!project.root.join("ended").exists(), "the body was ended");
    assert!(run_stopped(&run), "the run folder holds stopped");
    assert!(stopped(&project.root.join(".zaf")).is_some(), "the mark");
}

#[test]
fn build_stop_keeps_questions_and_workspaces() {
    let project = project();
    let workspace = project.root.join(".zaf/workspaces/feature/0.6.1-1-4");
    fs::create_dir_all(workspace.join("src")).expect("workspace");
    fs::write(workspace.join("src/export.rs"), "fn export() {}\n").expect("work");
    let (run, _) = start(&project);
    fs::write(run.join("questions"), format!("{QUESTION}\n")).expect("questions");
    let records = files(&project.root.join(".zaf").join(PHASES_DIR));
    let work = files(&workspace);
    let calls = project.gh_calls().len();

    let (code, stdout, stderr) = outcome(&project.zaf(&["spawn", "stop"]));

    assert_eq!(code, 0, "{stdout}{stderr}");
    // The question is untouched: the stop only read the board.
    let made: Vec<String> = project.gh_calls().into_iter().skip(calls).collect();
    assert!(
        made.iter().all(|call| call.starts_with("issue list")
            || call.starts_with("issue view")
            || call.starts_with("api ")),
        "{made:?}"
    );
    assert!(
        !made
            .iter()
            .any(|call| call.contains(&QUESTION.to_string()) && !call.starts_with("issue list")),
        "{made:?}"
    );
    // The workspace is as it was.
    assert_eq!(files(&workspace), work);
    // No run record is removed or rewritten; the one file added is `stopped`, empty.
    let after = files(&project.root.join(".zaf").join(PHASES_DIR));
    let mut expected = records.clone();
    expected.insert(
        run.strip_prefix(project.root.join(".zaf").join(PHASES_DIR))
            .expect("inside")
            .join("stopped"),
        Vec::new(),
    );
    assert_eq!(after, expected);
}

#[test]
fn a_dropped_running_ends_what_its_state_folder_records() {
    let project = project();
    // A phase a detached start began: no child of the test's own long-lived process.
    let (_, recorded) = start(&project);
    let mut long_lived = Command::new("sleep");
    long_lived.arg("600").current_dir(&project.root);
    let running = Running::start(long_lived);

    drop(running);

    let deadline = Instant::now() + Duration::from_secs(20);
    while let Some(group) = recorded.iter().find(|group| group_lives(**group)) {
        assert!(Instant::now() < deadline, "group {group} outlived the drop");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        stopped(&project.root.join(".zaf")).is_none(),
        "the mark the drop wrote is taken away again"
    );
}

/// A tick that ticks nothing: the hub's watch only has to hold the lock.
struct Idle;

impl zaf::app::spawn::watch::Tick for Idle {
    fn tick(&self, _: &zaf::app::schedule::scheduler::Asked) -> u8 {
        0
    }

    fn say(&self, _: &str) {}
}

#[test]
fn build_stop_ends_a_hubs_watch_and_leaves_the_hub_running() {
    let project = project();
    let state = project.root.join(".zaf");
    // This test's process is the hub: its watch holds the project's scheduler lock.
    let watches = zaf::app::spawn::watch::Watches::new();
    watches
        .handle()
        .start(
            &state,
            "0.6.1",
            Duration::from_secs(86_400),
            std::sync::Arc::new(Idle),
        )
        .expect("the hub's watch starts");
    let holding = zaf::app::schedule::lock::running(&state, &process::alive).expect("held");
    assert_eq!(holding.pid, std::process::id(), "the hub holds the lock");

    let (code, stdout, stderr) = outcome(&project.zaf(&["spawn", "stop"]));

    // Still here: the stop signalled no hub. Its watch ended on the mark and let the lock go.
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(
        stdout.contains(&format!(
            "stopped the hub's watch (pid {}); the hub goes on",
            std::process::id()
        )),
        "{stdout}"
    );
    assert!(!watches.handle().runs(&state), "the watch ended");
    assert!(zaf::app::schedule::lock::running(&state, &process::alive).is_none());
    assert!(stopped(&state).is_some(), "the build is marked stopped");
}
