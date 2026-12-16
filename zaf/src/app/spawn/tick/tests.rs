use super::*;
use crate::app::status::Launch;
use crate::domain::{EpicTask, Signature, Standing, TicketState};

fn task(number: u64, epic: u64, body: &str) -> Ticket {
    Ticket {
        id: TicketId::from(number),
        epic: Some(TicketId::from(epic)),
        title: format!("Task {number}").into(),
        body: body.into(),
        state: Some(TicketState::Ready),
        url: "".into(),
        kind: None,
    }
}

/// An open epic in `stage`'s conditions, with `tasks` as its open tasks.
fn epic_in(number: u64, signed: bool, challenged: bool, tasks: &[u64]) -> Epic {
    let body: crate::domain::TicketBody = format!("Goal: epic {number}").into();
    Epic {
        id: TicketId::from(number),
        title: format!("Epic {number}").into(),
        signature: signed.then(|| Signature::of(&body, SystemTime::UNIX_EPOCH)),
        planned_at: None,
        plan_again: None,
        records: Vec::new(),
        body,
        tasks: tasks
            .iter()
            .map(|task| EpicTask {
                number: TicketId::from(*task),
                title: format!("Task {task}").into(),
                body: "".into(),
                url: "".into(),
                state: Some(TicketState::Ready),
                standing: Standing::Open,
                group: None,
                kind: None,
                closed_at: None,
            })
            .collect(),
        challengers: vec![None; usize::from(challenged)],
    }
}

/// The ready tasks, each of its epic signed and challenged, so their phases may build them.
fn snapshot(ready: Vec<Ticket>) -> Snapshot {
    let mut epics: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for ticket in &ready {
        if let Some(epic) = ticket.epic {
            epics.entry(epic.get()).or_default().push(ticket.id.get());
        }
    }
    Snapshot {
        ready,
        epics: epics
            .iter()
            .map(|(epic, tasks)| epic_in(*epic, true, true, tasks))
            .collect(),
        ..Snapshot::default()
    }
}

fn settings(slots: u32) -> Settings {
    Settings {
        slots,
        merge_per_tick: 1,
    }
}

/// A launch that holds a slot: its process runs, whatever its role.
fn running(instance: &str) -> Launch {
    Launch {
        task: None,
        instance: instance.to_owned(),
        pid: Some(4242),
        started_at: None,
    }
}

fn numbers(values: &[u64]) -> Vec<TicketId> {
    values.iter().copied().map(TicketId::from).collect()
}

/// A board with a signed epic that has no task yet, for each of `epics`: planning's to launch.
fn unplanned(epics: &[u64]) -> Snapshot {
    board_of(
        epics
            .iter()
            .map(|epic| epic_in(*epic, true, false, &[]))
            .collect(),
    )
}

#[test]
fn no_free_slot_launches_nothing() {
    let state = SpawnState {
        launches: vec![running("planning instance 1 on #20")],
        ..SpawnState::default()
    };
    let plan = plan(&unplanned(&[2]), &state, Level::Green, settings(1));
    assert!(plan.launches.is_empty());
    assert_eq!(plan.slots.free, 0);
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::NoFreeSlot)]);
}

#[test]
fn no_team_launch_for_ready_tasks() {
    // Ready, unblocked, unclaimed tasks of challenged epics, with every slot free: the tasks'
    // phases build them, so the tick launches no instance on their account.
    let ready = vec![
        task(3, 2, "Goal: rows\nBlocked by: —"),
        task(4, 2, "Goal: columns\nBlocked by: —"),
        task(5, 2, ""),
        task(13, 12, "Goal: other epic\nBlocked by: —"),
    ];
    let state = SpawnState {
        next_instance: 12,
        ..SpawnState::default()
    };
    let plan = plan(&snapshot(ready), &state, Level::Green, settings(4));
    assert!(
        plan.launches.is_empty(),
        "ready tasks launch nothing: {:?}",
        launched(&plan)
    );
    assert_eq!(
        plan.epics,
        [
            (TicketId::from(2), EpicSkip::BuiltByPhases),
            (TicketId::from(12), EpicSkip::BuiltByPhases),
        ]
    );
    assert_eq!(plan.slots.free, 4, "no slot is taken for them either");
    assert_eq!(epic_candidates(&snapshot(vec![task(3, 2, "")]), &state), []);
    let text = plan.render_text();
    assert!(!text.contains("launching"), "{text}");
    assert!(!text.contains("team"), "{text}");

    // Whatever the stage mix, a launch is planning's or the challenger's, never a team's.
    let mut mixed = snapshot(vec![task(9, 8, "")]);
    mixed
        .epics
        .extend([epic_in(2, true, false, &[]), epic_in(4, true, false, &[5])]);
    let plan = super::plan(&mixed, &SpawnState::default(), Level::Green, settings(8));
    assert!(
        plan.launches.iter().all(|launch| {
            matches!(
                launch.instance.role.as_str(),
                PLANNING_ROLE | CHALLENGER_ROLE
            )
        }),
        "{:?}",
        launched(&plan)
    );
}

#[test]
fn planning_still_launches() {
    // An epic in its signed stage with no task gets a planning instance, even with another
    // epic's ready tasks on the board and the counter past zero.
    let mut board = snapshot(vec![task(9, 8, "Blocked by: —")]);
    board.epics.push(epic_in(2, true, false, &[]));
    let state = SpawnState {
        next_instance: 7,
        ..SpawnState::default()
    };
    let plan = plan(&board, &state, Level::Green, settings(2));
    assert_eq!(launched(&plan), ["planning instance 7 on #2"]);
    assert_eq!(plan.launches[0].instance.role.as_str(), PLANNING_ROLE);
    assert_eq!(plan.epics, [(TicketId::from(8), EpicSkip::BuiltByPhases)]);
    assert_eq!(
        plan.slots.free, 2,
        "the slots are counted before the launch"
    );

    // Once planning has answered the signature it is not launched again.
    board.launched = vec![past(PLANNING_ROLE, 2, 7, 60)];
    let plan = super::plan(&board, &state, Level::Green, settings(2));
    assert!(plan.launches.is_empty());
}

#[test]
fn two_epics_and_one_slot_launch_one() {
    let plan = plan(
        &unplanned(&[2, 12]),
        &SpawnState::default(),
        Level::Green,
        settings(1),
    );
    assert_eq!(plan.launches.len(), 1);
    assert_eq!(plan.launches[0].instance.epic, TicketId::from(2));
    assert_eq!(plan.epics, [(TicketId::from(12), EpicSkip::NoFreeSlot)]);
}

#[test]
fn the_guard_levels_change_the_slot_count() {
    assert_eq!(allowed_slots(4, Level::Green), 4);
    assert_eq!(allowed_slots(4, Level::Yellow), 2);
    assert_eq!(allowed_slots(1, Level::Yellow), 1);
    assert_eq!(allowed_slots(3, Level::Yellow), 1);
    assert_eq!(allowed_slots(4, Level::Orange), 1);
    assert_eq!(allowed_slots(4, Level::Red), 0);

    let board = unplanned(&[2, 12, 22]);
    let launched = |level| {
        plan(&board, &SpawnState::default(), level, settings(4))
            .launches
            .len()
    };
    assert_eq!(launched(Level::Green), 3);
    assert_eq!(launched(Level::Yellow), 2);
    assert_eq!(launched(Level::Orange), 1);
    assert_eq!(launched(Level::Red), 0);
}

#[test]
fn a_red_guard_names_itself_as_the_reason() {
    let plan = plan(
        &unplanned(&[2]),
        &SpawnState::default(),
        Level::Red,
        settings(2),
    );
    assert_eq!(plan.slots.allowed, 0);
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::GuardRed)]);
}

#[test]
fn a_second_epic_launches_beside_a_running_instance() {
    let state = SpawnState {
        launches: vec![running("planning instance 3 on #37")],
        next_instance: 4,
    };
    let plan = plan(&unplanned(&[50]), &state, Level::Green, settings(2));
    assert_eq!(plan.slots.running, 1);
    assert_eq!(plan.slots.free, 1);
    assert_eq!(launched(&plan), ["planning instance 4 on #50"]);
    assert!(plan.epics.is_empty());
}

