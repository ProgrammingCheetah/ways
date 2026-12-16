//! The tick's Bookkeeper step (design 0.6.2, D2 and D3): between the scheduler's questions and
//! the model start, one Bookkeeper on the version's waiting questions when the batch rule says due.

use std::cell::RefCell;

use super::*;
use crate::app::bookkeeper::launch::BookkeeperLaunched;
use crate::app::bookkeeper::runs::BATCH_FILE;
use crate::app::chair::ReleaseVersion;
use crate::app::spawn::escalations::gate_escalation;
use crate::app::spawn::runs::LAUNCH_FILE;
use crate::domain::{BatchRule, CauseMarker, InstanceName, StartAt};
use crate::manifest::BookkeeperSection;

/// The version the scheduler builds.
const VERSION: &str = "0.6.2";

/// Four waiting questions start a batch once none is newer than 10 seconds; the oldest waits at
/// most a minute. The tick runs at 100.
fn rule() -> BatchRule {
    BatchRule {
        start_at: StartAt::from(std::num::NonZeroU32::new(4).expect("not zero")),
        quiet: Duration::from_secs(10),
        longest_wait: Duration::from_secs(60),
    }
}

/// A question raised on `on`, opened at `opened`.
fn question(board: &FakeBoard, number: u64, on: u64, opened: u64) {
    board.add_question(Ticket {
        id: id(number),
        epic: None,
        title: format!("Question {number}").into(),
        body: format!("Raised on #{on}.\n\nWhy?").into(),
        state: None,
        url: "".into(),
        kind: None,
    });
    board.set_opened_at(id(number), time(opened));
}

/// An epic of `version` (an epic of none when `None`).
fn epic(board: &FakeBoard, number: u64, version: Option<&str>) {
    board.add_epic(id(number), "an epic");
    if let Some(version) = version {
        board.set_body(id(number), &format!("Release: {version}\n\nWhat it does."));
    }
}

/// The scene's board with the epics `10` (this version), `20` (another) and `30` (none), and
/// the questions raised on them.
fn board_with(questions: &[(u64, u64, u64)]) -> FakeBoard {
    let board = FakeBoard::default();
    epic(&board, 10, Some(VERSION));
    epic(&board, 20, Some("0.6.3"));
    epic(&board, 30, None);
    for &(number, on, opened) in questions {
        question(&board, number, on, opened);
    }
    board
}

/// A Bookkeeper run folder under `state`, its batch, and `exit` when it ended; a live holder
/// otherwise.
fn run_folder(state: &Path, number: u32, batch: &str, exit: Option<&str>) {
    let dir = state
        .join("runs")
        .join(format!("bookkeeper-instance-{number}-on-1"));
    let record = format!(
        r#"{{"instance":"bookkeeper instance {number} on #1","tasks":[],"reserved_at":"1970-01-01T00:00:00Z"}}"#
    );
    write(&dir.join(LAUNCH_FILE), &record);
    write(&dir.join(BATCH_FILE), batch);
    match exit {
        Some(exit) => write(&dir.join("exit"), exit),
        None => write(
            &dir.join(crate::app::spawn::runs::HOLDER_FILE),
            &format!(
                "{}\n",
                Holder {
                    pid: LIVE,
                    start: "1000".to_owned()
                }
            ),
        ),
    }
}

/// The batches the step launched.
#[derive(Default)]
struct Launches(RefCell<Vec<Vec<u64>>>);

impl Launches {
    fn batches(&self) -> Vec<Vec<u64>> {
        self.0.borrow().clone()
    }
}

