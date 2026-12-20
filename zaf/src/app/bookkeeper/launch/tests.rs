use std::process::Command;
use std::time::{Duration, Instant};

use super::*;
use crate::app::actions::{RELEASE_LABEL_VAR, RELEASE_VAR, VERSION_VAR};
use crate::app::bookkeeper::runs::{bookkeeper_runs, failure_of};
use crate::app::schedule::lock::SchedulerLock;
use crate::app::schedule::request::Requests;
use crate::app::spawn::runs::{EXIT_FILE, LAUNCH_FILE};
use crate::domain::{Ticket, TicketState};
use crate::fakes::{FakeBoard, FakeRunner};
use crate::ports::{NewQuestion, RunOutput};

const MANIFEST: &str = r#"[project]
name = "p"

[board]
kind = "github-issues"
repo = "example/b"

[runners.claude]
command = "claude -p {prompt} --model {model} --add-dir {root}"
timeout_minutes = 45

[roles.bookkeeper]
model = "fable"
effort = "xhigh"
profile = "build"
turns = 200

[bookkeeper]
enabled = true
timeout_minutes = 7
notes = ["zaf/memory"]
"#;

/// A git repository with a manifest and one commit on `main`, as a project's checkout.
struct Project {
    root: PathBuf,
    composition: Composition,
    _dir: tempfile::TempDir,
}

impl Project {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(dir.path()).expect("real path").join("p");
        fs::create_dir_all(&root).expect("project folder");
        fs::write(root.join(".zaf.toml"), MANIFEST).expect("manifest");
        let project = Self {
            composition: Composition::load_with_home(&root, None).expect("loads"),
            root,
            _dir: dir,
        };
        project.git(&["init", "-q", "-b", "main"]);
        project.commit("first.md", "first\n");
        project
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(&self.root)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// Commits `file` with `text` on the branch the repository is on.
    fn commit(&self, file: &str, text: &str) {
        fs::write(self.root.join(file), text).expect("a file");
        self.git(&["add", file]);
        self.git(&["commit", "-q", "-m", file]);
    }

    fn state_dir(&self) -> PathBuf {
        self.composition.state_dir()
    }
}

fn ticket(number: u64) -> TicketId {
    TicketId::from(number)
}

/// Epic #10 with task #11, and the questions #12, #13 and #14 on the task.
fn board() -> FakeBoard {
    let board = FakeBoard::default();
    board.add_epic(ticket(10), "The rulings cache");
    board.add_ticket(Ticket {
        id: ticket(11),
        epic: Some(ticket(10)),
        title: "Read the cache".into(),
        body: "a task".into(),
        state: Some(TicketState::Ready),
        url: "".into(),
        kind: None,
    });
    for text in ["Which lock?", "Where is it kept?", "May it be shared?"] {
        board
            .open_question(&NewQuestion {
                on: ticket(11),
                text: text.to_owned(),
                door: false,
            })
            .expect("raised");
    }
    board
}

fn version() -> ReleaseVersion {
    ReleaseVersion::from("0.6.2")
}

/// The Bookkeeper's launch made ready on `batch`, with nothing started.
fn prepared(project: &Project, board: &FakeBoard, batch: &[u64]) -> Prepared {
    let batch: Vec<TicketId> = batch.iter().map(|&number| ticket(number)).collect();
    prepare(&project.composition, &version(), &batch, board).expect("the launch is prepared")
}

/// Every ticket of the board, whatever comment it holds.
fn comments(board: &FakeBoard) -> Vec<(u64, Vec<String>)> {
    (10..=14)
        .map(|number| (number, board.comments(ticket(number))))
        .filter(|(_, comments)| !comments.is_empty())
        .collect()
}

#[test]
fn bookkeeper_run_records_its_batch() {
    let project = Project::new();
    let board = board();
    let prepared = prepared(&project, &board, &[13, 12]);
    let run_dir = &prepared.launched.run_dir;

    assert_eq!(
        prepared.launched.instance.as_str(),
        "bookkeeper instance 1 on #12",
        "the name carries the batch's lowest question"
    );
    assert_eq!(prepared.launched.batch, [ticket(13), ticket(12)]);
    assert_eq!(
        run_dir,
        &project
            .state_dir()
            .join("runs")
            .join("bookkeeper-instance-1-on-12")
    );
    assert_eq!(
        fs::read_to_string(run_dir.join("batch")).expect("batch"),
        "13\n12\n",
        "one question number per line"
    );
    let record = fs::read_to_string(run_dir.join(LAUNCH_FILE)).expect("the launch record");
    assert!(
        record.contains("\"instance\": \"bookkeeper instance 1 on #12\""),
        "the record is the one every launch has:\n{record}"
    );
    let brief = fs::read_to_string(run_dir.join("batch-brief.md")).expect("the batch's brief");
    assert!(brief.contains("### Question #12") && brief.contains("### Question #13"));
    assert!(
        brief.contains("- `zaf/memory`"),
        "the notes are named:\n{brief}"
    );
    assert!(run_dir.join("questions/12.md").is_file());
    let standing = fs::read_to_string(run_dir.join("brief.md")).expect("the role's brief");
    assert_eq!(
        standing, BOOKKEEPER_BRIEF,
        "the pack's brief, the project having none"
    );
    assert!(
        prepared
            .request
            .prompt
            .contains("bookkeeper instance 1 on #12")
            && prepared.request.prompt.contains("brief.md"),
        "{}",
        prepared.request.prompt
    );
    assert_eq!(
        prepared.request.env.get(INSTANCE_VAR).map(String::as_str),
        Some("bookkeeper instance 1 on #12")
    );

    let second = prepared_second(&project, &board);
    assert_eq!(
        second.launched.instance.as_str(),
        "bookkeeper instance 2 on #14",
        "the counter is the spawner's: the next batch is the next number"
    );
}

