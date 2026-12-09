use tempfile::TempDir;

use super::*;
use crate::app::local_ci::{GateKey, InputsDigest, PassKind, gate_key, passed_tree};
use crate::fakes::{FakeForge, FakeVcs};
use crate::ports::{BaseName, CheckName, SliceName, TreeId};

const BRANCH: &str = "feature/v1-1-2";

fn check(name: &str, state: CheckState) -> Check {
    Check {
        name: CheckName::from(name),
        state,
        finished_at: None,
    }
}

/// A forge whose branch is at the base commit with `checks`, the tree of that commit, and the
/// state folder a pass would be recorded under.
fn scene(checks: Vec<Check>) -> (RecordingForge, TreeId, TempDir) {
    let vcs = FakeVcs::default();
    vcs.open(&SliceName::from("s"), &BaseName::from("main"));
    let head = CommitId::from("fake-base-main");
    let root = PathBuf::from("/repo");
    let tree = vcs.tree_of(&root, &head).expect("tree");
    let forge = FakeForge::default();
    forge.set_branch(BRANCH, head.as_str(), checks);
    let state = TempDir::new().expect("state");
    let recording = RecordingForge::new(Box::new(forge), Box::new(vcs), root, state.path());
    (recording, tree, state)
}

fn read(forge: &RecordingForge) {
    forge
        .branch_checks(&BranchName::from(BRANCH))
        .expect("branch checks");
}

#[test]
fn forge_pass_recorded_when_every_check_is_green() {
    let checks = vec![
        check("build", CheckState::Passed),
        check("lint", CheckState::Passed),
    ];
    let (forge, tree, state) = scene(checks);
    read(&forge);
    assert!(passed_tree(state.path(), PassKind::Forge, &tree));
    let names = ["lint".to_owned(), "build".to_owned()];
    assert!(crate::app::local_ci::passed(
        state.path(),
        &crate::app::local_ci::forge_key(&tree, &names)
    ));
}

#[test]
fn no_forge_pass_while_a_check_is_red() {
    for bad in [CheckState::Failed, CheckState::Pending] {
        let checks = vec![check("build", CheckState::Passed), check("lint", bad)];
        let (forge, tree, state) = scene(checks);
        read(&forge);
        assert!(!passed_tree(state.path(), PassKind::Forge, &tree), "{bad}");
    }
}

#[test]
fn no_forge_pass_when_there_are_no_checks() {
    let (forge, tree, state) = scene(Vec::new());
    read(&forge);
    assert!(!passed_tree(state.path(), PassKind::Forge, &tree));
}

#[test]
fn local_pass_does_not_stand_for_a_forge_check() {
    let (forge, tree, state) = scene(vec![check("build", CheckState::Failed)]);
    let local: GateKey = GateKey {
        kind: PassKind::Gate,
        tree: tree.clone(),
        inputs: InputsDigest::from("gate"),
    };
    crate::app::local_ci::record_pass(state.path(), &local).expect("record");
    read(&forge);
    assert!(passed_tree(state.path(), PassKind::Gate, &tree));
    assert!(!passed_tree(state.path(), PassKind::Forge, &tree));

    // And the reverse: a forge pass is not a gate pass.
    let (forge, tree, state) = scene(vec![check("build", CheckState::Passed)]);
    read(&forge);
    assert!(passed_tree(state.path(), PassKind::Forge, &tree));
    assert!(!passed_tree(state.path(), PassKind::Gate, &tree));
    let _ = gate_key; // the gate's key is its own, never the forge's
}

/// A pull request whose checks, read by the pull request alone as gh reads them, are all green,
/// asked at one head while the pull request is at it, or, when `moved`, at a newer head with
/// another tree: its forge, the asked head's tree and the current head's, the state folder, the
/// pull request and the asked head.
fn pull_scene(moved: bool) -> (RecordingForge, TreeId, TreeId, TempDir, PrNumber, String) {
    let vcs = FakeVcs::default();
    vcs.open(&SliceName::from("s"), &BaseName::from("main"));
    let root = PathBuf::from("/repo");
    let asked = CommitId::from("fake-base-main");
    let now = if moved {
        vcs.changed_commit(&asked).expect("a new head")
    } else {
        asked.clone()
    };
    let (asked_tree, now_tree) = (
        vcs.tree_of(&root, &asked).expect("tree"),
        vcs.tree_of(&root, &now).expect("tree"),
    );
    let forge = FakeForge::default();
    let pr = forge
        .open_pr(&crate::fakes::PrRequest {
            slice: SliceName::from("s"),
            base: BaseName::from("main"),
            title: "a task".to_owned(),
            body: String::new(),
        })
        .expect("opens");
    forge.set_head(pr, Some(now.as_str())).expect("head");
    forge
        .set_checks(pr, vec![check("build", CheckState::Passed)])
        .expect("checks");
    let state = TempDir::new().expect("state");
    let recording = RecordingForge::new(Box::new(forge), Box::new(vcs), root, state.path());
    (
        recording,
        asked_tree,
        now_tree,
        state,
        pr,
        asked.as_str().to_owned(),
    )
}

#[test]
fn checks_of_a_stale_head_record_no_pass() {
    let (forge, asked, now, state, pr, head) = pull_scene(true);
    assert_ne!(asked, now);
    forge.checks_at(pr, Some(&head)).expect("checks");
    assert!(
        !passed_tree(state.path(), PassKind::Forge, &asked),
        "the checks read are the new head's, not the asked one's"
    );
}

#[test]
fn checks_at_the_current_head_record_its_pass() {
    let (forge, asked, _, state, pr, head) = pull_scene(false);
    forge.checks_at(pr, Some(&head)).expect("checks");
    assert!(passed_tree(state.path(), PassKind::Forge, &asked));
}
