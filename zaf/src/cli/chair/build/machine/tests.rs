use std::ffi::OsStr;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use super::{Launch, Machine, Processes, detach, dropped, signal_target};
use crate::app::chair::ReleaseVersion;
use crate::app::hub::controls::Failure;
use crate::app::schedule::lock::Holding;
use crate::app::settings::LocalSetting;
use crate::cli::chair::build::{Answered, Control, Controls, answer, asked};
use crate::cli::chair::keys::Key;
use crate::cli::chair::support::ways;
use crate::ports::Holder;

fn holding(pid: u32) -> Holding {
    Holding {
        pid,
        start: "12345".to_owned(),
        since: "2026-11-19T03:00:00Z".to_owned(),
        zaf: "0.5.1".to_owned(),
        version: "0.5.2".to_owned(),
        hub: false,
        end: None,
        ended: None,
    }
}

/// A machine that records what it was asked to start and signal, with `running` holding the lock.
#[derive(Default)]
struct Fake {
    running: Option<Holding>,
    launched: Mutex<Vec<Launch>>,
    terminated: Mutex<Vec<Holder>>,
    asked: Mutex<Vec<PathBuf>>,
}

impl Processes for Fake {
    fn program(&self) -> Result<PathBuf, String> {
        Ok(PathBuf::from("/usr/local/bin/zaf"))
    }

    fn scheduler(&self, _state_dir: &Path) -> Option<Holding> {
        self.running.clone()
    }

    fn terminate(&self, holder: &Holder) {
        self.terminated
            .lock()
            .expect("not poisoned")
            .push(holder.clone());
    }

    fn detach(&self, launch: &Launch) -> Result<u32, String> {
        self.launched
            .lock()
            .expect("not poisoned")
            .push(launch.clone());
        Ok(5150)
    }

    fn ask_tick(&self, state_dir: &Path) -> Result<Option<Holding>, String> {
        self.asked
            .lock()
            .expect("not poisoned")
            .push(state_dir.to_owned());
        Ok(self.running.clone())
    }
}

#[test]
fn the_sigterm_goes_to_the_scheduler_the_lock_names_and_no_other() {
    assert_eq!(
        signal_target(Some(&holding(4242)), 4242),
        Ok(Holder {
            pid: 4242,
            start: "12345".to_owned(),
        })
    );
    assert!(matches!(
        signal_target(Some(&holding(4343)), 4242),
        Err(Failure::Refused(why)) if why.starts_with("another scheduler holds the lock now (pid 4343")
    ));
    assert_eq!(
        signal_target(None, 4242),
        Err(Failure::Refused("no scheduler runs now".to_owned()))
    );
}

#[test]
fn a_hubs_watch_is_never_signalled_since_its_process_is_the_hub() {
    let watch = Holding {
        hub: true,
        ..holding(4242)
    };
    assert!(matches!(
        signal_target(Some(&watch), 4242),
        Err(Failure::Refused(why)) if why.starts_with("the scheduler is a hub's watch (pid 4242")
    ));
}

#[test]
fn stopping_signals_the_lock_holder_and_a_changed_lock_signals_nothing() {
    let machine = Machine::with(
        None,
        Fake {
            running: Some(holding(4242)),
            ..Fake::default()
        },
    );
    assert_eq!(
        machine.stop(Path::new("/srv/ways"), 4242),
        Ok("the scheduler (pid 4242) stops after its tick".to_owned())
    );
    assert!(machine.stop(Path::new("/srv/ways"), 999).is_err());
    assert_eq!(
        *machine.processes.terminated.lock().expect("not poisoned"),
        [Holder {
            pid: 4242,
            start: "12345".to_owned(),
        }],
        "one signal, to the pid asked about"
    );
}

