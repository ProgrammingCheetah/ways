use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use clap::CommandFactory;

use super::{Launch, Processes, Start, dropped, serve_broker, start, start_with};
use crate::app::broker::{Broker, LaunchKey, LaunchRecord, socket_in};
use crate::app::chair::ReleaseVersion;
use crate::app::hub::controls::Failure;
use crate::app::mcp::REFUSED_EXIT;
use crate::app::schedule::lock::Holding;
use crate::app::spawn::stop::mark;
use crate::cli::Cli;
use crate::cli::mcp::Catalog;
use crate::composition::{Composition, MANIFEST_FILE, STATE_DIR};
use crate::domain::{Instance, TicketId};
use crate::ports::Holder;

fn holding(pid: u32) -> Holding {
    Holding {
        pid,
        start: "12345".to_owned(),
        since: "2026-11-19T03:00:00Z".to_owned(),
        zaf: "0.5.1".to_owned(),
        version: "0.5.5".to_owned(),
        hub: false,
        end: None,
        ended: None,
    }
}

/// A machine that records what it was asked to start, with `running` holding the lock.
#[derive(Default)]
struct Fake {
    running: Option<Holding>,
    no_binary: bool,
    refuses: bool,
    launched: Mutex<Vec<Launch>>,
}

impl Processes for Fake {
    fn program(&self) -> Result<PathBuf, String> {
        if self.no_binary {
            return Err("no binary".to_owned());
        }
        Ok(PathBuf::from("/usr/local/bin/zaf"))
    }

    fn scheduler(&self, _state_dir: &Path) -> Option<Holding> {
        self.running.clone()
    }

    fn terminate(&self, _holder: &Holder) {}

    fn detach(&self, launch: &Launch) -> Result<u32, String> {
        self.launched
            .lock()
            .expect("not poisoned")
            .push(launch.clone());
        if self.refuses {
            return Err("it exited 1: zaf spawn: refused".to_owned());
        }
        Ok(5150)
    }

    fn ask_tick(&self, _state_dir: &Path) -> Result<Option<Holding>, String> {
        Ok(self.running.clone())
    }
}

fn version() -> ReleaseVersion {
    ReleaseVersion::from("0.5.5")
}

#[test]
fn spawn_start_starts_detached() {
    let fake = Fake::default();
    let root = Path::new("/srv/ways");

    let started = start(root, &version(), &fake).expect("started");

    let Start::Started { pid, log } = &started else {
        panic!("a new scheduler: {started:?}");
    };
    assert_eq!(*pid, 5150);
    assert_eq!(started.pid(), 5150);
    let launched = fake.launched.lock().expect("not poisoned");
    let [launch] = launched.as_slice() else {
        panic!("one launch: {launched:?}");
    };
    assert_eq!(launch.program, PathBuf::from("/usr/local/bin/zaf"));
    assert_eq!(launch.args, ["spawn", "--watch", "--version", "0.5.5"]);
    assert_eq!(launch.folder, root);
    assert_eq!(&launch.log, log);
    assert_eq!(log.parent(), Some(Path::new("/srv/ways/.zaf/logs")));
    let name = log.file_name().and_then(OsStr::to_str).expect("a name");
    assert!(name.ends_with("_spawn-watch-0.5.5.log"), "{name}");
}

#[test]
fn detached_log_is_named_by_the_number_the_lock_holds() {
    const ID: &str = "019b3f2a-7c10-7abc-8def-0123456789ab";
    let (root, _) = project();
    let folder = root.path().join(".teams/releases").join(ID);
    fs::create_dir_all(&folder).expect("the release folder");
    fs::write(folder.join("release.toml"), "number = \"0.6.7\"\n").expect("release.toml");
    let fake = Fake::default();

    // The chair's `b` names the release by its key.
    start(root.path(), &ReleaseVersion::from(ID), &fake).expect("started");

    let launched = fake.launched.lock().expect("not poisoned");
    assert_eq!(launched[0].args, ["spawn", "--watch", "--version", "0.6.7"]);
    let name = launched[0].log.file_name().and_then(OsStr::to_str);
    let name = name.expect("a name");
    assert!(name.ends_with("_spawn-watch-0.6.7.log"), "{name}");
}

