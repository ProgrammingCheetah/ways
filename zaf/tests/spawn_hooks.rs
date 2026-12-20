//! The tick's hooks, through the binary: `zaf spawn --once` runs `.zaf/actions/hooks/pre-tick`
//! first, from the project root and before any forge read; one that exits non-zero ends the tick
//! with exit 2 having started nothing, and without a hook the tick goes on. It ends by running
//! `post-tick` with the tick's outcome as JSON on stdin; a failing one changes nothing.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use common::{Project, outcome};

const MANIFEST: &str = "[project]\nname = \"example\"\n\n\
    [board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n\
    [runners.claude]\ncommand = \"true\"\n\n\
    [roles.team]\nmodel = \"opus\"\neffort = \"xhigh\"\nprofile = \"build\"\nturns = 5\nbatch = 2\n\n";

const SPAWN: [&str; 4] = ["spawn", "--once", "--version", "0.3.0"];

/// A project with current profiles and an empty board.
fn project() -> Project {
    let mut project = Project::new(MANIFEST);
    project.release("0.3.0");
    let config = project.temp.path().join("claude-config");
    fs::create_dir_all(&config).expect("config");
    project.env("CLAUDE_CONFIG_DIR", config.to_str().expect("utf-8"));
    project.on("*", "[]");
    project.provide_slice_actions();
    let (code, stdout, stderr) = outcome(&project.zaf(&["profile", "init"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    project
}

/// Writes `.zaf/actions/hooks/pre-tick` with `body` under its metadata.
fn pre_tick(project: &Project, body: &str) {
    let hooks = project.root.join(".zaf/actions/hooks");
    fs::create_dir_all(&hooks).expect("hooks");
    let file = hooks.join("pre-tick");
    fs::write(
        &file,
        format!(
            "#!/bin/sh\n# zaf description: before each tick\n# zaf 1: the tick must not run\n{body}\n"
        ),
    )
    .expect("hook");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("mode");
}

/// Writes `.zaf/actions/hooks/post-tick` with `body` under its metadata.
fn post_tick(project: &Project, body: &str) {
    let hooks = project.root.join(".zaf/actions/hooks");
    fs::create_dir_all(&hooks).expect("hooks");
    let file = hooks.join("post-tick");
    fs::write(
        &file,
        format!("#!/bin/sh\n# zaf description: after each tick\n# zaf 1: it failed\n{body}\n"),
    )
    .expect("hook");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("mode");
}

fn logs(root: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(root.join(".zaf/logs")) else {
        return Vec::new();
    };
    entries
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn a_failing_pre_tick_fails_the_tick() {
    let project = project();
    pre_tick(&project, "echo refused by the hook\nexit 1");
    let before = project.gh_calls().len();

    let (code, stdout, stderr) = outcome(&project.zaf(&SPAWN));

    assert_eq!(code, 2, "{stdout}{stderr}");
    assert!(stderr.contains("FAIL hooks/pre-tick: exit 1"), "{stderr}");
    assert!(stderr.contains("refused by the hook"), "{stderr}");
    // Nothing was read from the forge and nothing was reserved or launched.
    assert_eq!(project.gh_calls().len(), before, "no forge read");
    assert!(!project.root.join(".zaf/spawn.state").exists());
    assert_eq!(stdout, "", "no plan was printed");
    // The output and the exit code are in the hook's log.
    let log = logs(&project.root)
        .into_iter()
        .find(|name| name.ends_with("_hooks_pre-tick.log"))
        .expect("the hook's log");
    let text = fs::read_to_string(project.root.join(".zaf/logs").join(log)).expect("log");
    assert!(text.contains("refused by the hook"), "{text}");
    assert!(text.contains("hooks/pre-tick exit 1"), "{text}");
}

#[test]
fn a_passing_pre_tick_lets_it_run() {
    let project = project();
    // The hook runs from the project root.
    pre_tick(&project, "pwd > ran-here");

    let (code, stdout, stderr) = outcome(&project.zaf(&SPAWN));

    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(
        stdout.contains("nothing to do"),
        "the tick ran and printed its plan: {stdout}"
    );
    assert!(!project.gh_calls().is_empty(), "the tick read the forge");
    let here = fs::read_to_string(project.root.join("ran-here")).expect("the hook ran");
    let root = project.root.canonicalize().expect("root");
    assert_eq!(Path::new(here.trim()).canonicalize().expect("cwd"), root);
}

#[test]
fn an_idle_tick_runs_post_tick_with_idle_on_stdin() {
    let project = project();
    post_tick(&project, "cat > got-stdin");

    let (code, stdout, stderr) = outcome(&project.zaf(&SPAWN));

    assert_eq!(code, 0, "{stdout}{stderr}");
    let got = fs::read_to_string(project.root.join("got-stdin")).expect("the hook ran");
    let json: serde_json::Value = serde_json::from_str(&got).expect("JSON on stdin");
    assert_eq!(
        json,
        serde_json::json!({
            "started": null, "waits": [], "ran": [], "questions": [], "asked": [],
            "idle": true,
        })
    );
}

#[test]
fn a_failing_post_tick_leaves_the_exit_code() {
    let project = project();
    post_tick(&project, "echo post-tick refused\nexit 1");

    let (code, stdout, stderr) = outcome(&project.zaf(&SPAWN));

    assert_eq!(code, 0, "the tick's exit code is its own: {stdout}{stderr}");
    assert!(stdout.contains("nothing to do"), "the tick ran: {stdout}");
    assert!(stderr.contains("FAIL hooks/post-tick: exit 1"), "{stderr}");
    assert!(stderr.contains("post-tick refused"), "{stderr}");
}

#[test]
fn a_dry_run_runs_no_post_tick() {
    let project = project();
    post_tick(&project, "touch ran-post-tick");

    let (code, stdout, stderr) =
        outcome(&project.zaf(&["spawn", "--once", "--version", "0.3.0", "--dry-run"]));

    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(!project.root.join("ran-post-tick").exists());
}

#[test]
fn no_pre_tick_runs() {
    let project = project();
    assert!(!project.root.join(".zaf/actions/hooks").exists());

    let (code, stdout, stderr) = outcome(&project.zaf(&SPAWN));

    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(!project.gh_calls().is_empty(), "the tick read the forge");
    assert!(
        logs(&project.root).is_empty(),
        "no hook, no log: {:?}",
        logs(&project.root)
    );
}

/// Three ticks in a row that `spawn --once` ran and the pre-tick hook failed raise one escalated
/// question on the version's lowest open epic (0.6.3 D4). The tick itself raises it, not the
/// scheduler's loop: the hub's watch runs its ticks as `spawn --once`.
#[test]
fn three_failed_ticks_escalate_from_the_tick_itself() {
    let project = Project::new(
        "[project]\nname = \"example\"\n\n[board]\nkind = \"local\"\nlogin = \"zuri\"\n",
    );
    project.release("0.3.0");
    let epic = project.root.join(".zaf/board/tickets/1");
    fs::create_dir_all(&epic).expect("the epic's folder");
    fs::write(
        epic.join("0001-open.md"),
        "+++\nauthor = \"zuri\"\nat = 2026-11-26T10:00:00Z\ntype = \"Epic\"\n\
         title = \"The epic\"\nlabels = [\"epic\"]\n+++\nRelease: 0.3.0\n\nGoal.\n",
    )
    .expect("the epic");
    pre_tick(&project, "exit 1");

    for _ in 0..2 {
        let (code, stdout, stderr) = outcome(&project.zaf(&SPAWN));
        assert_eq!(code, 2, "{stdout}{stderr}");
        assert!(!stderr.contains("escalated"), "{stderr}");
    }
    let (code, stdout, stderr) = outcome(&project.zaf(&SPAWN));
    assert_eq!(code, 2, "{stdout}{stderr}");
    assert!(
        stderr.contains("escalated #2: the scheduler's ticks keep failing"),
        "{stderr}"
    );
    let question = project.root.join(".zaf/board/tickets/2");
    let text: String = fs::read_dir(&question)
        .expect("the question's folder")
        .map(|entry| fs::read_to_string(entry.expect("entry").path()).expect("a change"))
        .collect();
    assert!(text.contains("Ticks failed: 3."), "{text}");

    // While it is open, a fourth failed tick raises no second.
    let (_, _, stderr) = outcome(&project.zaf(&SPAWN));
    assert!(!stderr.contains("escalated"), "{stderr}");
    assert!(!project.root.join(".zaf/board/tickets/3").exists());
}