#[test]
fn starting_runs_the_verb_detached_in_the_project_with_its_log_under_zaf_logs() {
    let machine = Machine::with(None, Fake::default());
    let root = Path::new("/srv/ways");

    let said = machine
        .start(root, &ReleaseVersion::from("0.5.2"), "0.5.2")
        .expect("started");

    let launched = machine.processes.launched.lock().expect("not poisoned");
    let [launch] = launched.as_slice() else {
        panic!("one launch: {launched:?}");
    };
    assert_eq!(launch.program, PathBuf::from("/usr/local/bin/zaf"));
    assert_eq!(launch.args, ["spawn", "--watch", "--version", "0.5.2"]);
    assert_eq!(launch.folder, root);
    assert_eq!(launch.log.parent(), Some(Path::new("/srv/ways/.zaf/logs")));
    let name = launch
        .log
        .file_name()
        .and_then(OsStr::to_str)
        .expect("a name");
    assert!(name.ends_with("_spawn-watch-0.5.2.log"), "{name}");
    assert!(
        said.starts_with("the build of 0.5.2 started (pid 5150); its log is .zaf/logs/"),
        "{said}"
    );
}

#[test]
fn chair_start_lifts_the_stop_mark_on_a_yes() {
    use crate::app::spawn::stop::mark::{Stopped, mark_stopped, stopped};
    let dir = tempfile::tempdir().expect("root");
    let state_dir = crate::composition::state_dir_of(dir.path());
    let marked = Stopped {
        version: "0.6.5".to_owned(),
        at: std::time::SystemTime::now(),
    };
    mark_stopped(&state_dir, &marked).expect("marked");

    let machine = Machine::with(None, Fake::default());
    machine
        .start(dir.path(), &ReleaseVersion::from("0.6.5"), "0.6.5")
        .expect("started");

    assert_eq!(stopped(&state_dir), None, "the mark is lifted");
    let launched = machine.processes.launched.lock().expect("not poisoned");
    assert_eq!(launched.len(), 1);
}

#[test]
fn starting_is_refused_while_a_scheduler_runs() {
    let machine = Machine::with(
        None,
        Fake {
            running: Some(holding(4242)),
            ..Fake::default()
        },
    );
    let refused = machine.start(
        Path::new("/srv/ways"),
        &ReleaseVersion::from("0.5.2"),
        "0.5.2",
    );
    assert!(
        matches!(&refused, Err(Failure::Refused(why)) if why.starts_with("a scheduler already runs")),
        "{refused:?}"
    );
    assert!(
        machine
            .processes
            .launched
            .lock()
            .expect("not poisoned")
            .is_empty()
    );
}

#[test]
fn a_tick_is_asked_of_the_project_scheduler() {
    let machine = Machine::with(
        None,
        Fake {
            running: Some(holding(4242)),
            ..Fake::default()
        },
    );
    let said = machine.tick(Path::new("/srv/ways")).expect("asked");
    assert!(
        said.starts_with("asked the running scheduler for a tick: pid 4242"),
        "{said}"
    );
    assert_eq!(
        *machine.processes.asked.lock().expect("not poisoned"),
        [PathBuf::from("/srv/ways/.zaf")]
    );

    let none = Machine::with(None, Fake::default());
    assert_eq!(
        none.tick(Path::new("/srv/ways")),
        Err(Failure::Refused(
            "no scheduler runs now; b starts one".to_owned()
        ))
    );
}

#[test]
fn chair_sets_slots_in_the_local_layer() {
    let state = ways();
    let mut ask = asked('S', &state, None)
        .expect("S is a control key")
        .expect("something to ask");
    assert_eq!(answer(&ask, Key::Enter), Answered::Waiting, "nothing typed");
    let Answered::Ask(zero) = answer(&ask, Key::Char('0')) else {
        panic!("a digit is typed");
    };
    assert_eq!(answer(&zero, Key::Enter), Answered::Waiting, "no zero");
    for key in [Key::Char('1'), Key::Char('x'), Key::Char('2')] {
        if let Answered::Ask(next) = answer(&ask, key) {
            ask = next;
        }
    }
    let slots = NonZeroU32::new(12).expect("not zero");
    let control = Control::SetSlots {
        root: state.root.clone(),
        slots,
    };
    assert_eq!(answer(&ask, Key::Enter), Answered::Run(control));

    let machine = Machine::with(
        None,
        Fake {
            running: Some(holding(4242)),
            ..Fake::default()
        },
    );
    let ticks = || machine.processes.asked.lock().expect("not poisoned").len();
    let mut written = Vec::new();
    let said = machine.set_slots_through(&state.root, slots, |setting| {
        assert_eq!(ticks(), 0, "written before the tick is asked for");
        written.push(setting);
        Ok(())
    });
    assert_eq!(
        said,
        Ok("slots set to 12 for this machine; asked for a tick".to_owned())
    );
    assert_eq!(written, [LocalSetting::Slots(slots)]);
    assert_eq!(ticks(), 1);

    let refused = Failure::Failed("no".to_owned());
    assert_eq!(
        machine.set_slots_through(&state.root, slots, |_| Err(refused.clone())),
        Err(refused.clone())
    );
    assert_eq!(ticks(), 1, "nothing written, no tick");
}

