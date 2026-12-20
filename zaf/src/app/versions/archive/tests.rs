use std::cell::RefCell;
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::app::actions::PHASES_DIR;
use crate::app::chair::{BookkeeperView, InboxItem, NowView, QuestionView, Square};
use crate::app::hub::next::NextKind;
use crate::app::spawn::stop::build::run_stopped;
use crate::app::spawn::stop::{Processes, Signal};
use crate::domain::{Instance, InstanceNumber, RoleName, Ticket, TicketState};
use crate::fakes::FakeBoard;
use crate::fakes::FakeForge;
use crate::manifest::ProjectName;
use crate::ports::Holder;
use crate::ports::{BranchName, Forge, MergeOutcome, MergeStrategy, NewPullRequest, Opened};

fn version(name: &str) -> ReleaseVersion {
    ReleaseVersion::from(name.to_owned())
}

fn holder(pid: u32) -> Holder {
    Holder {
        pid,
        start: "1000".to_owned(),
    }
}

fn instance(number: u32) -> Instance {
    Instance {
        role: RoleName::from("implement"),
        epic: TicketId::from(1),
        number: InstanceNumber::from(number),
    }
}

fn at() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

/// Pids alive, and those that shrug off even `SIGKILL`.
struct Table {
    alive: RefCell<BTreeSet<u32>>,
    immortal: BTreeSet<u32>,
}

impl Table {
    fn with(pids: &[u32], immortal: &[u32]) -> Self {
        Self {
            alive: RefCell::new(pids.iter().copied().collect()),
            immortal: immortal.iter().copied().collect(),
        }
    }
}

impl Processes for Table {
    fn alive(&self, holder: &Holder) -> bool {
        self.alive.borrow().contains(&holder.pid)
    }

    fn group_of(&self, _: &Holder) -> Option<u32> {
        None
    }

    fn signal(&self, holder: &Holder, _: Option<u32>, _: Signal) {
        if !self.immortal.contains(&holder.pid) {
            self.alive.borrow_mut().remove(&holder.pid);
        }
    }

    fn pause(&self, _: Duration) {}
}

/// A run folder of `task` held by `pid`, and the task claimed.
fn running(state: &Path, board: &FakeBoard, task: u64, pid: u32) -> PathBuf {
    let dir = state
        .join(PHASES_DIR)
        .join(format!("implement-instance-{pid}-on-1-task-{task}"));
    std::fs::create_dir_all(&dir).expect("run folder");
    std::fs::write(dir.join("instance"), instance(pid).to_string()).expect("instance");
    std::fs::write(dir.join("pid"), holder(pid).to_string()).expect("pid");
    std::fs::write(dir.join("task"), format!("{task}\n")).expect("task");
    board.add_ticket(Ticket {
        id: TicketId::from(task),
        epic: Some(TicketId::from(1)),
        title: "A task".into(),
        body: "".into(),
        state: Some(TicketState::Ready),
        url: "".into(),
        kind: None,
    });
    board
        .claim(TicketId::from(task), &instance(pid))
        .expect("claim");
    dir
}

fn versions() -> Versions {
    Versions::of_states(&[
        ("0.6.5", VersionState::Active),
        ("0.6.6", VersionState::Active),
    ])
}

/// What the stop of one version does here: tasks 13 and 15 are 0.6.5's, task 14 is 0.6.6's.
fn tasks_of(version: &ReleaseVersion) -> BTreeSet<TicketId> {
    let tasks: &[u64] = match version.as_str() {
        "0.6.5" => &[13, 15],
        _ => &[14],
    };
    tasks.iter().copied().map(TicketId::from).collect()
}

fn entries(root: &Path) -> PathBuf {
    root.join(".teams/releases/versions.toml")
}

#[test]
fn archive_writes_its_entry_before_it_stops_anything() {
    struct Watching<'a> {
        entries: &'a Path,
        seen: RefCell<Option<String>>,
    }
    impl StopVersion for Watching<'_> {
        fn stop_version(&self, _: &ReleaseVersion) -> Archived {
            *self.seen.borrow_mut() = std::fs::read_to_string(self.entries).ok();
            Archived {
                stopped: Vec::new(),
                released: Vec::new(),
                failures: Vec::new(),
            }
        }
    }
    let root = tempfile::tempdir().expect("root");
    let file = entries(root.path());
    let stop = Watching {
        entries: &file,
        seen: RefCell::default(),
    };

    archive(&versions(), &version("0.6.5"), &stop, &file, at()).expect("archives");

    let seen = stop.seen.borrow().clone().expect("the entry was there");
    let table: toml::Table = seen.parse().expect("toml");
    assert_eq!(table["0.6.5"]["state"].as_str(), Some("archived"));
    assert!(table["0.6.5"].get("at").is_some());
}