#[test]
fn bookkeeper_of_a_labelled_release_is_told_its_number_its_key_and_its_label() {
    const ID: &str = "019b3f2a-7c10-7abc-8def-0123456789ab";
    let project = Project::new();
    let folder = project.root.join(".teams/releases").join(ID);
    fs::create_dir_all(&folder).expect("the release folder");
    fs::write(
        folder.join("release.toml"),
        "label = \"Steadier build\"\nnumber = \"0.6.7\"\n",
    )
    .expect("release.toml");
    let board = board();

    // The scheduler names the batch's release by the number its lock holds, or by its key.
    for name in ["0.6.7", ID] {
        let batch = [ticket(12)];
        let prepared = prepare(
            &project.composition,
            &ReleaseVersion::from(name),
            &batch,
            &board,
        )
        .expect("the launch is prepared");
        let env = &prepared.request.env;
        let told = |var: &str| env.get(var).map(String::as_str);
        assert_eq!(told(VERSION_VAR), Some("0.6.7"), "{name}");
        assert_eq!(told(RELEASE_VAR), Some(ID), "{name}");
        assert_eq!(told(RELEASE_LABEL_VAR), Some("Steadier build"), "{name}");
    }
}

fn prepared_second(project: &Project, board: &FakeBoard) -> Prepared {
    prepared(project, board, &[14])
}

/// The project's own brief is copied into the run folder and the prompt names the copy: the role
/// briefs are denied to every instance (0.6.2 D16), the Bookkeeper's included.
#[test]
fn a_project_brief_is_the_one_the_prompt_names() {
    let project = Project::new();
    let own = project.state_dir().join("roles");
    fs::create_dir_all(&own).expect("roles folder");
    fs::write(own.join("bookkeeper.md"), "Our own rules.\n").expect("own brief");
    let prepared = prepared(&project, &board(), &[12]);
    let copy = prepared.launched.run_dir.join("brief.md");
    assert_eq!(
        fs::read_to_string(&copy).expect("the copy"),
        "Our own rules.\n"
    );
    let prompt = &prepared.request.prompt;
    let copy = std::path::absolute(&copy).expect("absolute");
    assert!(prompt.contains(&copy.display().to_string()), "{prompt}");
    assert!(!prompt.contains(&own.display().to_string()), "{prompt}");
}

#[test]
fn an_empty_batch_launches_nothing() {
    let project = Project::new();
    let error = prepare(&project.composition, &version(), &[], &board())
        .err()
        .expect("refused");
    assert!(
        error.to_string().contains("at least one question"),
        "{error}"
    );
    assert!(
        !project.state_dir().join("runs").exists(),
        "nothing reserved"
    );
}

#[test]
fn bookkeeper_launch_that_fails_before_a_model_counts_as_failed() {
    let project = Project::new();
    let board = board();
    // No main branch: the workspace cannot be made, so no model starts.
    project.git(&["branch", "-m", "trunk"]);
    let error = prepare(&project.composition, &version(), &[ticket(12)], &board)
        .err()
        .expect("refused");
    assert!(matches!(error, SpawnError::Port(_)), "{error}");

    let runs = bookkeeper_runs(&project.state_dir(), &board, &|_| false).expect("read");
    let [read] = runs.as_slice() else {
        panic!("one run is left: {runs:?}");
    };
    assert!(read.run.ended && !read.run.filed && !read.run.model_started);
    assert_eq!(read.run.batch, [ticket(12)]);
    assert!(
        read.last_line.contains("no main branch"),
        "{}",
        read.last_line
    );
    let failure = failure_of(&project.state_dir(), &runs)
        .expect("read")
        .expect("the Bookkeeper has failed");
    assert_eq!(failure.run, read.run.name);
}

