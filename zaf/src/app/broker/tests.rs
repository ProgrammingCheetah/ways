use std::sync::Mutex;

use clap::CommandFactory;

use super::*;
use crate::cli::Cli;
use crate::cli::mcp::Catalog;
use crate::domain::Tick;

const TEXT: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

#[test]
fn a_key_reads_back_as_its_text() {
    let key: LaunchKey = TEXT.parse().expect("a key");
    assert_eq!(key.to_string(), TEXT);
}

#[test]
fn a_key_never_shows_in_debug() {
    let key: LaunchKey = TEXT.parse().expect("a key");
    assert_eq!(format!("{key:?}"), "LaunchKey(..)");
}

#[test]
fn text_that_is_not_a_key_is_refused() {
    let short = &TEXT[2..];
    let upper = TEXT.to_uppercase();
    let not_hex = format!("{short}zz");
    for text in ["", short, upper.as_str(), not_hex.as_str()] {
        assert_eq!(text.parse::<LaunchKey>(), Err(NotAKey), "{text}");
    }
}

#[test]
fn generated_keys_differ_and_read_back() {
    let one = LaunchKey::generate().expect("a key");
    let two = LaunchKey::generate().expect("a key");
    assert_ne!(one, two);
    assert_eq!(one.to_string().parse::<LaunchKey>(), Ok(one));
}

/// One run the broker started: the instance its runner was built for, and the run.
type Ran = (Instance, VerbRun);

/// A runner that keeps every run with the instance it was built for, and answers exit 0 with
/// `ran` on stdout.
struct Recorder {
    instance: Instance,
    log: Arc<Mutex<Vec<Ran>>>,
}

impl VerbRunner for Recorder {
    fn run(&self, run: VerbRun, _: &dyn Fn(Tick), _: &Cancel) -> VerbOutcome {
        self.log
            .lock()
            .expect("the log")
            .push((self.instance.clone(), run));
        VerbOutcome {
            stdout: "ran\n".to_owned(),
            stderr: String::new(),
            exit: 0,
        }
    }

    fn binary_stamp(&self) -> Option<String> {
        None
    }
}

/// The real line checker, which also reads `zaf [--json] bookkeeper file|check …` as the path
/// `bookkeeper file|check` while the binary has no such verb (#1868 adds it). Every line the
/// binary parses is the binary's.
struct Checker(Catalog);

impl LineChecker for Checker {
    fn check(&self, argv: &[String]) -> Result<CommandPath, String> {
        self.0.check(argv).or_else(|refused| {
            let words: Vec<&str> = argv
                .iter()
                .skip(1)
                .map(String::as_str)
                .filter(|word| *word != "--json")
                .collect();
            match words.as_slice() {
                ["bookkeeper", sub @ ("file" | "check"), ..] => {
                    Ok(CommandPath::new(["bookkeeper", *sub]))
                }
                // The `release` verb is not in the command line yet (0.6.6 D36).
                ["release", sub, ..] => Ok(CommandPath::new(["release", *sub])),
                _ => Err(refused),
            }
        })
    }
}

/// A state folder, a broker serving on its socket with the real line checker, and the log of
/// what it ran.
struct Bench {
    state: tempfile::TempDir,
    broker: Broker,
    log: Arc<Mutex<Vec<Ran>>>,
}

impl Bench {
    fn new() -> Self {
        let log = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&log);
        let mut bench = Self::serving(Box::new(
            move |record: &LaunchRecord| -> Box<dyn VerbRunner> {
                Box::new(Recorder {
                    instance: record.instance.clone(),
                    log: Arc::clone(&recorded),
                })
            },
        ));
        bench.log = log;
        bench
    }

    /// A bench whose broker runs each call with the runner `runner_for` builds; its log stays
    /// empty.
    fn serving(runner_for: Box<RunnerFor>) -> Self {
        let state = tempfile::tempdir().expect("a state folder");
        let service = Service {
            keys: Some(Keys::load(state.path()).expect("keys")),
            session: None,
            checker: Arc::new(Checker(Catalog::new(Cli::command()))),
            forbidden: ForbiddenSection::new(["zaf forge merge"]),
            runner_for,
            // A release is named by its key alone here.
            release_key: Box::new(|name| Some(ReleaseVersion::from(name))),
            // Epic 2000 builds 0.6.5, epic 2001 builds 0.6.4.
            epic_release: Box::new(|epic| match epic.get() {
                2000 => Some("0.6.5".to_owned()),
                2001 => Some("0.6.4".to_owned()),
                _ => None,
            }),
        };
        let broker = listen(&socket_in(state.path()), service).expect("serves");
        Self {
            state,
            broker,
            log: Arc::default(),
        }
    }

    /// Records a launch of `instance` in run folder `run`, with a new key, and hands back the
    /// record.
    fn launch(&self, run: &str, instance: &str) -> LaunchRecord {
        let instance: Instance = instance.parse().expect("an instance");
        let workspace = self.state.path().join("workspaces").join(run);
        let record = LaunchRecord {
            key: LaunchKey::generate().expect("a key"),
            role: instance.role.clone(),
            instance,
            task: TicketId::from(1667),
            workspace,
            phase_run: None,
            planning: None,
        };
        let folder = self.state.path().join(RUNS).join(run);
        fs::create_dir_all(&folder).expect("a run folder");
        record.write(&folder).expect("the record writes");
        record
    }

    /// Sends one request line and reads the reply.
    fn send(&self, line: &str) -> serde_json::Value {
        let mut stream = UnixStream::connect(self.broker.socket()).expect("the broker answers");
        stream.write_all(line.as_bytes()).expect("sends");
        stream.write_all(b"\n").expect("sends");
        let mut reply = String::new();
        BufReader::new(stream)
            .read_line(&mut reply)
            .expect("a reply");
        serde_json::from_str(&reply).expect("a JSON reply")
    }

    /// Calls `tool` with `args` under `key`.
    fn call(&self, key: &str, tool: &str, args: &[&str]) -> serde_json::Value {
        let request = serde_json::json!({"key": key, "tool": tool, "args": args, "stdin": null});
        self.send(&request.to_string())
    }

    fn ran(&self) -> Vec<Ran> {
        self.log.lock().expect("the log").clone()
    }
}

