use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::domain::{
    ContainerId, ContainerName, ContainerSpec, ImageRef, Instance, InstanceNumber, RoleName,
    Ticket, TicketState,
};
use crate::fakes::{ContainerCall, FakeBoard, FakeContainerRuntime};

const SCHEDULER: u32 = 50;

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

fn at() -> mark::Stopped {
    mark::Stopped {
        version: "0.6.1".to_owned(),
        at: UNIX_EPOCH + Duration::from_secs(1_800_000_000),
    }
}

/// Processes held in memory: the pids alive, the ones that shrug off even `SIGKILL`, every signal
/// sent in order, and the scheduler's lock, let go when the scheduler is ended.
struct Table {
    alive: RefCell<BTreeSet<u32>>,
    /// The process groups that have a process, each ended by any signal to it as a whole.
    groups: RefCell<BTreeSet<u32>>,
    immortal: BTreeSet<u32>,
    sent: RefCell<Vec<(u32, Option<u32>, Signal)>>,
    lock: RefCell<Option<File>>,
    /// The state folder of a hub's watch that lets its lock go once the stop mark is there.
    ends_on_mark: RefCell<Option<PathBuf>>,
    /// The start each pid that runs now was given, for the pids a test names.
    starts: Vec<(u32, &'static str)>,
}

impl Table {
    fn with(pids: &[u32]) -> Self {
        Self {
            alive: RefCell::new(pids.iter().copied().collect()),
            groups: RefCell::default(),
            immortal: BTreeSet::new(),
            sent: RefCell::default(),
            lock: RefCell::default(),
            ends_on_mark: RefCell::default(),
            starts: Vec::new(),
        }
    }

    /// The table with `groups` alive, each known by its id alone.
    fn grouped(self, groups: &[u32]) -> Self {
        self.groups.borrow_mut().extend(groups.iter().copied());
        self
    }

    /// The scheduler, pid [`SCHEDULER`], holding the lock under `state_dir`.
    fn scheduling(self, state_dir: &Path) -> Self {
        self.holding(state_dir, false)
    }

    /// A hub's watch in the hub, pid [`SCHEDULER`], holding the lock under `state_dir`; when it
    /// `ends`, it lets the lock go once the stop mark is there, as its loop does.
    fn watching(self, state_dir: &Path, ends: bool) -> Self {
        if ends {
            *self.ends_on_mark.borrow_mut() = Some(state_dir.to_owned());
        }
        self.holding(state_dir, true)
    }

    fn holding(self, state_dir: &Path, hub: bool) -> Self {
        std::fs::create_dir_all(state_dir).expect("state");
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(state_dir.join(lock::LOCK_FILE))
            .expect("lock file");
        file.lock().expect("lock");
        let line = lock::Holding {
            pid: SCHEDULER,
            start: "1000".to_owned(),
            since: "2027-01-15T08:00:00Z".to_owned(),
            zaf: "0.6.1".to_owned(),
            version: "0.6.1".to_owned(),
            hub,
            end: None,
            ended: None,
        }
        .line();
        file.write_all(line.as_bytes()).expect("line");
        self.alive.borrow_mut().insert(SCHEDULER);
        *self.lock.borrow_mut() = Some(file);
        self
    }

    fn signalled(&self) -> Vec<u32> {
        self.sent.borrow().iter().map(|(pid, _, _)| *pid).collect()
    }
}

impl Processes for Table {
    fn alive(&self, holder: &Holder) -> bool {
        self.alive.borrow().contains(&holder.pid)
    }

    fn group_of(&self, holder: &Holder) -> Option<u32> {
        self.alive(holder).then_some(holder.pid + 1000)
    }

    fn signal(&self, holder: &Holder, group: Option<u32>, signal: Signal) {
        self.sent.borrow_mut().push((holder.pid, group, signal));
        if self.immortal.contains(&holder.pid) {
            return;
        }
        self.alive.borrow_mut().remove(&holder.pid);
        if holder.pid == SCHEDULER {
            self.lock.borrow_mut().take();
        }
    }

    fn pause(&self, _: Duration) {
        let ends = self.ends_on_mark.borrow().clone();
        if ends.is_some_and(|state_dir| mark::stopped(&state_dir).is_some()) {
            self.lock.borrow_mut().take();
        }
    }

    fn group_alive(&self, group: u32) -> bool {
        self.groups.borrow().contains(&group)
    }