#[test]
fn a_blocker_cycle_among_ready_tasks_is_named_once() {
    let plan = plan(
        &snapshot(vec![
            task(3, 2, "Blocked by: #4"),
            task(4, 2, "Blocked by: #3"),
            task(5, 2, "Blocked by: —"),
        ]),
        &SpawnState::default(),
        Level::Green,
        settings(2),
    );
    assert_eq!(plan.cycles, [numbers(&[3, 4])]);
    assert!(plan.launches.is_empty());
    assert!(plan.render_text().contains("blocker cycle: #3 → #4 → #3\n"));
}

#[test]
fn a_blocker_cycle_an_open_task_leads_to_is_named() {
    let mut board = snapshot(vec![task(3, 2, "Blocked by: #7 #9")]);
    board.open.insert(TicketId::from(7), numbers(&[8]));
    board.open.insert(TicketId::from(8), numbers(&[7]));
    board.open.insert(TicketId::from(9), Vec::new());
    let plan = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(plan.cycles, [numbers(&[7, 8])]);
    assert!(plan.render_text().contains("blocker cycle: #7 → #8 → #7\n"));
}

#[test]
fn a_plain_open_blocker_is_no_cycle_and_no_dead_one() {
    let mut board = snapshot(vec![task(3, 2, "Blocked by: #7")]);
    board.open.insert(TicketId::from(7), Vec::new());
    let plan = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert!(plan.cycles.is_empty());
    assert!(plan.dead.is_empty());
    assert!(!plan.render_text().contains("blocker cycle"));
}

#[test]
fn the_plan_names_dead_blockers_in_text_and_json() {
    let mut board = snapshot(vec![task(3, 2, "Blocked by: #7 #8")]);
    board.dead.insert(TicketId::from(7), DeadReason::NotAnIssue);
    board
        .dead
        .insert(TicketId::from(8), DeadReason::ClosedNotPlanned);
    let plan = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    let text = plan.render_text();
    assert!(text.contains("dead blocker #7 on #3: not an issue\n"));
    assert!(text.contains("dead blocker #8 on #3: closed as not planned\n"));
    let json = plan.to_json(&[], &[]);
    assert_eq!(
        json["dead_blockers"],
        serde_json::json!([
            { "blocker": 7, "on": 3, "reason": "not an issue" },
            { "blocker": 8, "on": 3, "reason": "closed as not planned" },
        ])
    );
    assert_eq!(json["cycles"], serde_json::json!([]));
}

#[test]
fn the_json_carries_the_cycles_and_no_skipped_tasks() {
    let plan = plan(
        &snapshot(vec![
            task(3, 2, "Blocked by: #4"),
            task(4, 2, "Blocked by: #5"),
            task(5, 2, "Blocked by: #3"),
        ]),
        &SpawnState::default(),
        Level::Green,
        settings(2),
    );
    let json = plan.to_json(&[], &[]);
    assert_eq!(json["cycles"], serde_json::json!([[3, 4, 5]]));
    assert!(
        json["skipped"].get("tasks").is_none(),
        "no task is skipped: none is launched"
    );
}

fn past(role: &str, epic: u64, number: u32, at: u64) -> PastLaunch {
    PastLaunch {
        instance: format!("{role} instance {number} on #{epic}")
            .parse()
            .expect("an instance"),
        reserved_at: SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(at),
        graph: None,
        exit: Some(crate::domain::schedule::ExitCode::from(0)),
        from_ruling: false,
    }
}

fn board_of(epics: Vec<Epic>) -> Snapshot {
    Snapshot {
        epics,
        ..Snapshot::default()
    }
}

fn launched(plan: &Plan) -> Vec<String> {
    plan.launches
        .iter()
        .map(|launch| launch.instance.to_string())
        .collect()
}

#[test]
fn an_unsigned_epic_launches_nothing_whatever_its_tasks() {
    let mut board = snapshot(vec![task(3, 2, "")]);
    board.epics = vec![epic_in(2, false, true, &[3])];
    let plan = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert!(plan.launches.is_empty());
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::Unsigned)]);
}

#[test]
fn a_signed_epic_with_no_task_gets_one_planning_instance_per_signature() {
    let board = board_of(vec![epic_in(2, true, false, &[])]);
    let plan = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&plan), ["planning instance 1 on #2"]);

    // The signature is at the epoch: a planning run reserved after it has answered it.
    let mut planned = board.clone();
    planned.launched = vec![past(PLANNING_ROLE, 2, 1, 60)];
    let plan = super::plan(&planned, &SpawnState::default(), Level::Green, settings(2));
    assert!(plan.launches.is_empty());
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::PlannedNothing)]);
}

#[test]
fn a_planned_epic_gets_the_challenger_once() {
    let board = board_of(vec![epic_in(2, true, false, &[3])]);
    let plan = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&plan), ["challenger instance 1 on #2"]);

    let running_state = SpawnState {
        launches: vec![Launch {
            task: None,
            instance: "challenger instance 1 on #2".to_owned(),
            pid: Some(4242),
            started_at: None,
        }],
        ..SpawnState::default()
    };
    let plan = super::plan(&board, &running_state, Level::Green, settings(2));
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::ChallengerRuns)]);

    // Two runs ended with no report: no third launch.
    let mut ended = board.clone();
    ended.launched = vec![
        past(CHALLENGER_ROLE, 2, 1, 60),
        past(CHALLENGER_ROLE, 2, 2, 120),
    ];
    let plan = super::plan(&ended, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::ChallengerEnded)]);
}

#[test]
fn challenger_run_with_no_report_is_launched_again_once() {
    // The epic has no plan record: any challenger run answers it, and a report is the epic's.
    let mut board = board_of(vec![epic_in(2, true, false, &[3])]);
    board.launched = vec![past(CHALLENGER_ROLE, 2, 1, 60)];
    let plan = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&plan), ["challenger instance 1 on #2"]);

    // The same on a graph epic, its runs counted for the graph as it reads now.
    let epic = graph_epic("the first goal");
    let mut graph = board_of(vec![epic.clone()]);
    graph.launched = vec![challenger_on(graph_hash(&epic))];
    let plan = plan_of(&graph);
    assert_eq!(launched(&plan), ["challenger instance 1 on #2"]);

    // Launched again once: the second run ended with no report too.
    graph.launched.push(PastLaunch {
        reserved_at: at(120),
        ..challenger_on(graph_hash(&epic))
    });
    let plan = plan_of(&graph);
    assert!(plan.launches.is_empty());
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::ChallengerEnded)]);

    // A run that still runs holds the epic, and counts as a launch.
    let state = SpawnState {
        launches: vec![running("challenger instance 1 on #2")],
        ..SpawnState::default()
    };
    let mut running_one = board_of(vec![epic.clone()]);
    running_one.launched = vec![challenger_on(graph_hash(&epic))];
    let plan = super::plan(&running_one, &state, Level::Green, settings(2));
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::ChallengerRuns)]);

    // A report a re-plan voided answers no run on the graph as it reads now: the ended run is
    // launched again once all the same.
    let voided = Epic {
        challengers: vec![None],
        ..epic.clone()
    };
    let mut board = board_of(vec![voided]);
    board.launched = vec![challenger_on(graph_hash(&epic))];
    let plan = plan_of(&board);
    assert_eq!(launched(&plan), ["challenger instance 1 on #2"]);
}

fn plan_of(board: &Snapshot) -> Plan {
    plan(board, &SpawnState::default(), Level::Green, settings(2))
}

#[test]
fn a_challenge_fails_on_the_second_run_with_no_report() {
    let epic = graph_epic("the first goal");
    let hash = graph_hash(&epic);
    let first = challenger_on(hash.clone());
    let second = PastLaunch {
        instance: "challenger instance 2 on #2".parse().expect("an instance"),
        reserved_at: at(120),
        ..first.clone()
    };
    let epics = [epic.clone()];
    let failed = |launched: &[PastLaunch], running: &[Instance]| {
        failed_challenge(&epic, &epics, launched, running).map(|past| past.instance.to_string())
    };
    assert_eq!(failed(std::slice::from_ref(&first), &[]), None);
    assert_eq!(
        failed(&[second.clone(), first.clone()], &[]).as_deref(),
        Some("challenger instance 2 on #2")
    );
    assert_eq!(failed(&[first, second.clone()], &[second.instance]), None);
}