#[test]
fn broker_runs_a_tool_with_the_keys_role() {
    let bench = Bench::new();
    let challenger = bench.launch("challenger-1", "challenger instance 1 on #1415");
    let planner = bench.launch("planning-1", "planning instance 1 on #1415");

    let reply = bench.call(
        &challenger.key.to_string(),
        "board",
        &["report", "1667", "fine"],
    );
    assert_eq!(reply["exit"], 0, "{reply}");
    assert_eq!(reply["stdout"], "ran\n");
    let ran = bench.ran();
    assert_eq!(ran.len(), 1);
    let (instance, run) = &ran[0];
    assert_eq!(instance, &challenger.instance);
    assert_eq!(run.cwd, challenger.workspace);
    assert_eq!(run.argv, ["zaf", "board", "report", "1667", "fine"]);

    // The policy reads the role the key names: the challenger files nothing, planning may.
    let file = ["file", "1415", "A title", "--body", "x"];
    let refused = bench.call(&challenger.key.to_string(), "board", &file);
    assert_eq!(refused["exit"], REFUSED_EXIT, "{refused}");
    assert!(
        refused["stderr"]
            .as_str()
            .is_some_and(|text| text.contains("challenger files nothing")),
        "{refused}"
    );
    // planning is refused `board file` too, by its own row: a plan is filed as a graph.
    let planning = bench.call(&planner.key.to_string(), "board", &file);
    assert!(
        planning["stderr"]
            .as_str()
            .is_some_and(|text| text.contains("plan file")),
        "{planning}"
    );
    // An instance's row holds for every key: nobody moves themselves, the manifest's
    // `[forbidden]` holds.
    let claim = bench.call(&planner.key.to_string(), "board", &["claim", "1667"]);
    assert_eq!(claim["exit"], REFUSED_EXIT, "{claim}");
    let merge = bench.call(&planner.key.to_string(), "forge", &["merge", "3"]);
    assert_eq!(merge["exit"], REFUSED_EXIT, "{merge}");
    assert_eq!(bench.ran().len(), 1, "a refused call runs nothing");
}

#[test]
fn broker_refuses_an_unknown_key() {
    let bench = Bench::new();
    bench.launch("programmer-1", "programmer instance 1 on #1415");
    let stranger = LaunchKey::generate().expect("a key").to_string();
    for key in [stranger.as_str(), "", "not a key", TEXT] {
        let reply = bench.call(key, "board", &["ready"]);
        assert_eq!(reply["exit"], REFUSED_EXIT, "{reply}");
        assert!(
            reply["stderr"]
                .as_str()
                .is_some_and(|text| text.contains("unknown")),
            "{reply}"
        );
    }
    // A request that is not the wire's shape is refused as malformed.
    let reply = bench.send("{\"tool\": \"board\"}");
    assert_eq!(reply["exit"], USAGE_EXIT, "{reply}");
    assert!(bench.ran().is_empty());
}

#[test]
fn broker_refuses_sign_and_ruling() {
    let bench = Bench::new();
    for (run, instance) in [
        ("team-1", "team instance 1 on #1415"),
        ("engineer-1", "engineer instance 1 on #1415"),
    ] {
        let key = bench.launch(run, instance).key.to_string();
        let sign = bench.call(&key, "epic", &["sign", "1415"]);
        assert_eq!(sign["exit"], REFUSED_EXIT, "{sign}");
        let ruling = bench.call(&key, "board", &["ruling", "1727", "yes"]);
        assert_eq!(ruling["exit"], REFUSED_EXIT, "{ruling}");
        let flagged = bench.call(&key, "--json", &["board", "ruling", "1727", "yes"]);
        assert_eq!(flagged["exit"], REFUSED_EXIT, "{flagged}");
    }
    assert!(bench.ran().is_empty());
}

