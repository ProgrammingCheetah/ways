//! The plan graph's Python reference over its own fixtures (#1432, as ruled in #1472 and #1637).
//! `optimize.py` is the oracle that writes the fixtures' expected results; this runs its fixture
//! tests (`test_reference.Fixtures`) over `.teams/releases/0.6.0/plan-graph/fixtures/`, so a change
//! to the reference that a fixture does not agree with fails here. The Rust optimiser's own test,
//! `plan_graph_fixtures_all_hold`, reads its copy in `tests/data/plan-graph/` instead.

use std::path::Path;
use std::process::Command;

#[test]
fn plan_graph_reference_fixtures_all_hold() {
    run_reference("test_reference.Fixtures");
}

/// 0.6.5 D10 to D14: the reference gives the same graphs as the optimiser on the behaviour wait
/// fixtures (31, 32), read from the crate's copy in `tests/data/plan-graph/`.
#[test]
fn reference_agrees_on_the_behaviour_wait_fixtures() {
    run_reference("test_reference.BehaviourWaitFixtures");
}

fn run_reference(suite: &str) {
    let reference =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../.teams/releases/0.6.0/plan-graph/reference");
    let out = Command::new("python3")
        .args(["-B", "-m", "unittest", suite])
        .current_dir(&reference)
        .output()
        .unwrap_or_else(|e| panic!("python3 runs the reference's tests: {e}"));
    let report = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "the reference's fixture tests failed:\n{report}"
    );
    assert!(
        report.contains("Ran "),
        "the reference's fixture tests ran nothing:\n{report}"
    );
}