/// A planned graph epic (#2): one graph ticket holding `goal` and a filed plan record, with no
/// challenger report on it.
fn graph_epic(goal: &str) -> Epic {
    use crate::domain::plan::body::{PlannedTicket, Section};
    use crate::domain::plan::record::{FilingMark, PlanRecord};
    use crate::domain::plan::{NodeId, NodeKind};
    use crate::domain::{BodyHash, EpicRecord, SecurityTrigger, TaskModel, TaskSize, TaskTemplate};
    let body = PlannedTicket {
        node: NodeId::from("a"),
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
            writes: Default::default(),
            provides: Default::default(),
            implements: Default::default(),
            needs: Default::default(),
            behaviour_needs: Default::default(),
        }],
    }
    .to_string();
    let mut epic = epic_in(2, true, false, &[3]);
    epic.tasks[0].body = body.into();
    epic.records = vec![EpicRecord {
        record: PlanRecord {
            k: 1,
            design: BodyHash::of(&epic.body),
            dropped: Vec::new(),
            plan: "plan 1\n".to_owned(),
        },
        posted_at: None,
        mark: Some(FilingMark {
            k: 1,
            graph: "ab".repeat(32).parse().expect("a digest"),
        }),
    }];
    epic
}

fn graph_hash(epic: &Epic) -> GraphHash {
    PlanGraph::read(epic, &[]).hash()
}

/// A challenger launch on #2 that recorded `graph`.
fn challenger_on(graph: GraphHash) -> PastLaunch {
    PastLaunch {
        graph: Some(graph),
        ..past(CHALLENGER_ROLE, 2, 1, 60)
    }
}

#[test]
fn challenger_relaunched_after_graph_changes() {
    let challenged = graph_epic("the first goal");
    let launch = challenger_on(graph_hash(&challenged));
    let mut epic = Epic {
        challengers: vec![Some(graph_hash(&challenged))],
        ..challenged
    };
    let mut board = board_of(vec![epic.clone()]);
    board.launched = vec![launch.clone()];
    let first = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert!(first.launches.is_empty(), "challenged: its phases build it");

    epic.tasks[0].body = graph_epic("an edited goal").tasks.remove(0).body;
    let mut board = board_of(vec![epic]);
    board.launched = vec![launch];
    let edited = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&edited), ["challenger instance 1 on #2"]);
}

/// D43 after a re-plan: the report on the old plan stays on the epic, voided, yet a re-challenge
/// on the new graph that ended with no report is launched again once, and the second is
/// escalated.
#[test]
fn rechallenge_with_no_report_after_a_replan_is_launched_again_then_fails() {
    let replanned = graph_epic("a re-planned goal");
    let epic = Epic {
        challengers: vec![None],
        ..replanned.clone()
    };
    let first = challenger_on(graph_hash(&replanned));
    let mut board = board_of(vec![epic.clone()]);
    board.launched = vec![first.clone()];
    let plan = plan_of(&board);
    assert_eq!(launched(&plan), ["challenger instance 1 on #2"]);

    let second = PastLaunch {
        instance: "challenger instance 2 on #2".parse().expect("an instance"),
        reserved_at: at(120),
        ..first
    };
    board.launched.push(second);
    let plan = plan_of(&board);
    assert!(plan.launches.is_empty());
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::ChallengerEnded)]);
    assert_eq!(
        failed_challenge(&epic, &board.epics, &board.launched, &[])
            .map(|past| past.instance.to_string())
            .as_deref(),
        Some("challenger instance 2 on #2")
    );
}

#[test]
fn older_epic_challenger_launched_twice_at_most() {
    let mut board = board_of(vec![epic_in(2, true, false, &[3])]);
    board.launched = vec![
        past(CHALLENGER_ROLE, 2, 1, 60),
        past(CHALLENGER_ROLE, 2, 2, 120),
    ];
    let plan = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert!(plan.launches.is_empty());
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::ChallengerEnded)]);
}

fn at(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs)
}

#[test]
fn a_signed_epic_waits_from_its_signature() {
    let mut epic = epic_in(2, true, false, &[]);
    epic.signature = Some(Signature::of(&epic.body, at(100)));
    let board = board_of(vec![epic]);
    assert_eq!(
        epic_candidates(&board, &SpawnState::default()),
        [EpicCandidate {
            epic: TicketId::from(2),
            role: RoleName::from(PLANNING_ROLE),
            since: at(100),
        }]
    );
}

#[test]
fn a_planned_epic_waits_from_its_planning_exit() {
    let mut epic = epic_in(2, true, false, &[3]);
    epic.signature = Some(Signature::of(&epic.body, at(100)));
    epic.planned_at = Some(at(500));
    let board = board_of(vec![epic.clone()]);
    assert_eq!(
        epic_candidates(&board, &SpawnState::default()),
        [EpicCandidate {
            epic: TicketId::from(2),
            role: RoleName::from(CHALLENGER_ROLE),
            since: at(500),
        }],
        "the challenger waits from the planning exit, not from the signature"
    );

    // No exit marker on the epic: the signature stands in.
    epic.planned_at = None;
    let board = board_of(vec![epic]);
    assert_eq!(
        epic_candidates(&board, &SpawnState::default())
            .first()
            .map(|candidate| candidate.since),
        Some(at(100))
    );

    // A challenged epic and an unsigned one are not epic launches.
    let idle = board_of(vec![
        epic_in(4, true, true, &[5]),
        epic_in(6, false, false, &[]),
    ]);
    assert_eq!(epic_candidates(&idle, &SpawnState::default()), []);
}

#[test]
fn a_running_planning_instance_holds_its_epic_whatever_its_stage() {
    let board = board_of(vec![epic_in(2, true, false, &[3])]);
    let state = SpawnState {
        launches: vec![Launch {
            task: None,
            instance: "planning instance 1 on #2".to_owned(),
            pid: Some(4242),
            started_at: None,
        }],
        ..SpawnState::default()
    };
    let plan = plan(&board, &state, Level::Green, settings(2));
    assert!(plan.launches.is_empty());
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::PlanningRuns)]);
    assert_eq!(plan.slots.running, 1, "a launch holds a slot");
}

#[test]
fn a_question_on_the_epic_holds_every_launch() {
    let mut board = snapshot(vec![task(3, 2, "")]);
    board.questioned.insert(TicketId::from(2));
    let plan = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert!(plan.launches.is_empty());
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::Questioned)]);
}

#[test]
fn a_done_epic_launches_nothing() {
    let mut epic = epic_in(2, true, true, &[3]);
    epic.tasks[0].standing = Standing::Done;
    let plan = plan(
        &board_of(vec![epic]),
        &SpawnState::default(),
        Level::Green,
        settings(2),
    );
    assert_eq!(plan.epics, [(TicketId::from(2), EpicSkip::Done)]);
}

#[test]
fn each_epic_takes_the_launch_its_stage_calls_for_in_one_tick() {
    let mut board = snapshot(vec![task(9, 8, "")]);
    board.epics.extend([
        epic_in(2, true, false, &[]),
        epic_in(4, true, false, &[5]),
        epic_in(6, false, false, &[]),
    ]);
    let plan = plan(&board, &SpawnState::default(), Level::Green, settings(4));
    assert_eq!(
        launched(&plan),
        ["planning instance 1 on #2", "challenger instance 2 on #4",]
    );
    assert_eq!(
        plan.epics,
        [
            (TicketId::from(6), EpicSkip::Unsigned),
            (TicketId::from(8), EpicSkip::BuiltByPhases),
        ]
    );
}

mod half_filed {
    use std::path::Path;
    use std::time::UNIX_EPOCH;

    use super::*;
    use crate::app::plan::file::FileError;
    use crate::domain::plan::record::PlanRecord;
    use crate::domain::{BodyHash, DocumentSignature, TicketBody};
    use crate::fakes::{FakeBoard, FakeVcs};

    const EPIC: u64 = 7;

    const DESIGN: &str = "```toml vocabulary\n[areas]\n\"a\" = \"a\"\n\"b\" = \"b\"\n\
        [names.\"a.api\"]\nsignature = \"fn a()\"\n[names.\"b.api\"]\nsignature = \"fn b()\"\n```\n";

    fn manifest() -> Manifest {
        "[project]\nname = \"example\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n"
            .parse()
            .expect("manifest")
    }

    fn project(design: &str) -> tempfile::TempDir {
        let temp = tempfile::tempdir().expect("temp dir");
        let folder = temp.path().join(".teams/releases/0.6.0");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(
            folder.join("design.md"),
            DocumentSignature::sign(design, UNIX_EPOCH),
        )
        .expect("design");
        temp
    }