#[test]
fn only_zaf_home_passes_to_the_scheduler() {
    let names = [
        "PATH",
        "ZAF_HOME",
        "ZAF_INSTANCE",
        "ZAF_RUN",
        "ZAF_SCHEDULED_BY",
        "HOME",
    ];
    assert_eq!(
        dropped(names.iter().map(OsStr::new)),
        ["ZAF_INSTANCE", "ZAF_RUN", "ZAF_SCHEDULED_BY"]
    );
}

fn launch(folder: &Path, script: &str) -> Launch {
    Launch {
        program: PathBuf::from("/bin/sh"),
        args: vec!["-c".to_owned(), script.to_owned()],
        folder: folder.to_owned(),
        log: folder.join(".zaf").join("logs").join("run.log"),
        dropped: vec!["ZAF_INSTANCE".into()],
    }
}

#[test]
fn a_detached_process_leads_its_own_session_and_writes_its_log() {
    let folder = tempfile::tempdir().expect("a folder");
    let started = launch(folder.path(), "echo started; exec sleep 30");

    let pid = detach(&started, Duration::from_millis(200)).expect("it runs");

    let pid_t = libc::pid_t::try_from(pid).expect("a pid");
    // SAFETY: `getsid` and `kill` take plain values and touch no memory.
    let session = unsafe { libc::getsid(pid_t) };
    let until = std::time::Instant::now() + Duration::from_secs(5);
    let mut log = String::new();
    while log.is_empty() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
        log = std::fs::read_to_string(&started.log).expect("its log");
    }
    // SAFETY: as above.
    unsafe { libc::kill(pid_t, libc::SIGKILL) };
    assert_eq!(session, pid_t, "it leads a session of its own");
    assert_eq!(log, "started\n");
}

#[test]
fn a_process_that_ends_at_once_says_its_last_line() {
    let folder = tempfile::tempdir().expect("a folder");
    let refused = launch(folder.path(), "echo 'zaf spawn: refused' >&2; exit 1");

    let why = detach(&refused, Duration::from_secs(5)).expect_err("it ended");

    assert_eq!(why, "it exited 1: zaf spawn: refused");
}

#[test]
fn a_detached_process_inherits_no_descriptor_beyond_its_stdio() {
    use std::os::fd::AsRawFd;
    let folder = tempfile::tempdir().expect("a folder");
    let held = folder.path().join("held-by-the-chair");
    let file = std::fs::File::create(&held).expect("a file");
    // SAFETY: dup takes a plain descriptor that is open; the copy is closed below. A plain dup
    // is not close-on-exec: as a library's leaked descriptor would be.
    let leaked = unsafe { libc::dup(file.as_raw_fd()) };
    assert!(leaked >= 0);
    let listing = launch(folder.path(), "ls -l /proc/$$/fd; exit 3");

    let why = detach(&listing, Duration::from_secs(5)).expect_err("it ended");

    // SAFETY: `leaked` is the copy dup returned.
    unsafe { libc::close(leaked) };
    assert!(why.starts_with("it exited 3"), "{why}");
    let log = std::fs::read_to_string(&listing.log).expect("its log");
    if cfg!(target_os = "linux") {
        assert!(log.contains(" 0 -> "), "the listing is there: {log}");
        assert!(
            !log.contains("held-by-the-chair"),
            "the parent's descriptor {leaked} is not inherited:\n{log}"
        );
    }
}

