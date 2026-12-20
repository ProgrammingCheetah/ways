//! A question an instance started through `zaf launch` raises through the scheduler's broker is
//! recorded in the phase run the launch was made inside (#1791): the launch record names the
//! phase run the launcher inherited as `ZAF_RUN`, and the broker runs the instance's verbs with
//! `ZAF_RUN` set to it. Through the built binary: a real scheduler serves the broker, a real
//! `zaf launch` starts the instance, and the call goes over the wire with the instance's key
//! while the instance runs, since a key ends with its launch.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use common::{Project, Running, outcome};
use zaf::app::broker::BrokerClient;
use zaf::domain::Cancel;

const MANIFEST: &str = "[project]\nname = \"example\"\n\n\
    [board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n\
    [runners.claude]\ncommand = \"env > env.tmp && mv env.tmp env.seen; i=0; \
    while [ ! -e asked ] && [ $i -lt 600 ]; do sleep 0.05; i=$((i+1)); done\"\n\n\
    [roles.programmer]\nmodel = \"sonnet\"\neffort = \"high\"\nprofile = \"lean\"\nturns = 5\n\n\
    [spawn]\ntick_minutes = 60\n";

/// The task the phase runs, and the question the board files on it.
const TASK: &str = "2";
const QUESTION: &str = "9";

