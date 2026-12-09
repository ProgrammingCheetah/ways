use std::collections::BTreeSet;
use std::path::Path;

use super::optimise;
use crate::domain::plan::{
    Area, Behaviour, MovedWait, Name, Node, NodeId, NodeKind, Options, PlanInput, Size, WaitMove,
    Weight,
};

/// The waits the optimiser moved or dropped on a fixture's plan, with its options.
fn moved_of(file: &str) -> Vec<MovedWait> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../.teams/releases/0.6.0/plan-graph/fixtures")
        .join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let value: serde_json::Value = serde_json::from_str(&text).expect("a fixture is JSON");
    let plan: PlanInput = serde_json::from_value(value["plan"].clone()).expect("a fixture plan");
    let options: Options =
        serde_json::from_value(value["options"].clone()).expect("fixture options");
    optimise(&plan, options)
        .expect("the fixture's plan is optimised")
        .moved
}

fn wait(node: &str, name: &str, why: WaitMove) -> MovedWait {
    MovedWait {
        node: node.to_owned(),
        name: name.to_owned(),
        why,
    }
}

#[test]
fn optimiser_records_each_moved_wait() {
    // Lifted: B's wait on a.api and C's on b.api now come from the interfaces. B's on I:a.api is
    // then implied, since I:b.api keeps B's need of a.api and waits on I:a.api (D18).
    assert_eq!(
        moved_of("01-chain-becomes-wide.json"),
        [
            wait("B", "a.api", WaitMove::Lifted),
            wait("B", "a.api", WaitMove::Implied),
            wait("C", "b.api", WaitMove::Lifted),
        ]
    );
    // Implied: C's wait on A is implied by A, then B, then C.
    assert_eq!(
        moved_of("11-thin-drops-an-implied-wait.json"),
        [wait("C", "a", WaitMove::Implied)]
    );
    // Existing: A's need on cli is met by the code and makes no wait.
    assert_eq!(
        moved_of("06-existing-need-makes-no-edge.json"),
        [wait("A", "cli", WaitMove::Existing)]
    );
}

#[test]
fn a_moved_wait_names_the_node_a_merge_made() {
    // A and B both need cli, which the code meets, and merge into A+B: one record, of A+B.
    let node = |id: &str| Node {
        id: NodeId::from(id),
        kind: NodeKind::Body,
        filed: None,
        turns: Vec::new(),
        blocked_by: Vec::new(),
        epic: None,
        behaviours: vec![Behaviour {
            text: format!("{id} builds"),
            size: Size::Weight(Weight(1)),
            writes: BTreeSet::from([Area::from("app/update")]),
            provides: BTreeSet::new(),
            needs: BTreeSet::from([Name::from("cli")]),
            behaviour_needs: BTreeSet::new(),
            implements: BTreeSet::new(),
        }],
    };
    let mut plan = PlanInput::of(vec![node("A"), node("B")]);
    plan.existing = Some(BTreeSet::from([Name::from("cli")]));
    let optimised = optimise(&plan, Options::default()).expect("optimised");
    assert_eq!(optimised.nodes.len(), 1);
    assert_eq!(optimised.moved, [wait("A+B", "cli", WaitMove::Existing)]);
}