    /// Recorded as sent by pid 0, since no holder is named.
    fn signal_group(&self, group: u32, signal: Signal) {
        self.sent.borrow_mut().push((0, Some(group), signal));
        self.groups.borrow_mut().remove(&group);
    }

    fn started(&self, pid: u32) -> Option<String> {
        self.starts
            .iter()
            .find(|(of, _)| *of == pid)
            .map(|(_, start)| (*start).to_owned())
    }
}

/// Writes a run folder of `task` under `state_dir`, held by `pid`, recording `groups`.
fn run(state_dir: &Path, task: u64, pid: u32, groups: &[u32]) -> PathBuf {
    let dir = state_dir
        .join(PHASES_DIR)
        .join(format!("implement-instance-{pid}-on-1-task-{task}"));
    std::fs::create_dir_all(&dir).expect("run folder");
    std::fs::write(dir.join("instance"), instance(pid).to_string()).expect("instance");
    std::fs::write(dir.join("pid"), holder(pid).to_string()).expect("pid");
    let lines: String = groups.iter().map(|group| format!("{group}\n")).collect();
    std::fs::write(dir.join("groups"), lines).expect("groups");
    std::fs::write(dir.join("task"), format!("{task}\n")).expect("task");
    dir
}

/// Writes a run folder `name` under `state_dir`'s `runs/`: a launch's, held by `pid` and naming
/// `instance` in its record, or a local CI run's with neither; recording `groups`.
fn launch(state_dir: &Path, name: &str, held: Option<(u32, &str)>, groups: &[u32]) -> PathBuf {
    let dir = state_dir.join(RUNS_DIR).join(name);
    std::fs::create_dir_all(&dir).expect("run folder");
    if let Some((pid, instance)) = held {
        let record = format!(
            r#"{{"instance": "{instance}", "tasks": [], "reserved_at": "2027-01-15T08:00:00Z"}}"#
        );
        std::fs::write(dir.join(LAUNCH_FILE), record).expect("record");
        std::fs::write(dir.join(HOLDER_FILE), holder(pid).to_string()).expect("pid");
        // The broker's record of the launch's key, beside which its end is marked.
        std::fs::write(dir.join(crate::app::broker::LAUNCH_RECORD), "").expect("key record");
    }
    let lines: String = groups.iter().map(|group| format!("{group}\n")).collect();
    std::fs::write(dir.join("groups"), lines).expect("groups");
    dir
}

fn ticket(task: u64) -> Ticket {
    Ticket {
        id: TicketId::from(task),
        epic: Some(TicketId::from(1)),
        title: "A task".into(),
        body: "".into(),
        state: Some(TicketState::Ready),
        url: "".into(),
        kind: None,
    }
}

fn graces() -> Graces {
    Graces {
        run: Duration::from_millis(100),
        scheduler: Duration::from_millis(100),
    }
}

#[test]
fn runs_then_scheduler_then_marks_and_releases() {
    let state = tempfile::tempdir().expect("state");
    let first = run(state.path(), 13, 7, &[1007, 70]);
    let second = run(state.path(), 14, 8, &[1008]);
    let board = FakeBoard::default();
    for (task, number) in [(13, 7), (14, 8)] {
        board.add_ticket(ticket(task));
        board
            .claim(TicketId::from(task), &instance(number))
            .expect("claim");
    }
    let table = Table::with(&[7, 8]).scheduling(state.path());

    let stopped = stop_build(state.path(), &at(), &board, &table, graces(), None).expect("stops");

    assert!(stopped.failures.is_empty(), "{:?}", stopped.failures);
    assert_eq!(stopped.runs.len(), 2);
    assert_eq!(
        stopped.scheduler,
        Some(StoppedScheduler {
            pid: SCHEDULER,
            killed: false,
            hub: false,
        })
    );
    // Every group of every run gets its TERM before any KILL, and the scheduler comes after.
    let sent = table.sent.borrow().clone();
    let term: Vec<_> = sent
        .iter()
        .take_while(|(_, _, signal)| *signal == Signal::Terminate)
        .map(|(pid, group, _)| (*pid, *group))
        .collect();
    assert_eq!(
        term,
        vec![(7, Some(1007)), (7, Some(70)), (8, Some(1008))],
        "{sent:?}"
    );
    assert_eq!(table.signalled().last(), Some(&SCHEDULER));
    assert_eq!(
        sent.last().map(|(_, group, signal)| (*group, *signal)),
        Some((None, Signal::Terminate)),
        "the scheduler let its lock go on TERM"
    );
    assert!(mark::stopped(state.path()).is_some(), "the mark is there");
    assert!(run_stopped(&first) && run_stopped(&second));
    assert_eq!(stopped.released.len(), 2);
    assert!(board.claims().expect("claims").is_empty());
}

#[test]
fn build_stop_releases_a_phase_started_at_the_read() {
    let state = tempfile::tempdir().expect("state");
    let dir = run(state.path(), 13, 7, &[]);
    std::fs::remove_file(dir.join("pid")).expect("no holder yet");
    let board = FakeBoard::default();
    board.add_ticket(ticket(13));
    board
        .claim(TicketId::from(13), &instance(7))
        .expect("claim");
    let table = Table::with(&[]).scheduling(state.path());

    let stopped = stop_build(state.path(), &at(), &board, &table, graces(), None).expect("stops");

    assert!(stopped.failures.is_empty(), "{:?}", stopped.failures);
    assert_eq!(stopped.runs.len(), 1);
    assert!(run_stopped(&dir));
    assert_eq!(stopped.released.len(), 1);
    assert!(board.claims().expect("claims").is_empty());
}

#[test]
fn an_idle_build_is_only_marked() {
    let state = tempfile::tempdir().expect("state");
    let board = FakeBoard::default();
    let table = Table::with(&[]);

    let stopped = stop_build(state.path(), &at(), &board, &table, graces(), None).expect("stops");

    assert_eq!(
        stopped,
        BuildStopped {
            runs: Vec::new(),
            scheduler: None,
            released: Vec::new(),
            failures: Vec::new(),
        }
    );
    assert_eq!(mark::stopped(state.path()), Some(at()));
    assert!(table.sent.borrow().is_empty());
}

#[test]
fn a_survivor_is_not_marked_and_keeps_its_claim() {
    let state = tempfile::tempdir().expect("state");
    let dir = run(state.path(), 13, 7, &[7]);
    let board = FakeBoard::default();
    board.add_ticket(ticket(13));
    board
        .claim(TicketId::from(13), &instance(7))
        .expect("claim");
    let mut table = Table::with(&[7]);
    table.immortal.insert(7);

    let stopped = stop_build(state.path(), &at(), &board, &table, graces(), None).expect("stops");

    assert!(stopped.runs.is_empty());
    assert!(
        matches!(
            stopped.failures.as_slice(),
            [Failure::Survived { pid: 7, .. }]
        ),
        "{:?}",
        stopped.failures
    );
    assert!(!run_stopped(&dir));
    assert_eq!(board.claims().expect("claims").len(), 1);
}

#[test]
fn a_scheduler_that_holds_on_is_killed() {
    let state = tempfile::tempdir().expect("state");
    let board = FakeBoard::default();
    let table = Table::with(&[]).scheduling(state.path());
    // It shrugs off TERM: only the kill takes its lock away.
    struct Stubborn(Table);
    impl Processes for Stubborn {
        fn alive(&self, holder: &Holder) -> bool {
            self.0.alive(holder)
        }
        fn group_of(&self, holder: &Holder) -> Option<u32> {
            self.0.group_of(holder)
        }
        fn signal(&self, holder: &Holder, group: Option<u32>, signal: Signal) {
            if signal == Signal::Kill {
                self.0.signal(holder, group, signal);
            } else {
                self.0.sent.borrow_mut().push((holder.pid, group, signal));
            }
        }
        fn pause(&self, _: Duration) {}
    }
    let stubborn = Stubborn(table);

    let stopped =
        stop_build(state.path(), &at(), &board, &stubborn, graces(), None).expect("stops");

    assert_eq!(
        stopped.scheduler,
        Some(StoppedScheduler {
            pid: SCHEDULER,
            killed: true,
            hub: false,
        })
    );
    assert!(stopped.failures.is_empty(), "{:?}", stopped.failures);
}

#[test]
fn an_inline_run_is_ended_through_its_body_never_the_tick() {
    let state = tempfile::tempdir().expect("state");
    let dir = state.path().join(PHASES_DIR).join("merge-task-13");
    std::fs::create_dir_all(&dir).expect("run folder");
    std::fs::write(dir.join("inline"), holder(SCHEDULER).to_string()).expect("inline");
    std::fs::write(dir.join("inline-body"), holder(9).to_string()).expect("body");
    std::fs::write(dir.join("groups"), "9\n").expect("groups");
    std::fs::write(dir.join("task"), "13\n").expect("task");
    let board = FakeBoard::default();
    let table = Table::with(&[9, SCHEDULER]);

    let stopped = stop_build(state.path(), &at(), &board, &table, graces(), None).expect("stops");

    assert_eq!(stopped.runs.len(), 1);
    assert_eq!(stopped.runs[0].pid, 9);
    assert!(run_stopped(&dir));
    assert!(
        !table.signalled().contains(&SCHEDULER),
        "no scheduler holds the lock here, and the tick is never a run's holder"
    );
}

/// The spec of a build's container named `name`, as a fake runtime is left running with.
fn container(name: &str) -> ContainerSpec {
    ContainerSpec {
        name: ContainerName::from(name),
        image: ImageRef::from("alpine"),
        mounts: Vec::new(),
        caches: Vec::new(),
    }
}

#[test]
fn build_stop_ends_the_container() {
    let state = tempfile::tempdir().expect("state");
    run(state.path(), 13, 7, &[7]);
    let board = FakeBoard::default();
    board.add_ticket(ticket(13));
    board
        .claim(TicketId::from(13), &instance(7))
        .expect("claim");
    let table = Table::with(&[7]).scheduling(state.path());
    let runtime = FakeContainerRuntime::default();
    runtime.leave(&container("zaf-example-0.6.1"));
    let other = runtime.leave(&container("zaf-example-0.7.0"));
    let build = BuildContainer {
        runtime: &runtime,
        name: ContainerName::from("zaf-example-0.6.1"),
    };

    let stopped =
        stop_build(state.path(), &at(), &board, &table, graces(), Some(&build)).expect("stops");

    assert!(stopped.failures.is_empty(), "{:?}", stopped.failures);
    assert_eq!(stopped.released.len(), 1, "the claim went first");
    assert_eq!(
        runtime.calls(),
        vec![ContainerCall::End(ContainerId::from("zaf-example-0.6.1"))],
        "the container is ended once, by its name"
    );
    let running: Vec<ContainerId> = runtime.running().into_iter().map(|(_, id)| id).collect();
    assert_eq!(running, vec![other], "another build's container stays");
}

#[test]
fn the_stopped_file_is_written_and_read() {
    let dir = tempfile::tempdir().expect("run");
    assert!(!run_stopped(dir.path()));
    mark_run_stopped(dir.path()).expect("written");
    assert!(run_stopped(dir.path()));
    assert_eq!(
        std::fs::read_to_string(dir.path().join(STOPPED_FILE)).expect("read"),
        ""
    );
}

#[test]
fn launches_and_ci_runs_under_runs_are_ended_too() {
    let state = tempfile::tempdir().expect("state");
    let planning = launch(
        state.path(),
        "planning-instance-3-on-1",
        Some((20, "planning instance 3 on #1")),
        &[2020],
    );
    let ci = launch(state.path(), "ci-0002", None, &[30]);
    // An old CI run whose group is gone, a launch that recorded its end, and a launch the
    // scheduler has only reserved: none of them is signalled or marked.
    let old_ci = launch(state.path(), "ci-0001", None, &[31]);
    let ended = launch(
        state.path(),
        "planning-instance-2-on-1",
        Some((21, "planning instance 2 on #1")),
        &[2121],
    );
    std::fs::write(ended.join(EXIT_FILE), "0\n").expect("exit");
    let reserved = launch(
        state.path(),
        "challenger-instance-4-on-1",
        Some((SCHEDULER, "challenger instance 4 on #1")),
        &[],
    );
    let board = FakeBoard::default();
    let table = Table::with(&[20, 21])
        .grouped(&[2020, 30, 2121])
        .scheduling(state.path());

    let stopped = stop_build(state.path(), &at(), &board, &table, graces(), None).expect("stops");

    assert!(stopped.failures.is_empty(), "{:?}", stopped.failures);
    let runs: Vec<(&str, u32)> = stopped
        .runs
        .iter()
        .map(|run| (run.instance.as_str(), run.pid))
        .collect();
    assert_eq!(
        runs,
        vec![("ci-0002", 30), ("planning instance 3 on #1", 20)]
    );
    let sent = table.sent.borrow().clone();
    assert_eq!(
        sent,
        vec![
            (0, Some(30), Signal::Terminate),
            (20, None, Signal::Terminate),
            (0, Some(2020), Signal::Terminate),
            (SCHEDULER, None, Signal::Terminate),
        ],
        "the launcher alone, each live group as a whole, then the scheduler"
    );
    assert!(run_stopped(&planning) && run_stopped(&ci));
    for untouched in [&old_ci, &ended, &reserved] {
        assert!(!run_stopped(untouched), "{}", untouched.display());
    }
    // The ended launch's key names nothing; a CI run holds no key, and the rest are not ended.
    let key_ended = |run: &Path| run.join(crate::app::broker::LAUNCH_ENDED).exists();
    assert!(key_ended(&planning), "the ended launch's key is ended");
    for untouched in [&ci, &old_ci, &ended, &reserved] {
        assert!(!key_ended(untouched), "{}", untouched.display());
    }
    assert!(
        stopped.released.is_empty(),
        "a launch holds no task's claim"
    );
}

#[test]
fn a_hubs_watch_ends_on_the_mark_and_the_hub_is_never_signalled() {
    let state = tempfile::tempdir().expect("state");
    let table = Table::with(&[]).watching(state.path(), true);

    let stopped = stop_build(
        state.path(),
        &at(),
        &FakeBoard::default(),
        &table,
        graces(),
        None,
    )
    .expect("stops");

    assert!(stopped.failures.is_empty(), "{:?}", stopped.failures);
    assert_eq!(
        stopped.scheduler,
        Some(StoppedScheduler {
            pid: SCHEDULER,
            killed: false,
            hub: true,
        })
    );
    assert!(
        !table.signalled().contains(&SCHEDULER),
        "the hub was signalled: {:?}",
        table.sent.borrow()
    );
    assert!(table.lock.borrow().is_none(), "the watch let its lock go");
}

#[test]
fn a_hubs_watch_still_ticking_is_named_and_the_hub_is_not_killed() {
    let state = tempfile::tempdir().expect("state");
    let table = Table::with(&[]).watching(state.path(), false);

    let stopped = stop_build(
        state.path(),
        &at(),
        &FakeBoard::default(),
        &table,
        graces(),
        None,
    )
    .expect("stops");

    assert_eq!(stopped.failures, vec![Failure::HubWatch { pid: SCHEDULER }]);
    assert!(table.sent.borrow().is_empty(), "{:?}", table.sent.borrow());
    assert!(table.alive(&holder(SCHEDULER)), "the hub goes on");
}

#[test]
fn a_ci_run_whose_group_id_another_process_now_leads_is_no_live_run() {
    let state = tempfile::tempdir().expect("state");
    let ci = launch(state.path(), "ci-0003", None, &[]);
    // Recorded led by the run's process that started at 111; the id now leads one from 222.
    std::fs::write(ci.join("groups"), "40\n40 111\n").expect("groups");
    let table = Table {
        starts: vec![(40, "222")],
        ..Table::with(&[]).grouped(&[40])
    };

    let stopped = stop_build(
        state.path(),
        &at(),
        &FakeBoard::default(),
        &table,
        graces(),
        None,
    )
    .expect("stops");

    assert!(stopped.runs.is_empty(), "{:?}", stopped.runs);
    assert!(table.sent.borrow().is_empty(), "{:?}", table.sent.borrow());
    assert!(!run_stopped(&ci), "not marked stopped");
}

#[test]
fn a_launch_made_inside_a_phase_run_it_ended_has_its_key_ended() {
    let state = tempfile::tempdir().expect("state");
    // The phase run records the instance's group 2070, as `zaf launch` records it in both.
    run(state.path(), 13, 7, &[1007, 2070]);
    let made = launch(
        state.path(),
        "implement-instance-7-on-1",
        Some((71, "implement instance 7 on #1")),
        &[2070],
    );
    let other = launch(
        state.path(),
        "planning-instance-9-on-1",
        Some((91, "planning instance 9 on #1")),
        &[2090],
    );
    // Both launches' `zaf launch` are gone: the phase's end took this one, the other ended alone.
    let table = Table::with(&[7]);

    let stopped = stop_build(
        state.path(),
        &at(),
        &FakeBoard::default(),
        &table,
        graces(),
        None,
    )
    .expect("stops");

    assert!(stopped.failures.is_empty(), "{:?}", stopped.failures);
    assert!(made.join(crate::app::broker::LAUNCH_ENDED).exists());
    assert!(!other.join(crate::app::broker::LAUNCH_ENDED).exists());
}
