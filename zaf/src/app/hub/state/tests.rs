use std::time::{Duration, SystemTime};

use super::*;
use crate::app::spawn::tick::PlannedLaunch;
use crate::domain::{InstanceNumber, RoleName, Ticket};
use crate::fakes::{FakeBoard, FakeForge, FakeVcs};

mod line;

const EPIC: u64 = 100;

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

/// A task body that follows the template.
fn body() -> &'static str {
    "Goal: do it\nOwned paths: src/\nInterfaces: none\nDesign pages: none\n\
     Acceptance:\n  - it works\nTests: it_works\nSecurity trigger: no\n\
     Model: sonnet\nSize: S\nBlocked by: —\n"
}

/// A task of the epic in `state`.
fn task(number: u64, title: &str, state: TicketState) -> Ticket {
    Ticket {
        id: TicketId::from(number),
        epic: Some(TicketId::from(EPIC)),
        title: title.into(),
        body: body().into(),
        state: Some(state),
        url: format!("https://board.invalid/tickets/{number}").into(),
        kind: None,
    }
}

fn instance(role: &str, number: u32) -> Instance {
    Instance {
        role: RoleName::from(role),
        epic: TicketId::from(EPIC),
        number: InstanceNumber::from(number),
    }
}

fn alive(_: &Holder) -> bool {
    true
}

/// What every test reads: the board, nothing on the forge, and the state folder.
struct World {
    board: FakeBoard,
    forge: FakeForge,
    vcs: FakeVcs,
    dir: tempfile::TempDir,
    records: SliceRecords,
    prices: PriceTable,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let board = FakeBoard::default();
        board.add_challenged_epic(TicketId::from(EPIC), "The hub");
        Self {
            records: SliceRecords::in_state_dir(dir.path()),
            board,
            forge: FakeForge::default(),
            vcs: FakeVcs::default(),
            prices: PriceTable::default(),
            dir,
        }
    }

    /// The inputs of a read at `now`, which a test may change before it gathers.
    fn inputs(&self, now: SystemTime) -> StateInputs<'_> {
        StateInputs {
            lists: None,
            project: "example",
            root: self.dir.path(),
            state_dir: self.dir.path(),
            board: Ok(&self.board),
            forge: Some(&self.forge),
            vcs: Some(&self.vcs),
            records: &self.records,
            ledger: &[],
            prices: &self.prices,
            pull_base: Some("https://forge.invalid/example/repo/pulls/"),
            alive: &alive,
            now,
            places: None,
            gathered: None,
            releases: None,
        }
    }

    fn gather(&self, now: SystemTime) -> ProjectState {
        gather_state(&self.inputs(now))
    }
}

fn write_trace(world: &World, lines: &[&str]) {
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(
        world
            .dir
            .path()
            .join(crate::app::schedule::ticks::TICKS_FILE),
        text,
    )
    .expect("the trace");
}

#[test]
fn hub_state_carries_the_last_tick_result() {
    let world = World::new();
    assert_eq!(world.gather(at(1_000)).last_tick, None, "no trace, no tick");

    let ran = r#"{"at":"1970-01-01T00:01:40Z"}"#;
    let failed = r#"{"at":"1970-01-01T00:03:20Z","error":"the board is unreachable"}"#;
    let failed_again = r#"{"at":"1970-01-01T00:05:00Z","error":"the board is unreachable"}"#;
    write_trace(&world, &[ran, failed, failed_again]);

    let state = world.gather(at(1_000));
    let tick = state.last_tick.expect("the last tick");
    assert_eq!(tick.at, "1970-01-01T00:05:00Z");
    assert_eq!(tick.failure.as_deref(), Some("the board is unreachable"));
    assert_eq!(tick.failed_in_a_row, 2);
    assert!(
        state
            .problems
            .iter()
            .any(|problem| problem.kind == ProblemKind::TickFailed),
        "{:?}",
        state.problems
    );

    let ran_again = r#"{"at":"1970-01-01T00:06:40Z"}"#;
    write_trace(&world, &[ran, failed, failed_again, ran_again]);
    let state = world.gather(at(1_000));
    let tick = state.last_tick.expect("the last tick");
    assert_eq!((tick.failure, tick.failed_in_a_row), (None, 0));
    assert!(
        state
            .problems
            .iter()
            .all(|problem| problem.kind != ProblemKind::TickFailed)
    );
}

#[test]
fn epics_with_stage_and_groups() {
    let world = World::new();
    world.board.add_ticket(task(1, "Read", TicketState::Done));
    world.board.add_ticket(task(2, "Write", TicketState::Ready));
    world.board.add_ticket(task(3, "Serve", TicketState::Ready));
    world.board.add_ticket(task(4, "Loose", TicketState::Ready));
    for number in [1, 2] {
        world.board.set_group(TicketId::from(number), "state");
    }
    world.board.set_group(TicketId::from(3), "http");

    let state = world.gather(at(1_000));

    assert_eq!(state.reason, None);
    assert_eq!(state.project, "example");
    assert_eq!(state.epics.len(), 1);
    let epic = &state.epics[0];
    assert_eq!(epic.number, EPIC);
    assert_eq!(epic.title, "The hub");
    assert_eq!(epic.stage, EpicStage::Challenged);
    assert_eq!((epic.done, epic.total), (1, 4));
    assert_eq!(
        epic.groups,
        [
            GroupState {
                name: "http".to_owned(),
                done: 0,
                total: 1
            },
            GroupState {
                name: "state".to_owned(),
                done: 1,
                total: 2
            },
        ]
    );
    assert_eq!(epic.dollars, 0.0);
}

/// The every-task-dropped problems the hub reads from `world`.
fn dropped_problems(world: &World) -> Vec<Problem> {
    world
        .gather(at(1_000))
        .problems
        .into_iter()
        .filter(|problem| problem.kind == ProblemKind::EveryTaskDropped)
        .collect()
}