    fn section(node: &str, writes: &str) -> String {
        format!(
            "Task: Build {node}\nNode: {node}\nGoal: {node} works\nScope: the part\n\
             Out of scope: the rest\nInterfaces: none\nDesign pages: D2\nAcceptance:\n- it works\n\
             Tests: it_works\nSecurity trigger: no\nModel: sonnet\nSize: S\n\
             Writes: {writes}\nProvides: none\nNeeds: none\n\n"
        )
    }

    /// An epic with its plan record posted and nothing filed, no mark.
    fn board(root: &Path) -> FakeBoard {
        let board = FakeBoard::default();
        board.add_epic(EPIC.into(), "release");
        board.set_body(EPIC.into(), "Release: 0.6.0\n\nThe epic.");
        let record = PlanRecord {
            k: 1,
            design: BodyHash::of(&TicketBody::from(
                crate::app::release::design_text(root, &manifest(), "0.6.0").expect("design"),
            )),
            dropped: Vec::new(),
            plan: [section("A", "a"), section("B", "b")].concat(),
        };
        board
            .comment(EPIC.into(), &record.to_string())
            .expect("record");
        board.reset_calls();
        board
    }

    fn tick(root: &Path, board: &FakeBoard, state: &SpawnState) -> Vec<HalfFinished> {
        finish_half_filed(root, &manifest(), board, &FakeVcs::default(), state).expect("read")
    }

    #[test]
    fn tick_finishes_half_filed_plan() {
        let temp = project(DESIGN);
        let board = board(temp.path());
        let done = tick(temp.path(), &board, &SpawnState::default());

        assert_eq!(done.len(), 1);
        assert!(done[0].outcome.is_ok(), "{}", done[0].line());
        assert_eq!(board.calls("file_task"), 2);
        let epic = board.epic(EPIC.into()).expect("epic");
        assert!(epic.records[0].mark.is_some(), "the mark is posted");

        // The next tick has nothing left to finish.
        assert!(tick(temp.path(), &board, &SpawnState::default()).is_empty());
        assert_eq!(board.calls("file_task"), 2);
    }

    #[test]
    fn tick_leaves_plan_while_planner_runs() {
        let temp = project(DESIGN);
        let board = board(temp.path());
        let state = SpawnState {
            launches: vec![running(&format!("planning instance 3 on #{EPIC}"))],
            ..SpawnState::default()
        };
        assert!(tick(temp.path(), &board, &state).is_empty());
        assert_eq!(board.calls("file_task"), 0);
        assert_eq!(board.calls("comment"), 0);

        // A planner on another epic holds nothing here.
        let other = SpawnState {
            launches: vec![running("planning instance 3 on #99")],
            ..SpawnState::default()
        };
        assert_eq!(tick(temp.path(), &board, &other).len(), 1);
    }

    #[test]
    fn tick_does_not_repeat_design_question() {
        let temp = project(DESIGN);
        let board = board(temp.path());
        let changed = project(&format!("{DESIGN}\nA later edit.\n"));

        let first = tick(changed.path(), &board, &SpawnState::default());
        assert!(matches!(
            first[0].outcome,
            Err(FileError::DesignChanged { .. })
        ));
        assert_eq!(board.questions().expect("questions").len(), 1);

        let second = tick(changed.path(), &board, &SpawnState::default());
        assert!(second.is_empty(), "not retried while its question is open");
        assert_eq!(board.questions().expect("questions").len(), 1);
        assert_eq!(board.calls("file_task"), 0);
    }
}

mod sweep {
    use std::cell::RefCell;
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::app::actions::Ending;
    use crate::app::clean::{CleanPorts, GRACE, clean_with};
    use crate::domain::Pid;
    use crate::fakes::{FakeForge, FakeProcesses, PrRequest};
    use crate::ports::{BaseName, Found, PrNumber, SliceName};

    const EPIC: u64 = 1412;

    /// A project whose workspaces folder holds a folder per slice; a drop removes the folder.
    struct Project {
        _dir: tempfile::TempDir,
        root: PathBuf,
        workspaces: PathBuf,
        forge: FakeForge,
        processes: FakeProcesses,
        /// Each slice a drop was asked for.
        drops: RefCell<Vec<SliceName>>,
        /// The slices whose drop fails.
        failing: Vec<SliceName>,
    }

    impl Project {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let root = fs::canonicalize(dir.path()).expect("real path");
            let workspaces = root.join(".zaf/workspaces");
            fs::create_dir_all(&workspaces).expect("mkdir");
            Self {
                _dir: dir,
                root,
                workspaces,
                forge: FakeForge::default(),
                processes: FakeProcesses::default(),
                drops: RefCell::default(),
                failing: Vec::new(),
            }
        }

        fn slice(task: u64) -> SliceName {
            SliceName::from(format!("feature/0.6.1-{EPIC}-{task}").as_str())
        }

        /// The task's workspace folder, made.
        fn folder(&self, task: u64) -> PathBuf {
            let folder = self.workspaces.join(Self::slice(task).as_ref());
            fs::create_dir_all(&folder).expect("mkdir");
            folder
        }

        fn records(&self) -> SliceRecords {
            SliceRecords::new(&self.root)
        }

        /// The task's open slice record, naming its workspace.
        fn open(&self, task: u64) -> PathBuf {
            let folder = self.folder(task);
            let file = self.root.join(format!(".zaf/slices/{task}"));
            fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
            fs::write(file, folder.display().to_string()).expect("write");
            folder
        }

        /// A pull request for the task's open slice, recorded; merged when asked.
        fn pr(&self, task: u64, merged: bool) -> PrNumber {
            let pr = self
                .forge
                .open_pr(&PrRequest {
                    slice: Self::slice(task),
                    base: BaseName::from("feature/0.6.1"),
                    title: format!("task {task}"),
                    body: String::new(),
                })
                .expect("open pr");
            if merged {
                self.forge.merge(pr).expect("merge");
            }
            let file = self.root.join(format!(".zaf/slices/{task}.pr"));
            fs::write(file, pr.get().to_string()).expect("write");
            pr
        }

        /// The task's slice dropped: its records ended, its workspace left behind.
        fn dropped(&self, task: u64) -> PathBuf {
            let folder = self.open(task);
            self.records()
                .end(TicketId::from(task), Ending::Dropped(SystemTime::now()))
                .expect("end");
            folder
        }

        /// A process in `dir` that carries no run.
        fn run(&self, dir: &Path, pid: u32) {
            self.processes.run(
                dir,
                Found {
                    pid: Pid::from(pid),
                    terminal: false,
                },
            );
        }

        /// A process `task`'s phase run started in `dir`: it carries that run as its `ZAF_RUN`.
        fn run_of(&self, task: u64, dir: &Path, pid: u32) {
            let run = self
                .root
                .join(".zaf")
                .join(crate::app::actions::PHASES_DIR)
                .join(format!("implement-instance-1-on-{EPIC}-task-{task}"));
            fs::create_dir_all(&run).expect("mkdir");
            fs::write(run.join("task"), format!("{task}\n")).expect("task");
            self.processes.run_carrying(
                dir,
                &run,
                Found {
                    pid: Pid::from(pid),
                    terminal: false,
                },
            );
        }

