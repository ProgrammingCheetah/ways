use std::time::UNIX_EPOCH;

use super::*;

const BODY: &str = "Goal: one ticket shape over every backend.\n";

fn task(n: u64, state: TicketState, standing: Standing) -> EpicTask {
    EpicTask {
        number: TicketId::from(n),
        title: format!("task {n}").into(),
        body: "".into(),
        url: "".into(),
        state: Some(state),
        standing,
        group: None,
        kind: None,
        closed_at: None,
    }
}

fn epic() -> Epic {
    Epic {
        id: TicketId::from(1),
        title: "tickets".into(),
        body: BODY.into(),
        tasks: Vec::new(),
        signature: None,
        planned_at: None,
        plan_again: None,
        records: Vec::new(),
        challengers: Vec::new(),
    }
}

fn signed(epic: Epic) -> Epic {
    Epic {
        signature: Some(Signature::of(&epic.body, UNIX_EPOCH)),
        ..epic
    }
}

#[test]
fn a_body_hash_is_sha256_in_hex() {
    let hash = BodyHash::of(&"".into());
    assert_eq!(
        hash.as_str(),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn line_endings_and_trailing_space_do_not_move_the_hash() {
    let plain = BodyHash::of(&"Goal: g\nSize: s".into());
    assert_eq!(BodyHash::of(&"Goal: g\r\nSize: s\r\n\n  ".into()), plain);
    assert_ne!(BodyHash::of(&"Goal: g\nSize: m".into()), plain);
}

#[test]
fn a_hash_reads_back_from_its_hex_only() {
    let hash = BodyHash::of(&BODY.into());
    assert_eq!(hash.as_str().parse::<BodyHash>(), Ok(hash.clone()));
    assert_eq!(hash.as_str().to_uppercase().parse::<BodyHash>(), Ok(hash));
    assert!("abc".parse::<BodyHash>().is_err());
    assert!("z".repeat(64).parse::<BodyHash>().is_err());
}

#[test]
fn an_epic_walks_its_stages_in_order() {
    let mut epic = epic();
    assert_eq!(epic.stage(), EpicStage::Unsigned);
    epic = signed(epic);
    assert_eq!(epic.stage(), EpicStage::Signed);
    epic.tasks = vec![
        task(2, TicketState::Ready, Standing::Open),
        task(3, TicketState::Blocked, Standing::Open),
    ];
    assert_eq!(epic.stage(), EpicStage::Planned);
    epic.challengers = vec![None];
    assert_eq!(epic.stage(), EpicStage::Challenged);
    epic.tasks = vec![
        task(2, TicketState::Done, Standing::Done),
        task(3, TicketState::Ready, Standing::ClosedNotPlanned),
    ];
    assert_eq!(epic.stage(), EpicStage::Done);
    assert_eq!(epic.tally(), (1, 1), "a dropped task counts for nothing");
}

fn challenged_with(tasks: Vec<EpicTask>) -> Epic {
    Epic {
        tasks,
        challengers: vec![None],
        ..signed(epic())
    }
}

#[test]
fn epic_all_done_is_done() {
    let epic = challenged_with(vec![
        task(2, TicketState::Done, Standing::Done),
        task(3, TicketState::Done, Standing::Done),
    ]);
    assert_eq!(epic.stage(), EpicStage::Done);
    assert!(epic.finished_done());
}

#[test]
fn epic_one_done_rest_dropped_is_done() {
    let epic = challenged_with(vec![
        task(2, TicketState::Done, Standing::Done),
        task(3, TicketState::Ready, Standing::ClosedNotPlanned),
    ]);
    assert_eq!(epic.stage(), EpicStage::Done);
    assert!(epic.finished_done());
}

#[test]
fn epic_all_dropped_is_not_done() {
    let epic = challenged_with(vec![
        task(2, TicketState::Ready, Standing::ClosedNotPlanned),
        task(3, TicketState::Ready, Standing::ClosedNotPlanned),
    ]);
    assert_eq!(epic.stage(), EpicStage::Challenged);
    assert!(!epic.finished_done());
}

#[test]
fn epic_one_open_is_not_done() {
    let epic = challenged_with(vec![
        task(2, TicketState::Done, Standing::Done),
        task(3, TicketState::Ready, Standing::Open),
    ]);
    assert_eq!(epic.stage(), EpicStage::Challenged);
    assert!(!epic.finished_done());
}

#[test]
fn an_edit_voids_the_signature() {
    let mut epic = signed(epic());
    assert!(epic.signed());
    epic.body = format!("{BODY}Also: Projects.").into();
    assert!(!epic.signed());
    assert!(epic.signature_void());
    assert_eq!(epic.stage(), EpicStage::Unsigned);
}

#[test]
fn release_line_with_escape_is_cleaned_or_refused() {
    assert_eq!(release_of("Release: 0.6.\x1b[2J0\n\nGoal."), None);
    assert_eq!(release_of("Release: 0.6.0\u{9b}\n"), None);
    assert_eq!(release_of("Release: 0.6.0\x07"), None);
    assert_eq!(release_of("Release: 0.6.0\r\nGoal."), Some("0.6.0"));
}

#[test]
fn epic_of_a_version_reads_the_first_line_only() {
    let of = |body: &str| Epic {
        body: body.into(),
        ..epic()
    };
    let first = of("Release: 0.6.0\n\nGoal: one.");
    let crlf = of("Release: 0.6.0\r\nGoal: one.");
    let second = of("Goal: one.\nRelease: 0.6.0");
    let none = of(BODY);
    assert_eq!(first.release(), Some("0.6.0"));
    assert_eq!(crlf.release(), Some("0.6.0"));
    assert_eq!(second.release(), None);
    assert_eq!(none.release(), None);
    assert_eq!(release_of("Release: "), None);
    assert_eq!(release_of(""), None);

    let epics = [first, second, none, crlf];
    assert_eq!(of_version(&epics, "0.6.0").count(), 2);
    assert_eq!(of_version(&epics, "0.5.0").count(), 0);
    assert_eq!(release_of(&with_release("0.6.0", "Goal.")), Some("0.6.0"));
}

#[test]
fn a_stage_prints_as_its_word() {
    assert_eq!(EpicStage::Challenged.to_string(), "challenged");
    assert_eq!(
        serde_json::to_value(EpicStage::Unsigned).expect("serializes"),
        "unsigned"
    );
}

fn record_of(k: u64, marked: bool) -> EpicRecord {
    use crate::domain::plan::record::{FilingMark, GraphHash, PlanRecord};
    EpicRecord {
        record: PlanRecord {
            k,
            design: BodyHash::of(&BODY.into()),
            dropped: Vec::new(),
            plan: format!("plan {k}\n"),
        },
        posted_at: None,
        mark: marked.then(|| FilingMark {
            k,
            graph: "ab".repeat(32).parse::<GraphHash>().expect("a digest"),
        }),
    }
}

fn with_records(records: Vec<EpicRecord>) -> Epic {
    Epic {
        tasks: vec![task(2, TicketState::Ready, Standing::Open)],
        records,
        ..signed(epic())
    }
}

#[test]
fn epic_last_record_without_mark_not_planned() {
    let epic = with_records(vec![record_of(1, true), record_of(2, false)]);
    assert_eq!(epic.stage(), EpicStage::Signed);
    assert!(epic.half_filed());
}

/// A graph ticket: node `node`, one section with `goal`.
fn graph_task(number: u64, node: &str, goal: &str) -> EpicTask {
    use crate::domain::plan::body::{PlannedTicket, Section};
    use crate::domain::plan::{NodeId, NodeKind};
    use crate::domain::{SecurityTrigger, TaskModel, TaskSize, TaskTemplate};
    use std::collections::BTreeSet;
    let body = PlannedTicket {
        node: NodeId::from(node),
        kind: NodeKind::Body,
        signatures: Vec::new(),
        turns: Vec::new(),
        waits: Vec::new(),
        sections: vec![Section {
            key: None,
            template: TaskTemplate {
                goal: goal.to_owned(),
                owned_paths: "a path".to_owned(),
                scoped: false,
                out_of_scope: None,
                interfaces: "none".to_owned(),
                design_pages: "D1".to_owned(),
                architecture: String::new(),
                acceptance: vec!["a line".to_owned()],
                tests: "a test".to_owned(),
                security_trigger: SecurityTrigger::No,
                model: TaskModel::Sonnet,
                size: TaskSize::S,
                blocked_by: Vec::new(),
                style: None,
            },
            writes: BTreeSet::new(),
            provides: BTreeSet::new(),
            implements: BTreeSet::new(),
            needs: BTreeSet::new(),
            behaviour_needs: BTreeSet::new(),
        }],
    }
    .to_string();
    EpicTask {
        body: body.into(),
        ..task(number, TicketState::Ready, Standing::Open)
    }
}

/// A graph epic: two graph tickets and a filed plan record, with no challenger yet.
fn graph_epic() -> Epic {
    Epic {
        tasks: vec![
            graph_task(2, "a", "the first goal"),
            graph_task(3, "b", "the second goal"),
        ],
        records: vec![record_of(1, true)],
        ..signed(epic())
    }
}

/// A graph ticket `node` that takes its turn on the area `docs` after the node `after`.
fn turn_task(number: u64, node: &str, after: &str) -> EpicTask {
    use crate::domain::plan::body::PlannedTicket;
    use crate::domain::plan::{Area, NodeId, Turn};
    let task = graph_task(number, node, "a goal");
    let mut body: PlannedTicket = task.body.as_str().parse().expect("the body parses");
    body.turns = vec![Turn(NodeId::from(after), Area::from("docs"))];
    EpicTask {
        body: body.to_string().into(),
        ..task
    }
}

#[test]
fn turn_after_a_dropped_ticket_is_not_a_wait() {
    let waits = |standing: Standing| {
        let mut first = graph_task(2, "a", "the first goal");
        first.standing = standing;
        let epic = Epic {
            tasks: vec![first, turn_task(3, "b", "a")],
            records: vec![record_of(1, true)],
            ..signed(epic())
        };
        PlanGraph::read(&epic, &[]).orders.len()
    };
    assert_eq!(waits(Standing::Open), 1, "a turn after a live ticket waits");
    assert_eq!(waits(Standing::Done), 1, "and after a done one");
    assert_eq!(
        waits(Standing::ClosedNotPlanned),
        0,
        "not after a dropped one"
    );
}

/// `epic` with a challenger report ending in the hash its graph has now.
fn challenged_now(epic: Epic) -> Epic {
    let hash = PlanGraph::read(&epic, &[]).hash();
    Epic {
        challengers: vec![Some(hash)],
        ..epic
    }
}

#[test]
fn graph_epic_challenged_while_hash_matches() {
    assert!(!graph_epic().challenged());
    let epic = challenged_now(graph_epic());
    assert!(epic.challenged());
    assert_eq!(epic.stage(), EpicStage::Challenged);
}

#[test]
fn graph_epic_unchallenged_after_body_edit() {
    let mut epic = challenged_now(graph_epic());
    epic.tasks[0] = graph_task(2, "a", "an edited goal");
    assert!(!epic.challenged());
    assert_eq!(epic.stage(), EpicStage::Planned);
}

#[test]
fn graph_epic_still_challenged_after_ticket_closes() {
    let mut epic = challenged_now(graph_epic());
    epic.tasks[0].state = Some(TicketState::Done);
    epic.tasks[0].standing = Standing::Done;
    epic.tasks[0].closed_at = Some(UNIX_EPOCH);
    assert!(epic.challenged());
}

#[test]
fn graph_epic_challenged_by_any_one_of_its_reports() {
    let current = PlanGraph::read(&graph_epic(), &[]).hash();
    let stale = "cd".repeat(32).parse::<GraphHash>().expect("a digest");
    let epic = Epic {
        challengers: vec![Some(stale), None, Some(current)],
        ..graph_epic()
    };
    assert!(epic.challenged());
    let stale_only = Epic {
        challengers: vec![Some("cd".repeat(32).parse().expect("a digest")), None],
        ..graph_epic()
    };
    assert!(
        !stale_only.challenged(),
        "a report with no hash line does not hold a graph epic"
    );
}

#[test]
fn older_epic_challenged_by_any_report() {
    let epic = Epic {
        tasks: vec![task(2, TicketState::Ready, Standing::Open)],
        challengers: vec![None],
        ..signed(epic())
    };
    assert!(epic.records.is_empty());
    assert!(epic.challenged());
    assert_eq!(epic.stage(), EpicStage::Challenged);
    let unread = Epic {
        challengers: Vec::new(),
        ..epic
    };
    assert!(!unread.challenged());
}

#[test]
fn a_report_holds_the_hash_on_its_last_line() {
    let hash = "ab".repeat(32);
    let report = format!("All exact.\ngraph sha256:{hash}\n");
    assert_eq!(report_graph(&report), hash.parse().ok());
    assert_eq!(report_graph("All exact."), None);
    assert_eq!(
        report_graph(&format!("graph sha256:{hash}\nand more")),
        None
    );
    assert_eq!(report_graph("graph sha256:nothex"), None);
}

#[test]
fn epic_last_record_with_mark_planned() {
    let epic = with_records(vec![record_of(1, false), record_of(2, true)]);
    assert_eq!(epic.stage(), EpicStage::Planned);
    assert!(!epic.half_filed());
}

/// A graph ticket `node` whose one section provides, implements and needs the names given, with
/// `behaviour` among the needs as behaviour.
fn named_task(
    number: u64,
    node: &str,
    provides: &[&str],
    implements: &[&str],
    behaviour: &[&str],
) -> EpicTask {
    use crate::domain::plan::Name;
    use crate::domain::plan::body::PlannedTicket;
    let task = graph_task(number, node, "a goal");
    let mut body: PlannedTicket = task.body.as_str().parse().expect("the body parses");
    let names = |list: &[&str]| list.iter().map(|name| Name::from(*name)).collect();
    body.sections[0].provides = names(provides);
    body.sections[0].implements = names(implements);
    body.sections[0].behaviour_needs = names(behaviour);
    body.sections[0].needs = names(behaviour);
    EpicTask {
        body: body.to_string().into(),
        ..task
    }
}

/// The wait kinds of the orders from `from` to `to` in the graph read from `epic`.
fn kinds(epic: &Epic, from: &str, to: &str) -> Vec<crate::domain::plan::WaitKind> {
    PlanGraph::read(epic, &[])
        .orders
        .iter()
        .filter(|order| order.from.as_str() == from && order.to.as_str() == to)
        .map(|order| order.kind)
        .collect()
}

#[test]
fn read_takes_a_behaviour_wait_from_the_implementing_ticket() {
    use crate::domain::plan::body::{PlannedTicket, Signature};
    use crate::domain::plan::{Name, NodeKind, WaitKind};
    let interface = {
        let task = named_task(2, "I", &["a.api"], &[], &[]);
        let mut body: PlannedTicket = task.body.as_str().parse().expect("the body parses");
        body.kind = NodeKind::Interface;
        body.signatures = vec![Signature {
            name: Name::from("a.api"),
            shape: "fn a()".to_owned(),
        }];
        EpicTask {
            body: body.to_string().into(),
            ..task
        }
    };
    let epic = Epic {
        tasks: vec![
            interface,
            named_task(3, "a", &[], &["a.api"], &[]),
            named_task(4, "b", &[], &[], &["a.api"]),
        ],
        records: vec![record_of(1, true)],
        ..signed(epic())
    };
    assert_eq!(kinds(&epic, "a", "b"), [WaitKind::Behaviour]);
    assert!(kinds(&epic, "I", "b").is_empty(), "not on the stand-in");
}

#[test]
fn read_takes_a_behaviour_wait_from_the_provider_of_a_name_never_lifted() {
    use crate::domain::plan::WaitKind;
    let epic = Epic {
        tasks: vec![
            named_task(2, "a", &["a.api"], &[], &[]),
            named_task(3, "b", &[], &[], &["a.api"]),
        ],
        records: vec![record_of(1, true)],
        ..signed(epic())
    };
    assert_eq!(kinds(&epic, "a", "b"), [WaitKind::Behaviour]);
}

#[test]
fn read_takes_a_behaviour_wait_across_epics_from_the_implementer() {
    use crate::domain::plan::body::{PlannedTicket, Wait};
    use crate::domain::plan::read::WaitTarget;
    use crate::domain::plan::{Name, NodeId, WaitOn};
    let other = Epic {
        id: TicketId::from(9),
        tasks: vec![named_task(20, "x", &[], &["a.api"], &[])],
        ..epic()
    };
    let user = named_task(3, "b", &[], &[], &["a.api"]);
    let mut body: PlannedTicket = user.body.as_str().parse().expect("the body parses");
    body.waits = vec![Wait {
        on: WaitOn::Epic(TicketId::from(9)),
        name: Name::from("a.api"),
    }];
    let mine = Epic {
        tasks: vec![EpicTask {
            body: body.to_string().into(),
            ..user
        }],
        records: vec![record_of(1, true)],
        ..signed(epic())
    };
    let graph = PlanGraph::read(&mine, &[other]);
    let kept: Vec<_> = graph.kept.iter().collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(
        kept[0].on,
        WaitTarget::Ticket {
            ticket: TicketId::from(20),
            node: Some(NodeId::from("x")),
            interface: false,
        }
    );
}

/// The hash a 0.6.4 binary gave `epic`'s graph: its nodes and written waits as now, its waits
/// the ones given as `(from, to, name)`, every need read from the providers.
fn hash_of_0_6_4(epic: &Epic, waits: &[(&str, &str, &str)]) -> GraphHash {
    use crate::domain::plan::{Name, NodeId, Order, WaitKind};
    let now = PlanGraph::read(epic, &[]);
    let orders = waits
        .iter()
        .map(|(from, to, name)| {
            Order::new(
                NodeId::from(*from),
                NodeId::from(*to),
                Name::from(*name),
                WaitKind::Name,
            )
        })
        .collect();
    let mut old = PlanGraph::of(now.nodes.clone(), orders, now.kept.clone());
    old.written = now.written.clone();
    old.hash()
}

/// An epic whose one ticket provides `a.api` and whose other needs it as behaviour.
fn behaviour_epic() -> Epic {
    Epic {
        tasks: vec![
            named_task(2, "a", &["a.api"], &[], &[]),
            named_task(3, "b", &[], &[], &["a.api"]),
        ],
        records: vec![record_of(1, true)],
        ..signed(epic())
    }
}

#[test]
fn epic_filed_by_0_6_4_with_a_behaviour_wait_still_verifies() {
    let epic = behaviour_epic();
    let filed = hash_of_0_6_4(&epic, &[("a", "b", "a.api")]);
    assert_eq!(PlanGraph::read(&epic, &[]).hash(), filed);
}

#[test]
fn epic_filed_by_0_6_4_with_a_turn_and_a_name_between_two_tickets_still_verifies() {
    use crate::domain::plan::body::PlannedTicket;
    use crate::domain::plan::{Area, NodeId, Turn};
    let user = named_task(3, "b", &[], &[], &["a.api"]);
    let mut body: PlannedTicket = user.body.as_str().parse().expect("the body parses");
    body.turns = vec![Turn(NodeId::from("a"), Area::from("docs"))];
    let epic = Epic {
        tasks: vec![
            named_task(2, "a", &["a.api"], &[], &[]),
            EpicTask {
                body: body.to_string().into(),
                ..user
            },
        ],
        records: vec![record_of(1, true)],
        ..signed(epic())
    };
    // Thinned to the one wait with the greatest name, as 0.6.4 did.
    let filed = hash_of_0_6_4(&epic, &[("a", "b", "turn:docs")]);
    assert_eq!(PlanGraph::read(&epic, &[]).hash(), filed);
}

#[test]
fn behaviour_wait_that_makes_another_wait_unneeded_keeps_the_fingerprint() {
    use crate::domain::plan::body::{PlannedTicket, Signature};
    use crate::domain::plan::{Name, NodeKind};
    let interface = {
        let task = named_task(2, "I", &["a.api"], &[], &[]);
        let mut body: PlannedTicket = task.body.as_str().parse().expect("the body parses");
        body.kind = NodeKind::Interface;
        body.signatures = vec![Signature {
            name: Name::from("a.api"),
            shape: "fn a()".to_owned(),
        }];
        EpicTask {
            body: body.to_string().into(),
            ..task
        }
    };
    let epic = Epic {
        tasks: vec![
            interface,
            named_task(3, "a", &[], &["a.api"], &[]),
            named_task(4, "b", &[], &[], &["a.api"]),
        ],
        records: vec![record_of(1, true)],
        ..signed(epic())
    };
    let live = PlanGraph::read(&epic, &[]);
    assert!(
        live.orders
            .iter()
            .any(|o| o.from.as_str() == "a" && o.to.as_str() == "b"),
        "the live read waits on the implementer"
    );
    let filed = hash_of_0_6_4(&epic, &[("I", "a", "a.api"), ("I", "b", "a.api")]);
    assert_eq!(live.hash(), filed);
}

#[test]
fn challenge_of_an_epic_with_a_behaviour_wait_still_counts() {
    let epic = behaviour_epic();
    let held = Epic {
        challengers: vec![Some(hash_of_0_6_4(&epic, &[("a", "b", "a.api")]))],
        ..epic
    };
    assert!(held.challenged());
    assert_eq!(held.stage(), EpicStage::Challenged);
}