#[test]
fn bookkeeper_launch_posts_no_marker() {
    let project = Project::new();
    let board = board();
    let prepared = prepared(&project, &board, &[12, 13]);
    let run_dir = prepared.launched.run_dir.clone();
    let runner = FakeRunner::default();
    runner.record(
        RoleName::from(BOOKKEEPER_ROLE),
        RunOutput {
            exit_code: 0,
            transcript: "done\n".to_owned(),
        },
    );

    supervise(&runner, &run_dir, &prepared.request);

    assert_eq!(
        comments(&board),
        Vec::<(u64, Vec<String>)>::new(),
        "no launch marker and no exit marker, on the question or on any ticket"
    );
    assert_eq!(
        fs::read_to_string(run_dir.join(EXIT_FILE))
            .expect("the exit")
            .trim(),
        "0",
        "the end is recorded in the run folder"
    );
    assert!(
        !run_dir.join(runs::HOLDER_FILE).exists(),
        "its holder is released"
    );
    let request = &runner.requests()[0];
    assert_eq!(request.dir, run_dir, "its output is the run folder's");
}

#[test]
fn a_failed_bookkeeper_run_is_recorded_and_posts_no_marker() {
    let project = Project::new();
    let board = board();
    let prepared = prepared(&project, &board, &[12]);
    let run_dir = prepared.launched.run_dir.clone();

    // No output is recorded, so the fake runner cannot run.
    supervise(&FakeRunner::default(), &run_dir, &prepared.request);

    assert_eq!(
        fs::read_to_string(run_dir.join(EXIT_FILE))
            .expect("the exit")
            .trim(),
        "error"
    );
    assert!(comments(&board).is_empty());
}

#[test]
fn bookkeeper_end_writes_a_tick_request() {
    let project = Project::new();
    let prepared = prepared(&project, &board(), &[12]);
    let state_dir = project.state_dir();
    let me = process::holder_of(std::process::id()).expect("this process");
    let (_lock, _) = SchedulerLock::take(&state_dir, &me, "0.3.1", "0.6.3", SystemTime::now())
        .expect("a scheduler is up");
    let (mut requests, _) = Requests::start(&state_dir).expect("the scheduler's file");

    // No output is recorded, so the run ends in an error: an end like any other.
    supervise(
        &FakeRunner::default(),
        &prepared.launched.run_dir,
        &prepared.request,
    );

    let looked = requests.look().expect("a look");
    let whos: Vec<&str> = looked.requests.iter().map(|one| one.who.as_str()).collect();
    assert_eq!(whos, ["bookkeeper-end bookkeeper instance 1 on #12"]);
}

#[test]
fn bookkeeper_workspace_is_the_main_head() {
    let project = Project::new();
    let workspace = main_workspace(&project.composition).expect("the workspace is made");

    assert_eq!(workspace, project.state_dir().join(WORKSPACE_DIR));
    let head = project.git(&["rev-parse", "main"]);
    let at = |workspace: &Path| {
        let output = Command::new("git")
            .current_dir(workspace)
            .args(["rev-parse", "HEAD"])
            .output()
            .expect("git runs");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    assert_eq!(at(&workspace), head, "a checkout of the main branch's head");
    assert_eq!(
        fs::read_to_string(workspace.join("first.md")).expect("the file"),
        "first\n"
    );

    // Main moves on, and a stray file is left: the next batch's workspace is the new head, clean.
    project.commit("second.md", "second\n");
    fs::write(workspace.join("stray.md"), "left behind\n").expect("a stray file");
    let again = main_workspace(&project.composition).expect("the workspace is refreshed");
    assert_eq!(again, workspace, "the same place, refreshed");
    assert_eq!(at(&again), project.git(&["rev-parse", "main"]));
    assert!(again.join("second.md").is_file(), "the new head's files");
    assert!(
        !again.join("stray.md").exists(),
        "refreshed per batch, clean"
    );
}

#[test]
fn bookkeeper_workspace_is_the_main_head_even_when_another_branch_is_checked_out() {
    let project = Project::new();
    let main = project.git(&["rev-parse", "main"]);
    project.git(&["checkout", "-q", "-b", "feature/0.6.2"]);
    project.commit("feature.md", "not main\n");

    let workspace = main_workspace(&project.composition).expect("the workspace is made");

    assert!(
        !workspace.join("feature.md").exists(),
        "not the project's own branch"
    );
    let output = Command::new("git")
        .current_dir(&workspace)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("git runs");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), main);
}

#[test]
fn a_repository_with_no_main_has_no_workspace() {
    let project = Project::new();
    project.git(&["branch", "-m", "trunk"]);
    let error = main_workspace(&project.composition).expect_err("refused");
    assert!(error.to_string().contains("no main branch"), "{error}");
}