        /// The sweep over `done`, through the real `clean` on this project's ports.
        fn sweep(&self, done: &[Epic]) -> Vec<Swept> {
            let records = self.records();
            let drop = |slice: &SliceName| {
                self.drops.borrow_mut().push(slice.clone());
                if self.failing.contains(slice) {
                    return Err("FAIL workspace-drop: exit 1".to_owned());
                }
                fs::remove_dir_all(self.workspaces.join(slice.as_ref()))
                    .map_err(|error| error.to_string())
            };
            let state_dir = self.root.join(".zaf");
            let ports = CleanPorts {
                records: &records,
                workspaces: &self.workspaces,
                state_dir: &state_dir,
                forge: Ok(&self.forge),
                processes: &self.processes,
                drop: &drop,
            };
            sweep(done, &records, &|task| clean_with(&ports, task))
        }
    }

    /// A done epic: signed, challenged, every task done.
    fn done_epic(tasks: &[u64]) -> Epic {
        let mut epic = epic_in(EPIC, true, true, tasks);
        for task in &mut epic.tasks {
            task.standing = Standing::Done;
        }
        assert_eq!(epic.stage(), EpicStage::Done);
        epic
    }

    fn cleaned(swept: &[Swept]) -> Vec<u64> {
        swept
            .iter()
            .filter(|swept| swept.outcome.is_ok())
            .map(|swept| swept.task.get())
            .collect()
    }

    #[test]
    fn epic_sweep_drops_only_recorded_workspaces() {
        let project = Project::new();
        // 10 was dropped and its workspace left behind, with a process still in it.
        let left_behind = project.dropped(10);
        project.run_of(10, &left_behind, 101);
        // 11 has a folder no record names, and so has a stray one with a process in it.
        let unrecorded = project.folder(11);
        let stray = project.workspaces.join("stray");
        fs::create_dir_all(&stray).expect("mkdir");
        project.run(&stray, 301);
        // 12 was dropped and its workspace is gone already.
        let gone = project.dropped(12);
        fs::remove_dir_all(&gone).expect("rm");
        // 13's slice is open, its pull request not merged: a fix may still work there.
        let open = project.open(13);
        project.pr(13, false);
        project.run_of(13, &open, 131);

        let swept = project.sweep(&[done_epic(&[10, 11, 12, 13])]);

        assert_eq!(cleaned(&swept), vec![10]);
        assert_eq!(swept.len(), 1, "nothing else is named: {swept:?}");
        assert_eq!(
            swept[0].line(),
            format!("epic #{EPIC}: cleaned #10's workspace, ended 1 process(es)")
        );
        assert!(!left_behind.exists(), "the recorded workspace is dropped");
        for folder in [&unrecorded, &stray, &open] {
            assert!(folder.is_dir(), "{} is left alone", folder.display());
        }
        assert_eq!(*project.drops.borrow(), vec![Project::slice(10)]);
        assert_eq!(
            project.processes.ends(),
            vec![(vec![Pid::from(101)], GRACE)]
        );

        // The next tick finds nothing left to sweep.
        assert!(project.sweep(&[done_epic(&[10, 11, 12, 13])]).is_empty());
    }

    #[test]
    fn epic_sweep_warns_on_unknown_workspace() {
        use crate::app::spawn::digest::Block;
        use crate::app::workspaces::{UnknownWorkspace, unknown};

        let project = Project::new();
        // 10 was dropped and its workspace left behind: the sweep cleans it.
        project.dropped(10);
        // 11, of another epic, merged; its ended record still names its folder.
        let ended = project.folder(11);
        let file = project.root.join(".zaf/slices/11");
        fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
        fs::write(&file, ended.display().to_string()).expect("write");
        project
            .records()
            .end(TicketId::from(11), Ending::Merged)
            .expect("end");
        // 13's slice is open.
        let open = project.open(13);
        // 12 has a folder no record names, and so has a stray one with a process in it.
        let unrecorded = project.folder(12);
        let stray = project.workspaces.join("stray");
        fs::create_dir_all(&stray).expect("mkdir");
        project.run(&stray, 301);

        // The tick as `zaf spawn tick` puts it together: the sweep, then the warnings.
        let tick = || {
            let swept = project.sweep(&[done_epic(&[10, 12, 13])]);
            let mut block = Block::new(SystemTime::UNIX_EPOCH, 0);
            block.did.extend(swept.iter().map(Swept::line));
            block.warnings.extend(
                unknown(&project.workspaces, &project.records())
                    .iter()
                    .map(UnknownWorkspace::line),
            );
            block.render_text()
        };
        let warning = |folder: &Path| {
            format!(
                "unknown workspace {}: no slice record names it, and zaf leaves it",
                folder.display()
            )
        };

        let text = tick();

        let warned: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("unknown workspace "))
            .collect();
        assert_eq!(warned, vec![warning(&unrecorded), warning(&stray)]);
        for folder in [&unrecorded, &stray, &ended, &open] {
            assert!(folder.is_dir(), "{} is left alone", folder.display());
        }
        assert_eq!(*project.drops.borrow(), vec![Project::slice(10)]);
        assert!(
            project.processes.ends().is_empty(),
            "no process in an unknown folder is ended"
        );

        // The next tick warns again, and still removes nothing.
        let again = tick();
        assert!(again.contains(&warning(&unrecorded)) && again.contains(&warning(&stray)));
        assert!(unrecorded.is_dir() && stray.is_dir());
    }

    #[test]
    fn epic_sweep_cleans_a_merged_task_workspace() {
        let project = Project::new();
        // 20 merged, and the clean inside its merge failed: its open record and workspace stay.
        let workspace = project.open(20);
        project.pr(20, true);
        project.run_of(20, &workspace, 201);

        let swept = project.sweep(&[done_epic(&[20])]);

        assert_eq!(cleaned(&swept), vec![20]);
        assert!(
            !workspace.exists(),
            "the merged task's workspace is dropped"
        );
        assert_eq!(
            project.processes.ends(),
            vec![(vec![Pid::from(201)], GRACE)]
        );
    }

    #[test]
    fn epic_sweep_names_a_failure_and_goes_on() {
        let mut project = Project::new();
        project.failing = vec![Project::slice(30)];
        let failed = project.dropped(30);
        let next = project.dropped(31);

        let swept = project.sweep(&[done_epic(&[30, 31])]);

        assert_eq!(swept.len(), 2);
        assert_eq!(
            swept[0].line(),
            format!(
                "epic #{EPIC}: #30's workspace not cleaned: workspace-drop failed: \
                 FAIL workspace-drop: exit 1"
            )
        );
        assert_eq!(
            swept[1].line(),
            format!("epic #{EPIC}: cleaned #31's workspace")
        );
        assert!(failed.is_dir());
        assert!(!next.exists());
    }
}

/// A ruling the Bookkeeper made at `secs` on question `question`, asking for a re-plan of `epic`.
fn replan_ruling(question: u64, epic: u64, secs: u64) -> RuledQuestion {
    use crate::domain::{InstanceName, Replan, RulingRecord};
    RuledQuestion {
        question: TicketId::from(question),
        raised_on: Some(TicketId::from(epic + 1)),
        asked: "Which lock?".into(),
        ruling: RulingRecord {
            text: "A file lock.".into(),
            by: RulingBy::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #9")),
            replan: Some(Replan {
                epic: TicketId::from(epic),
                scope: "add the lock's task".into(),
            }),
        },
        at: Some(at(secs)),
    }
}

/// A filed plan record on an epic, posted at `secs`.
fn record_at(secs: u64) -> crate::domain::EpicRecord {
    use crate::domain::plan::record::{FilingMark, PlanRecord};
    crate::domain::EpicRecord {
        record: PlanRecord {
            k: 1,
            design: crate::domain::BodyHash::of(&"Goal: epic 2".into()),
            dropped: Vec::new(),
            plan: "plan 1\n".to_owned(),
        },
        posted_at: Some(at(secs)),
        mark: Some(FilingMark {
            k: 1,
            graph: "ab".repeat(32).parse::<GraphHash>().expect("a digest"),
        }),
    }
}

/// The challenged epic #2, its task #3 being built, with `rulings` read and `launched` recorded.
fn ruled(rulings: Vec<RuledQuestion>, launched: Vec<PastLaunch>) -> Snapshot {
    Snapshot {
        rulings,
        launched,
        ..board_of(vec![epic_in(2, true, true, &[3])])
    }
}

#[test]
fn tick_launches_planning_for_a_replan_ruling() {
    let board = ruled(vec![replan_ruling(41, 2, 700)], Vec::new());
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);
    assert_eq!(
        epic_candidates(&board, &SpawnState::default()),
        [EpicCandidate {
            epic: TicketId::from(2),
            role: RoleName::from(PLANNING_ROLE),
            since: at(700),
        }],
        "it waits from the ruling, as a fresh signature waits from the signature"
    );

    // Of two due rulings, the older weighs it.
    let two = ruled(
        vec![replan_ruling(41, 2, 700), replan_ruling(43, 2, 400)],
        Vec::new(),
    );
    assert_eq!(
        epic_candidates(&two, &SpawnState::default())
            .first()
            .map(|candidate| candidate.since),
        Some(at(400))
    );

    // Only a Bookkeeper's ruling counts, and only on the epic its replan line names.
    let mut engineers = replan_ruling(41, 2, 700);
    engineers.ruling.by = RulingBy::Engineer;
    let others = ruled(vec![engineers, replan_ruling(42, 8, 700)], Vec::new());
    let ticked = plan(&others, &SpawnState::default(), Level::Green, settings(2));
    assert!(ticked.launches.is_empty(), "{:?}", launched(&ticked));
    assert_eq!(ticked.epics, [(TicketId::from(2), EpicSkip::BuiltByPhases)]);

    // A ruling with no time is not due: it fails closed.
    let mut untimed = replan_ruling(41, 2, 700);
    untimed.at = None;
    let untimed = ruled(vec![untimed], Vec::new());
    assert!(epic_candidates(&untimed, &SpawnState::default()).is_empty());

    // An unsigned epic and a done one launch nothing for it.
    let mut done = epic_in(2, true, true, &[3]);
    done.tasks[0].standing = Standing::Done;
    let held = Snapshot {
        rulings: vec![replan_ruling(41, 2, 700), replan_ruling(42, 4, 700)],
        ..board_of(vec![done, epic_in(4, false, true, &[5])])
    };
    let ticked = plan(&held, &SpawnState::default(), Level::Green, settings(2));
    assert!(ticked.launches.is_empty());
    assert_eq!(
        ticked.epics,
        [
            (TicketId::from(2), EpicSkip::Done),
            (TicketId::from(4), EpicSkip::Unsigned),
        ]
    );
}