#[test]
fn spawn_start_hands_back_running() {
    let fake = Fake {
        running: Some(holding(4242)),
        ..Fake::default()
    };

    let said = start(Path::new("/srv/ways"), &version(), &fake).expect("handed back");

    assert_eq!(said, Start::Running(holding(4242)));
    assert_eq!(said.pid(), 4242);
    assert!(fake.launched.lock().expect("not poisoned").is_empty());
}

#[test]
fn spawn_start_says_why_it_could_not() {
    let root = Path::new("/srv/ways");
    let no_binary = Fake {
        no_binary: true,
        ..Fake::default()
    };
    assert_eq!(
        start(root, &version(), &no_binary),
        Err(Failure::Failed("no binary".to_owned()))
    );
    let refused = Fake {
        refuses: true,
        ..Fake::default()
    };
    assert_eq!(
        start(root, &version(), &refused),
        Err(Failure::Failed(
            "it exited 1: zaf spawn: refused".to_owned()
        ))
    );
}

#[test]
fn stopped_build_starts_no_tick_from_the_chairs_b() {
    let dir = tempfile::tempdir().expect("dir");
    let state = dir.path().join(STATE_DIR);
    let at = mark::Stopped {
        version: "0.6.1".to_owned(),
        at: SystemTime::UNIX_EPOCH,
    };
    mark::mark_stopped(&state, &at).expect("marked");
    let fake = Fake::default();

    let said = start(dir.path(), &version(), &fake);

    let Err(Failure::Refused(why)) = &said else {
        panic!("refused: {said:?}");
    };
    assert!(why.contains("build.stopped"), "{why}");
    assert!(why.contains("zaf spawn start"), "{why}");
    assert!(fake.launched.lock().expect("not poisoned").is_empty());

    mark::clear_stopped(&state).expect("cleared");
    assert_eq!(mark::stopped(&state), None);
    assert!(start(dir.path(), &version(), &fake).is_ok());
}