/// One tick of `gathered` on `machine` and `budget`, with the Bookkeeper's step when `step` is
/// on, its launches kept in `launches` and the state folder `state`.
fn tick_with(
    board: &dyn Board,
    state: &Path,
    gathered: &Gathered,
    machine: &Machine,
    budget: &Budget,
    on: bool,
    launches: &Launches,
) -> (PhaseTick, Vec<(u64, String)>) {
    let version = ReleaseVersion::from(VERSION);
    let mut launch = |batch: &[TicketId]| {
        let numbers: Vec<u64> = batch.iter().map(|question| question.get()).collect();
        let lowest = numbers.iter().min().copied().unwrap_or_default();
        launches.0.borrow_mut().push(numbers);
        Ok(BookkeeperLaunched {
            instance: InstanceName::from(format!("bookkeeper instance 1 on #{lowest}")),
            run_dir: state.join("runs"),
            batch: batch.to_vec(),
        })
    };
    let mut starts = Vec::new();
    let mut start = |planned: &PlannedModel| {
        if let PlannedModel::Phase { task, action, .. } = planned {
            starts.push((task.get(), action.as_str().to_owned()));
        }
        Ok(())
    };
    let section = BookkeeperSection {
        enabled: true,
        start_at: rule().start_at,
        quiet: rule().quiet,
        longest_wait: rule().longest_wait,
        ..BookkeeperSection::default()
    };
    let bookkeeper = DueStep::when_due(on, &section, &version, &live, &mut launch);
    let tick = tick(
        board,
        state,
        gathered,
        now(),
        machine,
        budget,
        &mut Steps {
            run: &mut |_: TicketId, _: &ActionName| 0,
            launch: &mut |_: TicketId, _: &ActionName| Ok(()),
            start: &mut start,
            pr_of: &mut |_: TicketId| None,
            merged: &mut |_: crate::ports::PrNumber| true,
            branch_head: &mut || None,
            group: &mut |_| {},
            log: &mut |_: &str| {},
            bookkeeper,
        },
    );
    (tick, starts)
}

#[test]
fn tick_launches_one_bookkeeper_holding_no_slot() {
    let scene = Scene::new();
    scene.task(3, "S");
    epic(&scene.board, 10, Some(VERSION));
    for (number, opened) in [(101, 0), (102, 20), (103, 30)] {
        question(&scene.board, number, 10, opened);
    }
    let state = tempfile::tempdir().expect("state");
    let launches = Launches::default();
    let (tick, starts) = tick_with(
        &scene.board,
        state.path(),
        &scene.gather(),
        &idle(1),
        &Budget::default(),
        true,
        &launches,
    );
    assert_eq!(
        launches.batches(),
        [[101, 102, 103]],
        "one Bookkeeper, on every waiting question, oldest first"
    );
    let launched = tick.bookkeeper.as_ref().expect("the tick names it");
    assert_eq!(launched.instance, "bookkeeper instance 1 on #101");
    assert!(tick.failed.is_empty(), "{:?}", tick.failed);
    // The only slot is still the model phase's: the Bookkeeper took none of it.
    assert_eq!(starts, [(3, "implement".to_owned())]);
    assert_eq!(
        tick.outcome.started.as_ref().map(|started| started.task),
        Some(id(3)),
        "and it was not the tick's one model start"
    );

    // At most one runs per project: while it runs, the next tick launches none.
    run_folder(state.path(), 1, "101\n102\n103\n", None);
    let (again, _) = tick_with(
        &scene.board,
        state.path(),
        &scene.gather(),
        &idle(1),
        &Budget::default(),
        true,
        &launches,
    );
    assert_eq!(again.bookkeeper, None);
    assert_eq!(launches.batches().len(), 1, "no second Bookkeeper");
}

#[test]
fn bookkeeper_runs_while_the_budget_is_red() {
    let scene = Scene::new();
    scene.task(3, "S");
    epic(&scene.board, 10, Some(VERSION));
    question(&scene.board, 101, 10, 0);
    let state = tempfile::tempdir().expect("state");
    let launches = Launches::default();
    // A red guard allows no slot, and the machine's budget has no unit to give.
    let red = Budget {
        units: Some(0),
        ..Budget::default()
    };
    let (tick, starts) = tick_with(
        &scene.board,
        state.path(),
        &scene.gather(),
        &idle(0),
        &red,
        true,
        &launches,
    );
    assert_eq!(starts, [], "no model starts on no slot");
    assert_eq!(tick.outcome.started, None);
    assert_eq!(launches.batches(), [[101]], "the Bookkeeper holds none");
    assert!(tick.bookkeeper.is_some());
}

