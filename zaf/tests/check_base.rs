//! `zaf check base [--version <v>]` (0.6.3 D12, #2053): zaf's gate on the head of the version's
//! integration branch.

mod common;

use std::path::Path;
use std::process::Command;

use common::{Project, outcome};

const HEAD: &str = "[project]\nname = \"example\"\n\n\
    [board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n\
    [vcs]\nkind = \"git\"\n\n\
    [branches]\nintegration = \"feature/{version}\"\n\n";

/// A gate that prints thirty numbered lines and the tree's `verdict`, and passes when it is green.
const GATE: &str = "[gate]\nfull = \"seq -f line-%g 30; cat verdict; grep -q green verdict\"\n";

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=zaf test",
            "-c",
            "user.email=test@zaf.invalid",
        ])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {args:?}");
}

fn commit(dir: &Path, verdict: &str) {
    std::fs::write(dir.join("verdict"), verdict).expect("written");
    git(dir, &["add", "verdict"]);
    git(dir, &["commit", "-q", "-m", "one"]);
}

/// A repository whose `feature/1.0.0` holds `integration` while the checked-out branch holds `other`.
fn project(manifest: &str, integration: &str, other: &str) -> Project {
    let project = Project::new(manifest);
    let root = &project.root;
    git(root, &["init", "-q"]);
    commit(root, integration);
    git(root, &["branch", "feature/1.0.0"]);
    commit(root, other);
    project
}

fn check(project: &Project) -> (i32, String, String) {
    outcome(&project.zaf(&["check", "base", "--version", "1.0.0"]))
}

#[test]
fn check_base_passes_a_green_integration_head() {
    let project = project(&format!("{HEAD}{GATE}"), "green\n", "red\n");
    let (code, stdout, stderr) = check(&project);
    assert_eq!((code, stdout.trim()), (0, "base passes"), "{stderr}");
}

#[test]
fn check_base_fails_a_red_integration_head_with_its_last_lines() {
    let project = project(&format!("{HEAD}{GATE}"), "red\n", "green\n");
    let (code, stdout, stderr) = check(&project);
    assert_eq!(code, 1, "{stderr}");
    assert!(stdout.starts_with("base fails\n"), "{stdout}");
    assert!(stdout.contains("line-30\nred\n"), "{stdout}");
    assert!(!stdout.contains("line-1\n"), "{stdout}");
}

#[test]
fn check_base_passes_with_no_gate() {
    let project = project(HEAD, "red\n", "other\n");
    let (code, stdout, stderr) = check(&project);
    assert_eq!((code, stdout.trim()), (0, "base passes"), "{stderr}");
}

#[test]
fn check_base_reads_the_remote_head_over_a_lagging_local_branch() {
    let project = project(&format!("{HEAD}{GATE}"), "green\n", "red\n");
    let remote = tempfile::tempdir().expect("a folder");
    git(remote.path(), &["init", "-q", "--bare"]);
    let url = remote.path().display().to_string();
    git(&project.root, &["remote", "add", "origin", &url]);
    // The remote's integration branch is the red commit; the local one stays green.
    let refspec = "HEAD:refs/heads/feature/1.0.0";
    git(&project.root, &["push", "-q", "origin", refspec]);
    let (code, stdout, stderr) = check(&project);
    assert_eq!(code, 1, "{stdout}{stderr}");
}

#[test]
fn check_base_takes_any_of_a_releases_names_and_checks_its_numbers_branch() {
    const ID: &str = "019b3f2a-7c10-7abc-8def-0123456789ab";
    let project = project(&format!("{HEAD}{GATE}"), "green\n", "red\n");
    let folder = project.root.join(".teams/releases").join(ID);
    std::fs::create_dir_all(&folder).expect("the release folder");
    std::fs::write(
        folder.join("release.toml"),
        "label = \"Steadier build\"\nnumber = \"1.0.0\"\n",
    )
    .expect("release.toml");

    for name in [ID, "steadier build", "1.0.0"] {
        let (code, stdout, stderr) = outcome(&project.zaf(&["check", "base", "--version", name]));
        assert_eq!(
            (code, stdout.trim()),
            (0, "base passes"),
            "{name}: {stderr}"
        );
    }
    let (code, _, stderr) = outcome(&project.zaf(&["check", "base", "--version", "Nothing"]));
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("no release is called Nothing"), "{stderr}");
}
