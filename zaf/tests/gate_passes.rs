//! The contract of the record of passed trees (0.6.3 D76 to D78, interfaces `gate-key` and
//! `gate-passes`): the task that fills `gate_key` and `forge_key` must pass it unchanged.

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;
use zaf::app::local_ci::{
    GateKey, InputsDigest, PassKind, forge_key, gate_key, passed, passed_tree, record_pass,
};
use zaf::composition::Composition;
use zaf::ports::{PortError, TreeId};

fn key(kind: PassKind, tree: &str, inputs: &str) -> GateKey {
    GateKey {
        kind,
        tree: TreeId::from(tree),
        inputs: InputsDigest::from(inputs),
    }
}

fn tree_passed(state: &Path, kind: PassKind, tree: &str) -> bool {
    passed_tree(state, kind, &TreeId::from(tree))
}

fn record_file(state: &Path) -> PathBuf {
    state.join("cache").join("gate-passes.jsonl")
}

/// The signatures are the promise: this fails to compile when one changes. The gate's key takes
/// the build's version from its caller, never from the environment (release review, D76).
#[test]
fn the_signatures_hold() {
    let _: fn(&Composition, &str, &TreeId) -> Result<GateKey, PortError> = gate_key;
    let _: fn(&TreeId, &[String]) -> GateKey = forge_key;
    let _: fn(&Path, &GateKey) -> bool = passed;
    let _: fn(&Path, &GateKey) -> std::io::Result<()> = record_pass;
    let _: fn(&Path, PassKind, &TreeId) -> bool = passed_tree;
}

#[test]
fn nothing_has_passed_where_nothing_is_recorded() {
    let state = TempDir::new().unwrap();
    assert!(!passed(state.path(), &key(PassKind::Gate, "t1", "a")));
    assert!(!tree_passed(state.path(), PassKind::Forge, "t1"));
}

#[test]
fn a_recorded_pass_is_found_by_its_whole_key_only() {
    let state = TempDir::new().unwrap();
    record_pass(state.path(), &key(PassKind::Gate, "t1", "a")).unwrap();
    assert!(passed(state.path(), &key(PassKind::Gate, "t1", "a")));
    assert!(!passed(state.path(), &key(PassKind::Gate, "t1", "b")));
    assert!(!passed(state.path(), &key(PassKind::Gate, "t2", "a")));
}

#[test]
fn a_gate_pass_does_not_stand_for_a_forge_pass_nor_the_reverse() {
    let state = TempDir::new().unwrap();
    record_pass(state.path(), &key(PassKind::Gate, "t1", "a")).unwrap();
    assert!(!passed(state.path(), &key(PassKind::Forge, "t1", "a")));
    assert!(!tree_passed(state.path(), PassKind::Forge, "t1"));
    record_pass(state.path(), &key(PassKind::Forge, "t2", "x")).unwrap();
    assert!(!tree_passed(state.path(), PassKind::Gate, "t2"));
}

#[test]
fn passed_tree_is_true_for_any_pass_of_that_kind_on_the_tree() {
    let state = TempDir::new().unwrap();
    record_pass(state.path(), &key(PassKind::Forge, "t1", "checks-one")).unwrap();
    assert!(tree_passed(state.path(), PassKind::Forge, "t1"));
    assert!(!tree_passed(state.path(), PassKind::Forge, "t2"));
}

#[test]
fn recording_twice_keeps_one_line_and_earlier_passes() {
    let state = TempDir::new().unwrap();
    record_pass(state.path(), &key(PassKind::Gate, "t1", "a")).unwrap();
    record_pass(state.path(), &key(PassKind::Gate, "t1", "a")).unwrap();
    record_pass(state.path(), &key(PassKind::Gate, "t2", "a")).unwrap();
    let text = fs::read_to_string(record_file(state.path())).unwrap();
    assert_eq!(text.lines().count(), 3, "a header and two passes: {text}");
    assert!(text.starts_with("{\"shape\":1}\n"));
    assert!(passed(state.path(), &key(PassKind::Gate, "t1", "a")));
    assert!(passed(state.path(), &key(PassKind::Gate, "t2", "a")));
}

#[test]
fn a_line_whose_hash_fails_drops_the_whole_file() {
    let state = TempDir::new().unwrap();
    record_pass(state.path(), &key(PassKind::Gate, "t1", "a")).unwrap();
    record_pass(state.path(), &key(PassKind::Gate, "t2", "a")).unwrap();
    let file = record_file(state.path());
    let text = fs::read_to_string(&file).unwrap();
    fs::write(&file, text.replacen("\"t2\"", "\"t3\"", 1)).unwrap();
    assert!(!passed(state.path(), &key(PassKind::Gate, "t1", "a")));
    assert!(!passed(state.path(), &key(PassKind::Gate, "t3", "a")));
    assert!(!tree_passed(state.path(), PassKind::Gate, "t1"));
}

#[test]
fn a_file_of_another_shape_or_that_does_not_parse_is_no_pass() {
    let state = TempDir::new().unwrap();
    let file = record_file(state.path());
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "{\"shape\":2}\n").unwrap();
    assert!(!passed(state.path(), &key(PassKind::Gate, "t1", "a")));
    fs::write(&file, "not json\n").unwrap();
    assert!(!passed(state.path(), &key(PassKind::Gate, "t1", "a")));
}

#[test]
fn recording_over_a_file_that_does_not_read_starts_it_again() {
    let state = TempDir::new().unwrap();
    let file = record_file(state.path());
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "garbage\n").unwrap();
    record_pass(state.path(), &key(PassKind::Gate, "t1", "a")).unwrap();
    assert!(passed(state.path(), &key(PassKind::Gate, "t1", "a")));
}