/// A project ready to build, whose board answers a question on task #2 as #9.
fn project() -> Project {
    let mut project = Project::new(MANIFEST);
    project.release("0.3.0");
    let config = project.temp.path().join("claude-config");
    fs::create_dir_all(&config).expect("config");
    project.env("CLAUDE_CONFIG_DIR", config.to_str().expect("utf-8"));
    project.on("*", "[]");
    project
        .on_first(
            "issue view 2 *",
            r#"{"number":2,"title":"Task 2","body":"","labels":[{"name":"task"},{"name":"ready"}],"parent":{"number":1},"state":"OPEN","comments":[]}"#,
        )
        .on_first(
            "issue create *",
            "https://github.com/example/tracker/issues/9\n",
        )
        .on_first("issue edit *", "")
        .on_first(
            "issue comment *",
            "https://github.com/example/tracker/issues/2#issuecomment-1\n",
        );
    project.provide_slice_actions();
    let (code, stdout, stderr) = outcome(&project.zaf(&["profile", "init"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    project.ready_to_build("0.3.0", true);
    project
}

/// Starts the scheduler, and waits until its broker serves.
fn scheduler(project: &Project) -> Running {
    let running = Running::start(
        project.command_in(&project.root, &["spawn", "--watch", "--version", "0.3.0"]),
    );
    running.wait_for("the broker serves", |out, _| out.contains("broker on "));
    running
}

/// A phase run folder of task #2 that has not ended: its `task` file and no `exit`. It lies
/// outside the state folder, so no tick of the scheduler reads it as one of its own phases.
fn phase_run(project: &Project) -> PathBuf {
    let phase = project.temp.path().join("phases").join("2-implement");
    fs::create_dir_all(&phase).expect("a phase run folder");
    fs::write(phase.join("task"), format!("{TASK}\n")).expect("its task");
    phase
}

/// A `zaf launch programmer` whose instance runs: it holds its key until [`Launch::end`].
struct Launch {
    child: Child,
    workspace: PathBuf,
    /// The instance's environment.
    seen: BTreeMap<String, String>,
}

impl Launch {
    /// Lets the instance end, and waits for `zaf launch` to exit 0.
    fn end(self) {
        fs::write(self.workspace.join("asked"), "").expect("the instance is let go");
        let output = self.child.wait_with_output().expect("zaf launch ends");
        let (code, stdout, stderr) = outcome(&output);
        assert_eq!(code, 0, "{stdout}{stderr}");
    }
}

/// Starts `zaf launch programmer` in a workspace inside the project, as the phase's action does,
/// with `ZAF_RUN` set to `phase` when there is one, and waits until its instance has written its
/// environment.
fn launch(project: &Project, phase: Option<&Path>) -> Launch {
    launch_role(project, "programmer", phase)
}

/// [`launch`] of `role`, whose instance is named for it.
fn launch_role(project: &Project, role: &str, phase: Option<&Path>) -> Launch {
    let workspace = project.root.join(".zaf/workspaces/feature-0.3.0-1-2");
    fs::create_dir_all(&workspace).expect("a workspace");
    let dir = workspace.to_str().expect("utf-8");
    let mut command = project.command_in(
        &project.root,
        &["launch", role, "--dir", dir, "--prompt", "Task #2."],
    );
    let instance = if role == "programmer" {
        "implement"
    } else {
        role
    };
    command.env("ZAF_INSTANCE", format!("{instance} instance 1 on #1"));
    if let Some(phase) = phase {
        command.env("ZAF_RUN", phase);
    }
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run zaf launch");
    let env = workspace.join("env.seen");
    let started = Instant::now();
    while !env.exists() {
        if let Some(status) = child.try_wait().expect("waits") {
            let output = child.wait_with_output().expect("its output");
            let (_, stdout, stderr) = outcome(&output);
            panic!("zaf launch ended ({status}) before its instance started: {stdout}{stderr}");
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the instance never wrote its environment"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let seen = fs::read_to_string(&env)
        .expect("the instance wrote its environment")
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    Launch {
        child,
        workspace,
        seen,
    }
}

/// Asks the question on task #2 through the broker, with the key the instance was given, and
/// hands back the broker's answer.
fn ask(seen: &BTreeMap<String, String>) -> zaf::ports::VerbOutcome {
    let client = BrokerClient::new(
        PathBuf::from(&seen["ZAF_BROKER"]),
        seen["ZAF_KEY"].parse().expect("a key"),
    );
    client.send(
        "board",
        vec![
            "question".to_owned(),
            TASK.to_owned(),
            "Which columns?".to_owned(),
        ],
        None,
        &Cancel::new(),
    )
}

/// [`ask`], which must be answered with the question's number.
fn ask_through_the_broker(seen: &BTreeMap<String, String>) {
    let asked = ask(seen);
    assert_eq!(asked.exit, 0, "{}{}", asked.stdout, asked.stderr);
    assert!(asked.stdout.contains("#9"), "{}", asked.stdout);
}

#[test]
fn brokered_board_question_is_recorded_in_the_phase_run() {
    let project = project();
    let _scheduler = scheduler(&project);
    let phase = phase_run(&project);
    let launch = launch(&project, Some(&phase));
    let seen = launch.seen.clone();
    // The instance's own `ZAF_RUN` is its launch's run folder, never the phase's.
    assert_ne!(seen["ZAF_RUN"], phase.display().to_string());

    ask_through_the_broker(&seen);
    launch.end();

    let questions = fs::read_to_string(phase.join("questions")).expect("the phase's questions");
    assert_eq!(questions, format!("{QUESTION}\n"));

    // The launch has ended, and its key with it.
    let after = ask(&seen);
    assert_eq!(after.exit, 1, "{}{}", after.stdout, after.stderr);
    assert!(after.stderr.contains("ended"), "{}", after.stderr);
    assert_eq!(
        fs::read_to_string(phase.join("questions")).expect("the phase's questions"),
        format!("{QUESTION}\n"),
        "nothing more is asked"
    );
}

#[test]
fn fix_instance_raises_a_question_through_the_mcp() {
    let project = project();
    let manifest = project.root.join(".zaf.toml");
    let text = fs::read_to_string(&manifest).expect("manifest");
    fs::write(
        &manifest,
        format!(
            "{text}\n[roles.fix]\nmodel = \"sonnet\"\neffort = \"high\"\nprofile = \"lean\"\nturns = 5\n"
        ),
    )
    .expect("manifest written");
    let _scheduler = scheduler(&project);
    let phase = phase_run(&project);
    let launch = launch_role(&project, "fix", Some(&phase));
    let seen = launch.seen.clone();
    assert!(seen.contains_key("ZAF_KEY"), "{seen:?}");
    assert!(seen.contains_key("ZAF_BROKER"), "{seen:?}");
    ask_through_the_broker(&seen);
    launch.end();
}

#[test]
fn a_brokered_question_of_a_launch_with_no_phase_run_is_recorded_nowhere() {
    let project = project();
    let _scheduler = scheduler(&project);
    let phase = phase_run(&project);
    let launch = launch(&project, None);
    let seen = launch.seen.clone();

    ask_through_the_broker(&seen);
    launch.end();

    assert!(!phase.join("questions").exists());
    let launched = Path::new(&seen["ZAF_RUN"]);
    assert!(
        !launched.join("questions").exists(),
        "{}",
        launched.display()
    );
}