#[test]
fn replan_planning_launched_once_per_ruling() {
    // The launch the first tick made is newer than the ruling: while it runs, it holds the epic.
    let board = ruled(
        vec![replan_ruling(41, 2, 700)],
        vec![past(PLANNING_ROLE, 2, 1, 800)],
    );
    let state = SpawnState {
        launches: vec![running("planning instance 1 on #2")],
        ..SpawnState::default()
    };
    let ticked = plan(&board, &state, Level::Green, settings(2));
    assert!(ticked.launches.is_empty());
    assert_eq!(ticked.epics, [(TicketId::from(2), EpicSkip::PlanningRuns)]);

    // Once it ended, the ruling is no longer due, filed or not.
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert!(ticked.launches.is_empty(), "{:?}", launched(&ticked));
    assert_eq!(ticked.epics, [(TicketId::from(2), EpicSkip::BuiltByPhases)]);

    // A newer ruling is due again: a planning launch older than it answers it not.
    let board = ruled(
        vec![replan_ruling(41, 2, 700), replan_ruling(45, 2, 900)],
        vec![past(PLANNING_ROLE, 2, 1, 800)],
    );
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);
}

/// The Engineer's answer `text`, given at `secs`, to question `question`: the re-plan question
/// zaf raised on `epic` for the ruling on `named` (I10).
fn answer_to_replan_question(
    question: u64,
    named: u64,
    epic: u64,
    text: &str,
    secs: u64,
) -> RuledQuestion {
    use crate::app::spawn::escalations::replan_question;
    use crate::domain::RulingRecord;
    RuledQuestion {
        question: TicketId::from(question),
        raised_on: Some(TicketId::from(epic)),
        asked: replan_question(TicketId::from(named)).as_str().into(),
        ruling: RulingRecord {
            text: text.into(),
            by: RulingBy::Engineer,
            replan: None,
        },
        at: Some(at(secs)),
    }
}

#[test]
fn an_engineers_answer_to_the_replan_question_replans_once_with_the_rulings_scope() {
    use crate::app::spawn::escalations::with_answered_replans;
    // The ruling on #41 asked a re-plan of #2 at 700; planning launched at 800 and filed nothing,
    // so zaf raised #50 on #2; the Engineer answers it at 900.
    let answered = |text: &str| {
        with_answered_replans(vec![
            replan_ruling(41, 2, 700),
            answer_to_replan_question(50, 41, 2, text, 900),
        ])
    };
    let first_run = || vec![past(PLANNING_ROLE, 2, 1, 800)];

    let rulings = answered("Re-plan #2 for: add the lock's task.");
    assert_eq!(
        rulings[1].ruling.replan, rulings[0].ruling.replan,
        "the answer carries the scope of the ruling its question names"
    );
    let board = ruled(rulings.clone(), first_run());
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);
    let due: Vec<TicketId> = due_replans(&board.epics[0], &board.rulings, &board.launched, &[])
        .iter()
        .map(|ruled| ruled.question)
        .collect();
    assert_eq!(due, [TicketId::from(50)], "the answer alone is due");

    // Once: a planning launch newer than the answer answers it, filed or not.
    let mut launched_since = first_run();
    launched_since.push(past(PLANNING_ROLE, 2, 2, 1000));
    let ticked = plan(
        &ruled(rulings, launched_since),
        &SpawnState::default(),
        Level::Green,
        settings(2),
    );
    assert!(ticked.launches.is_empty(), "{:?}", launched(&ticked));

    // Any other answer re-plans nothing.
    let declined = answered("No re-plan: the task goes on as it is.");
    assert_eq!(declined[1].ruling.replan, None);
    let ticked = plan(
        &ruled(declined, first_run()),
        &SpawnState::default(),
        Level::Green,
        settings(2),
    );
    assert!(ticked.launches.is_empty(), "{:?}", launched(&ticked));
}

#[test]
fn replan_waits_while_a_question_is_open_on_the_epic() {
    let mut board = ruled(vec![replan_ruling(41, 2, 700)], Vec::new());
    board.questioned.insert(TicketId::from(2));
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert!(ticked.launches.is_empty());
    assert_eq!(ticked.epics, [(TicketId::from(2), EpicSkip::Questioned)]);
    assert!(epic_candidates(&board, &SpawnState::default()).is_empty());

    board.questioned.clear();
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(
        launched(&ticked),
        ["planning instance 1 on #2"],
        "the question gone, it launches"
    );
}

#[test]
fn replan_leaves_the_stages_own_launches_as_they_are() {
    // A planned epic gets the challenger first, and a running challenger holds the re-plan.
    let rulings = vec![replan_ruling(41, 2, 700)];
    let planned = Snapshot {
        rulings: rulings.clone(),
        ..board_of(vec![epic_in(2, true, false, &[3])])
    };
    let ticked = plan(&planned, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["challenger instance 1 on #2"]);
    let state = SpawnState {
        launches: vec![running("challenger instance 1 on #2")],
        ..SpawnState::default()
    };
    let ticked = plan(&planned, &state, Level::Green, settings(2));
    assert_eq!(
        ticked.epics,
        [(TicketId::from(2), EpicSkip::ChallengerRuns)]
    );

    // Its challenger ended: the re-plan is planning's.
    let mut reported = epic_in(2, true, false, &[3]);
    reported.challengers = vec![None];
    let ended = Snapshot {
        launched: vec![past(CHALLENGER_ROLE, 2, 1, 600)],
        ..Snapshot {
            rulings: planned.rulings.clone(),
            ..board_of(vec![reported])
        }
    };
    let ticked = plan(&ended, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);

    // A signed epic with no task keeps its fresh planning, waiting from its signature.
    let mut fresh = epic_in(2, true, false, &[]);
    fresh.signature = Some(Signature::of(&fresh.body, at(100)));
    let fresh = Snapshot {
        rulings,
        ..board_of(vec![fresh])
    };
    assert_eq!(
        epic_candidates(&fresh, &SpawnState::default())
            .first()
            .map(|candidate| candidate.since),
        Some(at(100))
    );
}

#[test]
fn replan_facts_gathers_the_launches_the_run_and_the_records() {
    let mut untimed = record_at(0);
    untimed.posted_at = None;
    let mut epic = epic_in(2, true, true, &[3]);
    epic.records = vec![record_at(500), untimed];
    let ruling = replan_ruling(41, 2, 700);
    let launched = vec![
        past(PLANNING_ROLE, 2, 1, 300),
        past(PLANNING_ROLE, 2, 3, 900),
        past(PLANNING_ROLE, 2, 2, 800),
        past(CHALLENGER_ROLE, 2, 4, 950),
        past(PLANNING_ROLE, 8, 5, 990),
    ];
    let newest: Instance = "planning instance 3 on #2".parse().expect("an instance");
    let older: Instance = "planning instance 2 on #2".parse().expect("an instance");

    let runs = replan_facts(&epic, &ruling, &launched, std::slice::from_ref(&newest));
    assert_eq!(
        runs,
        ReplanFacts {
            ruled_at: Some(at(700)),
            planning_launches: vec![at(300), at(900), at(800)],
            planning_ended: false,
            plan_records: vec![at(500)],
        },
        "the epic's planning launches only, and its timed records"
    );
    assert_eq!(runs.state(), ReplanState::Launched);

    let ended = replan_facts(&epic, &ruling, &launched, std::slice::from_ref(&older));
    assert!(
        ended.planning_ended,
        "the newest after the ruling has ended"
    );
    assert_eq!(ended.state(), ReplanState::NotFiled);

    epic.records.push(record_at(1000));
    assert_eq!(
        replan_facts(&epic, &ruling, &launched, &[]).state(),
        ReplanState::Filed
    );
    assert_eq!(
        replan_facts(&epic, &ruling, &launched[..1], &[]),
        ReplanFacts {
            ruled_at: Some(at(700)),
            planning_launches: vec![at(300)],
            planning_ended: false,
            plan_records: vec![at(500), at(1000)],
        },
        "no planning launch after the ruling: nothing has ended"
    );
    assert_eq!(
        replan_facts(&epic_in(2, true, true, &[3]), &ruling, &launched[..1], &[]).state(),
        ReplanState::Due
    );
}