#[test]
fn archive_stops_the_versions_running_tasks() {
    let root = tempfile::tempdir().expect("root");
    let state = tempfile::tempdir().expect("state");
    let board = FakeBoard::default();
    let first = running(state.path(), &board, 13, 7);
    let second = running(state.path(), &board, 15, 9);
    let table = Table::with(&[7, 9], &[]);
    let stop = StopVersionTasks {
        state_dir: state.path(),
        board: &board,
        processes: &table,
        grace: Duration::from_millis(50),
        tasks_of: &tasks_of,
    };

    let done = archive(
        &versions(),
        &version("0.6.5"),
        &stop,
        &entries(root.path()),
        at(),
    )
    .expect("archives");

    assert_eq!(done.stopped.len(), 2);
    assert!(done.failures.is_empty(), "{:?}", done.failures);
    assert!(run_stopped(&first) && run_stopped(&second));
    assert!(table.alive.borrow().is_empty());
}

#[test]
fn archive_leaves_other_versions_running() {
    let root = tempfile::tempdir().expect("root");
    let state = tempfile::tempdir().expect("state");
    let board = FakeBoard::default();
    running(state.path(), &board, 13, 7);
    let other = running(state.path(), &board, 14, 8);
    let table = Table::with(&[7, 8], &[]);
    let stop = StopVersionTasks {
        state_dir: state.path(),
        board: &board,
        processes: &table,
        grace: Duration::from_millis(50),
        tasks_of: &tasks_of,
    };

    archive(
        &versions(),
        &version("0.6.5"),
        &stop,
        &entries(root.path()),
        at(),
    )
    .expect("archives");

    assert!(table.alive.borrow().contains(&8), "the other run lives");
    assert!(!run_stopped(&other));
    let claims = board.claims().expect("claims");
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].task, TicketId::from(14));
    let written = std::fs::read_to_string(entries(root.path())).expect("entries");
    assert!(!written.contains("0.6.6"), "{written}");
}

#[test]
fn archive_frees_the_claims_it_stopped() {
    let root = tempfile::tempdir().expect("root");
    let state = tempfile::tempdir().expect("state");
    let board = FakeBoard::default();
    running(state.path(), &board, 13, 7);
    let table = Table::with(&[7], &[]);
    let stop = StopVersionTasks {
        state_dir: state.path(),
        board: &board,
        processes: &table,
        grace: Duration::from_millis(50),
        tasks_of: &tasks_of,
    };

    let done = archive(
        &versions(),
        &version("0.6.5"),
        &stop,
        &entries(root.path()),
        at(),
    )
    .expect("archives");

    assert_eq!(
        done.released,
        vec![Released {
            task: TicketId::from(13),
            instance: instance(7),
        }]
    );
    assert!(board.claims().expect("claims").is_empty());
}

#[test]
fn archive_names_what_it_could_not_stop() {
    let root = tempfile::tempdir().expect("root");
    let state = tempfile::tempdir().expect("state");
    let board = FakeBoard::default();
    let stuck = running(state.path(), &board, 13, 7);
    let freed = running(state.path(), &board, 15, 9);
    let table = Table::with(&[7, 9], &[7]);
    let stop = StopVersionTasks {
        state_dir: state.path(),
        board: &board,
        processes: &table,
        grace: Duration::from_millis(50),
        tasks_of: &tasks_of,
    };

    let done = archive(
        &versions(),
        &version("0.6.5"),
        &stop,
        &entries(root.path()),
        at(),
    )
    .expect("the entry is written whatever survives");

    assert_eq!(done.failures.len(), 1, "{:?}", done.failures);
    assert!(matches!(
        &done.failures[0],
        Failure::Survived { pid: 7, run_dir, .. } if *run_dir == stuck
    ));
    assert!(run_stopped(&freed) && !run_stopped(&stuck));
    // The survivor keeps its claim; the one that ended is freed.
    let claims = board.claims().expect("claims");
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].task, TicketId::from(13));
    assert!(entries(root.path()).exists());
}

#[test]
fn an_archived_version_is_refused_and_nothing_is_written() {
    let root = tempfile::tempdir().expect("root");
    let known = Versions::of_states(&[(
        "0.6.5",
        VersionState::Archived(crate::domain::ArchivedBy::Release),
    )]);
    struct Never;
    impl StopVersion for Never {
        fn stop_version(&self, _: &ReleaseVersion) -> Archived {
            unreachable!("nothing is stopped")
        }
    }

    let refusal = archive(
        &known,
        &version("0.6.5"),
        &Never,
        &entries(root.path()),
        at(),
    )
    .expect_err("refused");

    assert_eq!(refusal, ArchiveRefusal::AlreadyArchived(version("0.6.5")));
    assert!(!entries(root.path()).exists());
}

