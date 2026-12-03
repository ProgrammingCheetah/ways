use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::*;
use crate::app::actions::Ending;
use crate::fakes::{FakeForge, FakeProcesses, PrRequest};
use crate::ports::{BaseName, PrNumber};

const TASK: u64 = 1438;
const SLICE: &str = "feature/0.6.1-1412-1438";

/// A project with the task's workspace in its workspaces folder, and a sibling's beside it.
struct Place {
    _dir: tempfile::TempDir,
    root: PathBuf,
    workspaces: PathBuf,
    workspace: PathBuf,
    sibling: PathBuf,
    forge: FakeForge,
    processes: FakeProcesses,
    /// Each drop asked for: the slice, and the processes still running then.
    drops: RefCell<Vec<(SliceName, Vec<Found>)>>,
}

impl Place {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = fs::canonicalize(dir.path()).expect("real path");
        let workspaces = root.join(".zaf/workspaces");
        let workspace = workspaces.join(SLICE);
        let sibling = workspaces.join("feature/0.6.1-1412-1440");
        for folder in [&workspace, &sibling] {
            fs::create_dir_all(folder).expect("mkdir");
        }
        Self {
            _dir: dir,
            root,
            workspaces,
            workspace,
            sibling,
            forge: FakeForge::default(),
            processes: FakeProcesses::default(),
            drops: RefCell::default(),
        }
    }

    fn task() -> TicketId {
        TicketId::from(TASK)
    }

    fn records(&self) -> SliceRecords {
        SliceRecords::new(&self.root)
    }

    /// The open slice's workspace record, naming `workspace`.
    fn record_workspace(&self, workspace: &Path) {
        let file = self.root.join(format!(".zaf/slices/{TASK}"));
        fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
        fs::write(file, workspace.display().to_string()).expect("write");
    }

    /// A pull request on the forge, recorded for the open slice; merged when asked.
    fn record_pr(&self, merged: bool) -> PrNumber {
        let pr = self
            .forge
            .open_pr(&PrRequest {
                slice: SliceName::from(SLICE),
                base: BaseName::from("feature/0.6.1"),
                title: "zaf clean".to_owned(),
                body: String::new(),
            })
            .expect("open pr");
        if merged {
            self.forge.merge(pr).expect("merge");
        }
        let file = self.root.join(format!(".zaf/slices/{TASK}.pr"));
        fs::write(file, pr.get().to_string()).expect("write");
        pr
    }

    /// The slice dropped: its records moved to the ended folder, with the time.
    fn dropped(&self) {
        self.record_workspace(&self.workspace);
        self.records()
            .end(Self::task(), Ending::Dropped(SystemTime::now()))
            .expect("end");
    }

    fn state_dir(&self) -> PathBuf {
        self.root.join(".zaf")
    }

    /// A phase run folder of `task` named `name`, recording `groups`.
    fn phase_run(&self, name: &str, task: u64, groups: &[u32]) -> PathBuf {
        let run = self.state_dir().join(PHASES_DIR).join(name);
        fs::create_dir_all(&run).expect("mkdir");
        fs::write(run.join("task"), format!("{task}\n")).expect("task");
        let lines: String = groups.iter().map(|group| format!("{group}\n")).collect();
        fs::write(run.join("groups"), lines).expect("groups");
        run
    }

    /// A process the task's own run started in `dir`: it carries that run as its `ZAF_RUN`.
    fn run(&self, dir: &Path, pid: u32, terminal: bool) {
        let run = self.phase_run("implement-instance-1-on-1412-task-1438", TASK, &[]);
        self.carrying(dir, &run, pid, terminal);
    }

    /// A process in `dir` that carries `run` as its `ZAF_RUN`.
    fn carrying(&self, dir: &Path, run: &Path, pid: u32, terminal: bool) {
        self.processes.run_carrying(
            dir,
            run,
            Found {
                pid: Pid::from(pid),
                terminal,
            },
        );
    }

    /// A process in `dir` that carries no run: one the Engineer started there.
    fn stranger(&self, dir: &Path, pid: u32) {
        self.processes.run(
            dir,
            Found {
                pid: Pid::from(pid),
                terminal: false,
            },
        );
    }

    fn clean(&self) -> Result<Cleaned, CleanError> {
        let records = self.records();
        let drop = |slice: &SliceName| {
            self.drops
                .borrow_mut()
                .push((slice.clone(), self.processes.running()));
            Ok(())
        };
        clean_with(
            &CleanPorts {
                records: &records,
                workspaces: &self.workspaces,
                state_dir: &self.state_dir(),
                forge: Ok(&self.forge),
                processes: &self.processes,
                drop: &drop,
            },
            Self::task(),
        )
    }

    fn pids(found: &[Found]) -> Vec<u32> {
        found.iter().map(|found| found.pid.get()).collect()
    }
}

