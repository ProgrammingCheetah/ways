use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use super::*;
use crate::app::projects::Projects;

/// The team's address, which nothing in zaf's place may hold.
const TEAM: &str = "https://forge.team.invalid/team/project.git";

/// Runs git in `dir` with no user config, failing the test when it fails; its stdout.
fn git(dir: &Path, args: &[&str]) -> String {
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
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A team's checkout with a commit on `main`, its remotes on the team's forge, and an empty zaf
/// home beside it.
struct Scene {
    dir: TempDir,
    checkout: PathBuf,
    home: PathBuf,
}

impl Scene {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let checkout = dir.path().join("project");
        let home = dir.path().join("zaf-home");
        fs::create_dir_all(&checkout).expect("checkout");
        fs::create_dir_all(&home).expect("home");
        git(&checkout, &["init", "--quiet", "--initial-branch=main"]);
        fs::write(checkout.join("README.md"), "one\n").expect("file");
        git(&checkout, &["add", "."]);
        git(&checkout, &["commit", "--quiet", "-m", "first"]);
        git(&checkout, &["remote", "add", "origin", TEAM]);
        git(&checkout, &["remote", "add", "upstream", TEAM]);
        git(&checkout, &["config", "remote.origin.pushurl", TEAM]);
        Self {
            dir,
            checkout,
            home,
        }
    }

    fn isolate(&self) -> Isolated {
        isolate_with_home(&self.checkout, None, Some(&self.home)).expect("zaf's place is made")
    }
}

/// Every file of a repository's own git config, as text.
fn config(git_dir: &Path) -> String {
    fs::read_to_string(git_dir.join("config")).expect("its config")
}

#[test]
fn isolate_makes_a_clone_whose_remotes_never_reach_the_team() {
    let scene = Scene::new();
    let made = scene.isolate();

    let checkout = fs::canonicalize(&scene.checkout).expect("canonical");
    let root = fs::canonicalize(&scene.home)
        .expect("canonical")
        .join("isolated/project");
    assert_eq!(made.root, root, "the root defaults under the zaf home");
    assert_eq!(made.store, root.join("store.git"));
    assert_eq!(made.repo, root.join("repo"));

    assert_eq!(
        git(&made.store, &["rev-parse", "--is-bare-repository"]),
        "true"
    );
    assert_eq!(git(&made.store, &["remote"]), "source");
    assert_eq!(
        git(&made.store, &["config", "--get", "remote.source.url"]),
        checkout.to_string_lossy()
    );
    assert_eq!(git(&made.repo, &["remote"]), "origin");
    assert_eq!(
        git(&made.repo, &["config", "--get", "remote.origin.url"]),
        made.store.to_string_lossy()
    );
    for git_dir in [made.store.clone(), made.repo.join(".git")] {
        let text = config(&git_dir);
        assert!(
            !text.contains("team.invalid") && !text.contains("pushurl"),
            "{} holds the team's address:\n{text}",
            git_dir.display()
        );
    }
    assert_eq!(
        git(&made.repo, &["log", "--format=%s", "main"]),
        "first",
        "the clone holds the checkout's history"
    );

    let manifest = fs::read_to_string(made.repo.join(".zaf.toml")).expect("the manifest");
    let parsed: toml::Table = manifest.parse().expect("the manifest is TOML");
    assert_eq!(parsed["board"]["kind"].as_str(), Some("local"));
    assert_eq!(parsed["forge"]["kind"].as_str(), Some("local"));
    assert_eq!(parsed["vcs"]["kind"].as_str(), Some("git"));
    assert_eq!(parsed["project"]["name"].as_str(), Some("project"));
    assert_eq!(
        parsed["isolated"]["source"].as_str(),
        Some(checkout.to_string_lossy().as_ref())
    );
    assert_eq!(
        parsed["environment"]["instances"]["clean"].as_bool(),
        Some(true)
    );
    assert!(!manifest.contains("team.invalid"));

    let listed = Projects::read(&scene.home);
    assert_eq!(listed.len(), 1, "the project is registered: {listed:?}");
    assert_eq!(listed[0].folder, made.repo);

    assert_eq!(
        config(&checkout.join(".git")).matches(TEAM).count(),
        3,
        "the checkout is only read"
    );
}

#[test]
fn isolate_refuses_what_it_cannot_make_safely() {
    let scene = Scene::new();
    let plain = scene.dir.path().join("plain");
    fs::create_dir_all(&plain).expect("plain");
    let error = isolate_with_home(&plain, None, Some(&scene.home)).expect_err("no checkout");
    assert!(
        matches!(&error, SetupError::Isolate(said) if said.contains("no git checkout")),
        "{error}"
    );

    let inside = scene.checkout.join("zaf");
    let error = isolate_with_home(&scene.checkout, Some(&inside), None).expect_err("inside");
    assert!(
        matches!(&error, SetupError::Isolate(said) if said.contains("inside the checkout")),
        "{error}"
    );
    assert!(!inside.exists(), "nothing is made in the checkout");

    let error = isolate_with_home(&scene.checkout, None, None).expect_err("no home, no root");
    assert!(matches!(error, SetupError::Isolate(_)), "{error}");

    let root = scene.dir.path().join("place");
    isolate_with_home(&scene.checkout, Some(&root), None).expect("made under --root");
    let error = isolate_with_home(&scene.checkout, Some(&root), None).expect_err("again");
    assert!(
        matches!(&error, SetupError::Isolate(said) if said.contains("already there")),
        "{error}"
    );
    assert!(
        Projects::read(&scene.home).is_empty(),
        "with no home nothing is registered"
    );
}

