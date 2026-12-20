//! `zaf brief` through the built binary and the fake `gh`: the `## Actions` section the verb
//! writes, and the instance and zaf home it reads from the environment.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

use common::{Project, outcome, write};
use zaf::domain::DocumentSignature;

const MANIFEST: &str = r#"[project]
name = "example"

[board]
kind = "github-issues"
repo = "example/tracker"
"#;

const ACTION: &str = "#!/bin/sh\n# zaf description: DESCRIPTION\n# zaf 1: failed\ntrue\n";

fn action(description: &str) -> String {
    ACTION.replace("DESCRIPTION", description)
}

fn project() -> Project {
    let mut project = Project::new(MANIFEST);
    project
        .on(
            "issue view 4 *",
            r#"{"number":4,"title":"A task","body":"","labels":[{"name":"task"},{"name":"ready"}],"parent":{"number":1},"state":"OPEN","comments":[]}"#,
        )
        .on("issue list *", "[]");
    write(
        &project.root,
        ".zaf/actions/slice-pr",
        &action("open the task's pull request"),
    );
    write(
        &project.home,
        "actions/notify",
        &action("tell the Engineer a task is done"),
    );
    project
}

/// The pack the run printed the path of.
fn pack(stdout: &str) -> String {
    let path = stdout.lines().next().expect("a path");
    fs::read_to_string(path).expect("pack")
}

/// A project whose `feature/0.6.3` holds signed objectives and `design` as its design, briefed for
/// version 0.6.3: the project, the pack and the `papers/` of the instance's briefs folder, which a
/// build's container mounts (D72).
fn brief_with_design(design: &str) -> (Project, String, PathBuf) {
    let mut project = project();
    let manifest = project.root.join(".zaf.toml");
    let text = fs::read_to_string(&manifest).expect("manifest");
    let release = "[branches]\nintegration = \"feature/{version}\"\n\
                   [release]\nfolder = \"releases/{version}\"\n";
    fs::write(&manifest, format!("{text}\n{release}")).expect("manifest");
    let objectives = DocumentSignature::sign("# Objectives\n", UNIX_EPOCH);
    write(&project.root, "releases/0.6.3/objectives.md", &objectives);
    write(&project.root, "releases/0.6.3/design.md", design);
    git(&project.root, &["init", "-q"]);
    git(&project.root, &["add", "releases"]);
    git(&project.root, &["commit", "-q", "-m", "The papers"]);
    git(&project.root, &["branch", "feature/0.6.3"]);
    // The working copy is not the integration head: what it holds is never staged.
    write(&project.root, "releases/0.6.3/design.md", "# Edited here\n");
    project.env("ZAF_VERSION", "0.6.3");
    let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4"]));
    assert_eq!(code, 0, "{stderr}");
    let text = pack(&stdout);
    let root = fs::canonicalize(&project.root).expect("the root");
    let papers = root.join(".zaf/briefs/local/papers");
    (project, text, papers)
}

fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(root)
        .args(["-c", "user.name=Test", "-c", "user.email=a@example.com"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

#[test]
fn brief_carries_the_signed_release_design() {
    let design = DocumentSignature::sign("# Design\n", UNIX_EPOCH);
    let (project, text, papers) = brief_with_design(&design);
    let staged = fs::read_to_string(papers.join("design.md")).expect("the staged design");
    assert_eq!(staged, design);
    assert!(papers.join("objectives.md").is_file());
    // The pack names the copies, which a containerised instance can read; nothing is staged in
    // `runs/`, which the container never mounts.
    let listed = format!(
        "## Release papers\n\n- `{}`: signed\n- `{}`: signed\n",
        papers.join("objectives.md").display(),
        papers.join("design.md").display()
    );
    assert!(text.contains(&listed), "{text}");
    assert!(!project.root.join(".zaf/runs/local/papers").exists());
}

/// A labelled release keeps its papers in its key's folder while the build takes its number
/// (0.6.6 D3, D25): the number in `ZAF_VERSION` finds the release, and the branch is the number's.
#[test]
fn brief_stages_the_papers_from_the_keys_folder() {
    const KEY: &str = "01a3185c-5000-7bab-abab-abababababab";
    let mut project = project();
    let manifest = project.root.join(".zaf.toml");
    let text = fs::read_to_string(&manifest).expect("manifest");
    let release = "[branches]\nintegration = \"feature/{version}\"\n\
                   [release]\nfolder = \"releases/{version}\"\n";
    fs::write(&manifest, format!("{text}\n{release}")).expect("manifest");
    let folder = format!("releases/{KEY}");
    let objectives = DocumentSignature::sign("# Objectives\n", UNIX_EPOCH);
    let design = DocumentSignature::sign("# Design\n", UNIX_EPOCH);
    write(
        &project.root,
        &format!("{folder}/release.toml"),
        "label = \"Steadier build\"\nnumber = \"0.6.7\"\n",
    );
    write(
        &project.root,
        &format!("{folder}/objectives.md"),
        &objectives,
    );
    write(&project.root, &format!("{folder}/design.md"), &design);
    git(&project.root, &["init", "-q"]);
    git(&project.root, &["add", "releases"]);
    git(&project.root, &["commit", "-q", "-m", "The papers"]);
    git(&project.root, &["branch", "feature/0.6.7"]);
    project.env("ZAF_VERSION", "0.6.7");
    let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4"]));
    assert_eq!(code, 0, "{stderr}");
    let text = pack(&stdout);
    let root = fs::canonicalize(&project.root).expect("the root");
    let papers = root.join(".zaf/briefs/local/papers");
    let staged = fs::read_to_string(papers.join("design.md")).expect("the staged design");
    assert_eq!(staged, design);
    let listed = format!(
        "## Release papers\n\n- `{}`: signed\n- `{}`: signed\n",
        papers.join("objectives.md").display(),
        papers.join("design.md").display()
    );
    assert!(text.contains(&listed), "{text}");
}

#[test]
fn brief_leaves_out_an_unsigned_design() {
    // Signed, then edited: the signature no longer verifies.
    let edited = DocumentSignature::sign("# Design\n", UNIX_EPOCH) + "One more line.\n";
    for design in ["# Design\n", edited.as_str()] {
        let (_project, text, papers) = brief_with_design(design);
        assert!(!papers.join("design.md").exists(), "{design}");
        assert!(papers.join("objectives.md").is_file());
        let listed = "- `releases/0.6.3/design.md`: unsigned, so not copied\n";
        assert!(text.contains(listed), "{text}");
        let objectives = format!("- `{}`: signed\n", papers.join("objectives.md").display());
        assert!(text.contains(&objectives), "{text}");
    }
}

#[test]
fn the_verb_lists_the_project_and_machine_actions() {
    let project = project();
    let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4"]));
    assert_eq!(code, 0, "{stderr}");
    let text = pack(&stdout);
    assert!(
        text.contains(
            "## Actions\n\n\
             - notify (machine): tell the Engineer a task is done\n\
             - slice-pr (project): open the task's pull request\n"
        ),
        "{text}"
    );
}

#[test]
fn the_verb_hides_what_the_instance_may_not_read() {
    let mut project = project();
    write(
        &project.root,
        ".zaf/actions/merge",
        "#!/bin/sh\n# zaf description: merge it\n# zaf mode: 750\n# zaf group: team\n# zaf 1: failed\ntrue\n",
    );
    project.env("ZAF_INSTANCE", "programmer instance 1 on #1");
    let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4"]));
    assert_eq!(code, 0, "{stderr}");
    let text = pack(&stdout);
    assert!(text.contains("- slice-pr (project)"), "{text}");
    assert!(!text.contains("- merge (project)"), "{text}");
}

#[test]
fn a_malformed_instance_fails_the_brief_naming_it() {
    for bad in ["nobody", "  ", ""] {
        let mut project = project();
        project.env("ZAF_INSTANCE", bad);
        let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4"]));
        assert_eq!(code, 1, "{bad:?}: {stdout}{stderr}");
        assert!(stderr.contains("ZAF_INSTANCE"), "{stderr}");
        assert!(stderr.contains(&format!("{bad:?}")), "{stderr}");
        assert_eq!(stdout, "");
    }
}

#[test]
fn without_a_zaf_home_only_the_project_actions_are_listed() {
    let mut project = project();
    // Neither ZAF_HOME nor HOME: the machine has no zaf home.
    project.env("ZAF_HOME", "");
    project.env("HOME", "");
    let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4"]));
    assert_eq!(code, 0, "{stderr}");
    let text = pack(&stdout);
    assert!(
        text.contains("## Actions\n\n- slice-pr (project): open the task's pull request\n\n"),
        "{text}"
    );
    assert!(!text.contains("notify"), "{text}");
}

/// A project whose Task type lists two phases, and whose task 4 is of that type.
fn phased_project() -> Project {
    project_with_phases(r#"["build", "check"]"#)
}

/// A project whose Task type lists `list`, and whose task 4 is of that type.
fn project_with_phases(list: &str) -> Project {
    let manifest = format!("{MANIFEST}\n[phases]\nTask = {list}\n");
    let mut project = Project::new(&manifest);
    project
        .on(
            "issue view 4 *",
            r#"{"number":4,"title":"A task","body":"","labels":[{"name":"task"},{"name":"ready"}],"parent":{"number":1},"state":"OPEN","comments":[],"issueType":{"name":"Task","id":"IT_1"}}"#,
        )
        .on("issue list *", "[]");
    project
}

#[test]
fn brief_refuses_an_unlisted_phase() {
    let project = phased_project();
    for phase in ["review", "nonsense"] {
        let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4", "--phase", phase]));
        assert_eq!(code, 1, "{stdout}{stderr}");
        assert!(
            stderr.contains(&format!("`{phase}` is not a phase of")),
            "{stderr}"
        );
        assert!(stderr.contains("build, check"), "{stderr}");
        assert_eq!(stdout, "");
    }
}

#[test]
fn brief_accepts_an_on_fail_phase() {
    let project = phased_project();
    write(
        &project.root,
        ".zaf/actions/check",
        "#!/bin/sh\n# zaf description: wait on CI\n# zaf 1: failed\n# zaf kind: wait\n# zaf ends: ci-done\n# zaf on-fail: fix\ntrue\n",
    );
    let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4", "--phase", "fix"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(pack(&stdout).contains("## Ticket"));
    // An action no listed phase names as its on-fail is still refused.
    let (code, _, stderr) = outcome(&project.zaf(&["brief", "4", "--phase", "nonsense"]));
    assert_eq!(code, 1, "{stderr}");
}

/// 0.6.3 D64: the `fast` phase's pack carries Fast's brief as `## Fast`, from the brief zaf
/// embeds, and no other phase's pack does.
#[test]
fn brief_for_fast_carries_fasts_brief() {
    let project = project_with_phases(r#"["work", "fast"]"#);
    let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4", "--phase", "fast"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    let text = pack(&stdout);
    let fast = text
        .find("## Fast\n\nYou are the Fast instance")
        .expect(&text);
    let rulings = text.find("## Rulings").expect("rulings");
    assert!(rulings < fast, "after the rulings: {text}");
    for needle in [
        "Pick **one measure** before you change anything",
        "`.zaf/review.md` in the workspace",
        "tagged `[fast]`",
    ] {
        assert!(text.contains(needle), "the pack lacks {needle}: {text}");
    }
    assert!(!text.contains("\n# Fast"), "no second title: {text}");
    assert!(!text.contains("## Pretty"), "{text}");

    let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4", "--phase", "work"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(
        !pack(&stdout).contains("## Fast"),
        "only fast's pack has it"
    );
}

/// D46: the `write` phase's pack carries the leg's brief as `## Leg`, and no other phase's does.
#[test]
fn brief_for_write_carries_the_legs_brief() {
    let project = project_with_phases(r#"["work", "write"]"#);
    let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4", "--phase", "write"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    let text = pack(&stdout);
    assert!(text.contains("## Leg\n\nYou are writing one leg"), "{text}");

    let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4", "--phase", "work"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(
        !pack(&stdout).contains("## Leg"),
        "only write's pack has it"
    );
}

#[test]
fn a_listed_phase_of_a_task_with_no_pr_gets_todays_pack() {
    let project = phased_project();
    let (code, stdout, stderr) = outcome(&project.zaf(&["brief", "4", "--phase", "check"]));
    assert_eq!(code, 0, "{stderr}");
    let text = pack(&stdout);
    for heading in ["## Diff", "## Findings", "## Hand-off"] {
        assert!(!text.contains(heading), "{text}");
    }
    assert!(text.contains("## Ticket"), "{text}");
}