#[test]
fn bookkeeper_launched_only_under_a_broker() {
    let board = board_with(&[(101, 10, 0)]);
    let state = tempfile::tempdir().expect("state");
    let launches = Launches::default();
    let (tick, _) = tick_with(
        &board,
        state.path(),
        &Gathered::default(),
        &idle(1),
        &Budget::default(),
        false,
        &launches,
    );
    assert_eq!(launches.batches(), Vec::<Vec<u64>>::new());
    assert_eq!(tick.bookkeeper, None, "a tick that is not the scheduler's");
    assert_eq!(board.calls("opened_at"), 0, "and it reads nothing for it");

    // The step itself: the broker and the Bookkeeper's being on are both needed.
    let version = ReleaseVersion::from(VERSION);
    let on = BookkeeperSection {
        enabled: true,
        ..BookkeeperSection::default()
    };
    let mut launch = |_: &[TicketId]| Err("never".to_owned());
    let mut step = |under_broker: bool, section: &BookkeeperSection| {
        DueStep::when_due(under_broker, section, &version, &live, &mut launch).is_some()
    };
    assert!(step(true, &on), "the scheduler's tick, the Bookkeeper on");
    assert!(!step(false, &on), "--once, the hub or a phase's end");
    assert!(
        !step(true, &BookkeeperSection::default()),
        "the Bookkeeper off"
    );
}

#[test]
fn batch_takes_only_the_versions_questions() {
    // 101 is on this version's epic, 102 on another version's, 103 on an epic of none, 104 is
    // escalated, and 105 is raised on no epic at all.
    let board = board_with(&[
        (101, 10, 0),
        (102, 20, 0),
        (103, 30, 0),
        (104, 10, 0),
        (105, 99, 0),
    ]);
    board
        .escalate(
            id(104),
            &gate_escalation(CauseMarker::NoCheck).expect("a gate marker"),
        )
        .expect("escalates");
    let state = tempfile::tempdir().expect("state");
    let launches = Launches::default();
    let (tick, _) = tick_with(
        &board,
        state.path(),
        &Gathered::default(),
        &idle(1),
        &Budget::default(),
        true,
        &launches,
    );
    assert_eq!(launches.batches(), [[101]]);
    assert_eq!(
        tick.bookkeeper.map(|launched| launched.batch),
        Some(vec![id(101)])
    );
}

#[test]
fn unreached_question_goes_first_in_the_next_batch() {
    // Run 1 took 105 and 106 and answered 106; 105 is still open and keeps its age, though a
    // newer question has a lower number.
    let board = board_with(&[(105, 10, 0), (101, 10, 50), (106, 10, 0)]);
    let mut filed = gate_escalation(CauseMarker::NoCheck).expect("a gate marker");
    filed.by = crate::domain::Escalator::Bookkeeper(InstanceName::from(
        "bookkeeper instance 1 on #1".to_owned(),
    ));
    board.escalate(id(106), &filed).expect("escalates");
    let state = tempfile::tempdir().expect("state");
    run_folder(state.path(), 1, "105\n106\n", Some("0"));
    let launches = Launches::default();
    let (_, _) = tick_with(
        &board,
        state.path(),
        &Gathered::default(),
        &idle(1),
        &Budget::default(),
        true,
        &launches,
    );
    assert_eq!(launches.batches(), [[105, 101]]);
}

#[test]
fn an_escalation_left_without_its_label_keeps_its_question_out_of_the_batch() {
    // 104's escalation comment posted and its label never set: it is the Engineer's all the same.
    let board = board_with(&[(101, 10, 0), (104, 10, 0)]);
    board.escalation_as(
        id(104),
        crate::fakes::OWN_LOGIN,
        &gate_escalation(CauseMarker::NoCheck).expect("a gate marker"),
    );
    let state = tempfile::tempdir().expect("state");
    let launches = Launches::default();
    let (_, _) = tick_with(
        &board,
        state.path(),
        &Gathered::default(),
        &idle(1),
        &Budget::default(),
        true,
        &launches,
    );
    assert_eq!(launches.batches(), [[101]]);
}