/// The ticket's acceptance (#1869, 0.6.2 D15): `bookkeeper file` runs for the key whose record
/// names the role `bookkeeper`, and is refused to every other key, whatever its role.
#[test]
fn broker_runs_bookkeeper_file_only_for_the_bookkeepers_key() {
    let bench = Bench::new();
    let bookkeeper = bench.launch("bookkeeper-1", "bookkeeper instance 1 on #1836");
    let set = "[[entry]]\n";

    let request = serde_json::json!({
        "key": bookkeeper.key.to_string(),
        "tool": "bookkeeper",
        "args": ["file"],
        "stdin": set,
    });
    let reply = bench.send(&request.to_string());
    assert_eq!(reply["exit"], 0, "{reply}");
    let ran = bench.ran();
    assert_eq!(ran.len(), 1);
    let (instance, run) = &ran[0];
    assert_eq!(instance, &bookkeeper.instance);
    assert_eq!(run.argv, ["zaf", "bookkeeper", "file"]);
    assert_eq!(run.stdin.as_deref(), Some(set));
    assert_eq!(run.cwd, bookkeeper.workspace);

    for (run, instance) in [
        ("programmer-1", "programmer instance 1 on #1836"),
        ("team-1", "team instance 1 on #1836"),
        ("planning-1", "planning instance 1 on #1836"),
        ("challenger-1", "challenger instance 1 on #1836"),
        ("engineer-1", "engineer instance 1 on #1836"),
    ] {
        let key = bench.launch(run, instance).key.to_string();
        for args in [&["file"][..], &["file", "--more"][..]] {
            let refused = bench.call(&key, "bookkeeper", args);
            assert_eq!(refused["exit"], REFUSED_EXIT, "{instance}: {refused}");
            assert!(
                refused["stderr"]
                    .as_str()
                    .is_some_and(|text| text.contains("only the Bookkeeper")),
                "{instance}: {refused}"
            );
        }
        let flagged = bench.call(&key, "--json", &["bookkeeper", "file"]);
        assert_eq!(flagged["exit"], REFUSED_EXIT, "{instance}: {flagged}");
    }
    assert_eq!(bench.ran().len(), 1, "a refused call runs nothing");

    // `bookkeeper check` files nothing, and stays open to every key.
    let programmer = bench.launch("programmer-2", "programmer instance 2 on #1836");
    let check = bench.call(&programmer.key.to_string(), "bookkeeper", &["check"]);
    assert_eq!(check["exit"], 0, "{check}");
}

/// The ticket's acceptance (#1869, 0.6.2 D15): `NEVER_BROKERED` holds for the Bookkeeper's key
/// as for every other: it may file an answer set, never sign or rule.
#[test]
fn broker_refuses_sign_and_ruling_to_the_bookkeepers_key() {
    let bench = Bench::new();
    let key = bench
        .launch("bookkeeper-1", "bookkeeper instance 1 on #1836")
        .key
        .to_string();
    let sign = bench.call(&key, "epic", &["sign", "1836"]);
    assert_eq!(sign["exit"], REFUSED_EXIT, "{sign}");
    let ruling = bench.call(&key, "board", &["ruling", "1727", "yes"]);
    assert_eq!(ruling["exit"], REFUSED_EXIT, "{ruling}");
    let flagged = bench.call(&key, "--json", &["board", "ruling", "1727", "yes"]);
    assert_eq!(flagged["exit"], REFUSED_EXIT, "{flagged}");
    for refused in [&sign, &ruling, &flagged] {
        assert!(
            refused["stderr"]
                .as_str()
                .is_some_and(|text| text.contains("refused through the broker")),
            "{refused}"
        );
    }
    assert!(bench.ran().is_empty());
}

#[test]
fn release_verbs_are_never_brokered() {
    let bench = Bench::new();
    for (run, instance) in [
        ("programmer-1", "programmer instance 1 on #1836"),
        ("release-1", "release instance 1 on #1836"),
        ("planning-1", "planning instance 1 on #1836"),
        ("bookkeeper-1", "bookkeeper instance 1 on #1836"),
    ] {
        let key = bench.launch(run, instance).key.to_string();
        for verb in ["new", "label", "number", "to-label"] {
            for (tool, args) in [("release", &[verb][..]), ("--json", &["release", verb][..])] {
                let refused = bench.call(&key, tool, args);
                assert_eq!(refused["exit"], REFUSED_EXIT, "{instance}: {refused}");
                assert!(
                    refused["stderr"]
                        .as_str()
                        .is_some_and(|text| text.contains("refused through the broker")),
                    "{instance}: {refused}"
                );
            }
        }
    }
    assert!(bench.ran().is_empty());
}

#[test]
fn broker_reads_an_unknown_keys_launch_record() {
    let bench = Bench::new();
    // The broker serves before the launch: the record is read when its key first calls.
    let record = bench.launch("programmer-2", "programmer instance 2 on #1415");
    let reply = bench.call(&record.key.to_string(), "board", &["ready"]);
    assert_eq!(reply["exit"], 0, "{reply}");
    assert_eq!(bench.ran()[0].0, record.instance);

    // A run folder that is gone takes its key with it.
    fs::remove_dir_all(bench.state.path().join(RUNS).join("programmer-2")).expect("removed");
    let gone = bench.call(&record.key.to_string(), "board", &["ready"]);
    assert_eq!(gone["exit"], REFUSED_EXIT, "{gone}");
}