#[test]
fn hub_reports_every_task_dropped_epic() {
    let world = World::new();
    world.board.add_ticket(task(1, "Read", TicketState::Ready));
    world.board.add_ticket(task(2, "Write", TicketState::Ready));
    for number in [1, 2] {
        world.board.close_not_planned(TicketId::from(number));
    }

    let problems = dropped_problems(&world);

    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].detail, "epic #100 The hub: every task dropped");
    assert_eq!((&problems[0].fix, problems[0].verb), (&None, None));
    let json = serde_json::to_value(&problems[0]).expect("json");
    assert_eq!(json["kind"], "every_task_dropped");
}

#[test]
fn hub_reports_no_problem_for_one_done_rest_dropped() {
    let world = World::new();
    world.board.add_ticket(task(1, "Read", TicketState::Done));
    world.board.add_ticket(task(2, "Write", TicketState::Ready));
    world.board.close_not_planned(TicketId::from(2));

    assert_eq!(dropped_problems(&world), []);
}

#[test]
fn hub_reports_no_problem_for_epic_without_tasks() {
    let world = World::new();

    assert_eq!(dropped_problems(&world), []);
}

#[test]
fn epic_release_read_from_body() {
    let world = World::new();
    world
        .board
        .set_body(TicketId::from(EPIC), "Release: 0.5.2\n\nGoal: one.");

    let state = world.gather(at(1_000));

    assert_eq!(state.epics[0].release.as_deref(), Some("0.5.2"));
}

#[test]
fn epic_without_release_line_is_none() {
    let world = World::new();
    world
        .board
        .set_body(TicketId::from(EPIC), "Goal: one.\nRelease: 0.5.2");

    let state = world.gather(at(1_000));

    assert_eq!(state.epics[0].release, None);
}

#[test]
fn queue_states() {
    let world = World::new();
    world
        .board
        .add_ticket(task(1, "Ready one", TicketState::Ready));
    world
        .board
        .add_ticket(task(2, "Claimed one", TicketState::Ready));
    world
        .board
        .add_ticket(task(3, "Blocked one", TicketState::Blocked));
    world
        .board
        .add_ticket(task(4, "Asked one", TicketState::Question));
    world
        .board
        .add_ticket(task(5, "Done one", TicketState::Done));
    world
        .board
        .claim(TicketId::from(2), &instance("programmer", 7))
        .expect("claims");
    // A pull request recorded for the claimed task.
    std::fs::create_dir_all(world.dir.path().join("slices")).expect("slices");

    let state = world.gather(at(1_000));

    let queue: Vec<(u64, TicketState)> = state
        .queue
        .iter()
        .map(|task| (task.number, task.state))
        .collect();
    assert_eq!(
        queue,
        [
            (1, TicketState::Ready),
            (2, TicketState::Claimed),
            (3, TicketState::Blocked),
            (4, TicketState::Question),
        ],
        "a done task is not in the queue"
    );
    let ready = &state.queue[0];
    assert_eq!(ready.epic, EPIC);
    assert_eq!(
        ready.issue_url.as_deref(),
        Some("https://board.invalid/tickets/1")
    );
    assert_eq!(ready.phase, None);
    assert_eq!(ready.instance, None);
    let claimed = &state.queue[1];
    assert_eq!(
        claimed.instance.as_deref(),
        Some("programmer instance 7 on #100")
    );
    assert_eq!(claimed.phase.as_deref(), Some("claim"));
    assert_eq!(
        claimed.issue_url.as_deref(),
        Some("https://board.invalid/tickets/2")
    );
    assert_eq!(claimed.pull_request, None);
    assert_eq!(claimed.pull_request_url, None);
}

#[test]
fn running_instance() {
    let world = World::new();
    world
        .board
        .add_ticket(task(2, "Claimed one", TicketState::Ready));
    let programmer = instance("programmer", 7);
    world
        .board
        .claim(TicketId::from(2), &programmer)
        .expect("claims");
    let holder = Holder {
        pid: 4242,
        start: "1000".to_owned(),
    };
    let folder = runs::reserve(
        world.dir.path(),
        &PlannedLaunch {
            instance: programmer,
        },
        &holder,
        "2026-10-28T01:00:00Z",
    )
    .expect("reserves");
    runs::mark_started(&folder, "2026-10-28T01:00:10Z").expect("starts");
    let started = humantime::parse_rfc3339("2026-10-28T01:00:10Z").expect("time");

    let state = world.gather(started + Duration::from_secs(95));

    assert_eq!(state.instances.len(), 1);
    let running = &state.instances[0];
    assert_eq!(running.instance, "programmer instance 7 on #100");
    assert_eq!(running.role, "programmer");
    assert_eq!(running.task, Some(2));
    assert_eq!(running.phase.as_deref(), Some("claim"));
    assert_eq!(running.run_seconds, Some(95));
    assert_eq!(running.last_tool_call, None);

    let dead = gather_state(&StateInputs {
        alive: &|_| false,
        ..world.inputs(started)
    });
    assert!(dead.instances.is_empty(), "a dead process is not running");
    assert!(
        state.orphaned.is_empty(),
        "a running instance's claim is its own"
    );
    assert_eq!(
        dead.orphaned,
        [OrphanedClaim {
            task: 2,
            instance: "programmer instance 7 on #100".to_owned(),
        }],
        "the claim of an instance that ended is orphaned, as `zaf status` reads it"
    );
}

#[test]
fn unreachable_board_reason() {
    const MANIFEST: &str = "[project]\nname = \"example\"\n\n[board]\nkind = \"forgejo-issues\"\n\
        repo = \"example/tracker\"\nurl = \"http://forgejo.invalid\"\n\
        token_env = \"TEST_HUB_STATE_TOKEN\"\n";
    assert!(
        std::env::var_os("TEST_HUB_STATE_TOKEN").is_none(),
        "the test's variable is never set"
    );
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join(".zaf.toml"), MANIFEST).expect("manifest");

    let state = gather_project(dir.path(), at(1_000));

    let reason = state.reason.expect("a reason");
    assert!(reason.contains("TEST_HUB_STATE_TOKEN"), "{reason}");
    assert!(state.epics.is_empty() && state.queue.is_empty());
    assert_eq!(state.project, "example");
    assert_eq!(state.root, dir.path());

    // A project with no manifest is a project with a reason too.
    let bare = tempfile::tempdir().expect("tempdir");
    let state = gather_project(bare.path(), at(1_000));
    assert!(state.reason.expect("a reason").contains("manifest"));
}