/// A board with epic 1 and a running task 13 under it, a forge with an open pull request, and
/// the stop of version 0.6.5 over them: what the archive path is given to act on.
fn archived_with_a_pull_request() -> (FakeBoard, FakeForge, Opened, tempfile::TempDir) {
    let state = tempfile::tempdir().expect("state");
    let board = FakeBoard::default();
    board.add_epic(TicketId::from(1), "An epic");
    running(state.path(), &board, 13, 7);
    let forge = FakeForge::default();
    let opened = forge
        .open_pull_request(&NewPullRequest {
            head: BranchName::from("feature/0.6.5-1-13"),
            base: BranchName::from("feature/0.6.5"),
            title: "A task".to_owned().into(),
            body: String::new().into(),
        })
        .expect("opens");
    let table = Table::with(&[7], &[]);
    let stop = StopVersionTasks {
        state_dir: state.path(),
        board: &board,
        processes: &table,
        grace: Duration::from_millis(50),
        tasks_of: &tasks_of,
    };
    let root = tempfile::tempdir().expect("root");
    archive(
        &versions(),
        &version("0.6.5"),
        &stop,
        &entries(root.path()),
        at(),
    )
    .expect("archives");
    (board, forge, opened, state)
}

#[test]
fn archive_leaves_pull_requests_open() {
    let (_board, forge, opened, _state) = archived_with_a_pull_request();
    let Opened::New(pr) = opened else {
        panic!("a new pull request");
    };

    // Still open: a closed one is refused its merge, and an open one merges.
    let merged = forge
        .merge_pull_request(pr.number, MergeStrategy::Merge, None)
        .expect("the pull request is still open");
    assert_eq!(merged, MergeOutcome::Merged);
}

#[test]
fn archive_leaves_the_epics_on_the_board() {
    let (board, _forge, _opened, _state) = archived_with_a_pull_request();

    assert_eq!(board.closed_as(TicketId::from(1)), None, "the epic is open");
    let epics = board.epics().expect("epics");
    assert!(epics.iter().any(|epic| epic.id == TicketId::from(1)));
}

#[test]
fn archive_preview_counts_what_stops_and_what_stays() {
    fn square(ticket: u64, state: SquareState, pr: Option<u64>) -> Square {
        Square {
            ticket: TicketId::from(ticket),
            title: format!("Task {ticket}"),
            state,
            phase: None,
            blocked_by: Vec::new(),
            question: None,
            waits: Vec::new(),
            phases_done: 0,
            phases_total: 0,
            pull_request: pr.map(|number| (number, None)),
            cost: None,
        }
    }
    fn epic(number: u64, release: &str, stage: EpicStage, squares: Vec<Square>) -> EpicView {
        EpicView {
            number: TicketId::from(number),
            title: format!("Epic {number}"),
            stage,
            half_filed: false,
            release: Some(ReleaseVersion::from(release.to_owned())),
            done: 0,
            total: 0,
            question: None,
            hold: None,
            hold_way_out: None,
            closed: false,
            squares,
        }
    }
    fn question(number: u64, raised_on: u64) -> InboxItem {
        InboxItem {
            kind: NextKind::Question,
            title: format!("Question #{number}"),
            blocks: 0,
            how: String::new(),
            command: None,
            link: None,
            number: Some(TicketId::from(number)),
            question: Some(QuestionView {
                text: "Which?".to_owned(),
                raised_on: Some(TicketId::from(raised_on)),
                door: false,
                proposal: None,
                escalation: None,
                holds: Vec::new(),
            }),
            release: None,
        }
    }
    let state = ChairState {
        project: ProjectName::from("ways"),
        root: PathBuf::from("/srv/ways"),
        gathered_at: UNIX_EPOCH,
        reason: None,
        inbox: vec![question(900, 11), question(901, 21), question(902, 10)],
        problems: Vec::new(),
        now: NowView::default(),
        epics: vec![
            epic(
                10,
                "0.6.5",
                EpicStage::Challenged,
                vec![
                    square(11, SquareState::Running, Some(500)),
                    square(12, SquareState::Done, Some(501)),
                    square(13, SquareState::Ready, None),
                ],
            ),
            epic(14, "0.6.5", EpicStage::Done, Vec::new()),
            epic(
                20,
                "0.6.6",
                EpicStage::Challenged,
                vec![square(21, SquareState::Running, Some(600))],
            ),
        ],
        bookkeeper: BookkeeperView::default(),
        versions: Vec::new(),
        releases: Vec::new(),
        closed: Vec::new(),
    };
    let found = preview(&state, &version("0.6.5"));
    assert_eq!(found.epics, 2);
    assert_eq!(found.done, 1);
    assert_eq!(found.running, vec![TicketId::from(11)]);
    assert_eq!(found.pull_requests, 1);
    assert_eq!(found.questions, 2);
}
