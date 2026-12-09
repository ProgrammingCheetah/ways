//! The pack's `pretty` and `fast` actions, run as files with a stand-in `zaf` first on PATH: each is
//! a model action that ends `exit`, starts its instance on `zaf brief --phase <phase>` in the slice
//! workspace, and posts the review the instance left there with `zaf board review --phase
//! <phase>`. The review lies in the workspace's `.zaf/`, where the role may write and nothing is
//! committed, never in the phase run folder, which every profile denies (0.6.3 D62, D64). Outside
//! the ways repository, where the pack is not beside the crate, nothing runs.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

mod common;
use common::outcome;

/// A stand-in `zaf`: records each call's arguments one per line; `brief` prints a pack path then a
/// size; `launch` plays the instance, writing `FAKE_REVIEW` (when set) to the file its prompt names
/// after `Write your review to: `; `board` keeps what it reads on stdin as `posted`.
const FAKE_ZAF: &str = r##"#!/bin/sh
printf '%s\n' "$*" >> "$FAKE_DIR/zaf.calls"
case $1 in
    brief)
        echo "/packs/brief-$2.md"
        echo "10 lines"
        ;;
    launch)
        if [ -n "$FAKE_REVIEW" ]; then
            review=${6##*Write your review to: }
            mkdir -p "$(dirname "$review")"
            printf '%s\n' "$FAKE_REVIEW" > "$review"
        fi
        ;;
    board)
        cat > "$FAKE_DIR/posted"
        ;;
esac
exit 0
"##;

/// A review in the format Pretty and Fast write.
const REVIEW: &str = "- [fast] src/lib.rs:3: one pass: wall time, 9 ms → 4 ms — fixed";

/// The slice the runs are on.
const SLICE: &str = "feature/slice";

fn pack() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../plugins/teams/actions")
}

/// A project to run an action in: the fakes, the state folder, the slice workspace (an open jj
/// one) and the phase run folder under `phases/`.
struct Scene {
    temp: tempfile::TempDir,
}

impl Scene {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temp dir");
        let scene = Self { temp };
        fs::create_dir_all(scene.fakes()).expect("fakes");
        fs::create_dir_all(scene.workspace().join(".jj")).expect("workspace");
        fs::create_dir_all(scene.run()).expect("run folder");
        let fake = scene.fakes().join("zaf");
        fs::write(&fake, FAKE_ZAF).expect("fake");
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).expect("mode");
        scene
    }

    fn fakes(&self) -> PathBuf {
        self.temp.path().join("fakes")
    }

    fn state(&self) -> PathBuf {
        self.temp.path().join(".zaf")
    }

    fn workspaces(&self) -> PathBuf {
        self.state().join("workspaces")
    }

    fn workspace(&self) -> PathBuf {
        self.workspaces().join(SLICE)
    }

    fn run(&self) -> PathBuf {
        self.state().join("phases/pretty-1-task-7")
    }

    /// Runs `action` on `#7`, the instance leaving `review` (none when `None`).
    fn act(&self, action: &Path, review: Option<&str>) -> Output {
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let path = std::env::join_paths(
            std::iter::once(self.fakes()).chain(std::env::split_paths(&inherited)),
        )
        .expect("search path");
        let mut command = Command::new(action);
        command
            .arg("#7")
            .current_dir(self.fakes())
            .env("PATH", path)
            .env("FAKE_DIR", self.fakes())
            .env("ZAF_ROOT", self.temp.path())
            .env("ZAF_STATE", self.state())
            .env("ZAF_WORKSPACES", self.workspaces())
            .env("ZAF_SLICE", SLICE)
            .env("ZAF_RUN", self.run())
            .env_remove("ZAF_VCS")
            .env_remove("FAKE_REVIEW");
        if let Some(review) = review {
            command.env("FAKE_REVIEW", review);
        }
        command.output().expect("run the action")
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.fakes().join("zaf.calls"))
            .expect("zaf ran")
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

/// `action`'s headers name a model action of a task that ends on its exit.
fn assert_headers(action: &Path) {
    let text = fs::read_to_string(action).expect("the action");
    for header in [
        "# zaf kind: model",
        "# zaf ends: exit",
        "# zaf target: task",
    ] {
        assert!(text.lines().any(|line| line == header), "{header}");
    }
}