#[test]
fn hub_reports_one_problem_for_all_stale_profiles() {
    const MANIFEST: &str = "[project]\nname = \"example\"\n\n[board]\nkind = \"forgejo-issues\"\n\
        repo = \"example/tracker\"\nurl = \"http://forgejo.invalid\"\n\
        token_env = \"TEST_HUB_STATE_TOKEN\"\n\n\
        [runners.claude]\ncommand = \"true\"\n\n\
        [roles.team]\nmodel = \"opus\"\neffort = \"xhigh\"\nprofile = \"build\"\nturns = 5\nbatch = 2\n\n\
        [roles.programmer]\nmodel = \"sonnet\"\neffort = \"high\"\nprofile = \"lean\"\nturns = 5\nbatch = 2\n";
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join(".zaf.toml"), MANIFEST).expect("manifest");
    // Both profiles have a home and no stamp: both are stale.
    for name in ["build", "lean"] {
        std::fs::create_dir_all(dir.path().join(".zaf/profiles").join(name)).expect("home");
    }

    let state = gather_project(dir.path(), at(1_000));

    let profiles: Vec<&Problem> = state
        .problems
        .iter()
        .filter(|problem| problem.kind == ProblemKind::Profile)
        .collect();
    assert_eq!(profiles.len(), 1, "{:?}", state.problems);
    let problem = profiles[0];
    assert_eq!(
        problem.detail,
        "profiles lean and build have no stamp: run zaf profile init"
    );
    assert_eq!(
        problem.fix.as_deref(),
        Some(format!("cd {} && zaf profile init", dir.path().display()).as_str())
    );
}

#[test]
fn the_value_serializes_with_its_documented_names() {
    let world = World::new();
    world
        .board
        .add_ticket(task(2, "Claimed one", TicketState::Ready));
    world
        .board
        .claim(TicketId::from(2), &instance("programmer", 7))
        .expect("claims");

    let state = world.gather(at(1_000));
    let json: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&state).expect("serializes")).expect("json");

    let names = |value: &serde_json::Value| -> Vec<String> {
        value
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect()
    };
    for key in [
        "project",
        "root",
        "gathered_at",
        "reason",
        "epics",
        "queue",
        "instances",
        "watch",
        "last_tick",
    ] {
        assert!(json.get(key).is_some(), "{key} in {:?}", names(&json));
    }
    assert_eq!(json["gathered_at"], "1970-01-01T00:16:40Z");
    assert!(json["reason"].is_null());
    // No scheduler runs and no tick has run: the watch reads as down, with nothing else to say.
    assert_eq!(
        json["watch"],
        serde_json::json!({
            "running": false, "pid": null, "since": null, "zaf": null, "version": null,
            "last_tick": null,
        })
    );
    assert!(json["last_tick"].is_null());
    let epic = &json["epics"][0];
    for key in [
        "number", "title", "stage", "release", "done", "total", "dollars", "groups",
    ] {
        assert!(epic.get(key).is_some(), "{key} in {:?}", names(epic));
    }
    assert_eq!(epic["stage"], "challenged");
    assert!(epic["release"].is_null());
    let queued = &json["queue"][0];
    for key in [
        "number",
        "title",
        "epic",
        "state",
        "group",
        "instance",
        "phase",
        "issue_url",
        "pull_request",
        "pull_request_url",
    ] {
        assert!(queued.get(key).is_some(), "{key} in {:?}", names(queued));
    }
    assert_eq!(queued["state"], "claimed");

    let unreachable = ProjectState {
        reason: Some("the board cannot be reached: no token".to_owned()),
        ..state.clone()
    };
    let json = serde_json::to_value(&unreachable).expect("serializes");
    assert_eq!(json["reason"], "the board cannot be reached: no token");
    let instance_keys = [
        "instance",
        "role",
        "task",
        "number",
        "title",
        "phase",
        "run_seconds",
        "last_tool_call",
    ];
    let sample = serde_json::to_value(InstanceState {
        instance: "team instance 1 on #1".to_owned(),
        role: "team".to_owned(),
        task: None,
        number: None,
        title: None,
        phase: None,
        run_seconds: None,
        last_tool_call: None,
    })
    .expect("serializes");
    for key in instance_keys {
        assert!(sample.get(key).is_some(), "{key}");
    }
}

#[test]
fn a_queue_task_shows_its_place_not_its_label() {
    use crate::app::actions::ActionName;
    use crate::domain::schedule::{Place, WaitingOn};

    let world = World::new();
    world
        .board
        .add_ticket(task(1, "Blocked by hand", TicketState::Blocked));
    world
        .board
        .add_ticket(task(2, "Ready by hand", TicketState::Ready));
    world
        .board
        .add_ticket(task(3, "Merged, not yet labelled", TicketState::Claimed));
    world
        .board
        .add_ticket(task(4, "Not placed", TicketState::Question));
    let lane = Place::InLane {
        next: ActionName::from("implement"),
        since: at(10),
    };
    let places: Places = [
        (TicketId::from(1), lane),
        (
            TicketId::from(2),
            Place::Waiting([WaitingOn::Ticket(TicketId::from(1))].into()),
        ),
        (TicketId::from(3), Place::Done),
    ]
    .into();

    let state = gather_state(&StateInputs {
        places: Some(&places),
        ..world.inputs(at(1_000))
    });

    let queue: Vec<(u64, TicketState)> = state
        .queue
        .iter()
        .map(|task| (task.number, task.state))
        .collect();
    // #1 is in the lane, #2 waits on #1, #3 is done by its merge, and #4 keeps its label's word.
    assert_eq!(
        queue,
        [
            (1, TicketState::Ready),
            (2, TicketState::Blocked),
            (4, TicketState::Question),
        ]
    );
}