fn pids(pids: &[u32]) -> Vec<Pid> {
    pids.iter().copied().map(Pid::from).collect()
}

#[test]
fn clean_ends_processes_then_drops_workspace() {
    let place = Place::new();
    place.dropped();
    place.run(&place.workspace, 101, false);
    place.run(&place.workspace.join("target/debug"), 102, false);
    place.run(&place.sibling, 201, false);

    let cleaned = place.clean().expect("clean");

    assert_eq!(
        cleaned,
        Cleaned {
            ended: pids(&[101, 102]),
            left: Vec::new(),
            unowned: Vec::new(),
            dropped: true,
        }
    );
    assert_eq!(place.processes.ends(), vec![(pids(&[101, 102]), GRACE)]);
    // The workspace's processes were gone before it was dropped; the sibling's still runs.
    let drops = place.drops.borrow();
    assert_eq!(drops.len(), 1, "one drop");
    assert_eq!(drops[0].0, SliceName::from(SLICE));
    assert_eq!(Place::pids(&drops[0].1), vec![201]);
}

#[test]
fn clean_leaves_a_process_with_a_terminal() {
    let place = Place::new();
    place.dropped();
    place.run(&place.workspace, 101, true);
    place.run(&place.workspace, 102, false);

    let cleaned = place.clean().expect("clean");

    assert_eq!(cleaned.ended, pids(&[102]));
    assert_eq!(cleaned.left, pids(&[101]));
    assert!(cleaned.dropped);
    assert_eq!(place.processes.ends(), vec![(pids(&[102]), GRACE)]);
    assert_eq!(Place::pids(&place.processes.running()), vec![101]);
}

#[test]
fn clean_leaves_a_lone_terminal_and_ends_nothing() {
    let place = Place::new();
    place.dropped();
    place.run(&place.workspace, 101, true);

    let cleaned = place.clean().expect("clean");

    assert_eq!(cleaned.left, pids(&[101]));
    assert!(cleaned.ended.is_empty());
    assert!(place.processes.ends().is_empty(), "no end asked for");
    assert_eq!(place.drops.borrow().len(), 1);
}

#[test]
fn clean_refuses_an_open_task() {
    let place = Place::new();
    place.record_workspace(&place.workspace);
    place.run(&place.workspace, 101, false);

    // An open slice with no pull request, then with one not merged.
    assert_eq!(place.clean(), Err(CleanError::Open(Place::task())));
    place.record_pr(false);
    assert_eq!(place.clean(), Err(CleanError::Open(Place::task())));

    assert!(place.processes.ends().is_empty(), "nothing ended");
    assert!(place.drops.borrow().is_empty(), "nothing dropped");
    assert_eq!(Place::pids(&place.processes.running()), vec![101]);
}

#[test]
fn clean_refuses_an_open_slice_beside_an_earlier_dropped_one() {
    let place = Place::new();
    place.dropped();
    // The task's slice was opened again: its fix works in the workspace.
    place.record_workspace(&place.workspace);
    place.record_pr(false);

    assert_eq!(place.clean(), Err(CleanError::Open(Place::task())));
    assert!(place.drops.borrow().is_empty(), "nothing dropped");
}

#[test]
fn clean_takes_an_open_slice_whose_pull_request_merged() {
    let place = Place::new();
    place.record_workspace(&place.workspace);
    place.record_pr(true);
    place.run(&place.workspace, 101, false);

    let cleaned = place.clean().expect("clean");

    assert_eq!(cleaned.ended, pids(&[101]));
    assert_eq!(place.drops.borrow()[0].0, SliceName::from(SLICE));
}

#[test]
fn clean_refuses_when_the_forge_cannot_say_merged() {
    let place = Place::new();
    place.record_workspace(&place.workspace);
    place.record_pr(true);
    place.forge.fail_merged_reads();

    assert!(matches!(place.clean(), Err(CleanError::Port(_))));
    assert!(place.drops.borrow().is_empty(), "nothing dropped");
}