/// A key lives as long as its launch: once the launch is marked ended its calls are refused as an
/// unknown key's, and its record stays unchanged beside the mark.
#[test]
fn broker_refuses_the_key_of_a_launch_that_has_ended() {
    let bench = Bench::new();
    let record = bench.launch("programmer-6", "programmer instance 6 on #1415");
    let folder = bench.state.path().join(RUNS).join("programmer-6");
    let written = fs::read_to_string(folder.join(LAUNCH_RECORD)).expect("reads");
    let live = bench.call(&record.key.to_string(), "board", &["ready"]);
    assert_eq!(live["exit"], 0, "{live}");

    end_launch(&folder).expect("ends");
    end_launch(&folder).expect("ends again");
    let ended = bench.call(&record.key.to_string(), "board", &["ready"]);
    assert_eq!(ended["exit"], REFUSED_EXIT, "{ended}");
    assert!(
        ended["stderr"]
            .as_str()
            .is_some_and(|text| text.contains("ended")),
        "{ended}"
    );
    assert_eq!(bench.ran().len(), 1, "the ended key ran nothing");
    assert_eq!(
        fs::read_to_string(folder.join(LAUNCH_RECORD)).expect("reads"),
        written,
        "the record is never rewritten (ruling #1803)"
    );
    let mark = fs::metadata(folder.join(LAUNCH_ENDED)).expect("the mark");
    assert_eq!(mark.mode() & 0o777, 0o600);

    // A folder with no record is left as it is.
    let empty = bench.state.path().join(RUNS).join("keeper-1");
    fs::create_dir_all(&empty).expect("a run folder");
    end_launch(&empty).expect("nothing to end");
    assert!(!empty.join(LAUNCH_ENDED).exists());
}

/// D39: a session's key names its caller while its opener serves it, and names nothing once that
/// ended, its handle dropped; another session's key is not touched.
#[test]
fn sessions_key_names_nothing_once_it_ended() {
    let sessions = Sessions::default();
    let caller = McpCaller::Planning(crate::domain::ReleaseVersion::from("0.6.5"));
    let (one, two) = (
        LaunchKey::generate().expect("a key"),
        LaunchKey::generate().expect("a key"),
    );
    let first = sessions.open(one.clone(), caller.clone());
    let second = sessions.open(two.clone(), caller.clone());
    assert_eq!(first.key(), &one);
    assert_eq!(sessions.caller(&one), Some(caller.clone()));
    assert_eq!(sessions.caller(&two), Some(caller.clone()));

    drop(first);
    assert_eq!(sessions.caller(&one), None, "the ended key names nothing");
    assert_eq!(sessions.caller(&two), Some(caller), "the other lives on");
    drop(second);
    assert_eq!(sessions.caller(&two), None);
}

/// A runner whose run waits up to `limit` for its cancel, and sends whether it came.
struct Waiter {
    limit: Duration,
    came: std::sync::mpsc::Sender<bool>,
}

impl VerbRunner for Waiter {
    fn run(&self, _: VerbRun, _: &dyn Fn(Tick), cancel: &Cancel) -> VerbOutcome {
        let started = std::time::Instant::now();
        while !cancel.is_cancelled() && started.elapsed() < self.limit {
            thread::sleep(Duration::from_millis(5));
        }
        let _ = self.came.send(cancel.is_cancelled());
        VerbOutcome {
            stdout: String::new(),
            stderr: String::new(),
            exit: 0,
        }
    }

    fn binary_stamp(&self) -> Option<String> {
        None
    }
}

/// A bench whose calls each wait up to `limit` for their cancel, and the receiver of whether it
/// came.
fn waiting(limit: Duration) -> (Bench, std::sync::mpsc::Receiver<bool>) {
    let (came, said) = std::sync::mpsc::channel();
    let bench = Bench::serving(Box::new(move |_: &LaunchRecord| -> Box<dyn VerbRunner> {
        Box::new(Waiter {
            limit,
            came: came.clone(),
        })
    }));
    (bench, said)
}

/// A brokered verb's client that goes away (an instance that ended, a call it cancelled) has its
/// verb cancelled: nothing is left to answer, and nothing it asked for may run on alone.
#[test]
fn a_call_whose_client_goes_away_is_cancelled() {
    let (bench, said) = waiting(Duration::from_secs(20));
    let record = bench.launch("programmer-7", "programmer instance 7 on #1415");
    let request =
        serde_json::json!({"key": record.key.to_string(), "tool": "board", "args": ["ready"]});
    let mut stream = UnixStream::connect(bench.broker.socket()).expect("the broker answers");
    stream
        .write_all(format!("{request}\n").as_bytes())
        .expect("sends");
    drop(stream);
    assert_eq!(
        said.recv_timeout(Duration::from_secs(10)),
        Ok(true),
        "the verb is cancelled once its client has gone"
    );

    // A client that stays for its reply is answered, its verb never cancelled.
    let (bench, said) = waiting(Duration::from_millis(300));
    let record = bench.launch("programmer-8", "programmer instance 8 on #1415");
    let reply = bench.call(&record.key.to_string(), "board", &["ready"]);
    assert_eq!(reply["exit"], 0, "{reply}");
    assert_eq!(said.recv_timeout(Duration::from_secs(10)), Ok(false));
}