#[test]
fn the_hub_shows_the_scheduler_from_its_lock() {
    let world = World::new();
    let me = Holder {
        pid: 4242,
        start: "123456".to_owned(),
    };
    let (lock, _) = crate::app::schedule::lock::SchedulerLock::take(
        world.dir.path(),
        &me,
        "0.3.1",
        "0.4.0",
        at(1_000),
    )
    .expect("the scheduler's lock");

    // `alive` says every process lives: the lock names a running scheduler.
    let state = world.gather(at(2_000));

    assert_eq!(
        state.watch,
        Some(WatchState {
            end: None,
            running: true,
            pid: Some(4242),
            since: Some("1970-01-01T00:16:40Z".to_owned()),
            zaf: Some("0.3.1".to_owned()),
            version: Some("0.4.0".to_owned()),
            last_tick: None,
        })
    );

    // Stopped, it clears its line, and the hub shows it down.
    lock.release();
    let state = world.gather(at(3_000));
    assert_eq!(state.watch.map(|watch| watch.running), Some(false));
}

// The machine state: every project on a zaf home's list, read apart under one bound.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use super::machine::{Reader, gather_machine_with};
use crate::app::projects::Projects;
use crate::domain::{Budget, Units};

/// A project folder with a manifest, on the list of `home`.
fn listed(parent: &Path, home: &Path, name: &str) -> PathBuf {
    let root = parent.join(name);
    std::fs::create_dir_all(&root).expect("project folder");
    std::fs::write(root.join(".zaf.toml"), "").expect("manifest");
    let root = std::fs::canonicalize(root).expect("canonical");
    Projects::add(home, &root).expect("add");
    root
}

/// A project read that found `running` instances.
fn read_with(root: &Path, now: SystemTime, running: usize) -> ProjectState {
    let name = root.file_name().expect("name").to_string_lossy();
    let mut state = unreadable(root, now, String::new());
    state.reason = None;
    state.instances = (0..running)
        .map(|number| InstanceState {
            instance: format!("programmer instance {number} on #{EPIC}"),
            role: "programmer".to_owned(),
            task: None,
            number: None,
            title: None,
            phase: None,
            run_seconds: None,
            last_tool_call: None,
        })
        .collect();
    state.epics = vec![EpicState {
        number: EPIC,
        title: format!("The epic of {name}"),
        stage: EpicStage::Challenged,
        half_filed: false,
        release: None,
        url: None,
        done: 0,
        total: 1,
        dollars: 0.0,
        groups: Vec::new(),
        line_state: LineState::NotStarted,
        line_question: None,
        hold: None,
        tasks: Vec::new(),
    }];
    state
}

fn machine(home: &Path, bound: Duration, reader: Arc<Reader>) -> MachineState {
    gather_machine_with(
        home,
        at(1_000),
        bound,
        Units::default(),
        Budget::default(),
        reader,
    )
}

#[test]
fn machine_holds_every_project() {
    let dir = tempfile::tempdir().expect("temp");
    let home = dir.path().join("home");
    let alpha = listed(dir.path(), &home, "alpha");
    let beta = listed(dir.path(), &home, "beta");

    let state = machine(
        &home,
        Duration::from_secs(10),
        Arc::new(|root, now| read_with(root, now, 0)),
    );

    let roots: Vec<_> = state.projects.iter().map(|project| &project.root).collect();
    assert_eq!(roots, [&alpha, &beta], "in the order they joined");
    assert!(
        state
            .projects
            .iter()
            .all(|project| !project.missing && project.reason.is_none())
    );
    assert_eq!(state.projects[0].epics[0].title, "The epic of alpha");
    assert_eq!(state.projects[1].epics[0].title, "The epic of beta");
    assert_eq!(state.machine.projects, 2);
}

#[test]
fn missing_project_kept() {
    let dir = tempfile::tempdir().expect("temp");
    let home = dir.path().join("home");
    let fine = listed(dir.path(), &home, "fine");
    let gone = listed(dir.path(), &home, "gone");
    // A gone folder is dropped from the list on read (D49); a gone manifest stays, as missing.
    std::fs::remove_file(gone.join(".zaf.toml")).expect("remove the manifest");
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&reads);

    let state = machine(
        &home,
        Duration::from_secs(10),
        Arc::new(move |root, now| {
            counted.fetch_add(1, Ordering::SeqCst);
            read_with(root, now, 0)
        }),
    );

    assert_eq!(state.projects.len(), 2);
    assert_eq!(state.projects[0].root, fine);
    assert!(!state.projects[0].missing);
    let second = &state.projects[1];
    assert!(second.missing);
    assert_eq!(second.root, gone);
    assert_eq!(second.project, "gone");
    assert_eq!(second.reason.as_deref(), Some("its manifest is gone"));
    assert!(second.epics.is_empty() && second.queue.is_empty());
    assert_eq!(
        reads.load(Ordering::SeqCst),
        1,
        "no read for the missing one"
    );
    let json = serde_json::to_value(second).expect("serializes");
    assert_eq!(json["missing"], true);
}

#[test]
fn slow_board_does_not_hold_others() {
    let dir = tempfile::tempdir().expect("temp");
    let home = dir.path().join("home");
    let fine = listed(dir.path(), &home, "fine");
    let slow = listed(dir.path(), &home, "slow");
    // The slow read waits on a channel nobody feeds until the test ends.
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    let slow_root = slow.clone();

    let started = std::time::Instant::now();
    let state = machine(
        &home,
        Duration::from_millis(300),
        Arc::new(move |root, now| {
            if root == slow_root {
                let _ = held.lock().expect("held").recv();
            }
            read_with(root, now, 1)
        }),
    );
    let took = started.elapsed();
    drop(release);

    assert!(took < Duration::from_secs(5), "the bound held: {took:?}");
    let [first, second] = &state.projects[..] else {
        panic!("both projects: {:?}", state.projects);
    };
    assert_eq!(first.root, fine);
    assert_eq!(first.reason, None);
    assert_eq!(first.epics.len(), 1, "the other project is complete");
    assert_eq!(first.instances.len(), 1);
    assert_eq!(second.root, slow);
    assert!(!second.missing);
    let reason = second.reason.as_deref().expect("its reason");
    assert!(reason.contains("did not answer within"), "{reason}");
    assert!(second.epics.is_empty());
}