/// Runs `phase`'s action with an instance that leaves a review, and checks it was asked to write
/// it in the workspace, and that the action moved it to the run folder and posted it from there.
fn posts_the_review_left_in_the_workspace(phase: &str) {
    let action = pack().join(phase);
    if !action.is_file() {
        return;
    }
    assert_headers(&action);
    let scene = Scene::new();
    let (code, stdout, stderr) = outcome(&scene.act(&action, Some(REVIEW)));
    assert_eq!(code, 0, "{stdout}{stderr}");

    let calls = scene.calls();
    assert_eq!(calls[0], format!("brief 7 --phase {phase}"), "{calls:?}");
    let workspace = scene.workspace().display().to_string();
    assert!(
        calls[1].starts_with(&format!("launch {phase} --dir {workspace} --prompt ")),
        "{calls:?}"
    );
    assert!(calls[1].contains("/packs/brief-7.md"), "{calls:?}");
    // The prompt names a file in the workspace's `.zaf/`, never one under `phases/`.
    let review = scene.workspace().join(".zaf/review.md");
    assert!(
        calls[1].ends_with(&format!("Write your review to: {}", review.display())),
        "{calls:?}"
    );
    assert!(
        !calls[1].contains(&scene.state().join("phases").display().to_string()),
        "the instance may not write under phases/: {calls:?}"
    );
    assert_eq!(
        calls[2],
        format!("board review 7 --phase {phase}"),
        "{calls:?}"
    );
    assert_eq!(calls.len(), 3, "{calls:?}");

    // Posted as written, kept in the run folder, and gone from the workspace.
    let posted = fs::read_to_string(scene.fakes().join("posted")).expect("posted");
    assert_eq!(posted.trim_end(), REVIEW);
    let kept = fs::read_to_string(scene.run().join("review.md")).expect("kept");
    assert_eq!(kept.trim_end(), REVIEW);
    assert!(!review.exists(), "the review left the workspace");
}

/// Runs `phase`'s action whose instance leaves no review, an old one lying in the workspace: the
/// old one is removed before the launch, the run is refused and nothing is posted.
fn refuses_a_run_that_left_no_review(phase: &str) {
    let action = pack().join(phase);
    if !action.is_file() {
        return;
    }
    let scene = Scene::new();
    let old = scene.workspace().join(".zaf/review.md");
    fs::create_dir_all(old.parent().expect("folder")).expect("folder");
    fs::write(&old, "- [old] a:1: b — fixed\n").expect("an old review");
    let (code, stdout, stderr) = outcome(&scene.act(&action, None));
    assert_eq!(code, 1, "{stdout}{stderr}");
    assert!(stderr.contains("left no review"), "{stderr}");
    assert!(
        !scene.calls().iter().any(|call| call.starts_with("board")),
        "nothing is posted"
    );
    assert!(!scene.fakes().join("posted").exists());
}

/// Runs `phase`'s action with no `ZAF_RUN`: refused, nothing called.
fn refuses_without_a_run_folder(phase: &str) {
    let action = pack().join(phase);
    if !action.is_file() {
        return;
    }
    let scene = Scene::new();
    let output = Command::new(&action)
        .arg("7")
        .env("ZAF_ROOT", scene.temp.path())
        .env("ZAF_STATE", scene.state())
        .env("ZAF_WORKSPACES", scene.workspaces())
        .env("ZAF_SLICE", SLICE)
        .env_remove("ZAF_RUN")
        .output()
        .expect("run the action");
    let (code, _, stderr) = outcome(&output);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("ZAF_RUN"), "{stderr}");
}

#[test]
fn pretty_action_runs_pretty_and_posts_its_review() {
    posts_the_review_left_in_the_workspace("pretty");
}

#[test]
fn pretty_action_refuses_a_run_that_left_no_review() {
    refuses_a_run_that_left_no_review("pretty");
}

#[test]
fn pretty_action_needs_its_run_folder() {
    refuses_without_a_run_folder("pretty");
}

#[test]
fn fast_action_runs_fast_and_posts_its_review() {
    posts_the_review_left_in_the_workspace("fast");
}

#[test]
fn fast_action_refuses_a_run_that_left_no_review() {
    refuses_a_run_that_left_no_review("fast");
}

/// The review file the actions name, `.zaf/review.md`, is ignored by the allow-list `zaf setup`
/// writes into `.zaf/.gitignore`, so jj never snapshots it and git never stages it.
#[test]
fn the_review_in_the_workspace_is_never_committed() {
    let temp = tempfile::tempdir().expect("temp dir");
    let ignore = zaf::app::setup::IGNORE_LINES.join("\n");
    fs::create_dir_all(temp.path().join(".zaf")).expect(".zaf");
    fs::write(temp.path().join(".zaf/.gitignore"), format!("{ignore}\n")).expect("ignore");
    let git = |args: &[&str]| {
        Command::new("git")
            .current_dir(temp.path())
            .args(args)
            .output()
            .expect("git runs")
    };
    assert!(git(&["init", "-q"]).status.success());
    let ignored = git(&["check-ignore", "-q", ".zaf/review.md"]);
    assert_eq!(ignored.status.code(), Some(0), "{ignored:?}");
}