/// D14: a brokered verb's process group joins the `groups` of the phase run its launch names, so
/// a stop of the build or of the task ends it; one whose group cannot be recorded there is ended.
#[test]
fn a_brokered_verbs_group_joins_its_phase_runs_groups() {
    use crate::adapters::verb_process::TICK_INTERVAL;
    use crate::app::schedule::record::groups;
    use crate::domain::Pid;

    let dir = tempfile::tempdir().expect("a folder");
    let phase = dir.path().join("phases/7-implement");
    fs::create_dir_all(&phase).expect("a phase run");
    let instance: Instance = "programmer instance 3 on #7".parse().expect("an instance");
    let process = VerbProcess::standing_in("/bin/sh", TICK_INTERVAL);
    let leader = VerbRun {
        argv: ["zaf", "-c", "echo $$"].map(String::from).to_vec(),
        stdin: None,
        cwd: PathBuf::from("/"),
    };

    let inside = record_of(&instance, Some(&phase));
    let outcome = verb_runner(process.clone(), Path::new("/"), &inside, None).run(
        leader.clone(),
        &|_| {},
        &Cancel::new(),
    );
    assert_eq!(outcome.exit, 0, "{}", outcome.stderr);
    let group: u32 = outcome.stdout.trim().parse().expect("a pid");
    assert_eq!(groups(&phase), [Pid::from(group)]);

    let gone = record_of(&instance, Some(&dir.path().join("phases/gone")));
    let outcome =
        verb_runner(process, Path::new("/"), &gone, None).run(leader, &|_| {}, &Cancel::new());
    assert_ne!(outcome.exit, 0, "{}", outcome.stdout);
    assert!(
        outcome.stderr.contains("could not be recorded"),
        "{}",
        outcome.stderr
    );
}

#[test]
fn a_record_others_may_read_is_not_trusted() {
    let bench = Bench::new();
    let record = bench.launch("programmer-3", "programmer instance 3 on #1415");
    let path = bench
        .state
        .path()
        .join(RUNS)
        .join("programmer-3")
        .join(LAUNCH_RECORD);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod");
    let reply = bench.call(&record.key.to_string(), "board", &["ready"]);
    assert_ne!(reply["exit"], 0, "{reply}");
    assert!(bench.ran().is_empty());
}

#[test]
fn a_record_writes_mode_600_and_reads_back() {
    let dir = tempfile::tempdir().expect("a folder");
    let run = dir.path().join(RUNS).join("one");
    fs::create_dir_all(&run).expect("a run folder");
    let record = LaunchRecord {
        key: TEXT.parse().expect("a key"),
        instance: "programmer instance 4 on #1415"
            .parse()
            .expect("an instance"),
        role: RoleName::from("programmer"),
        task: TicketId::from(1667),
        workspace: PathBuf::from("/work/space"),
        phase_run: Some(PathBuf::from("/state/phases/1667-implement")),
        planning: None,
    };
    let path = record.write(&run).expect("writes");
    let meta = fs::metadata(&path).expect("there");
    assert_eq!(meta.mode() & 0o777, 0o600);
    assert!(record.write(&run).is_err(), "never overwritten");
    let keys = Keys::load(dir.path()).expect("keys");
    assert_eq!(keys.find(&record.key).expect("reads"), Some(record.clone()));

    // A launch with no phase run writes no `phase_run` line, and reads back as none.
    let outside = LaunchRecord {
        key: LaunchKey::generate().expect("a key"),
        phase_run: None,
        ..record
    };
    let other = dir.path().join(RUNS).join("two");
    fs::create_dir_all(&other).expect("a run folder");
    let text = fs::read_to_string(outside.write(&other).expect("writes")).expect("reads");
    assert!(!text.contains("phase_run"), "{text}");
    assert_eq!(keys.find(&outside.key).expect("reads"), Some(outside));
}

/// Ruling #1803: a record that has no `phase_run` field, as every record before #1791, reads as a
/// launch with no phase run; one whose phase run is not an absolute path does not read.
#[test]
fn a_record_with_no_phase_run_field_reads_as_none() {
    let text = format!(
        "key = \"{TEXT}\"\ninstance = \"programmer instance 1 on #2\"\nrole = \"programmer\"\ntask = 3\nworkspace = \"/w\"\n"
    );
    let record = LaunchRecord::parse(Path::new("launch.toml"), &text).expect("reads");
    assert_eq!(record.phase_run, None);

    let inside = format!("{text}phase_run = \"/state/phases/3-implement\"\n");
    let record = LaunchRecord::parse(Path::new("launch.toml"), &inside).expect("reads");
    assert_eq!(
        record.phase_run,
        Some(PathBuf::from("/state/phases/3-implement"))
    );

    for bad in ["phases/3-implement", ""] {
        let relative = format!("{text}phase_run = \"{bad}\"\n");
        let error = LaunchRecord::parse(Path::new("launch.toml"), &relative).expect_err(bad);
        assert!(error.to_string().contains("phase run"), "{error}");
    }
}

#[test]
fn a_record_whose_role_is_not_its_instances_does_not_read() {
    let text = format!(
        "key = \"{TEXT}\"\ninstance = \"programmer instance 1 on #2\"\nrole = \"planning\"\ntask = 3\nworkspace = \"/w\"\n"
    );
    let error = LaunchRecord::parse(Path::new("launch.toml"), &text).expect_err("refused");
    assert!(error.to_string().contains("role"), "{error}");
    let relative = text
        .replace("role = \"planning\"", "role = \"programmer\"")
        .replace("\"/w\"", "\"w\"");
    assert!(LaunchRecord::parse(Path::new("launch.toml"), &relative).is_err());
}