#[test]
fn machine_line_sums() {
    let dir = tempfile::tempdir().expect("temp");
    let home = dir.path().join("home");
    listed(dir.path(), &home, "alpha");
    listed(dir.path(), &home, "beta");
    let gone = listed(dir.path(), &home, "gone");
    std::fs::remove_file(gone.join(".zaf.toml")).expect("remove the manifest");

    let state = gather_machine_with(
        &home,
        at(1_000),
        Duration::from_secs(10),
        Units::whole(2),
        Budget {
            units: Some(24),
            ..Budget::default()
        },
        Arc::new(|root, now| {
            let running = if root.ends_with("alpha") { 2 } else { 1 };
            read_with(root, now, running)
        }),
    );

    assert_eq!(state.machine.instances, 3, "the running instances of both");
    assert_eq!(state.machine.projects, 3, "the missing one is listed");
    assert_eq!(state.machine.in_use.as_f64(), 2.0);
    assert_eq!(state.machine.budget.units, Some(24));
    let json = serde_json::to_value(&state).expect("serializes");
    assert_eq!(json["machine"]["instances"], 3);
    assert_eq!(json["machine"]["in_use_units"], 2.0);
    assert_eq!(json["machine"]["budget"]["units"], 24);
    assert_eq!(json["projects"].as_array().map(Vec::len), Some(3));
}

#[test]
fn a_read_that_hangs_holds_one_thread() {
    let dir = tempfile::tempdir().expect("temp");
    let home = dir.path().join("home");
    listed(dir.path(), &home, "stuck");
    let (release, held) = mpsc::channel::<()>();
    let held = Mutex::new(held);
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&reads);
    let reader: Arc<Reader> = Arc::new(move |root, now| {
        counted.fetch_add(1, Ordering::SeqCst);
        let _ = held.lock().expect("held").recv();
        read_with(root, now, 0)
    });

    let bound = Duration::from_millis(100);
    let first = machine(&home, bound, Arc::clone(&reader));
    let reason = first.projects[0].reason.as_deref().expect("its reason");
    assert!(reason.contains("did not answer within"), "{reason}");
    // The first read is still on its thread: the next refreshes start no other.
    for _ in 0..3 {
        let again = machine(&home, bound, Arc::clone(&reader));
        let reason = again.projects[0].reason.as_deref().expect("its reason");
        assert!(reason.contains("has not ended"), "{reason}");
    }
    assert_eq!(reads.load(Ordering::SeqCst), 1);

    // Once it ends, the project is read again.
    drop(release);
    let mut read = None;
    for _ in 0..100 {
        let state = machine(&home, Duration::from_secs(10), Arc::clone(&reader));
        if state.projects[0].reason.is_none() {
            read = Some(state);
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(read.is_some(), "read again after the hung read ended");
}

#[test]
fn a_line_task_carries_its_waits_and_the_releases_due_are_read() {
    use crate::app::actions::ActionName;
    use crate::app::release::DueRelease;
    use crate::domain::schedule::{Place, WaitingOn};

    let world = World::new();
    world
        .board
        .add_ticket(task(1, "In the lane", TicketState::Ready));
    world
        .board
        .add_ticket(task(2, "Waits on a ruling", TicketState::Blocked));
    world
        .board
        .add_ticket(task(3, "Not placed", TicketState::Ready));
    let places: Places = [
        (
            TicketId::from(1),
            Place::InLane {
                next: ActionName::from("implement"),
                since: at(10),
            },
        ),
        (
            TicketId::from(2),
            Place::Waiting(
                [
                    WaitingOn::Question(TicketId::from(45)),
                    WaitingOn::Ticket(TicketId::from(1)),
                ]
                .into(),
            ),
        ),
    ]
    .into();
    let seen = std::cell::Cell::new(0);
    let due = |epics: &[Epic]| {
        seen.set(epics.len());
        vec![DueRelease {
            version: "0.5.3".to_owned(),
            shown: "0.5.3".to_owned(),
            phase: crate::app::release::Phase::Design,
            unclear: Vec::new(),
        }]
    };

    let state = gather_state(&StateInputs {
        places: Some(&places),
        releases: Some(&due),
        ..world.inputs(at(1_000))
    });

    let waits: Vec<(u64, Option<Vec<WaitState>>)> = state.epics[0]
        .tasks
        .iter()
        .map(|task| (task.number, task.waits.clone()))
        .collect();
    let wait = |on, number| WaitState {
        on,
        number: Some(number),
        commit: None,
    };
    assert_eq!(
        waits,
        [
            (1, Some(Vec::new())),
            (
                2,
                Some(vec![
                    wait(WaitKind::Question, 45),
                    wait(WaitKind::Ticket, 1)
                ])
            ),
            (3, None),
        ]
    );
    assert_eq!(
        seen.get(),
        1,
        "the releases are worked out from the epics read"
    );
    assert_eq!(
        state.releases_due,
        [ReleaseDueState {
            version: "0.5.3".to_owned(),
            shown: "0.5.3".to_owned(),
            phase: "design".to_owned(),
            command: "zaf begin --version 0.5.3".to_owned(),
            unclear: Vec::new(),
        }]
    );
    let json = serde_json::to_value(&state).expect("serializes");
    assert_eq!(json["epics"][0]["tasks"][1]["waits"][0]["on"], "question");
    assert_eq!(json["releases_due"][0]["phase"], "design");
    assert_eq!(json["orphaned"], serde_json::json!([]));
}

/// A project whose manifest has `[phases]` and a forge, so the hub's read places its tickets.
fn phased_project() -> (tempfile::TempDir, Composition) {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join(".zaf.toml"),
        "[project]\nname = \"demo\"\n[board]\nkind = \"github-issues\"\nrepo = \"owner/demo\"\n\
         [forge]\nkind = \"github\"\nrepo = \"owner/demo\"\n[phases]\nTask = [\"implement\"]\n",
    )
    .expect("manifest");
    let composition = Composition::load_with_home(dir.path(), None).expect("loads");
    (dir, composition)
}