#[test]
fn isolate_copies_the_checkouts_identity() {
    let scene = Scene::new();
    git(&scene.checkout, &["config", "user.name", "Ada Team"]);
    git(
        &scene.checkout,
        &["config", "user.email", "ada@team.invalid"],
    );
    let made = scene.isolate();
    for place in [&made.repo, &made.store] {
        assert_eq!(
            git(place, &["config", "--local", "--get", "user.name"]),
            "Ada Team"
        );
        assert_eq!(
            git(place, &["config", "--local", "--get", "user.email"]),
            "ada@team.invalid"
        );
    }
}

#[test]
fn isolate_copies_untracked_claude_md_and_excludes_it() {
    let scene = Scene::new();
    fs::write(scene.checkout.join("CLAUDE.md"), "the team's\n").expect("CLAUDE.md");
    git(&scene.checkout, &["add", "CLAUDE.md"]);
    git(
        &scene.checkout,
        &["commit", "--quiet", "-m", "instructions"],
    );
    fs::write(scene.checkout.join("CLAUDE.local.md"), "mine\n").expect("CLAUDE.local.md");

    let made = scene.isolate();
    assert_eq!(made.copied, [RepoPath::from("CLAUDE.local.md")]);
    assert_eq!(
        fs::read_to_string(made.repo.join("CLAUDE.local.md")).expect("the copy"),
        "mine\n"
    );
    assert_eq!(
        fs::read_to_string(made.repo.join("CLAUDE.md")).expect("the clone's own"),
        "the team's\n",
        "a tracked one comes with the clone"
    );
    let exclude = fs::read_to_string(made.repo.join(".git/info/exclude")).expect("exclude");
    let lines: Vec<&str> = exclude.lines().collect();
    for name in ["/.zaf.toml", "/.zaf/", "/CLAUDE.local.md"] {
        assert!(lines.contains(&name), "{name} is excluded:\n{exclude}");
    }
    assert!(
        !lines.contains(&"/CLAUDE.md"),
        "a tracked one is not:\n{exclude}"
    );
    assert_eq!(
        git(&made.repo, &["status", "--porcelain"]),
        "",
        "nothing zaf put in the clone is there to commit"
    );
    assert_eq!(
        copied_instructions(&made.repo),
        [made.repo.join("CLAUDE.local.md")]
    );

    // Each start copies again: an edit in the checkout reaches the clone, and the exclude is
    // not written twice.
    fs::write(scene.checkout.join("CLAUDE.local.md"), "edited\n").expect("edit");
    let again = copy_instructions(&scene.checkout, &made.repo).expect("copied again");
    assert_eq!(again, [RepoPath::from("CLAUDE.local.md")]);
    assert_eq!(
        fs::read_to_string(made.repo.join("CLAUDE.local.md")).expect("the copy"),
        "edited\n"
    );
    let after = fs::read_to_string(made.repo.join(".git/info/exclude")).expect("exclude");
    assert_eq!(after, exclude);
}

#[test]
fn isolate_copies_both_instruction_files_when_neither_is_tracked() {
    let scene = Scene::new();
    fs::write(scene.checkout.join("CLAUDE.md"), "untracked\n").expect("CLAUDE.md");
    fs::write(scene.checkout.join("CLAUDE.local.md"), "mine\n").expect("CLAUDE.local.md");
    let made = scene.isolate();
    assert_eq!(
        made.copied,
        [
            RepoPath::from("CLAUDE.md"),
            RepoPath::from("CLAUDE.local.md")
        ]
    );
    assert_eq!(git(&made.repo, &["status", "--porcelain"]), "");
}

#[test]
fn isolate_clones_a_jj_checkout_with_jj() {
    if Command::new("jj").arg("--version").output().is_err() {
        return;
    }
    let scene = Scene::new();
    let jj = Command::new("jj")
        .current_dir(&scene.checkout)
        .args(["git", "init", "--colocate", "--quiet"])
        .output()
        .expect("jj runs");
    assert!(
        jj.status.success(),
        "{}",
        String::from_utf8_lossy(&jj.stderr)
    );
    git(&scene.checkout, &["config", "user.name", "Ada Team"]);

    let made = scene.isolate();
    assert!(made.repo.join(".jj").is_dir(), "the clone is jj's");
    assert_eq!(git(&made.repo, &["remote"]), "origin");
    assert!(!config(&made.repo.join(".git")).contains("team.invalid"));
    let manifest = fs::read_to_string(made.repo.join(".zaf.toml")).expect("the manifest");
    assert!(manifest.contains("kind = \"jj\""), "{manifest}");
}

#[test]
fn isolate_names_main_the_stores_default_branch_whatever_the_checkout_has_out() {
    let scene = Scene::new();
    // The Engineer is at work on a feature branch when zaf's place is made.
    git(&scene.checkout, &["switch", "--quiet", "-c", "feature/wip"]);
    fs::write(scene.checkout.join("wip.txt"), "wip\n").expect("file");
    git(&scene.checkout, &["add", "."]);
    git(&scene.checkout, &["commit", "--quiet", "-m", "wip"]);

    let made = scene.isolate();

    // The store's default branch is the one `store-sync` lands the default base in, never the
    // branch the checkout had out, so the local forge answers the base (D3).
    assert_eq!(
        git(&made.store, &["symbolic-ref", "--short", "HEAD"]),
        DEFAULT_BASE_BRANCH
    );
    let records = scene.dir.path().join("records");
    let forge = crate::adapters::local_forge::LocalForge::open(&made.store, &records)
        .expect("the local forge opens");
    assert_eq!(
        crate::ports::Forge::default_branch(&forge),
        Ok(crate::ports::BranchName::from("main"))
    );
}