#[test]
fn the_runs_rulings_are_read_through_the_cache() {
    let board = board_with(&[(105, 10, 0)]);
    let state = tempfile::tempdir().expect("state");
    run_folder(state.path(), 1, "105\n", Some("0"));
    let launches = Launches::default();
    let (_, _) = tick_with(
        &board,
        state.path(),
        &Gathered::default(),
        &idle(1),
        &Budget::default(),
        true,
        &launches,
    );
    assert!(
        state.path().join("cache/rulings.jsonl").is_file(),
        "the rulings cache serves the runs' rulings"
    );
}

#[test]
fn failed_bookkeeper_starts_no_batch_until_resumed() {
    let board = board_with(&[(101, 10, 0)]);
    let state = tempfile::tempdir().expect("state");
    // Run 1 ended and filed nothing.
    run_folder(state.path(), 1, "101\n", Some("0"));
    let launches = Launches::default();
    let run = || {
        tick_with(
            &board,
            state.path(),
            &Gathered::default(),
            &idle(1),
            &Budget::default(),
            true,
            &launches,
        )
    };
    let (tick, _) = run();
    assert_eq!(tick.bookkeeper, None);
    assert!(tick.failed.is_empty(), "{:?}", tick.failed);
    assert_eq!(launches.batches(), Vec::<Vec<u64>>::new());

    let later = std::time::SystemTime::now() + Duration::from_secs(60);
    write(
        &state
            .path()
            .join(crate::app::bookkeeper::resume::RESUMED_FILE),
        &humantime::format_rfc3339_nanos(later).to_string(),
    );
    run();
    assert_eq!(launches.batches(), [[101]]);
}

#[test]
fn bookkeeper_off_changes_no_tick() {
    let waiting = board_with(&[(101, 10, 0), (102, 10, 5)]);
    let quiet = board_with(&[]);
    let (state_a, state_b) = (
        tempfile::tempdir().expect("state"),
        tempfile::tempdir().expect("state"),
    );
    let launches = Launches::default();
    let (with_questions, _) = tick_with(
        &waiting,
        state_a.path(),
        &Gathered::default(),
        &idle(1),
        &Budget::default(),
        false,
        &launches,
    );
    let (without, _) = tick_with(
        &quiet,
        state_b.path(),
        &Gathered::default(),
        &idle(1),
        &Budget::default(),
        false,
        &launches,
    );
    assert_eq!(with_questions, without, "the same tick, questions or none");
    assert_eq!(launches.batches(), Vec::<Vec<u64>>::new());
    for read in ["escalations", "opened_at", "epics"] {
        assert_eq!(waiting.calls(read), 0, "{read} is not read for it");
    }
}

#[test]
fn bookkeeper_reads_no_question_of_an_archived_version() {
    use crate::app::bookkeeper::due::{launch_due, waiting};
    use crate::domain::{ArchivedBy, VersionState};

    let board = board_with(&[(101, 10, 0), (102, 10, 0)]);
    let state = tempfile::tempdir().expect("state");
    let version = ReleaseVersion::from(VERSION);

    let open = waiting(
        &board,
        state.path(),
        &version,
        &VersionState::Active,
        &live,
        now(),
    )
    .expect("reads");
    assert_eq!(open.questions.len(), 2, "an active version's are waiting");

    let archived = VersionState::Archived(ArchivedBy::Release);
    let shut = waiting(&board, state.path(), &version, &archived, &live, now()).expect("reads");
    assert!(shut.questions.is_empty(), "an archived version's are not");

    // The step launches nothing for it, whatever the rule says.
    let launches = Launches::default();
    let mut launch = |batch: &[TicketId]| {
        let numbers = batch.iter().map(|question| question.get()).collect();
        launches.0.borrow_mut().push(numbers);
        Err("never".to_owned())
    };
    let on = BookkeeperSection {
        enabled: true,
        start_at: rule().start_at,
        quiet: rule().quiet,
        longest_wait: rule().longest_wait,
        ..BookkeeperSection::default()
    };
    let mut step = DueStep::when_due(true, &on, &version, &live, &mut launch)
        .expect("on")
        .in_state(archived);
    let launched = launch_due(&board, state.path(), &mut step, now()).expect("reads");
    assert_eq!(launched, None);
    assert_eq!(launches.batches(), Vec::<Vec<u64>>::new());
}