/// A board with an epic, a task under it and a question open on the task, its port calls counted
/// from here.
fn counted_board() -> FakeBoard {
    let board = FakeBoard::default();
    board.add_challenged_epic(TicketId::from(EPIC), "The hub");
    board.add_ticket(task(101, "the task", TicketState::Ready));
    board
        .open_question(&NewQuestion {
            on: TicketId::from(101),
            text: "why?".to_owned(),
            door: false,
        })
        .expect("opens");
    board.reset_calls();
    board
}

#[test]
fn hub_next_version_is_the_number_offered() {
    let (dir, composition) = phased_project();
    let folder = dir
        .path()
        .join(".teams/releases/01a3185c-5000-7bab-abab-abababababab");
    std::fs::create_dir_all(&folder).expect("folder");
    std::fs::write(
        folder.join("release.toml"),
        "label = \"Labels first\"\nnumber = \"0.5.2\"\n",
    )
    .expect("release.toml");

    let state = read_project(&composition, Ok(&counted_board()), Vec::new(), at(10));

    assert_eq!(state.status.next_version.as_deref(), Some("0.5.3"));
}

#[test]
fn hub_read_reads_epics_once() {
    let (_dir, composition) = phased_project();
    let board = counted_board();
    let state = read_project(&composition, Ok(&board), Vec::new(), at(10));
    assert_eq!(board.calls("epics"), 1);
    assert_eq!(state.epics.len(), 1, "{state:?}");
}

#[test]
fn hub_read_reads_questions_once() {
    let (_dir, composition) = phased_project();
    let board = counted_board();
    let state = read_project(&composition, Ok(&board), Vec::new(), at(10));
    assert_eq!(board.calls("questions"), 1);
    assert_eq!(state.questions.len(), 1, "{state:?}");
}

/// 0.6.1 D4: the hub reads a `[board] kind = "local"` project through the port, as it reads the
/// other kinds: its epics, its queue and its questions, with no token and no reason.
#[test]
fn hub_shows_a_local_board() {
    use crate::domain::{NewEpic, NewTask, TicketType};

    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join(".zaf.toml"),
        "[project]\nname = \"demo\"\n[board]\nkind = \"local\"\nlogin = \"zuri\"\n",
    )
    .expect("manifest");
    let composition = Composition::load_with_home(dir.path(), None).expect("loads");
    let board = composition.board().expect("the local board opens");
    let epic = board
        .file_epic(&NewEpic {
            title: "The hub".into(),
            body: "Release: 0.6.1".into(),
        })
        .expect("the epic is filed");
    let task = board
        .file_task(&NewTask {
            epic,
            title: "the task".into(),
            body: "Goal: show it.".into(),
            state: TicketState::Ready,
            group: None,
            kind: TicketType::task(),
        })
        .expect("the task is filed");
    let question = board
        .open_question(&NewQuestion {
            on: task,
            text: "why?".to_owned(),
            door: false,
        })
        .expect("the question opens");

    let state = gather_project(dir.path(), at(1_000));

    assert_eq!(state.reason, None, "{state:?}");
    assert_eq!(state.project, "demo");
    let epics: Vec<(u64, &str)> = state
        .epics
        .iter()
        .map(|shown| (shown.number, shown.title.as_str()))
        .collect();
    assert_eq!(epics, [(epic.get(), "The hub")], "{state:?}");
    let queue: Vec<(u64, u64, &str)> = state
        .queue
        .iter()
        .map(|shown| (shown.number, shown.epic, shown.title.as_str()))
        .collect();
    assert_eq!(queue, [(task.get(), epic.get(), "the task")], "{state:?}");
    let questions: Vec<(u64, Option<u64>)> = state
        .questions
        .iter()
        .map(|shown| (shown.number, shown.raised_on))
        .collect();
    assert_eq!(questions, [(question.get(), Some(task.get()))], "{state:?}");
}

/// A board that escalated some of its questions (design 0.6.2, D13), or cannot list them: every
/// read but `escalations` is the fake's.
struct Escalating {
    board: FakeBoard,
    escalated: Result<Vec<crate::domain::Escalated>, PortError>,
}

impl Board for Escalating {
    fn escalations(&self) -> Result<Vec<crate::domain::Escalated>, PortError> {
        self.escalated.clone()
    }
    fn epics(&self) -> Result<Vec<Epic>, PortError> {
        self.board.epics()
    }
    fn epic(&self, id: TicketId) -> Result<Epic, PortError> {
        self.board.epic(id)
    }
    fn standing(&self, number: TicketId) -> Result<crate::domain::Standing, PortError> {
        self.board.standing(number)
    }
    fn standing_at(&self, number: TicketId) -> Result<crate::domain::StandingAt, PortError> {
        self.board.standing_at(number)
    }
    fn opened_at(&self, number: TicketId) -> Result<Option<SystemTime>, PortError> {
        self.board.opened_at(number)
    }
    fn blocked(&self) -> Result<Vec<Ticket>, PortError> {
        self.board.blocked()
    }
    fn open_tickets(&self) -> Result<Vec<crate::domain::OpenTicket>, PortError> {
        self.board.open_tickets()
    }
    fn trusted_logins(&self) -> Result<Vec<crate::ports::Login>, PortError> {
        self.board.trusted_logins()
    }
    fn open_doors(&self) -> Result<Vec<TicketId>, PortError> {
        self.board.open_doors()
    }
    fn questions_on(&self, task: TicketId) -> Result<Vec<(Ticket, Option<String>)>, PortError> {
        self.board.questions_on(task)
    }
    fn ready(&self) -> Result<Vec<Ticket>, PortError> {
        self.board.ready()
    }
    fn task(&self, number: TicketId) -> Result<Ticket, PortError> {
        self.board.task(number)
    }
    fn claim(
        &self,
        task: TicketId,
        instance: &Instance,
    ) -> Result<crate::ports::ClaimOutcome, PortError> {
        self.board.claim(task, instance)
    }
    fn heartbeat(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        self.board.heartbeat(task, instance)
    }
    fn claims(&self) -> Result<Vec<ClaimRecord>, PortError> {
        self.board.claims()
    }
    fn release(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        self.board.release(task, instance)
    }
    fn set_state(&self, task: TicketId, label: TicketState) -> Result<(), PortError> {
        self.board.set_state(task, label)
    }
    fn comment(&self, issue: TicketId, body: &str) -> Result<(), PortError> {
        self.board.comment(issue, body)
    }
    fn report(&self, task: TicketId, instance: &Instance, body: &str) -> Result<(), PortError> {
        self.board.report(task, instance, body)
    }
    fn questions(&self) -> Result<Vec<Ticket>, PortError> {
        self.board.questions()
    }
    fn open_question(&self, question: &NewQuestion) -> Result<TicketId, PortError> {
        self.board.open_question(question)
    }
    fn record_ruling(
        &self,
        question: TicketId,
        ruling: &crate::domain::RulingRecord,
    ) -> Result<Option<TicketId>, PortError> {
        self.board.record_ruling(question, ruling)
    }
}