#[test]
fn the_socket_is_mode_600_and_goes_with_the_broker() {
    let bench = Bench::new();
    let socket = bench.broker.socket().to_path_buf();
    let meta = fs::metadata(&socket).expect("the socket");
    assert_eq!(meta.mode() & 0o777, 0o600);
    // A second broker on the same socket is refused while the first answers.
    let second = listen(
        &socket,
        Service {
            keys: Some(Keys::load(bench.state.path()).expect("keys")),
            session: None,
            checker: Arc::new(Catalog::new(Cli::command())),
            forbidden: ForbiddenSection::default(),
            runner_for: Box::new(|_: &LaunchRecord| -> Box<dyn VerbRunner> {
                unreachable!("nothing runs")
            }),
            epic_release: Box::new(|_| None),
            release_key: Box::new(|_| None),
        },
    );
    assert!(second.is_err());
    drop(bench.broker);
    assert!(!socket.exists());
}

/// A call to `tool` with `args`, `stdin` and `--json`.
fn tool_call(tool: &str, args: &[&str], stdin: Option<&str>) -> crate::domain::ToolCall {
    crate::domain::ToolCall {
        tool: tool.to_owned(),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        stdin: stdin.map(str::to_owned),
        json: true,
        more: false,
    }
}

/// The ticket's acceptance (#1674): a launched instance's `zaf mcp` sends each call to the
/// working broker with its key, and the broker's answer is the call's result.
#[test]
fn mcp_forwards_a_call_with_its_key() {
    use crate::app::mcp::Forwarder;

    let bench = Bench::new();
    let record = bench.launch("programmer-5", "programmer instance 5 on #1415");
    let specs = Catalog::from_command(&Cli::command());
    let client = BrokerClient::new(bench.broker.socket().to_path_buf(), record.key.clone());
    let forwarder = Forwarder::new(specs.clone(), Ok(client));
    assert_eq!(forwarder.list(), specs, "the tool list is the server's own");

    let result = forwarder.call(
        tool_call("board", &["report", "1674", "fine"], Some("body")),
        &Cancel::new(),
    );
    assert_eq!(result.exit, 0, "{}", result.text);
    assert!(!result.is_error);
    assert_eq!(result.text, "ran\n");
    let ran = bench.ran();
    assert_eq!(ran.len(), 1);
    let (instance, run) = &ran[0];
    assert_eq!(instance, &record.instance, "the key names the instance");
    assert_eq!(run.cwd, record.workspace, "it runs in the key's workspace");
    assert_eq!(
        run.argv,
        ["zaf", "board", "--json", "report", "1674", "fine"]
    );
    assert_eq!(run.stdin.as_deref(), Some("body"));

    // The broker's refusal is the result, shaped as the server's own: nothing runs.
    let refused = forwarder.call(tool_call("board", &["claim", "1674"], None), &Cancel::new());
    assert_eq!(refused.exit, REFUSED_EXIT, "{}", refused.text);
    assert!(refused.is_error);
    assert!(refused.text.ends_with("exit 1"), "{}", refused.text);
    assert_eq!(bench.ran().len(), 1);

    // Another key is refused by the broker, never run with this one's.
    let stranger = BrokerClient::new(
        bench.broker.socket().to_path_buf(),
        LaunchKey::generate().expect("a key"),
    );
    let unknown = Forwarder::new(Vec::new(), Ok(stranger))
        .call(tool_call("board", &["ready"], None), &Cancel::new());
    assert_eq!(unknown.exit, REFUSED_EXIT, "{}", unknown.text);
    assert!(unknown.text.contains("unknown"), "{}", unknown.text);
    assert_eq!(bench.ran().len(), 1);
}

#[test]
fn mcp_with_no_broker_answering_fails_with_exit_2() {
    let dir = tempfile::tempdir().expect("a folder");
    let client = BrokerClient::new(socket_in(dir.path()), TEXT.parse().expect("a key"));
    let outcome = client.send("board", vec!["ready".to_owned()], None, &Cancel::new());
    assert_eq!(outcome.exit, USAGE_EXIT);
    assert!(
        outcome.stderr.contains("did not answer"),
        "{}",
        outcome.stderr
    );
}

/// A record of `instance`'s launch, made inside `phase_run` when there is one.
fn record_of(instance: &Instance, phase_run: Option<&Path>) -> LaunchRecord {
    LaunchRecord {
        key: TEXT.parse().expect("a key"),
        instance: instance.clone(),
        role: instance.role.clone(),
        task: TicketId::from(7),
        workspace: PathBuf::from("/"),
        phase_run: phase_run.map(Path::to_path_buf),
        planning: None,
    }
}