#[test]
fn clean_refuses_a_task_with_no_record() {
    let place = Place::new();
    place.run(&place.workspace, 101, false);

    assert_eq!(place.clean(), Err(CleanError::NoRecord(Place::task())));
    assert!(place.processes.ends().is_empty(), "nothing ended");
}

#[test]
fn clean_touches_no_workspace_outside_the_workspaces_folder() {
    let place = Place::new();
    let elsewhere = place.root.join("src");
    fs::create_dir_all(&elsewhere).expect("mkdir");
    place.record_workspace(&elsewhere);
    place
        .records()
        .end(Place::task(), Ending::Dropped(SystemTime::now()))
        .expect("end");
    place.run(&elsewhere, 101, false);

    assert_eq!(
        place.clean(),
        Err(CleanError::Outside {
            task: Place::task(),
            workspace: elsewhere,
        })
    );
    assert!(place.processes.ends().is_empty(), "nothing ended");
    assert!(place.drops.borrow().is_empty(), "nothing dropped");
}

#[test]
fn clean_refuses_the_workspaces_folder_itself() {
    let place = Place::new();
    place.record_workspace(&place.workspaces);
    place
        .records()
        .end(Place::task(), Ending::Dropped(SystemTime::now()))
        .expect("end");

    assert!(matches!(place.clean(), Err(CleanError::Outside { .. })));
    assert!(place.drops.borrow().is_empty(), "nothing dropped");
}

#[test]
fn clean_drops_a_workspace_already_gone() {
    let place = Place::new();
    place.dropped();
    fs::remove_dir_all(&place.workspace).expect("rm");

    let cleaned = place.clean().expect("clean");

    assert!(cleaned.ended.is_empty());
    assert_eq!(place.drops.borrow()[0].0, SliceName::from(SLICE));
}

#[test]
fn clean_reports_a_failed_drop() {
    let place = Place::new();
    place.dropped();
    let records = place.records();
    let drop = |_: &SliceName| Err("FAIL workspace-drop: exit 1".to_owned());
    let cleaned = clean_with(
        &CleanPorts {
            records: &records,
            workspaces: &place.workspaces,
            state_dir: &place.state_dir(),
            forge: Ok(&place.forge),
            processes: &place.processes,
            drop: &drop,
        },
        Place::task(),
    );
    assert_eq!(
        cleaned,
        Err(CleanError::Drop("FAIL workspace-drop: exit 1".to_owned()))
    );
}

#[test]
fn clean_never_ends_itself() {
    let place = Place::new();
    place.dropped();
    place.run(&place.workspace, std::process::id(), false);

    let cleaned = place.clean().expect("clean");

    assert!(cleaned.ended.is_empty());
    assert!(place.processes.ends().is_empty(), "no end asked for");
}

#[test]
fn clean_ends_only_what_the_tasks_runs_started() {
    let place = Place::new();
    place.dropped();
    // The task's phase run, and a launch made inside it: both record the instance's group 700.
    let phase = place.phase_run("implement-instance-1-on-1412-task-1438", TASK, &[700]);
    let launch = place
        .state_dir()
        .join(crate::app::spawn::RUNS_DIR)
        .join("implement-instance-1-on-1412");
    fs::create_dir_all(&launch).expect("mkdir");
    fs::write(launch.join("groups"), "700\n").expect("groups");
    // Another task's run, whose process strayed into this workspace.
    let other = place.phase_run("implement-instance-2-on-1412-task-1440", 1440, &[800]);
    place.carrying(&place.workspace, &phase, 101, false);
    place.carrying(&place.workspace, &launch, 102, false);
    place.carrying(&place.workspace, &other, 103, false);
    // An editor's language server the Engineer opened there carries no run at all.
    place.stranger(&place.workspace, 104);

    let cleaned = place.clean().expect("clean");

    assert_eq!(cleaned.ended, pids(&[101, 102]));
    assert_eq!(cleaned.unowned, pids(&[103, 104]));
    assert!(cleaned.left.is_empty());
    assert_eq!(place.processes.ends(), vec![(pids(&[101, 102]), GRACE)]);
    assert_eq!(Place::pids(&place.processes.running()), vec![103, 104]);
}
