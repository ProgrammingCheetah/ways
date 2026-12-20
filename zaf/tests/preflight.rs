//! The preflight the tick and `zaf doctor` share, through the binary (0.6.3 E1 D3): what stops a
//! tick after the manifest has loaded fails doctor too.

mod common;

use std::fs;
use std::process::{Child, Command, Stdio};

use common::{Project, outcome};
use zaf::app::preflight::{PreflightCheck, preflight};
use zaf::composition::Composition;

/// A runner command whose `;` leaves a role's tool limit with nowhere to land.
const REFUSED_COMMAND: &str = "true; true";

fn manifest(command: &str, forbidden: &str) -> String {
    format!(
        "[project]\nname = \"example\"\n\n\
         [board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n\
         [runners.claude]\ncommand = \"{command}\"\n\n\
         [roles.team]\nmodel = \"opus\"\neffort = \"xhigh\"\nprofile = \"build\"\nturns = 5\n\
         batch = 2\n\n\
         [forbidden]\ncommands = [\"{forbidden}\"]\n"
    )
}

/// A project with its profiles generated and the board empty.
fn generated() -> Project {
    let mut project = Project::new(&manifest("true", "git push"));
    project.release("0.2.1");
    let config = project.temp.path().join("claude-config");
    fs::create_dir_all(&config).expect("config");
    project.env("CLAUDE_CONFIG_DIR", config.to_str().expect("utf-8"));
    project.on("*", "[]");
    project.provide_slice_actions();
    let (code, stdout, stderr) = outcome(&project.zaf(&["profile", "init"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    project
}

fn rewrite(project: &Project, command: &str, forbidden: &str) {
    fs::write(project.root.join(".zaf.toml"), manifest(command, forbidden)).expect("manifest");
}

/// A child process that is killed and reaped when it goes out of scope.
struct RunGuard(Child);

impl Drop for RunGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A live launch of the `team` role, so the tick may not rebuild the `build` profile.
fn run_using_build(project: &Project) -> RunGuard {
    let child = RunGuard(
        Command::new("sleep")
            .arg("60")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("child"),
    );
    let run = project.root.join(".zaf/runs/team-instance-1-on-1");
    fs::create_dir_all(&run).expect("run folder");
    let holder = zaf::adapters::process::holder_of(child.0.id()).expect("the child runs");
    let record = serde_json::json!({
        "instance": "team instance 1 on #1",
        "tasks": [],
        "reserved_at": "2026-12-06T10:00:00Z",
    });
    fs::write(run.join("launch.json"), record.to_string()).expect("record");
    fs::write(run.join("pid"), holder.to_string()).expect("pid");
    child
}

const SPAWN: [&str; 4] = ["spawn", "--once", "--version", "0.2.1"];

#[test]
fn doctor_fails_on_a_runner_command_the_tick_refuses() {
    let project = generated();
    let (code, stdout, stderr) = outcome(&project.zaf(&["doctor"]));
    assert_eq!(code, 0, "{stdout}{stderr}");

    rewrite(&project, REFUSED_COMMAND, "git push");
    // The profiles are made again, so the runner is all that is wrong.
    let (code, stdout, stderr) = outcome(&project.zaf(&["profile", "init"]));
    assert_eq!(code, 0, "{stdout}{stderr}");

    let (code, stdout, stderr) = outcome(&project.zaf(&SPAWN));
    assert_eq!(code, 2, "{stdout}{stderr}");
    let refusal = stderr
        .lines()
        .find_map(|line| line.strip_prefix("zaf spawn: "))
        .expect("the tick's refusal");

    let (code, stdout, stderr) = outcome(&project.zaf(&["doctor"]));
    assert_eq!(code, 1, "{stdout}{stderr}");
    for role in ["planning", "challenger"] {
        let head = format!("runner {role}: ");
        assert_eq!(
            stdout.lines().filter(|l| l.starts_with(&head)).count(),
            1,
            "{stdout}"
        );
    }
    assert!(
        stdout.contains(&format!("runner planning: {refusal}")),
        "{stdout}"
    );
}

#[test]
fn doctor_fails_on_a_stale_profile_the_tick_refuses() {
    let project = generated();
    let _run = run_using_build(&project);
    rewrite(&project, "true", "gh pr merge");

    let (code, stdout, stderr) = outcome(&project.zaf(&SPAWN));
    // The run holds the profile, so the tick waits and launches nothing on it.
    assert_eq!(code, 0, "{stdout}{stderr}");
    let refusal = stderr
        .lines()
        .find_map(|line| line.strip_prefix("zaf spawn: launches wait to regenerate: "))
        .expect("the tick's refusal");
    assert!(refusal.contains("older than the manifest"), "{stderr}");

    let (code, stdout, stderr) = outcome(&project.zaf(&["doctor"]));
    assert_eq!(code, 1, "{stdout}{stderr}");
    assert!(stdout.lines().any(|line| line == refusal), "{stdout}");
}

#[test]
fn tick_and_doctor_share_one_preflight() {
    let project = generated();
    let _run = run_using_build(&project);
    rewrite(&project, REFUSED_COMMAND, "gh pr merge");
    let composition = Composition::load_with_home(&project.root, None).expect("loads");
    let failures = preflight(&composition);
    let (runners, others): (Vec<_>, Vec<_>) = failures
        .iter()
        .partition(|failure| matches!(failure.check, PreflightCheck::Runner(_)));
    assert_eq!(runners.len(), 2, "{failures:?}");
    assert!(
        others
            .iter()
            .any(|failure| matches!(failure.check, PreflightCheck::Profile(_))),
        "{failures:?}"
    );

    // The tick stops on the first and says no other.
    let (_, stdout, stderr) = outcome(&project.zaf(&SPAWN));
    assert!(
        stderr.contains(&failures[0].detail.to_string()),
        "{stdout}{stderr}"
    );
    assert!(!stderr.contains("older than the manifest"), "{stderr}");

    // Doctor says each.
    let (code, stdout, stderr) = outcome(&project.zaf(&["doctor"]));
    assert_eq!(code, 1, "{stdout}{stderr}");
    for failure in runners {
        assert!(
            stdout.lines().any(|line| line == failure.to_string()),
            "{failure}: {stdout}"
        );
    }
    assert!(stdout.contains("older than the manifest"), "{stdout}");
}
