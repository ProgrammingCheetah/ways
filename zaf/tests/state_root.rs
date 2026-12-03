//! `[state] root` moves zaf's state out of the project (0.6.1 D8): with it set, a phase run, an
//! action's log, a gate run, the profiles and a slice record are all written under that root, and
//! no state under the project's `.zaf`, which keeps only its committed `.gitignore`, `actions` and
//! `roles`. The workspaces keep following `[workspaces] path`, which unset stays `.zaf/workspaces`
//! under the project. The built binary on a temp project, the fake `gh` standing in for the board
//! and the forge, and every action in the machine's tier, so the project has no `.zaf` of its own
//! to begin with.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{Project, outcome};
use zaf::app::actions::PHASES_DIR;
use zaf::composition::Composition;

const HEAD: &str = "[project]\nname = \"example\"\n\n\
    [board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n\
    [forge]\nkind = \"github\"\nrepo = \"example/tracker\"\n\n\
    [gate]\nfull = \"true\"\nlight = \"true\"\n\n\
    [phases]\nTask = [\"implement\", \"review\"]\n\n";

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

/// A project whose state root is `state`, outside it, with task 4 of epic 1 at its first phase.
fn project(state: &Path) -> Project {
    let mut project = Project::new(&format!("{HEAD}[state]\nroot = \"{}\"\n", state.display()));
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
    project.on("issue view 4 *", &ticket.to_string());
    project.on(
        "issue list --label task --state open *",
        &format!("[{ticket}]"),
    );
    project.on("issue list --label epic *", "[]");
    project.on("issue list --label task --state all *", "[]");
    project.on("issue list --label claimed *", "[]");
    project.on("issue list --label question *", "[]");
    project.on("*", "[]");
    let config = project.temp.path().join("claude-config");
    fs::create_dir_all(&config).expect("config");
    project.env("CLAUDE_CONFIG_DIR", config.to_str().expect("utf-8"));
    project.env("ZAF_VERSION", "v1");
    project
}

/// Writes the machine tier's action `name`: `metadata` under its description, then `body`.
fn action(project: &Project, name: &str, metadata: &str, body: &str) {
    let dir = project.home.join("actions");
    fs::create_dir_all(&dir).expect("actions");
    let file = dir.join(name);
    fs::write(
        &file,
        format!("#!/bin/sh\n# zaf description: {name}\n# zaf 1: failed\n{metadata}{body}"),
    )
    .expect("action");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("mode");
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

/// The entries of `dir`, none when it is not there.
fn entries(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .map(|entries| entries.map(|entry| entry.expect("entry").path()).collect())
        .unwrap_or_default()
}

#[test]
fn state_root_moves_runs_logs_phases_profiles_and_slice_records() {
    let outside = tempfile::tempdir().expect("temp dir");
    let state = outside.path().join("state");
    let project = project(&state);
    let workspace = outside.path().join("workspace-4");
    for name in ["slice-pr", "slice-merge", "slice-drop"] {
        action(&project, name, "", "true\n");
    }
    action(
        &project,
        "slice-open",
        "",
        &format!(
            "mkdir -p '{dir}'\necho '{dir}'\n",
            dir = workspace.display()
        ),
    );
    action(
        &project,
        "implement",
        "# zaf kind: model\n# zaf ends: exit\n",
        "true\n",
    );
    action(
        &project,
        "review",
        "# zaf kind: wait\n# zaf ends: review-posted\n",
        "true\n",
    );

    // A profile.
    let (code, stdout, stderr) = outcome(&project.zaf(&["profile", "init"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(
        state.join("profiles/lean").is_dir(),
        "{:?}",
        entries(&state)
    );

    // A slice record, kept from the action's hand-back, and the action's log.
    let (code, stdout, stderr) = outcome(&project.zaf(&["do", "slice-open", "4"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert_eq!(
        fs::read_to_string(state.join("slices/4")).expect("the slice record"),
        workspace.display().to_string()
    );
    assert!(
        entries(&state.join("logs"))
            .iter()
            .any(|log| log.to_string_lossy().contains("slice-open")),
        "{:?}",
        entries(&state.join("logs"))
    );

    // A gate run, in the slice's workspace, kept with the project's runs, beside the check's
    // record.
    let (code, stdout, stderr) = outcome(&project.zaf(&["check", "4"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(state.join("runs/check-task-4.json").is_file());
    assert!(
        entries(&state.join("runs"))
            .iter()
            .any(|run| run.to_string_lossy().contains("light-")),
        "{:?}\n{stdout}{stderr}",
        entries(&state.join("runs"))
    );

    // A phase record, which the launcher ends with the action's exit.
    let (code, stdout, stderr) = outcome(&project.zaf(&["spawn", "phase", "4", "implement"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    let runs = entries(&state.join(PHASES_DIR));
    assert_eq!(runs.len(), 1, "{runs:?}");
    await_file(&runs[0].join("exit"));

    // The project's own `.zaf` keeps only what is committed there, which the first run makes;
    // no state.
    let committed = [".gitignore", "actions", "roles"];
    let written: Vec<PathBuf> = entries(&project.root.join(".zaf"))
        .into_iter()
        .filter(|entry| {
            !committed
                .iter()
                .any(|name| entry.file_name().is_some_and(|file| file == *name))
        })
        .collect();
    assert!(
        written.is_empty(),
        "written under the project's .zaf: {written:?}"
    );
    for committed in ["actions", "roles"] {
        let held = entries(&project.root.join(".zaf").join(committed));
        assert!(held.is_empty(), "written under .zaf/{committed}: {held:?}");
    }
    assert!(
        !workspace.join(".zaf").exists(),
        "written under the workspace's .zaf: {:?}",
        entries(&workspace.join(".zaf"))
    );
}

#[test]
fn workspaces_follow_workspaces_path_not_state_root() {
    let outside = tempfile::tempdir().expect("temp dir");
    let state = outside.path().join("state");
    let project = project(&state);
    action(
        &project,
        "places",
        "",
        "echo \"$ZAF_STATE\"\necho \"$ZAF_WORKSPACES\"\n",
    );

    let composition =
        Composition::load_with_home(&project.root, Some(&project.home)).expect("the project loads");
    let workspaces = project.root.join(".zaf/workspaces");
    assert_eq!(composition.state_dir(), state);
    assert_eq!(composition.workspaces_dir(), workspaces);
    assert_eq!(composition.action_places().workspaces, workspaces);

    // An action is told the same: the state moved, the workspaces where they are today.
    let (code, stdout, stderr) = outcome(&project.zaf(&["do", "places"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    let log = entries(&state.join("logs"))
        .into_iter()
        .find(|log| log.to_string_lossy().contains("places"))
        .expect("the action's log, under the state root");
    let said = fs::read_to_string(log).expect("the log");
    let lines: Vec<&str> = said.lines().filter(|line| !line.is_empty()).collect();
    assert!(lines.contains(&state.to_str().expect("utf-8")), "{said}");
    assert!(
        lines.contains(&workspaces.to_str().expect("utf-8")),
        "{said}"
    );
}