/// 0.6.2 D19: each open question carries its escalation (who, why, the recommended answer and
/// what it rests on), for the page to fill the answer field with; a question not escalated, and
/// one whose escalation the Engineer has answered, carries none.
#[test]
fn hub_state_carries_each_escalation() {
    use crate::domain::{Escalated, Escalation, Escalator, InstanceName};

    let (_dir, composition) = phased_project();
    let board = counted_board();
    let ask = |text: &str| {
        board
            .open_question(&NewQuestion {
                on: TicketId::from(101),
                text: text.to_owned(),
                door: false,
            })
            .expect("opens")
    };
    let by_bookkeeper = ask("which launcher?");
    let by_zaf = ask("No check: abc123.");
    let plain = ask("why not?");
    let rested = ask("and then?");
    let answered = |question: u64| Escalated {
        question: TicketId::from(question),
        escalation: Escalation {
            by: Escalator::Zaf,
            reason: "answered".into(),
            recommended: "answered".into(),
            rests_on: Vec::new(),
        },
        open: false,
    };
    let escalating = Escalating {
        board,
        escalated: Ok(vec![
            Escalated {
                question: by_bookkeeper,
                escalation: Escalation {
                    by: Escalator::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #100")),
                    reason: "It changes the signed design's D9.".into(),
                    recommended: "Keep D9: implement starts its programmer through zaf.".into(),
                    rests_on: vec![rested],
                },
                open: true,
            },
            Escalated {
                question: by_zaf,
                escalation: Escalation {
                    by: Escalator::Zaf,
                    reason: "A gate question.".into(),
                    recommended: "Look at the runner first.".into(),
                    rests_on: Vec::new(),
                },
                open: true,
            },
            // Answered since: its question is no longer open, so no question carries it.
            answered(999),
        ]),
    };

    let state = read_project(&composition, Ok(&escalating), Vec::new(), at(10));

    let of = |number: TicketId| {
        state
            .questions
            .iter()
            .find(|shown| shown.number == number.get())
            .unwrap_or_else(|| panic!("#{number} is listed: {state:?}"))
            .escalation
            .clone()
    };
    assert_eq!(
        of(by_bookkeeper),
        Some(QuestionEscalation {
            by: "bookkeeper instance 1 on #100".to_owned(),
            reason: "It changes the signed design's D9.".to_owned(),
            recommended: "Keep D9: implement starts its programmer through zaf.".to_owned(),
            rests_on: vec![rested.get()],
        })
    );
    assert_eq!(
        of(by_zaf).map(|escalation| (escalation.by, escalation.recommended)),
        Some(("zaf".to_owned(), "Look at the runner first.".to_owned()))
    );
    assert_eq!(of(plain), None);
    assert_eq!(of(rested), None);

    let json = serde_json::to_value(&state).expect("serializes");
    let shown = |number: TicketId| {
        json["questions"]
            .as_array()
            .expect("questions")
            .iter()
            .find(|question| question["number"] == number.get())
            .expect("listed")
            .clone()
    };
    assert_eq!(
        shown(by_bookkeeper)["escalation"]["recommended"],
        "Keep D9: implement starts its programmer through zaf."
    );
    assert_eq!(
        shown(by_bookkeeper)["escalation"]["rests_on"],
        serde_json::json!([rested.get()])
    );
    assert_eq!(shown(plain)["escalation"], serde_json::Value::Null);
}

/// A board that cannot list its escalations leaves them unknown, never none (the port's "never
/// none"): every open question then counts as escalated, so `zaf epic wait` and the watch view
/// leave none to the Bookkeeper unseen (fail closed).
#[test]
fn hub_state_counts_every_question_escalated_when_the_escalations_cannot_be_read() {
    let (_dir, composition) = phased_project();
    let listed = Escalating {
        board: counted_board(),
        escalated: Ok(Vec::new()),
    };
    let state = read_project(&composition, Ok(&listed), Vec::new(), at(10));
    assert!(!state.escalations_unread);
    assert!(
        state
            .questions
            .iter()
            .all(|question| !state.escalated(question)),
        "nothing escalated: {state:?}"
    );

    let unread = Escalating {
        board: counted_board(),
        escalated: Err(PortError::Backend("the forge is down".to_owned())),
    };
    let state = read_project(&composition, Ok(&unread), Vec::new(), at(10));

    assert_eq!(state.reason, None, "the rest of the read stands: {state:?}");
    assert!(state.escalations_unread);
    assert!(!state.questions.is_empty());
    assert!(
        state
            .questions
            .iter()
            .all(|question| state.escalated(question)),
        "every question counts as escalated: {state:?}"
    );
    assert!(
        state
            .questions
            .iter()
            .all(|question| question.escalation.is_none()),
        "and none shows an escalation it does not have"
    );
}