/// A ruling made at `secs` by `by` on question `question`, raised on `on`, with no re-plan line.
fn plain_ruling(question: u64, on: u64, by: RulingBy, secs: u64) -> RuledQuestion {
    use crate::domain::RulingRecord;
    RuledQuestion {
        question: TicketId::from(question),
        raised_on: Some(TicketId::from(on)),
        asked: "Which lock?".into(),
        ruling: RulingRecord {
            text: "A file lock.".into(),
            by,
            replan: None,
        },
        at: Some(at(secs)),
    }
}

/// The Bookkeeper's ruler, for a plain ruling.
fn bookkeeper() -> RulingBy {
    RulingBy::Bookkeeper(crate::domain::InstanceName::from(
        "bookkeeper instance 1 on #9",
    ))
}

/// The signed epic #2, signed at 100, with no task: its planning run, launched at 200, ended at
/// 300 by its exit marker and filed nothing. `rulings` are read and `launched` recorded beside it.
fn planned_nothing(rulings: Vec<RuledQuestion>, launched: Vec<PastLaunch>) -> Snapshot {
    let mut epic = epic_in(2, true, false, &[]);
    epic.signature = Some(Signature::of(&epic.body, at(100)));
    epic.planned_at = Some(at(300));
    let mut launched = launched;
    launched.insert(0, past(PLANNING_ROLE, 2, 1, 200));
    Snapshot {
        rulings,
        launched,
        ..board_of(vec![epic])
    }
}

#[test]
fn tick_plans_again_after_a_ruling_on_a_planners_question() {
    // The Engineer's ruling on a question raised on the epic, newer than the run's end.
    let board = planned_nothing(
        vec![plain_ruling(41, 2, RulingBy::Engineer, 400)],
        Vec::new(),
    );
    let signature = board.epics[0].signature.clone();
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);
    assert_eq!(
        epic_candidates(&board, &SpawnState::default()),
        [EpicCandidate {
            epic: TicketId::from(2),
            role: RoleName::from(PLANNING_ROLE),
            since: at(400),
        }],
        "it waits from the ruling"
    );
    assert_eq!(board.epics[0].signature, signature, "the signature is kept");

    // The Bookkeeper's ruling counts alike.
    let board = planned_nothing(vec![plain_ruling(41, 2, bookkeeper(), 400)], Vec::new());
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);

    // So does one on a question raised on one of the epic's tickets.
    let mut board = planned_nothing(
        vec![plain_ruling(41, 3, RulingBy::Engineer, 400)],
        Vec::new(),
    );
    board.epics[0].tasks = epic_in(2, true, false, &[3]).tasks;
    let epic = &board.epics[0];
    assert_eq!(
        plan_again_rulings(epic, at(100), &board.rulings, &board.launched, &[]).len(),
        1
    );
}

#[test]
fn ruling_clears_planned_nothing_with_the_bookkeeper_off() {
    // The Engineer's ruling clears it; the tick reads it whatever the Bookkeeper's switch.
    let board = planned_nothing(
        vec![plain_ruling(41, 2, RulingBy::Engineer, 400)],
        Vec::new(),
    );
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);
}

#[test]
fn ruling_clears_planned_nothing_with_the_bookkeeper_on() {
    let board = planned_nothing(vec![plain_ruling(41, 2, bookkeeper(), 400)], Vec::new());
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);
}

#[test]
fn tick_skips_an_epic_with_no_ruling_since_its_planning_run() {
    let skipped = |board: &Snapshot| {
        let ticked = plan(board, &SpawnState::default(), Level::Green, settings(2));
        assert!(ticked.launches.is_empty(), "{:?}", launched(&ticked));
        assert_eq!(
            ticked.epics,
            [(TicketId::from(2), EpicSkip::PlannedNothing)]
        );
    };
    // No ruling at all.
    skipped(&planned_nothing(Vec::new(), Vec::new()));
    // A ruling before the run's end: the run had it.
    skipped(&planned_nothing(
        vec![plain_ruling(41, 2, RulingBy::Engineer, 250)],
        Vec::new(),
    ));
    // A ruling at the run's end exactly is not newer.
    skipped(&planned_nothing(
        vec![plain_ruling(41, 2, RulingBy::Engineer, 300)],
        Vec::new(),
    ));
    // A ruling on a question raised elsewhere, or on none.
    let mut nowhere = plain_ruling(42, 2, RulingBy::Engineer, 400);
    nowhere.raised_on = None;
    skipped(&planned_nothing(
        vec![plain_ruling(41, 8, RulingBy::Engineer, 400), nowhere],
        Vec::new(),
    ));
    // A ruling with no time fails closed.
    let mut untimed = plain_ruling(41, 2, RulingBy::Engineer, 400);
    untimed.at = None;
    skipped(&planned_nothing(vec![untimed], Vec::new()));

    // With no exit marker, the run's launch stands in for its end.
    let mut board = planned_nothing(
        vec![plain_ruling(41, 2, RulingBy::Engineer, 250)],
        Vec::new(),
    );
    board.epics[0].planned_at = None;
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);
    // An exit marker older than the run's launch is an earlier run's: the launch stands in.
    board.epics[0].planned_at = Some(at(150));
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);
}

#[test]
fn plan_again_launched_once_per_ruling() {
    let ruling = vec![plain_ruling(41, 2, RulingBy::Engineer, 400)];
    // While the launch the first tick made runs, it holds the epic.
    let mut board = planned_nothing(ruling, vec![past(PLANNING_ROLE, 2, 2, 500)]);
    let state = SpawnState {
        launches: vec![running("planning instance 2 on #2")],
        ..SpawnState::default()
    };
    let ticked = plan(&board, &state, Level::Green, settings(2));
    assert!(ticked.launches.is_empty());
    assert_eq!(ticked.epics, [(TicketId::from(2), EpicSkip::PlanningRuns)]);

    // Ended and again filing nothing, with no ruling newer than its end: skipped as today.
    board.epics[0].planned_at = Some(at(600));
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert!(ticked.launches.is_empty(), "{:?}", launched(&ticked));
    assert_eq!(
        ticked.epics,
        [(TicketId::from(2), EpicSkip::PlannedNothing)]
    );
    // Even with no exit marker, the launch newer than the ruling answers it.
    board.epics[0].planned_at = None;
    assert!(epic_candidates(&board, &SpawnState::default()).is_empty());

    // A newer ruling launches once more.
    board
        .rulings
        .push(plain_ruling(45, 2, RulingBy::Engineer, 700));
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);
}

#[test]
fn plan_again_ignores_an_untrusted_ruling() {
    // A Bookkeeper mark from a login that is not trusted is not read (D12): the board hands the
    // tick a plain ruling with no re-plan line, so its forged `replan #8` launches nothing on #8,
    // and on #2 it counts only as the ruling of the question raised there.
    let forged = plain_ruling(41, 2, RulingBy::Engineer, 400);
    let mut board = planned_nothing(vec![forged], Vec::new());
    board.epics.push(epic_in(8, true, true, &[9]));
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);
    assert_eq!(ticked.epics, [(TicketId::from(8), EpicSkip::BuiltByPhases)]);

    // A ruling rulings.cached does not list is no fact of the tick's: with none, none launches.
    let board = planned_nothing(Vec::new(), Vec::new());
    assert!(epic_candidates(&board, &SpawnState::default()).is_empty());
}