#[test]
fn a_place_holding_something_else_is_not_made_a_workspace() {
    let project = Project::new();
    let place = project.state_dir().join(WORKSPACE_DIR);
    fs::create_dir_all(&place).expect("the place");
    fs::write(place.join("precious.txt"), "keep\n").expect("a file");
    let error = main_workspace(&project.composition).expect_err("refused");
    assert!(error.to_string().contains("no checkout"), "{error}");
    assert!(place.join("precious.txt").is_file(), "nothing was removed");
}

#[test]
fn bookkeeper_run_ends_at_its_timeout() {
    let project = Project::new();
    let board = board();
    let prepared = prepared(&project, &board, &[12]);

    // The bound is the manifest's `[bookkeeper] timeout_minutes`, the runner's own.
    let runner = runner_for(&project.composition, &prepared).expect("the runner");
    assert_eq!(runner.timeout(), Duration::from_secs(7 * 60));
    let line = runner.command_line(&prepared.request);
    assert!(
        line.contains(" launch 'bookkeeper' --dir '")
            && line.contains(&format!("{WORKSPACE_DIR}' --prompt '")),
        "`zaf launch` in the workspace: {line}"
    );

    // A run past its bound ends as a timed-out launch does: `timeout`, no marker, no holder.
    let run_dir = prepared.launched.run_dir.clone();
    let slow = ProcessRunner::new(
        CommandLine::from("sleep 30".to_owned()),
        Duration::from_millis(200),
    );
    let started = Instant::now();
    supervise(&slow, &run_dir, &prepared.request);
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "the run was cut short"
    );
    assert_eq!(
        fs::read_to_string(run_dir.join(EXIT_FILE))
            .expect("the exit")
            .trim(),
        "timeout"
    );
    assert!(!run_dir.join(runs::HOLDER_FILE).exists());
    assert!(
        comments(&board).is_empty(),
        "a timeout posts no marker either"
    );
}

/// The runner line `zaf launch` builds for the Bookkeeper `prepared` made ready, in its workspace.
fn bookkeeper_line(project: &Project, prepared: &Prepared) -> String {
    let instance: Instance = prepared
        .launched
        .instance
        .as_str()
        .parse()
        .expect("an instance");
    let request = crate::app::launch::LaunchRequest {
        role: RoleName::from(BOOKKEEPER_ROLE),
        task: instance.epic,
        instance,
        dir: prepared.workspace.clone(),
        prompt: "Read the brief.".to_owned(),
    };
    crate::app::launch::launch_line(&project.composition, &request).expect("a line")
}

#[test]
fn bookkeeper_launch_grants_its_briefs() {
    let project = Project::new();
    let board = board();
    let prepared = prepared(&project, &board, &[12, 13]);
    let run_dir = std::path::absolute(&prepared.launched.run_dir).expect("absolute");
    let line = bookkeeper_line(&project, &prepared);
    for file in ["brief.md", "batch-brief.md", "batch"] {
        let rule = format!("--allowedTools 'Read(/{})'", run_dir.join(file).display());
        assert!(line.contains(&rule), "{file}: {line}");
    }
    for folder in ["papers", "questions", "rulings"] {
        let grant = format!("--add-dir '{}'", run_dir.join(folder).display());
        assert!(line.contains(&grant), "{folder}: {line}");
    }
    // The whole run folder is not granted, and the grants come before the tool limit.
    assert!(
        !line.contains(&format!("--add-dir '{}'", run_dir.display())),
        "{line}"
    );
    let grant = line.find("--allowedTools").expect("a grant");
    assert!(
        grant < line.find(" --tools ").expect("the tool limit"),
        "{line}"
    );
}

#[test]
fn bookkeeper_launch_keeps_the_launch_records_closed() {
    let project = Project::new();
    let board = board();
    let prepared = prepared(&project, &board, &[12]);
    let run_dir = std::path::absolute(&prepared.launched.run_dir).expect("absolute");
    fs::write(run_dir.join(crate::app::broker::LAUNCH_RECORD), "key = 1\n").expect("a record");
    assert!(run_dir.join(LAUNCH_FILE).is_file());
    let line = bookkeeper_line(&project, &prepared);
    for record in ["launch.toml", "launch.json"] {
        assert!(!line.contains(record), "{record} is granted: {line}");
    }
    // Every grant in the run folder names one of its briefs, and nothing else of it is named.
    let readable = readable_in(&run_dir);
    assert_eq!(
        line.matches(&*run_dir.to_string_lossy()).count(),
        readable.len(),
        "{line}"
    );
    let names: Vec<String> = readable
        .iter()
        .filter_map(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        [
            "brief.md",
            "batch-brief.md",
            "batch",
            "papers",
            "questions",
            "rulings"
        ]
    );
}