#[test]
fn spawn_start_drops_claude_and_zaf_variables() {
    let names: Vec<OsString> = [
        "PATH",
        "HOME",
        "ZAF_HOME",
        "ZAF_DEPTH",
        "ZAF_INSTANCE",
        "CLAUDECODE",
        "CLAUDE_CONFIG_DIR",
        "CLAUDE_PROJECT_DIR",
        "NOT_CLAUDE",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    let fake = Fake::default();

    start_with(
        Path::new("/srv/ways"),
        &version(),
        &fake,
        &names,
        SystemTime::UNIX_EPOCH,
    )
    .expect("started");

    let launched = fake.launched.lock().expect("not poisoned");
    let dropped: Vec<&str> = launched[0]
        .dropped
        .iter()
        .filter_map(|name| name.to_str())
        .collect();
    assert_eq!(
        dropped,
        [
            "ZAF_DEPTH",
            "ZAF_INSTANCE",
            "CLAUDECODE",
            "CLAUDE_CONFIG_DIR",
            "CLAUDE_PROJECT_DIR"
        ]
    );
}

#[test]
fn a_variable_that_only_holds_claude_in_its_name_stays() {
    assert!(dropped(["MY_CLAUDE", "claude_lower"].iter().map(OsStr::new)).is_empty());
}

/// A project with a manifest in a folder of its own, and its composition.
fn project() -> (tempfile::TempDir, Composition) {
    let root = tempfile::tempdir().expect("a project folder");
    fs::write(
        root.path().join(MANIFEST_FILE),
        "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n",
    )
    .expect("the manifest");
    let composition = Composition::load_with_home(root.path(), None).expect("loads");
    (root, composition)
}

/// The broker of `composition`'s scheduler, with the binary's own line checker.
fn broker(composition: &Composition) -> Broker {
    serve_broker(composition, Arc::new(Catalog::new(Cli::command())), None)
        .expect("the broker serves")
}

/// Sends one call under `key` on `socket` and reads the reply.
fn call(socket: &Path, key: &str, tool: &str, args: &[&str]) -> serde_json::Value {
    let mut stream = UnixStream::connect(socket).expect("the broker answers");
    let request = serde_json::json!({"key": key, "tool": tool, "args": args, "stdin": null});
    writeln!(stream, "{request}").expect("sends");
    let mut reply = String::new();
    BufReader::new(stream)
        .read_line(&mut reply)
        .expect("a reply");
    serde_json::from_str(&reply).expect("a JSON reply")
}

/// A new key's text, which no launch has.
fn stranger() -> String {
    LaunchKey::generate().expect("a key").to_string()
}

#[test]
fn scheduler_serves_the_broker_while_running() {
    let (_root, composition) = project();
    let state = composition.state_dir();
    let broker = broker(&composition);
    let socket = socket_in(&state);
    assert_eq!(broker.socket(), socket);
    let meta = fs::symlink_metadata(&socket).expect("the socket is there");
    assert!(meta.file_type().is_socket());
    assert_eq!(meta.mode() & 0o777, 0o600);

    // An unknown key is refused.
    let unknown = call(&socket, &stranger(), "board", &["ready"]);
    assert_eq!(unknown["exit"], REFUSED_EXIT, "{unknown}");
    assert!(
        unknown["stderr"]
            .as_str()
            .is_some_and(|text| text.contains("unknown")),
        "{unknown}"
    );

    // A launch recorded under the state folder after the broker started is known by its key,
    // read from the record: the call reaches the broker's own rules, which refuse a signing.
    let instance: Instance = "team instance 1 on #1415".parse().expect("an instance");
    let record = LaunchRecord {
        key: LaunchKey::generate().expect("a key"),
        role: instance.role.clone(),
        instance,
        task: TicketId::from(1677),
        workspace: state.join("workspaces").join("team-1"),
        phase_run: None,
        planning: None,
    };
    let run = state.join("runs").join("team-1");
    fs::create_dir_all(&run).expect("a run folder");
    record.write(&run).expect("the record writes");
    let sign = call(&socket, &record.key.to_string(), "epic", &["sign", "1415"]);
    assert_eq!(sign["exit"], REFUSED_EXIT, "{sign}");
    assert!(
        sign["stderr"]
            .as_str()
            .is_some_and(|text| text.contains("refused through the broker")),
        "{sign}"
    );
}

#[test]
fn scheduler_removes_the_broker_socket_on_exit() {
    let (_root, composition) = project();
    let socket = socket_in(&composition.state_dir());

    // A normal end, and a stop signal's, which ends the loop and returns the same way.
    drop(broker(&composition));
    assert!(fs::symlink_metadata(&socket).is_err(), "the socket is gone");

    // An end on an error that unwinds.
    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _broker = broker(&composition);
        assert!(socket.exists());
        panic!("the scheduler failed");
    }));
    assert!(unwound.is_err());
    assert!(fs::symlink_metadata(&socket).is_err(), "the socket is gone");

    // A scheduler that is gone without ending (killed, or `exec`ed) leaves its socket, and no
    // broker answers on it: the next start removes it and serves.
    drop(UnixListener::bind(&socket).expect("a stale socket"));
    assert!(fs::symlink_metadata(&socket).is_ok_and(|meta| meta.file_type().is_socket()));
    let next = broker(&composition);
    let reply = call(&socket, &stranger(), "board", &["ready"]);
    assert_eq!(reply["exit"], REFUSED_EXIT, "{reply}");

    // A socket a broker answers on is not stale: a second scheduler's broker is refused, and the
    // first goes on serving until it ends.
    let second = serve_broker(&composition, Arc::new(Catalog::new(Cli::command())), None);
    assert!(second.is_err());
    assert!(socket.exists());
    drop(next);
    assert!(fs::symlink_metadata(&socket).is_err(), "the socket is gone");
}

#[test]
fn refused_start_names_the_failing_test() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("gate.log");
    fs::write(
        &file,
        "running 2 tests\ntest a::passes ... ok\ntest a::breaks ... FAILED\n\nfailures:\n    a::breaks\n\ntest result: FAILED. 1 passed; 1 failed\n",
    )
    .unwrap();
    let (why, failing) = super::base_refusal("0.6.5", "0.6.5", Some(&file));
    let names: Vec<&str> = failing.iter().map(AsRef::as_ref).collect();
    assert_eq!(names, ["a::breaks"]);
    assert!(why.starts_with("red base:"), "{why}");
    assert!(!why.contains("no failing test is named"), "{why}");
}

#[test]
fn refused_start_with_no_test_named_quotes_the_output() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("gate.log");
    let lines: Vec<String> = (1..=40).map(|n| format!("line {n}")).collect();
    fs::write(&file, lines.join("\n")).unwrap();
    let (why, failing) = super::base_refusal("0.6.5", "0.6.5", Some(&file));
    assert!(failing.is_empty());
    assert!(why.contains("line 40"), "{why}");
    assert!(why.contains("line 26"), "{why}");
    assert!(!why.contains("line 25\n"), "{why}");
}
