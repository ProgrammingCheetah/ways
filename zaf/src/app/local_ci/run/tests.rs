use std::fs;
use std::path::PathBuf;
use std::process::Command;

use super::*;
use crate::composition::{MANIFEST_FILE, STORE_DIR};
use crate::ports::TreeId;

/// A project whose gate line is `gate`, beside a store holding one commit.
struct Project {
    _dir: tempfile::TempDir,
    composition: Composition,
    checkout: PathBuf,
    output: PathBuf,
    tree: TreeId,
    commit: CommitId,
}

impl Project {
    fn new(gate: &str) -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let root = dir.path().join("repo");
        fs::create_dir_all(&root).expect("the root");
        let manifest = format!(
            "[project]\nname = \"b\"\n[board]\nkind = \"forgejo-issues\"\nurl = \"https://forgejo.test\"\nrepo = \"e/b\"\ntoken_env = \"T\"\n[gate]\nfull = \"{gate}\"\n"
        );
        fs::write(root.join(MANIFEST_FILE), manifest).expect("the manifest");
        let store = dir.path().join(STORE_DIR);
        fs::create_dir_all(&store).expect("the store");
        fs::write(store.join("file"), "x").expect("a file");
        for args in [
            &["init", "-q"][..],
            &["add", "file"],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "one",
            ],
        ] {
            let status = Command::new("git")
                .args(args)
                .current_dir(&store)
                .status()
                .expect("git runs");
            assert!(status.success());
        }
        let parse = |spec: &str| {
            let out = Command::new("git")
                .args(["rev-parse", spec])
                .current_dir(&store)
                .output()
                .expect("git runs");
            String::from_utf8(out.stdout)
                .expect("text")
                .trim()
                .to_owned()
        };
        let tree = TreeId::from(parse("HEAD^{tree}").as_str());
        let commit = CommitId::from(parse("HEAD").as_str());
        Self {
            composition: Composition::load_with_home(&root, None).expect("loads"),
            checkout: dir.path().join("ci0"),
            output: dir.path().join("output"),
            tree,
            commit,
            _dir: dir,
        }
    }

    fn gate(&self) -> Result<CheckState, PortError> {
        gate_at(
            &self.composition,
            "0.0.0",
            &self.checkout,
            &At::Tree(&self.tree),
            &self.output,
        )
    }

    fn output(&self) -> String {
        fs::read_to_string(&self.output).unwrap_or_default()
    }
}

#[test]
fn gate_on_a_passed_tree_answers_at_once() {
    let project = Project::new("exit 1");
    let key = gate_key(&project.composition, "0.0.0", &project.tree).expect("a key");
    record_pass(&project.composition.state_dir(), &key).expect("recorded");
    assert_eq!(project.gate().expect("answers"), CheckState::Passed);
    assert!(!project.checkout.exists(), "no checkout is prepared");
}

#[test]
fn passed_tree_logs_passed_at_tree() {
    let project = Project::new("true");
    assert_eq!(project.gate().expect("runs"), CheckState::Passed);
    assert_eq!(project.output(), "");
    fs::remove_dir_all(&project.checkout).expect("checkout removed");
    assert_eq!(project.gate().expect("answers"), CheckState::Passed);
    assert_eq!(
        project.output(),
        format!("passed at {}\n", project.tree.as_str())
    );
    assert!(!project.checkout.exists(), "no checkout is prepared");
}

#[test]
fn passed_commit_records_its_tree() {
    let project = Project::new("true");
    let verdict = gate_at(
        &project.composition,
        "0.0.0",
        &project.checkout,
        &At::Commit(&project.commit),
        &project.output,
    )
    .expect("runs");
    assert_eq!(verdict, CheckState::Passed);
    let key = gate_key(&project.composition, "0.0.0", &project.tree).expect("a key");
    assert!(
        passed(&project.composition.state_dir(), &key),
        "a CI run's pass is recorded under its commit's tree"
    );
    // So the tree answers at once, with no checkout.
    fs::remove_dir_all(&project.checkout).expect("checkout removed");
    assert_eq!(project.gate().expect("answers"), CheckState::Passed);
    assert!(!project.checkout.exists(), "no checkout is prepared");
}

#[test]
fn failed_commit_records_nothing() {
    let project = Project::new("exit 1");
    let verdict = gate_at(
        &project.composition,
        "0.0.0",
        &project.checkout,
        &At::Commit(&project.commit),
        &project.output,
    )
    .expect("runs");
    assert_eq!(verdict, CheckState::Failed);
    let key = gate_key(&project.composition, "0.0.0", &project.tree).expect("a key");
    assert!(!passed(&project.composition.state_dir(), &key));
}

#[test]
fn failed_tree_runs_again() {
    let project = Project::new("echo x >> ../count; exit 1");
    assert_eq!(project.gate().expect("runs"), CheckState::Failed);
    assert_eq!(project.gate().expect("runs again"), CheckState::Failed);
    let count = fs::read_to_string(project.checkout.with_file_name("count")).expect("count");
    assert_eq!(count.lines().count(), 2);
}