impl Bench {
    /// Records the launch of a planning session bound to `version`, with a new key.
    fn launch_planning(&self, run: &str, version: &str) -> LaunchRecord {
        let instance: Instance = "planning instance 1 on #2000".parse().expect("an instance");
        let record = LaunchRecord {
            key: LaunchKey::generate().expect("a key"),
            role: instance.role.clone(),
            instance,
            task: TicketId::from(2000),
            workspace: self.state.path().join("workspaces").join(run),
            phase_run: None,
            planning: Some(ReleaseVersion::from(version)),
        };
        let folder = self.state.path().join(RUNS).join(run);
        fs::create_dir_all(&folder).expect("a run folder");
        record.write(&folder).expect("the record writes");
        record
    }
}

#[test]
fn planning_session_files_an_epic_of_its_version() {
    let bench = Bench::new();
    let session = bench.launch_planning("session", "0.6.5");
    let key = session.key.to_string();
    let reply = bench.call(
        &key,
        "epic",
        &["file", "--version", "0.6.5", "--title", "An epic"],
    );
    assert_eq!(reply["exit"], 0, "{reply}");
    // It reads an epic of its version, and the broker ran both as the session's instance.
    let reply = bench.call(&key, "epic", &["show", "2000"]);
    assert_eq!(reply["exit"], 0, "{reply}");
    assert_eq!(bench.ran().len(), 2);
}

#[test]
fn planning_session_cannot_file_an_epic_of_another_version() {
    let bench = Bench::new();
    let session = bench.launch_planning("session", "0.6.5");
    let key = session.key.to_string();
    let filed = bench.call(
        &key,
        "epic",
        &["file", "--version", "0.6.4", "--title", "An epic"],
    );
    assert_eq!(filed["exit"], REFUSED_EXIT, "{filed}");
    // Reading an epic of another version, or one the board does not name, is refused too.
    for epic in ["2001", "9999"] {
        let shown = bench.call(&key, "epic", &["show", epic]);
        assert_eq!(shown["exit"], REFUSED_EXIT, "{epic}: {shown}");
    }
    // Nor does the session sign, plan or claim.
    for (tool, args) in [
        ("epic", vec!["sign", "2000"]),
        ("plan", vec!["file", "2000"]),
        ("board", vec!["claim", "1"]),
    ] {
        let reply = bench.call(&key, tool, &args);
        assert_eq!(reply["exit"], REFUSED_EXIT, "{tool}: {reply}");
    }
    assert!(bench.ran().is_empty(), "a refused call runs nothing");
}

#[test]
fn planning_session_marks_itself_ready() {
    let bench = Bench::new();
    let session = bench.launch_planning("session", "0.6.5");
    let reply = bench.call(&session.key.to_string(), "begin", &["ready"]);
    assert_eq!(reply["exit"], 0, "{reply}");
    let other = bench.call(&session.key.to_string(), "begin", &["window", "x"]);
    assert_eq!(other["exit"], REFUSED_EXIT, "{other}");
}

#[test]
fn planning_session_reads_the_board() {
    let bench = Bench::new();
    let session = bench.launch_planning("session", "0.6.5");
    let key = session.key.to_string();
    for (tool, args) in [("board", vec!["ready"]), ("status", vec![])] {
        let reply = bench.call(&key, tool, &args);
        assert_eq!(reply["exit"], 0, "{tool}: {reply}");
    }
}

/// What `ZAF_RUN` the verb of `record`'s launch sees, run by the broker's own runner over a
/// scheduler's environment that has a `ZAF_RUN` of its own: `unset` when it has none.
fn zaf_run_seen(record: &LaunchRecord) -> String {
    use crate::adapters::verb_process::TICK_INTERVAL;
    let process = VerbProcess::standing_in("/bin/sh", TICK_INTERVAL);
    let run = VerbRun {
        argv: ["zaf", "-c", "echo \"${ZAF_RUN-unset}\""]
            .map(String::from)
            .to_vec(),
        stdin: None,
        cwd: record.workspace.clone(),
    };
    let mut scheduler: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os()
        .filter(|(name, _)| name != RUN_VAR)
        .collect();
    scheduler.push((RUN_VAR.into(), "/state/phases/9-scheduler".into()));
    let outcome = verb_runner(process, Path::new("/"), record, None).run_in(
        &run,
        scheduler,
        &|_| {},
        &Cancel::new(),
    );
    assert_eq!(outcome.exit, 0, "{}", outcome.stderr);
    outcome.stdout.trim_end().to_owned()
}

/// #1791: a launch made outside a phase run has no `ZAF_RUN` in its brokered verbs, not even the
/// scheduler's own; one made inside a phase run has that run's.
#[test]
fn brokered_verb_of_a_launch_with_no_phase_run_has_no_zaf_run() {
    let instance: Instance = "programmer instance 3 on #7".parse().expect("an instance");
    let outside = record_of(&instance, None);
    assert!(
        brokered_vars(Path::new("/"), &outside, None)
            .iter()
            .all(|(name, _)| name != RUN_VAR)
    );
    assert_eq!(zaf_run_seen(&outside), "unset");

    // A phase run that is there, since the verb's group is recorded in it.
    let dir = tempfile::tempdir().expect("a folder");
    let phase = dir.path().join("phases/7-implement");
    fs::create_dir_all(&phase).expect("a phase run");
    let inside = record_of(&instance, Some(&phase));
    assert_eq!(zaf_run_seen(&inside), phase.display().to_string());
}