/// The chair's `b` and `zaf spawn start` launch the same process: the same program, arguments,
/// folder and log folder, through the same app function.
#[test]
fn chair_and_spawn_start_take_the_same_road() {
    let root = Path::new("/srv/ways");
    let chair = Machine::with(None, Fake::default());
    chair
        .start(root, &ReleaseVersion::from("0.6.0"), "0.6.0")
        .expect("the chair starts");
    let verb = Fake::default();
    // The state dir of `/srv/ways` is not there to lift a stop mark from; the verb's own path is
    // the same `start` the chair calls.
    crate::app::spawn::scheduler::start(root, &ReleaseVersion::from("0.6.0"), &verb)
        .expect("the verb starts");

    let launched = |fake: &Fake| fake.launched.lock().expect("not poisoned").clone();
    let (chair, verb) = (launched(&chair.processes), launched(&verb));
    let [from_chair] = chair.as_slice() else {
        panic!("one launch: {chair:?}");
    };
    let [from_verb] = verb.as_slice() else {
        panic!("one launch: {verb:?}");
    };
    assert_eq!(from_chair.program, from_verb.program);
    assert_eq!(from_chair.args, from_verb.args);
    assert_eq!(from_chair.folder, from_verb.folder);
    assert_eq!(from_chair.dropped, from_verb.dropped);
    assert_eq!(from_chair.log.parent(), from_verb.log.parent());
}

/// `b` runs no base check and watches nothing: it launches at once, and the process it launched
/// goes on running with nothing left of the chair.
#[test]
fn quitting_the_chair_during_the_base_check_leaves_the_start_running() {
    // The start launched, with no check in the chair: a root with no project to check at all.
    let machine = Machine::with(None, Fake::default());
    machine
        .start(
            Path::new("/nonexistent/project"),
            &ReleaseVersion::from("0.6.0"),
            "0.6.0",
        )
        .expect("launched with no check of the chair's own");
    assert_eq!(
        machine
            .processes
            .launched
            .lock()
            .expect("not poisoned")
            .len(),
        1
    );

    // The real detach returns at once, however long the start takes, and the start survives.
    let folder = tempfile::tempdir().expect("a folder");
    let slow = launch(folder.path(), "exec sleep 30");
    let began = std::time::Instant::now();
    let pid = super::Real.detach(&slow).expect("it launched");
    let quick = began.elapsed() < Duration::from_millis(1000);
    let pid_t = libc::pid_t::try_from(pid).expect("a pid");
    // SAFETY: signal 0 only asks whether the process exists; `kill` takes plain values.
    let alive = unsafe { libc::kill(pid_t, 0) } == 0;
    // SAFETY: as above.
    unsafe { libc::kill(pid_t, libc::SIGKILL) };
    assert!(quick, "the launch waited for the start");
    assert!(alive, "the start runs on its own");
}

/// The chair's close drops everything it holds; the build it started, and the task that build is
/// running, are in a session of their own and go on.
#[test]
fn quitting_the_chair_with_a_task_running_leaves_the_build_running() {
    let folder = tempfile::tempdir().expect("a folder");
    let task_pid = folder.path().join("task.pid");
    // The build: it runs a task (a child) and waits on it.
    let script = format!("sleep 30 & echo $! > {}; wait", task_pid.display());
    let build = launch(folder.path(), &script);
    let machine = Machine::with(None, super::Real);
    let build_pid = machine
        .processes
        .detach(&build)
        .expect("the build launched");

    let until = std::time::Instant::now() + Duration::from_secs(5);
    while !task_pid.exists() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    let task: libc::pid_t = std::fs::read_to_string(&task_pid)
        .expect("the task started")
        .trim()
        .parse()
        .expect("a pid");
    let build_pid = libc::pid_t::try_from(build_pid).expect("a pid");

    // The chair quits: what it held is dropped.
    drop(machine);
    std::thread::sleep(Duration::from_millis(200));

    // SAFETY: signal 0 only asks whether the process exists; `kill` takes plain values.
    let alive = |pid| unsafe { libc::kill(pid, 0) } == 0;
    let (build_alive, task_alive) = (alive(build_pid), alive(task));
    // SAFETY: as above; both are ours, ended so the test leaves nothing behind.
    unsafe {
        libc::kill(task, libc::SIGKILL);
        libc::kill(build_pid, libc::SIGKILL);
    }
    assert!(build_alive, "the build ended with the chair");
    assert!(task_alive, "the task ended with the chair");
}