/// 0.6.3 D10: while the Bookkeeper has failed, the questions are the Engineer's, as when it is
/// off: for `zaf epic wait` and the watch view (this read) and for the chair.
#[test]
fn failed_bookkeeper_questions_wait_on_the_engineer() {
    use crate::app::bookkeeper::resume::RESUMED_FILE;
    use crate::app::chair::{BookkeeperFacts, ReleaseVersion};
    use crate::app::schedule::lock::SchedulerLock;
    use crate::domain::WaitsOn;

    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join(".zaf.toml"),
        r#"[project]
name = "demo"

[board]
kind = "github-issues"
repo = "owner/demo"

[roles.bookkeeper]
model = "fable"
effort = "xhigh"
profile = "build"
turns = 200

[bookkeeper]
enabled = true
"#,
    )
    .expect("manifest");
    let composition = Composition::load_with_home(dir.path(), None).expect("loads");
    let state_dir = composition.state_dir();
    let run = state_dir.join("runs/bookkeeper-instance-1-on-1");
    std::fs::create_dir_all(&run).expect("run folder");
    std::fs::write(
        run.join(runs::LAUNCH_FILE),
        r#"{"instance":"bookkeeper instance 1 on #1","tasks":[],"reserved_at":"1970-01-01T00:00:00Z"}"#,
    )
    .expect("record");
    std::fs::write(run.join("exit"), "error").expect("exit");
    let me = process::holder_of(std::process::id()).expect("this process");
    let _lock = SchedulerLock::take(&state_dir, &me, "0.6.3", "0.6.3", at(0)).expect("lock");

    let board = counted_board();
    let state = read_project(&composition, Ok(&board), Vec::new(), at(10));
    let facts = BookkeeperFacts::read(
        &board,
        &composition.manifest().bookkeeper,
        Some(&ReleaseVersion::from("0.6.3")),
        &state_dir,
        &process::alive,
        at(10),
    )
    .expect("facts");
    assert!(!state.questions.is_empty());
    for question in &state.questions {
        assert!(state.escalated(question), "{state:?}");
        assert_eq!(facts.of(TicketId::from(question.number)), WaitsOn::Engineer);
    }

    let later = SystemTime::now() + Duration::from_secs(60);
    std::fs::write(
        state_dir.join(RESUMED_FILE),
        humantime::format_rfc3339_nanos(later).to_string(),
    )
    .expect("resumed");
    let state = read_project(&composition, Ok(&board), Vec::new(), at(10));
    assert!(!state.bookkeeper_failed, "{state:?}");
}

/// The hub over a board and run folders on which each hold holds one epic
/// ([`every_hold`](crate::app::spawn::tick::held::every_hold)): `epic` carries `reason` and
/// `way_out`, and the chair's item read from the hub's state says the same.
fn hub_and_chair_show(epic: u64, reason: &str, way_out: &str) {
    use crate::app::hub::next::{Inbox, NextKind, items};
    let mut world = World::new();
    world.board = crate::app::spawn::tick::held::every_hold(world.dir.path());

    let state = world.gather(at(1_000));

    assert_eq!(state.reason, None);
    let shown = state
        .epics
        .iter()
        .find(|shown| shown.number == epic)
        .and_then(|shown| shown.hold.clone());
    assert_eq!(
        shown,
        Some(HoldState {
            reason: reason.to_owned(),
            way_out: way_out.to_owned(),
        })
    );
    let item = items(&Inbox::from(&state))
        .into_iter()
        .find(|item| item.kind == NextKind::Held && item.number == Some(epic))
        .expect("the chair's item");
    assert_eq!(item.title, format!("Epic #{epic} is held: {reason}"));
    assert_eq!(item.how, way_out);
}

#[test]
fn hub_and_chair_show_a_question_hold() {
    hub_and_chair_show(2, "question #9 is open on the epic", "rule #9");
}

#[test]
fn hub_and_chair_show_a_planned_nothing_hold() {
    hub_and_chair_show(
        3,
        "planning ran once since the signature and filed no task",
        "rule its question, or zaf plan again 3",
    );
}

#[test]
fn hub_and_chair_show_a_planning_failed_hold() {
    hub_and_chair_show(
        4,
        "planning failed twice",
        "fix the cause, then zaf plan again 4",
    );
}

#[test]
fn hub_and_chair_show_a_replan_cap_hold() {
    hub_and_chair_show(
        5,
        "planning from rulings filed nothing three times",
        "zaf plan again 5",
    );
}

#[test]
fn hub_and_chair_show_a_version_hold() {
    hub_and_chair_show(
        7,
        "#6's planner was refused on the design's vocabulary (#12)",
        "rule #12",
    );
}

/// An epic the tick launches on is held nowhere: a signed epic with no planning run yet.
#[test]
fn hub_shows_no_hold_on_an_epic_the_tick_launches_on() {
    let world = World::new();
    let state = world.gather(at(1_000));
    assert_eq!(state.epics[0].hold, None);
}

/// The keys of a JSON object, sorted.
fn keys_of(value: &serde_json::Value) -> Vec<String> {
    let mut keys: Vec<String> = value
        .as_object()
        .expect("an object")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

/// D32: the page is drawn from the gathered state, and what the chair learned about versions
/// stays out of its JSON: no key of the project, its status or an epic names a version's state.
#[test]
fn hub_page_state_is_unchanged_by_versions() {
    let world = World::new();
    world
        .board
        .add_ticket(task(2, "Claimed one", TicketState::Ready));
    let json = serde_json::to_value(world.gather(at(1_000))).expect("serializes");

    assert_eq!(
        keys_of(&json),
        [
            "bookkeeper_failed",
            "epics",
            "escalations_unread",
            "gathered_at",
            "instances",
            "last_tick",
            "missing",
            "orphaned",
            "problems",
            "project",
            "questions",
            "queue",
            "reason",
            "releases_due",
            "root",
            "status",
            "watch",
        ]
    );
    assert_eq!(
        keys_of(&json["status"]),
        [
            "cycles",
            "dead_blockers",
            "guard",
            "next_version",
            "slots",
            "unparsed"
        ]
    );
    let text = serde_json::to_string(&json).expect("text");
    for word in ["archived", "version_state", "versions"] {
        assert!(!text.contains(word), "{word} in the page's state");
    }
}