#[test]
fn a_brokered_verb_carries_its_instance_and_the_mark() {
    let instance: Instance = "team instance 2 on #7".parse().expect("an instance");
    let vars = brokered_vars(Path::new("/"), &record_of(&instance, None), None);
    let caller = crate::app::actions::Caller::from_values(
        vars.iter()
            .find(|(name, _)| name == INSTANCE_VAR)
            .map(|(_, value)| value.as_os_str()),
        vars.iter()
            .find(|(name, _)| name == BROKERED_VAR)
            .map(|(_, value)| value.as_os_str()),
    );
    assert_eq!(caller, Ok(crate::domain::Caller::Brokered(instance)));
}

/// A brokered verb is told the project root, whatever the scheduler's own `ZAF_ROOT` says and
/// whatever manifest its workspace holds: the Bookkeeper files from its workspace.
#[test]
fn bookkeeper_files_from_its_workspace() {
    use crate::adapters::verb_process::TICK_INTERVAL;
    let instance: Instance = "bookkeeper instance 4 on #7".parse().expect("an instance");
    let workspace = tempfile::tempdir().expect("a workspace");
    fs::write(
        workspace.path().join(".zaf.toml"),
        "[project]\nname = \"w\"\n",
    )
    .expect("manifest");
    let mut record = record_of(&instance, None);
    record.workspace = workspace.path().to_path_buf();
    let run = VerbRun {
        argv: ["zaf", "-c", "echo \"${ZAF_ROOT-unset}\""]
            .map(String::from)
            .to_vec(),
        stdin: None,
        cwd: record.workspace.clone(),
    };
    let scheduler = vec![(ROOT_VAR.into(), "/not/the/root".into())];
    let process = VerbProcess::standing_in("/bin/sh", TICK_INTERVAL);
    let outcome = verb_runner(process, Path::new("/the/project"), &record, None).run_in(
        &run,
        scheduler,
        &|_| {},
        &Cancel::new(),
    );
    assert_eq!(outcome.exit, 0, "{}", outcome.stderr);
    assert_eq!(outcome.stdout.trim_end(), "/the/project");
}

/// A brokered verb runs with the version the scheduler builds, which the scheduler's own
/// environment does not carry: a fix's `zaf do sync-base` names the integration branch from it.
/// A broker whose host builds no version sets none.
#[test]
fn a_brokered_verb_carries_the_version_the_scheduler_builds() {
    let instance: Instance = "programmer instance 3 on #7".parse().expect("an instance");
    let record = record_of(&instance, None);
    let version = |vars: Vec<(std::ffi::OsString, std::ffi::OsString)>| {
        vars.into_iter()
            .find(|(name, _)| name == crate::app::actions::VERSION_VAR)
            .map(|(_, value)| value)
    };
    assert_eq!(
        version(brokered_vars(Path::new("/"), &record, Some("0.6.3"))),
        Some("0.6.3".into())
    );
    assert_eq!(version(brokered_vars(Path::new("/"), &record, None)), None);
}

/// 0.6.6 D26: every call of a planning session's broker has the release's key as `ZAF_RELEASE`,
/// and `ZAF_VERSION` only once the release has a number.
#[test]
fn planning_box_broker_sets_zaf_release_and_no_version_without_a_number() {
    use crate::adapters::verb_process::TICK_INTERVAL;

    const KEY: &str = "0192f0c1-7a2b-7c3d-8e4f-5a6b7c8d9e0f";
    let project = tempfile::tempdir().expect("a project");
    let root = project.path();
    let manifest = "[project]\nname = \"p\"\n\n\
        [board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n";
    fs::write(root.join(".zaf.toml"), manifest).expect("a manifest");
    let composition = Composition::load_with_home(root, None).expect("the project");
    let folder = ReleaseFolder::of(composition.root(), composition.manifest(), KEY);
    fs::create_dir_all(folder.path()).expect("a release folder");
    // The stand-in reads this script as `zaf`'s arguments and prints what it was given.
    let program = root.join("zaf");
    fs::write(
        &program,
        "#!/bin/sh\necho \"${ZAF_RELEASE-unset} ${ZAF_VERSION-unset}\"\n",
    )
    .expect("a stand-in");
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("chmod");

    let state = tempfile::tempdir().expect("a state folder");
    let key = LaunchKey::generate().expect("a key");
    let broker = serve_for_session(
        &composition,
        &socket_in(state.path()),
        key.clone(),
        &ReleaseVersion::from(KEY),
        Arc::new(Checker(Catalog::new(Cli::command()))),
        VerbProcess::standing_in(&program, TICK_INTERVAL),
    )
    .expect("serves");
    let client = BrokerClient::new(broker.socket().to_path_buf(), key);
    let seen = || {
        let outcome = client.send("board", vec!["ready".to_owned()], None, &Cancel::new());
        assert_eq!(outcome.exit, 0, "{}", outcome.stderr);
        outcome.stdout.trim_end().to_owned()
    };

    assert_eq!(seen(), format!("{KEY} unset"));
    // A number given while the session runs is on its next call.
    fs::write(folder.path().join("release.toml"), "number = \"0.6.7\"\n").expect("a number");
    assert_eq!(seen(), format!("{KEY} 0.6.7"));
}