#[test]
fn plan_again_leaves_a_replan_ruling_to_replan_launch() {
    // A Bookkeeper ruling with a replan line on the epic whose planning filed nothing is the
    // re-plan launch's: it launches planning once, and the plan-again rule counts it not.
    let mut replan = replan_ruling(41, 2, 400);
    replan.raised_on = Some(TicketId::from(2));
    let board = planned_nothing(vec![replan], Vec::new());
    let epic = &board.epics[0];
    assert!(plan_again_rulings(epic, at(100), &board.rulings, &board.launched, &[]).is_empty());
    assert_eq!(
        due_replans(epic, &board.rulings, &board.launched, &[]).len(),
        1
    );
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);
    assert_eq!(epic_candidates(&board, &SpawnState::default()).len(), 1);
}

#[test]
fn plan_again_waits_while_a_question_is_open_on_the_epic() {
    let mut board = planned_nothing(
        vec![plain_ruling(41, 2, RulingBy::Engineer, 400)],
        Vec::new(),
    );
    board.questioned.insert(TicketId::from(2));
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert!(ticked.launches.is_empty());
    assert_eq!(ticked.epics, [(TicketId::from(2), EpicSkip::Questioned)]);

    board.questioned.clear();
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(
        launched(&ticked),
        ["planning instance 1 on #2"],
        "the question gone, it launches"
    );
}

#[test]
fn plans_again_wants_a_due_ruling_newer_than_the_run() {
    assert!(plans_again(at(300), Some(at(400)), ReplanState::Due));
    assert!(!plans_again(at(300), Some(at(300)), ReplanState::Due));
    assert!(!plans_again(at(300), Some(at(200)), ReplanState::Due));
    assert!(!plans_again(at(300), None, ReplanState::Due));
    assert!(!plans_again(at(300), Some(at(400)), ReplanState::Launched));
    assert!(!plans_again(at(300), Some(at(400)), ReplanState::NotFiled));
    assert!(!plans_again(at(300), Some(at(400)), ReplanState::Filed));
}

/// `board`'s first epic with a plan-again mark posted at `seconds`.
fn marked(mut board: Snapshot, seconds: u64) -> Snapshot {
    board.epics[0].plan_again = Some(crate::domain::PlanAgain {
        at: at(seconds),
        note: None,
    });
    board
}

#[test]
fn plan_again_launches_planning_once() {
    // A mark newer than the run that filed nothing launches planning, waiting since the mark.
    let mut board = marked(planned_nothing(Vec::new(), Vec::new()), 400);
    assert_eq!(
        epic_candidates(&board, &SpawnState::default()),
        [EpicCandidate {
            epic: TicketId::from(2),
            role: RoleName::from(PLANNING_ROLE),
            since: at(400),
        }]
    );

    // The launch it made answers the mark: nothing more, however that run ended.
    board.launched.push(past(PLANNING_ROLE, 2, 2, 500));
    let ticked = plan(&board, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(
        ticked.epics,
        [(TicketId::from(2), EpicSkip::PlannedNothing)]
    );

    // A newer mark launches once more.
    let ticked = plan(
        &marked(board, 700),
        &SpawnState::default(),
        Level::Green,
        settings(2),
    );
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);

    // A mark older than the last run launches nothing.
    let old = marked(planned_nothing(Vec::new(), Vec::new()), 150);
    assert!(epic_candidates(&old, &SpawnState::default()).is_empty());

    // An epic built by its phases plans again for a mark too.
    let built = marked(board_of(vec![epic_in(2, true, true, &[3])]), 400);
    let ticked = plan(&built, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(launched(&ticked), ["planning instance 1 on #2"]);

    // An open question on the epic still holds it.
    let mut asked = marked(planned_nothing(Vec::new(), Vec::new()), 400);
    asked.questioned.insert(TicketId::from(2));
    let ticked = plan(&asked, &SpawnState::default(), Level::Green, settings(2));
    assert_eq!(ticked.epics, [(TicketId::from(2), EpicSkip::Questioned)]);
}

#[test]
fn plan_again_mark_read_only_from_a_trusted_login() {
    use crate::ports::Board as _;

    let board = crate::fakes::FakeBoard::default();
    board.add_epic(2.into(), "release");
    let read = || crate::app::plan::again::read_plan_again(&board, 2.into()).expect("read");
    let mark = crate::domain::PLAN_AGAIN_MARK;

    board.comment_as(2.into(), "stranger", &format!("{mark}\nPlan it again."));
    assert_eq!(read(), None, "a stranger's mark is not read");

    board
        .comment(2.into(), &format!("{mark}\nThe scope grew."))
        .expect("posted");
    let note = read().expect("the board's own mark").note;
    assert_eq!(note, Some("The scope grew.".into()));

    // A later stranger's mark does not replace the trusted one.
    board.comment_as(2.into(), "stranger", mark);
    assert_eq!(read().expect("still read").note, note);
}

/// A selection standing in for `done_epics`: epics with a done task, none open and no question.
fn all_done(epics: &[EpicTasks]) -> Vec<TicketId> {
    epics
        .iter()
        .filter(|epic| epic.done > 0 && epic.open == 0 && !epic.questions_open)
        .map(|epic| epic.epic)
        .collect()
}

/// A board on which no epic depends on anything open.
fn no_dependency(_: TicketId) -> Result<Vec<TicketId>, PortError> {
    Ok(Vec::new())
}

/// A signed, challenged epic whose one task is done.
fn finished_epic(id: u64, task: u64) -> Epic {
    let mut epic = epic_in(id, true, true, &[task]);
    epic.tasks[0].standing = Standing::Done;
    epic
}

#[test]
fn tick_closes_an_epic_whose_tasks_are_all_done() {
    let epics = [finished_epic(1, 10), epic_in(2, true, true, &[20])];
    let asked = std::cell::RefCell::new(Vec::new());

    let closed = close_done(
        &epics,
        &BTreeSet::new(),
        &all_done,
        &no_dependency,
        &|epic| {
            asked.borrow_mut().push(epic);
            Ok(())
        },
    );

    assert_eq!(*asked.borrow(), vec![TicketId::from(1)]);
    let lines: Vec<String> = closed.iter().map(Closing::line).collect();
    assert_eq!(lines, vec!["closed epic #1: every task done"]);

    // A question open on one of its tasks reaches the selection.
    let questioned = BTreeSet::from([TicketId::from(10)]);
    let asked_of = close_done(&epics, &questioned, &all_done, &no_dependency, &|_| Ok(()));
    assert!(asked_of.is_empty());
}

#[test]
fn tick_goes_on_when_close_epic_fails() {
    let epics = [finished_epic(1, 10), finished_epic(2, 20)];
    let refused = || PortError::Rejected("no".to_owned());

    let closed = close_done(
        &epics,
        &BTreeSet::new(),
        &all_done,
        &no_dependency,
        &|epic| {
            if epic == TicketId::from(1) {
                Err(refused())
            } else {
                Ok(())
            }
        },
    );

    let lines: Vec<String> = closed.iter().map(Closing::line).collect();
    assert_eq!(
        lines,
        vec![
            format!("could not close epic #1: {}", refused()),
            "closed epic #2: every task done".to_owned(),
        ]
    );
}

#[test]
fn done_epic_with_an_open_dependency_is_not_closed() {
    let epics = [finished_epic(1, 10), finished_epic(2, 20)];
    let asked = std::cell::RefCell::new(Vec::new());
    let open = |epic| {
        Ok(if epic == TicketId::from(1) {
            vec![TicketId::from(7), TicketId::from(9)]
        } else {
            Vec::new()
        })
    };

    let closed = close_done(&epics, &BTreeSet::new(), &all_done, &open, &|epic| {
        asked.borrow_mut().push(epic);
        Ok(())
    });

    assert_eq!(*asked.borrow(), vec![TicketId::from(2)]);
    let lines: Vec<String> = closed.iter().map(Closing::line).collect();
    assert_eq!(
        lines,
        vec![
            "epic #1 is not closed: it depends on #7, #9, still open",
            "closed epic #2: every task done",
        ]
    );
}

#[test]
fn done_epic_whose_dependencies_cannot_be_read_is_not_closed() {
    let epics = [finished_epic(1, 10)];
    let unread = |_| Err(PortError::Rejected("no".to_owned()));

    let closed = close_done(&epics, &BTreeSet::new(), &all_done, &unread, &|_| {
        panic!("no close is asked")
    });

    assert!(matches!(closed[0].outcome, Err(Unclosed::Failed(_))));
}
