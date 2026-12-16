//! `zaf check` and `zaf verify`: run a target's checks, print the record, store it
//! under `.zaf/runs/` for `--status`, and exit by its verdict.
//!
//! Exit codes: 0 clean, 1 must-fix present (or a task line failed), 2 a step
//! failed or timed out, or a backend is missing, 3 the failure is the base's.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

mod base;
mod tree;

pub use base::run as base;

use super::Cli;
use super::exit::{self, BACKEND, REFUSED};
use super::json::{or_say, print_json};
use super::screen::Screen;
use super::slice::{VERSION_VAR, refuse_not_open};
use crate::app::actions::{RunOutcome, Terminal};
use crate::app::brief::RUNS_DIR;
use crate::app::chair::ReleaseVersion;
use crate::app::check::base::check_base;
use crate::app::check::{
    CheckRecord, Engine, EngineSettings, Shell, Step, StepPorts, Target, TaskInputs, check_task,
};
use crate::app::schedule::gather::integration_branch;
use crate::composition::{Composition, CompositionError};
use crate::domain::screen::{Line, Meaning, Text, clean};
use crate::domain::{SecurityTrigger, TaskBody, TicketId};
use crate::manifest::{CheckTarget, CommandLine, RunnerName};
use crate::ports::{
    Board, BranchName, CheckState, Forge, Gate, GateRun, PortError, PrNumber, Runner,
    Shell as ShellPort,
};

/// Runs the configured check steps for a target, or reads the last result.
pub fn run(cli: &Cli, target: &str, status: bool, commit: Option<&str>, kind: Option<&str>) -> u8 {
    if target == "tree" {
        return tree::run(cli, commit, kind);
    }
    if commit.is_some() || kind.is_some() {
        crate::eprintln_zaf!(
            "zaf check: a commit and --kind go with `tree`: `check tree <commit>`"
        );
        return REFUSED;
    }
    match target.parse::<Target>() {
        Ok(target) => check(cli, target, status),
        Err(error) => {
            crate::eprintln_zaf!("zaf {}: {error}", cli.verb.path());
            REFUSED
        }
    }
}

/// Checks a task's acceptance lines and declared interfaces (`check <task>` by another name).
pub fn verify(cli: &Cli, task: TicketId) -> u8 {
    check(cli, Target::Task(task), false)
}

fn check(cli: &Cli, target: Target, status: bool) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let stored = stored_path(&composition, &target);
    if status {
        return show_stored(cli, &path, &stored);
    }
    // The manifest's `[env]` for every command the check runs. A value that needs a version the
    // caller has not set runs nothing, rather than run without it.
    let version = std::env::var(VERSION_VAR)
        .ok()
        .filter(|version| !version.is_empty());
    let env = match composition.project_env(version.as_deref()) {
        Ok(env) => env,
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}; set {VERSION_VAR}");
            return BACKEND;
        }
    };
    let (record, slice_line) = match target {
        Target::Task(task) => match check_task_target(&path, &composition, &target, task, &env) {
            Ok((record, line)) => (record, Some(line)),
            Err(code) => return code,
        },
        Target::Pr { pr, task } => {
            let version = version.as_deref();
            match check_pr_target(&path, &composition, &target, pr, task, version, &env) {
                Ok(record) => (record, None),
                Err(code) => return code,
            }
        }
    };
    if let Err(error) = store(&stored, &record) {
        crate::eprintln_zaf!("zaf {path}: the result was not stored for --status: {error}");
    }
    if let Some(line) = slice_line.filter(|_| !cli.json) {
        println!("{line}");
    }
    print(cli, &record);
    record.verdict.code()
}

/// Builds the gate to run inside a directory.
type GateIn<'a> = dyn Fn(&Path) -> Result<Box<dyn Gate>, CompositionError> + 'a;

/// What a task check reaches outside the process, so a test can stand in for each.
struct TaskPorts<'a> {
    /// The board, to read the ticket.
    board: &'a dyn Board,
    /// Builds the gate to run inside a directory.
    gate_in: &'a GateIn<'a>,
    /// Builds the shell that runs each named test inside a directory.
    shell_in: &'a dyn Fn(&Path) -> Box<dyn Shell>,
}

/// A port shell serving a task check's named tests.
struct DirShell(Box<dyn ShellPort>);

impl Shell for DirShell {
    fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
        self.0.run(line)
    }
}

fn check_task_target(
    path: &str,
    composition: &Composition,
    target: &Target,
    task: TicketId,
    env: &BTreeMap<String, String>,
) -> Result<(CheckRecord, String), u8> {
    let board = composition
        .board()
        .map_err(|error| exit::fail_composition(path, &error))?;
    check_task_with_board(path, composition, board.as_ref(), target, task, env)
}

/// [`check_task_in_slice`] with the live gate and shell: both run with `env` set.
fn check_task_with_board(
    path: &str,
    composition: &Composition,
    board: &dyn Board,
    target: &Target,
    task: TicketId,
    env: &BTreeMap<String, String>,
) -> Result<(CheckRecord, String), u8> {
    let ports = TaskPorts {
        board,
        gate_in: &|dir| composition.gate_in_with_env(dir, env),
        shell_in: &|dir| Box::new(DirShell(composition.tests_shell_in_with_env(dir, env))),
    };
    check_task_in_slice(path, composition, &ports, target, task)
}

/// Checks a task inside its slice's workspace, the one the slice record names: the gate and the
/// named tests run there. A task with no record is refused and nothing runs, at the project root
/// or anywhere else: the workspace is never guessed from the branch patterns or the folder.
fn check_task_in_slice(
    path: &str,
    composition: &Composition,
    ports: &TaskPorts<'_>,
    target: &Target,
    task: TicketId,
) -> Result<(CheckRecord, String), u8> {
    let Some(dir) = composition.slice_records().workspace(task) else {
        return Err(refuse_not_open(path, composition, task));
    };
    let ticket = ports
        .board
        .task(task)
        .map_err(|error| exit::fail(path, &error))?;
    let body = ticket.task_body().map_err(|error| {
        crate::eprintln_zaf!("zaf {path}: {task} is not a task ticket: {error}");
        REFUSED
    })?;
    let gate = match (ports.gate_in)(&dir) {
        Ok(gate) => Some(gate),
        Err(CompositionError::Absent { .. }) => None,
        Err(error) => return Err(exit::fail_composition(path, &error)),
    };
    let tests = composition
        .manifest()
        .gate
        .as_ref()
        .and_then(|section| section.tests.as_ref());
    let shell = (ports.shell_in)(&dir);
    let inputs = TaskInputs {
        gate: gate.as_deref(),
        tests,
        shell: shell.as_ref(),
        root: &dir,
    };
    let began = SystemTime::now();
    let check = check_task(&body, &inputs);
    let line = format!("workspace {}", dir.display());
    Ok((CheckRecord::from_task(target, &check, began), line))
}

fn check_pr_target(
    path: &str,
    composition: &Composition,
    target: &Target,
    pr: PrNumber,
    task: Option<TicketId>,
    version: Option<&str>,
    env: &BTreeMap<String, String>,
) -> Result<CheckRecord, u8> {
    let configured = composition
        .manifest()
        .check
        .targets
        .get(&CheckTarget::Pr)
        .map(|section| section.steps.as_slice())
        .unwrap_or_default();
    let steps = configured
        .iter()
        .map(|text| text.parse::<Step>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            crate::eprintln_zaf!("zaf {path}: [check.pr] {error}");
            BACKEND
        })?;
    // Without the task, a `?flagged` step runs: a security review is never skipped by omission.
    let flagged = match task {
        Some(task) => security_flagged(&task_body(path, composition, task)?),
        None => true,
    };
    let ports: Arc<dyn StepPorts> = Arc::new(LivePorts {
        composition: composition.clone(),
        env: env.clone(),
        version: version.map(str::to_owned),
    });
    let mut settings = EngineSettings::new(composition.root().to_owned(), composition.state_dir());
    settings.ci_grace = Duration::from_secs(composition.manifest().check.ci_grace_seconds);
    Ok(run_steps(ports, settings, &steps, target, pr, flagged))
}

/// Runs the steps and builds the pull request's record.
///
/// The head is read before any step starts and stored as read: a head that moves during
/// the run leaves the old one in the record, so the result does not count for the new one.
/// A forge that fails or reports no head leaves none, and nothing else changes.
fn run_steps(
    ports: Arc<dyn StepPorts>,
    settings: EngineSettings,
    steps: &[Step],
    target: &Target,
    pr: PrNumber,
    flagged: bool,
) -> CheckRecord {
    let began = SystemTime::now();
    let head = ports
        .forge()
        .and_then(|forge| forge.head(pr))
        .ok()
        .flatten();
    let report = Engine::new(ports, settings).run(steps, pr, flagged);
    CheckRecord::from_report(target, &report, head, began)
}

/// Whether any behaviour of the task carries a security trigger, so a `?flagged` step runs.
fn security_flagged(body: &TaskBody) -> bool {
    body.behaviours()
        .iter()
        .any(|behaviour| behaviour.security_trigger != SecurityTrigger::No)
}

/// The task's body as the shape it claims, planned or the older template, so a pull request
/// check reads a planned ticket as the task check does.
fn task_body(path: &str, composition: &Composition, task: TicketId) -> Result<TaskBody, u8> {
    let board = composition
        .board()
        .map_err(|error| exit::fail_composition(path, &error))?;
    let ticket = board.task(task).map_err(|error| exit::fail(path, &error))?;
    ticket.task_body().map_err(|error| {
        crate::eprintln_zaf!("zaf {path}: {task} is not a task ticket: {error}");
        REFUSED
    })
}

/// The live ports a check reaches, built from the composition inside each step's thread.
struct LivePorts {
    composition: Composition,
    /// The manifest's `[env]`, resolved, set on every line the shell runs.
    env: BTreeMap<String, String>,
    /// The release the pull request builds toward; without one the base is not known.
    version: Option<String>,
}

impl Shell for LivePorts {
    /// Runs the line through the composition's shell, at the project root, with `[env]` set.
    fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
        self.composition
            .shell_in_with_env(self.composition.root(), &self.env)
            .run(line)
    }
}

impl StepPorts for LivePorts {
    fn forge(&self) -> Result<Box<dyn Forge>, PortError> {
        self.composition.forge().map_err(unavailable)
    }

    fn runner(&self, name: &RunnerName) -> Result<Box<dyn Runner>, PortError> {
        self.composition.runner(name).map_err(unavailable)
    }

    /// The forge pass of `head`'s tree in the record of passed trees; false when the tree cannot
    /// be read.
    fn forge_passed(&self, head: &str) -> bool {
        let Ok(vcs) = self.composition.vcs() else {
            return false;
        };
        let Ok(tree) = vcs.tree_of(self.composition.root(), &crate::ports::CommitId::from(head))
        else {
            return false;
        };
        crate::app::local_ci::passed_tree(
            &self.composition.state_dir(),
            crate::app::local_ci::PassKind::Forge,
            &tree,
        )
    }

    fn base_branch(&self) -> Option<BranchName> {
        integration_branch(
            &self.composition.manifest().branches,
            self.version.as_deref(),
        )
    }

    fn base_gate(&self) -> Option<CheckState> {
        let version = ReleaseVersion::from(self.version.as_deref()?);
        check_base(&self.composition, &version).ok()
    }

    /// Runs the action as `zaf do <name>` would from here: the same tiers, modes and log. A step
    /// has no one at the terminal to answer it, so a `terminal: yes` action is refused.
    fn action(&self, name: &str) -> RunOutcome {
        super::do_action::run_named(
            name,
            &[],
            None,
            Terminal::Absent,
            super::do_action::VersionFrom::Env,
        )
    }
}

fn unavailable(error: CompositionError) -> PortError {
    PortError::Unavailable(error.to_string())
}

fn runs_dir(composition: &Composition) -> PathBuf {
    composition.state_dir().join(RUNS_DIR)
}

/// Where a target's record is stored: `<state>/runs/check-<slug>.json`, one per task and
/// per pull request.
fn stored_path(composition: &Composition, target: &Target) -> PathBuf {
    runs_dir(composition).join(format!("check-{}.json", target.slug()))
}

fn store(stored: &std::path::Path, record: &CheckRecord) -> std::io::Result<()> {
    if let Some(dir) = stored.parent() {
        std::fs::create_dir_all(dir)?;
        let ignore = dir.join(".gitignore");
        if !ignore.exists() {
            std::fs::write(&ignore, "*\n")?;
        }
    }
    let text = serde_json::to_string_pretty(record).map_err(std::io::Error::other)?;
    std::fs::write(stored, text)
}

fn show_stored(cli: &Cli, path: &str, stored: &std::path::Path) -> u8 {
    let text = match std::fs::read_to_string(stored) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            crate::eprintln_zaf!("zaf {path}: no stored result at {}", stored.display());
            return REFUSED;
        }
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: cannot read {}: {error}", stored.display());
            return BACKEND;
        }
    };
    match serde_json::from_str::<CheckRecord>(&text) {
        Ok(record) => {
            print(cli, &record);
            record.verdict.code()
        }
        Err(error) => {
            crate::eprintln_zaf!(
                "zaf {path}: {} is not a check result: {error}",
                stored.display()
            );
            BACKEND
        }
    }
}

fn print(cli: &Cli, record: &CheckRecord) {
    if cli.json {
        or_say(print_json(record));
    } else {
        let screen = Screen::detect();
        print!("{}", screen.draw(&record_lines(record, &screen)));
    }
}

/// What a status paints as: a pass or a run that went through is `Done`, a failure, a timeout or
/// a must-fix finding is `Failed`, and a line nobody judged (manual, skipped, a note) is `Dim`.
fn status_meaning(status: &str) -> Meaning {
    match status {
        "pass" | "ran" => Meaning::Done,
        "fail" | "failed" | "timed-out" | "must" => Meaning::Failed,
        _ => Meaning::Dim,
    }
}

/// The record as screen lines: one per checked line, then the verdict. Joined, the pieces are
/// what [`CheckRecord`] displays. Words from the task body (a subject, an acceptance line) and
/// from a finding go through `clean` when painted, so a control character in them cannot reach
/// the terminal; with colour off the text is as it is, byte for byte.
fn record_lines(record: &CheckRecord, screen: &Screen) -> Vec<Line> {
    let words = |text: &str| -> Text {
        if screen.colour {
            clean(text).into()
        } else {
            text.into()
        }
    };
    let mut lines: Vec<Line> = record
        .lines
        .iter()
        .map(|line| record_line_pieces(line, &words))
        .collect();
    let verdict = match record.verdict.code() {
        0 => Meaning::Done,
        _ => Meaning::Failed,
    };
    lines.push(vec![
        (Meaning::Noun, words(&record.target)),
        (Meaning::Dim, ": ".into()),
        (verdict, record.verdict.to_string().into()),
    ]);
    lines
}

/// One checked line's pieces: the status, the source, the location (a path) and the text, which
/// is a test name or interface id (`Noun`) unless the line failed (`Failed`).
fn record_line_pieces(line: &crate::app::check::RecordLine, words: &dyn Fn(&str) -> Text) -> Line {
    let status = status_meaning(&line.status);
    let mut pieces: Line = vec![
        (status, format!("{:<9}", line.status).into()),
        (Meaning::Dim, " ".into()),
        (Meaning::Verb, words(&line.source)),
    ];
    if let Some(location) = &line.location {
        pieces.push((Meaning::Dim, " ".into()));
        pieces.push((Meaning::Noun, words(location)));
    }
    if !line.text.is_empty() {
        let names = matches!(line.source.as_str(), "test" | "interface");
        let meaning = match status {
            Meaning::Failed => Meaning::Failed,
            _ if names => Meaning::Noun,
            _ => status,
        };
        pieces.push((Meaning::Dim, " ".into()));
        pieces.push((meaning, words(&line.text)));
    }
    if !line.also.is_empty() {
        let also = format!(" (also {})", line.also.join(", "));
        pieces.push((Meaning::Dim, words(&also)));
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composition::STATE_DIR;
    use crate::domain::TaskBody;

    fn project(manifest: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("ZAF.toml"), manifest).expect("manifest");
        dir
    }

    const MANIFEST: &str = "[project]\nname = \"example\"\n\n\
        [board]\nkind = \"github-issues\"\nrepo = \"owner/example\"\n\n\
        [gate]\nfull = \"true\"\ntests = \"test {name} = passes\"\n";

    #[test]
    fn the_live_shell_runs_a_line_at_the_project_root() {
        let dir = project(MANIFEST);
        let composition = Composition::load_with_home(dir.path(), None).expect("loads");
        let shell = LivePorts {
            composition,
            env: BTreeMap::new(),
            version: None,
        };
        let passed = shell.run(&CommandLine::from("echo hello")).expect("runs");
        assert_eq!(passed.output, "hello\n");
        let failed = shell.run(&CommandLine::from("exit 4")).expect("runs");
        assert_eq!(failed.verdict, crate::ports::GateVerdict::Failed);
        let at_root = shell.run(&CommandLine::from("cat ZAF.toml")).expect("runs");
        assert!(
            at_root.output.starts_with("[project]"),
            "{}",
            at_root.output
        );
    }

    #[test]
    fn an_absent_forge_or_runner_is_unavailable() {
        let dir = project(MANIFEST);
        let composition = Composition::load_with_home(dir.path(), None).expect("loads");
        let ports = LivePorts {
            composition,
            env: BTreeMap::new(),
            version: None,
        };
        assert!(matches!(ports.forge(), Err(PortError::Unavailable(_))));
        let missing = ports.runner(&RunnerName::from("local"));
        assert!(matches!(missing, Err(PortError::Unavailable(_))));
    }

    const SLICE: &str = "feature/0.1.1-37-46";

    /// A task ticket whose checks need no test run and no symbol: the gate line decides.
    fn ticket() -> crate::domain::Ticket {
        let body = "Goal: gate the slice.\n\
            Owned paths: src/lib.rs\n\
            Interfaces: none\n\
            Design pages: none\n\
            Architecture: the cli module wires ports; the check stays directory-agnostic\n\
            Acceptance:\n\
            \x20 - the gate runs in the slice\n\
            Tests: beside each module\n\
            Security trigger: no\n\
            Model: sonnet\n\
            Size: S\n\
            Blocked by: —\n";
        crate::domain::Ticket {
            id: TicketId::from(46),
            epic: Some(TicketId::from(37)),
            title: "check gates the slice".into(),
            body: body.into(),
            state: None,
            url: "".into(),
            kind: None,
        }
    }

    /// A gate that records the directory it was built for each time it runs.
    struct DirGate {
        dir: PathBuf,
        ran: Arc<std::sync::Mutex<Vec<PathBuf>>>,
    }

    impl Gate for DirGate {
        fn run(&self, _level: crate::ports::GateLevel) -> Result<GateRun, PortError> {
            self.ran.lock().expect("lock").push(self.dir.clone());
            Ok(GateRun {
                verdict: crate::ports::GateVerdict::Passed,
                output: "ok\n".to_owned(),
            })
        }
    }

    /// A shell the fake ticket must never reach: it names no test, so a run is a failure.
    struct NoShell;

    impl Shell for NoShell {
        fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
            panic!("the fake ticket names no test to run, yet the shell ran {line:?}")
        }
    }

    /// Runs `check <task>` against fakes; returns the exit code, the result, and every gate run.
    fn check_with_fakes(
        composition: &Composition,
    ) -> (Result<(CheckRecord, String), u8>, Vec<PathBuf>) {
        let board = crate::fakes::FakeBoard::default();
        board.add_ticket(ticket());
        let ran = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorder = Arc::clone(&ran);
        let gate_in = move |dir: &Path| -> Result<Box<dyn Gate>, CompositionError> {
            Ok(Box::new(DirGate {
                dir: dir.to_owned(),
                ran: Arc::clone(&recorder),
            }))
        };
        let ports = TaskPorts {
            board: &board,
            gate_in: &gate_in,
            shell_in: &|_| Box::new(NoShell),
        };
        let target = Target::Task(TicketId::from(46));
        let outcome =
            check_task_in_slice("check", composition, &ports, &target, TicketId::from(46));
        let runs = ran.lock().expect("lock").clone();
        (outcome, runs)
    }

    /// Writes the slice record the way `slice-open` leaves it: the workspace path, alone.
    fn record_workspace(root: &Path, task: u64, workspace: &Path) {
        let slices = root.join(".zaf/slices");
        std::fs::create_dir_all(&slices).expect("slices dir");
        std::fs::write(
            slices.join(task.to_string()),
            workspace.to_string_lossy().as_bytes(),
        )
        .expect("record");
    }

    #[test]
    fn check_runs_in_the_recorded_workspace() {
        let dir = project(MANIFEST);
        let composition = Composition::load_with_home(dir.path(), None).expect("loads");
        // The workspace is where the record says, not where the branch patterns would put it.
        let elsewhere = tempfile::tempdir().expect("workspace dir");
        let workspace = elsewhere.path().canonicalize().expect("absolute");
        record_workspace(dir.path(), 46, &workspace);
        let (outcome, runs) = check_with_fakes(&composition);
        let (record, line) = outcome.expect("checked");
        assert_eq!(runs, vec![workspace.clone()]);
        assert_eq!(line, format!("workspace {}", workspace.display()));
        assert_eq!(record.verdict, crate::app::check::Verdict::Clean);
    }

    /// A shell that passes every line and keeps each one it ran.
    struct RecordingShell(Arc<std::sync::Mutex<Vec<String>>>);

    impl Shell for RecordingShell {
        fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
            self.0.lock().expect("lock").push(line.to_string());
            Ok(GateRun {
                verdict: crate::ports::GateVerdict::Passed,
                output: "ok\n".to_owned(),
            })
        }
    }

    /// A ticket of the given body, checked in a recorded workspace on a recording shell and the
    /// passing gate; returns the outcome and every line the shell ran.
    fn check_body(body: &str) -> (Result<(CheckRecord, String), u8>, Vec<String>) {
        let dir = project(MANIFEST);
        let composition = Composition::load_with_home(dir.path(), None).expect("loads");
        let elsewhere = tempfile::tempdir().expect("workspace dir");
        let workspace = elsewhere.path().canonicalize().expect("absolute");
        record_workspace(dir.path(), 46, &workspace);
        let board = crate::fakes::FakeBoard::default();
        board.add_ticket(crate::domain::Ticket {
            body: body.into(),
            ..ticket()
        });
        let gate_ran = Arc::new(std::sync::Mutex::new(Vec::new()));
        let gate_recorder = Arc::clone(&gate_ran);
        let gate_in = move |dir: &Path| -> Result<Box<dyn Gate>, CompositionError> {
            Ok(Box::new(DirGate {
                dir: dir.to_owned(),
                ran: Arc::clone(&gate_recorder),
            }))
        };
        let ran = Arc::new(std::sync::Mutex::new(Vec::new()));
        let shell_recorder = Arc::clone(&ran);
        let shell_in = move |_: &Path| -> Box<dyn Shell> {
            Box::new(RecordingShell(Arc::clone(&shell_recorder)))
        };
        let ports = TaskPorts {
            board: &board,
            gate_in: &gate_in,
            shell_in: &shell_in,
        };
        let target = Target::Task(TicketId::from(46));
        let outcome =
            check_task_in_slice("check", &composition, &ports, &target, TicketId::from(46));
        let lines = ran.lock().expect("lock").clone();
        (outcome, lines)
    }

    /// A planned ticket of two behaviours, `a` and `b`, each with its own tests and acceptance.
    fn merged_body() -> String {
        let section = |key: &str, acceptance: &str, tests: &str| {
            format!(
                "Behaviour: {key}\n\
                 Goal: gate the slice.\n\
                 Owned paths: src/lib.rs\n\
                 Interfaces: none\n\
                 Design pages: none\n\
                 Architecture: the cli module wires ports\n\
                 Acceptance:\n\
                 \x20 - {acceptance}\n\
                 Tests: {tests}\n\
                 Security trigger: no\n\
                 Model: sonnet\n\
                 Size: S\n"
            )
        };
        format!(
            "Node: A+B\n{}{}",
            section("a", "behaviour a holds", "t_a"),
            section("b", "behaviour b holds", "t_b"),
        )
    }

    #[test]
    fn check_of_merged_ticket_runs_both_behaviours_tests() {
        let (outcome, ran) = check_body(&merged_body());
        let (record, _) = outcome.expect("checked");
        assert_eq!(ran, ["test t_a = passes", "test t_b = passes"]);
        assert_eq!(record.verdict, crate::app::check::Verdict::Clean);
    }

    #[test]
    fn check_of_merged_ticket_checks_both_acceptances() {
        let body = TaskBody::parse(&merged_body()).expect("parses");
        let dir = tempfile::tempdir().expect("temp dir");
        let shell = RecordingShell(Arc::default());
        let inputs = TaskInputs {
            gate: None,
            tests: None,
            shell: &shell,
            root: dir.path(),
        };
        let check = check_task(&body, &inputs);
        let acceptance: Vec<&str> = check
            .lines
            .iter()
            .filter(|line| line.kind == crate::app::check::LineKind::Acceptance)
            .map(|line| line.subject.as_str())
            .collect();
        assert_eq!(acceptance, ["behaviour a holds", "behaviour b holds"]);
    }

    #[test]
    fn pr_check_reads_a_planned_ticket_and_flags_any_triggered_behaviour() {
        let plain = TaskBody::parse(&merged_body()).expect("a planned body parses");
        assert!(!security_flagged(&plain));
        let triggered = merged_body().replacen(
            "Security trigger: no",
            "Security trigger: yes it signals processes",
            1,
        );
        let triggered = TaskBody::parse(&triggered).expect("a planned body parses");
        assert!(security_flagged(&triggered));
        let older = TaskBody::parse(ticket().body.as_str()).expect("an older body parses");
        assert!(!security_flagged(&older));
    }

    #[test]
    fn check_of_older_ticket_unchanged() {
        let older = ticket()
            .body
            .as_str()
            .replace("Tests: beside each module", "Tests: t_old");
        let (outcome, ran) = check_body(&older);
        outcome.expect("checked");
        assert_eq!(ran, ["test t_old = passes"]);
    }

    #[test]
    fn check_of_a_body_that_is_not_a_task_is_refused() {
        let (outcome, ran) = check_body("Goal: only a goal");
        assert_eq!(outcome.err(), Some(REFUSED));
        assert!(ran.is_empty(), "the shell ran {ran:?}");
    }

    const ENV_MANIFEST: &str = r#"[project]
name = "example"

[board]
kind = "github-issues"
repo = "owner/example"

[gate]
full = "true"
light = "printf '%s|%s' \"$CARGO_TARGET_DIR\" \"$HOME\" > seen && test -n \"$PATH\""

[env]
CARGO_TARGET_DIR = "{root}/.zaf/target"
HOME = "/overridden"
"#;

    #[test]
    fn check_runs_the_gate_with_env() {
        let dir = project(ENV_MANIFEST);
        let composition = Composition::load_with_home(dir.path(), None).expect("loads");
        let elsewhere = tempfile::tempdir().expect("workspace dir");
        let workspace = elsewhere.path().canonicalize().expect("absolute");
        record_workspace(dir.path(), 46, &workspace);
        let board = crate::fakes::FakeBoard::default();
        board.add_ticket(ticket());
        let env = composition.project_env(None).expect("resolves");
        let target = Target::Task(TicketId::from(46));
        let (record, _) = check_task_with_board(
            "check",
            &composition,
            &board,
            &target,
            TicketId::from(46),
            &env,
        )
        .expect("checked");
        // The gate saw the variable at the absolute root, an `[env]` key over an inherited one,
        // and the rest of the inherited environment (PATH) still in place.
        assert_eq!(record.verdict, crate::app::check::Verdict::Clean);
        let seen = std::fs::read_to_string(workspace.join("seen")).expect("the gate ran");
        let expected = format!("{}/.zaf/target|/overridden", composition.root().display());
        assert_eq!(seen, expected);
        assert!(Path::new(seen.split('|').next().expect("value")).is_absolute());
    }

    #[test]
    fn a_command_line_runs_with_env_over_the_inherited_environment() {
        let dir = project(ENV_MANIFEST);
        let composition = Composition::load_with_home(dir.path(), None).expect("loads");
        let env = composition.project_env(None).expect("resolves");
        let shell = LivePorts {
            composition,
            env,
            version: None,
        };
        let line = CommandLine::from("echo \"$CARGO_TARGET_DIR $HOME\"; test -n \"$PATH\"");
        let ran = shell.run(&line).expect("runs");
        assert_eq!(ran.verdict, crate::ports::GateVerdict::Passed);
        assert!(
            ran.output.ends_with("/.zaf/target /overridden\n"),
            "{}",
            ran.output
        );
    }

    #[test]
    fn a_version_placeholder_without_a_version_names_the_key_and_the_placeholder() {
        let manifest = ENV_MANIFEST.replace("{root}/.zaf/target", "{root}/target-{version}");
        let dir = project(&manifest);
        let composition = Composition::load_with_home(dir.path(), None).expect("loads");
        let error = composition.project_env(None).expect_err("needs a version");
        let text = error.to_string();
        assert!(text.contains("CARGO_TARGET_DIR"), "{text}");
        assert!(text.contains("{version}"), "{text}");
        let env = composition.project_env(Some("0.2.0")).expect("resolves");
        assert!(env["CARGO_TARGET_DIR"].ends_with("/target-0.2.0"));
    }

    #[test]
    fn check_without_a_record_refuses() {
        let dir = project(MANIFEST);
        let composition = Composition::load_with_home(dir.path(), None).expect("loads");
        // A workspace that predates the records sits where the patterns would put it: no record,
        // so it is refused rather than guessed at.
        std::fs::create_dir_all(dir.path().join(".zaf/workspaces").join(SLICE)).expect("old");
        // With `slice-open` provided, the refusal is the slice not being open.
        std::fs::create_dir_all(dir.path().join(".zaf/actions")).expect("actions");
        std::fs::write(dir.path().join(".zaf/actions/slice-open"), "#!/bin/sh\n").expect("action");
        let (outcome, runs) = check_with_fakes(&composition);
        assert_eq!(outcome.err(), Some(REFUSED));
        assert!(runs.is_empty(), "the gate ran at {runs:?}");
        // A record whose workspace has gone is no record either.
        let gone = dir.path().join("gone");
        record_workspace(dir.path(), 46, &gone);
        let (outcome, runs) = check_with_fakes(&composition);
        assert_eq!(outcome.err(), Some(REFUSED));
        assert!(runs.is_empty(), "the gate ran at {runs:?}");
    }

    /// Lends a shared fake forge to a step's thread.
    struct SharedForge(Arc<crate::fakes::FakeForge>);

    impl Forge for SharedForge {
        fn merged_from(
            &self,
            head: &crate::ports::BranchName,
            base: &crate::ports::BranchName,
        ) -> Result<Option<crate::ports::PrRef>, PortError> {
            self.0.merged_from(head, base)
        }

        fn checks(&self, pr: PrNumber) -> Result<Vec<crate::ports::Check>, PortError> {
            self.0.checks(pr)
        }

        fn branch_checks(
            &self,
            branch: &crate::ports::BranchName,
        ) -> Result<crate::ports::BranchChecks, PortError> {
            self.0.branch_checks(branch)
        }

        fn review_comments(
            &self,
            pr: PrNumber,
        ) -> Result<Vec<crate::ports::ReviewComment>, PortError> {
            self.0.review_comments(pr)
        }

        fn pull_request(&self, pr: PrNumber) -> Result<crate::ports::PullRequest, PortError> {
            self.0.pull_request(pr)
        }

        fn checks_at(
            &self,
            pr: PrNumber,
            head: Option<&str>,
        ) -> Result<Vec<crate::ports::Check>, PortError> {
            self.0.checks_at(pr, head)
        }

        fn head(&self, pr: PrNumber) -> Result<Option<String>, PortError> {
            self.0.head(pr)
        }

        fn merged(&self, pr: PrNumber) -> Result<bool, PortError> {
            self.0.merged(pr)
        }

        fn changed_files(&self, pr: PrNumber) -> Result<crate::domain::ChangedFiles, PortError> {
            self.0.changed_files(pr)
        }

        fn scanning_alerts(
            &self,
            pr: PrNumber,
        ) -> Result<Vec<crate::ports::ScanningAlert>, PortError> {
            self.0.scanning_alerts(pr)
        }

        fn handoff(&self, pr: PrNumber) -> Result<Option<String>, PortError> {
            self.0.handoff(pr)
        }

        fn set_handoff(&self, pr: PrNumber, text: &str) -> Result<(), PortError> {
            self.0.set_handoff(pr, text)
        }

        fn open_pull_request(
            &self,
            request: &crate::ports::NewPullRequest,
        ) -> Result<crate::ports::Opened, PortError> {
            self.0.open_pull_request(request)
        }

        fn default_branch(&self) -> Result<crate::ports::BranchName, PortError> {
            self.0.default_branch()
        }

        fn merge_pull_request(
            &self,
            pr: PrNumber,
            strategy: crate::ports::MergeStrategy,
            head: Option<&crate::ports::CommitId>,
        ) -> Result<crate::ports::MergeOutcome, PortError> {
            self.0.merge_pull_request(pr, strategy, head)
        }

        fn check_runs(&self, pr: PrNumber) -> Result<Vec<crate::ports::CheckRun>, PortError> {
            self.0.check_runs(pr)
        }

        fn check_log(
            &self,
            link: &crate::ports::CheckLink,
        ) -> Result<crate::ports::CheckLog, PortError> {
            self.0.check_log(link)
        }
    }

    /// Ports whose shell fails the one step and, when told, moves the pull request's head
    /// while it runs.
    struct MovingPorts {
        forge: Arc<crate::fakes::FakeForge>,
        pr: PrNumber,
        moves_to: Option<&'static str>,
    }

    impl Shell for MovingPorts {
        fn run(&self, _line: &CommandLine) -> Result<GateRun, PortError> {
            if let Some(head) = self.moves_to {
                self.forge.set_head(self.pr, Some(head))?;
            }
            Ok(GateRun {
                verdict: crate::ports::GateVerdict::Failed,
                output: "error: something broke\n".to_owned(),
            })
        }
    }

    impl StepPorts for MovingPorts {
        fn forge(&self) -> Result<Box<dyn Forge>, PortError> {
            Ok(Box::new(SharedForge(Arc::clone(&self.forge))))
        }

        fn runner(&self, name: &RunnerName) -> Result<Box<dyn Runner>, PortError> {
            Err(PortError::Unavailable(format!("no runner {name}")))
        }
    }

    /// A pull request on a fake forge, at `head` when one is given.
    fn pull_request(head: Option<&str>) -> (Arc<crate::fakes::FakeForge>, PrNumber) {
        let forge = Arc::new(crate::fakes::FakeForge::default());
        let pr = forge
            .open_pr(&crate::fakes::PrRequest {
                slice: crate::ports::SliceName::from("feature/one-task"),
                base: crate::ports::BaseName::from("feature/one"),
                title: "#7 one task".to_owned(),
                body: String::new(),
            })
            .expect("opens");
        forge.set_head(pr, head).expect("sets the head");
        (forge, pr)
    }

    /// Runs one failing `command:lint` step over the ports.
    fn run_lint(ports: MovingPorts) -> CheckRecord {
        let dir = tempfile::tempdir().expect("temp dir");
        let pr = ports.pr;
        let settings = EngineSettings::new(dir.path().to_owned(), dir.path().join(STATE_DIR));
        let steps = vec!["command:lint".parse::<Step>().expect("step")];
        let target = Target::Pr { pr, task: None };
        run_steps(Arc::new(ports), settings, &steps, &target, pr, false)
    }

    #[test]
    fn record_keeps_the_head_from_before_the_steps() {
        let (forge, pr) = pull_request(Some("old-head"));
        let ports = MovingPorts {
            forge: Arc::clone(&forge),
            pr,
            moves_to: Some("new-head"),
        };
        let record = run_lint(ports);
        assert_eq!(
            forge.head(pr).expect("reads"),
            Some("new-head".to_owned()),
            "the head moved during the run"
        );
        assert_eq!(record.head.as_deref(), Some("old-head"));
        assert!(record.at.is_some());
    }

    #[test]
    fn no_head_from_the_forge_keeps_the_verdict() {
        let run = |head: Option<&str>| {
            let (forge, pr) = pull_request(head);
            run_lint(MovingPorts {
                forge,
                pr,
                moves_to: None,
            })
        };
        let with_head = run(Some("abc123"));
        let without = run(None);
        assert_eq!(with_head.head.as_deref(), Some("abc123"));
        assert_eq!(without.head, None);
        assert_eq!(without.verdict, with_head.verdict);
        assert_eq!(without.verdict.code(), 1);
        // Each run kept its log in a temp project of its own, so the paths differ.
        let unlogged = |record: &CheckRecord| -> Vec<(String, String)> {
            let text = |line: &crate::app::check::RecordLine| match line.text.split_once(", log ") {
                Some((reason, _)) => reason.to_owned(),
                None => line.text.clone(),
            };
            record
                .lines
                .iter()
                .map(|line| (line.status.clone(), text(line)))
                .collect()
        };
        assert_eq!(unlogged(&without), unlogged(&with_head));
        // A forge that cannot answer at all (no such pull request) is the same: none.
        let (forge, _) = pull_request(None);
        let elsewhere = PrNumber::from(99);
        let dir = tempfile::tempdir().expect("temp dir");
        let settings = EngineSettings::new(dir.path().to_owned(), dir.path().join(STATE_DIR));
        let steps = vec!["command:lint".parse::<Step>().expect("step")];
        let target = Target::Pr {
            pr: elsewhere,
            task: None,
        };
        let ports = MovingPorts {
            forge,
            pr: elsewhere,
            moves_to: None,
        };
        let record = run_steps(Arc::new(ports), settings, &steps, &target, elsewhere, false);
        assert_eq!(record.head, None);
        assert_eq!(record.verdict, with_head.verdict);
    }

    fn screen(colour: bool) -> Screen {
        Screen {
            colour,
            live: false,
            rows: 24,
            columns: 80,
        }
    }

    fn line(status: &str, source: &str, text: &str) -> crate::app::check::RecordLine {
        crate::app::check::RecordLine {
            status: status.to_owned(),
            source: source.to_owned(),
            location: None,
            text: text.to_owned(),
            also: Vec::new(),
        }
    }

    /// One passing line and one failing line.
    fn mixed_record() -> CheckRecord {
        CheckRecord {
            target: "task:46".to_owned(),
            verdict: crate::app::check::Verdict::MustFix,
            lines: vec![
                line("pass", "test", "the_gate_holds"),
                line("fail", "interface", "Missing: not found in the tree"),
            ],
            head: None,
            at: None,
        }
    }

    #[test]
    fn the_coloured_result_stripped_is_the_plain_result() {
        let record = mixed_record();
        let on = screen(true);
        let off = screen(false);
        let coloured = on.draw(&record_lines(&record, &on));
        let plain = off.draw(&record_lines(&record, &off));
        assert!(coloured.contains('\x1b'));
        assert_eq!(crate::cli::screen::strip_escapes(&coloured), plain);
        assert_eq!(plain, format!("{record}\n"));
        assert!(!plain.contains('\x1b'));
    }

    #[test]
    fn a_pass_is_green_a_failure_red() {
        use crate::cli::screen::code;
        let record = mixed_record();
        let on = screen(true);
        let drawn = on.draw(&record_lines(&record, &on));
        let mut rows = drawn.lines();
        let pass = rows.next().expect("the pass");
        let fail = rows.next().expect("the failure");
        assert!(
            pass.starts_with(&on.paint(Meaning::Done, "pass     ")),
            "{pass}"
        );
        assert!(
            fail.starts_with(&on.paint(Meaning::Failed, "fail     ")),
            "{fail}"
        );
        assert!(
            pass.contains(&on.paint(Meaning::Noun, "the_gate_holds")),
            "{pass}"
        );
        assert!(pass.contains(&format!("\x1b[{}m", code(Meaning::Done))));
        assert!(fail.contains(&format!("\x1b[{}m", code(Meaning::Failed))));
    }

    #[test]
    fn a_control_character_in_the_task_body_is_cleaned_when_painted() {
        let mut record = mixed_record();
        record.lines.push(line("manual", "acceptance", "a\x1b[2Jb"));
        let on = screen(true);
        let drawn = on.draw(&record_lines(&record, &on));
        assert!(drawn.contains("a [2Jb"), "{drawn:?}");
        assert_eq!(
            drawn.matches('\x1b').count(),
            drawn.matches("\x1b[").count()
        );
        let off = screen(false);
        assert!(off.draw(&record_lines(&record, &off)).contains("a\x1b[2Jb"));
    }

    #[test]
    fn a_stored_record_reads_back_with_its_exit_code() {
        let dir = project(MANIFEST);
        let composition = Composition::load_with_home(dir.path(), None).expect("loads");
        let target = Target::Pr {
            pr: PrNumber::from(5),
            task: None,
        };
        let stored = stored_path(&composition, &target);
        let record = CheckRecord {
            target: target.to_string(),
            verdict: crate::app::check::Verdict::MustFix,
            lines: Vec::new(),
            head: None,
            at: None,
        };
        store(&stored, &record).expect("stores");
        assert!(stored.ends_with(".zaf/runs/check-pr-5.json"));
        let cli = <Cli as clap::Parser>::try_parse_from(["zaf", "check", "pr:5", "--status"])
            .expect("parses");
        assert_eq!(show_stored(&cli, "check", &stored), 1);
        let absent = stored.with_file_name("check-pr-6.json");
        assert_eq!(show_stored(&cli, "check", &absent), REFUSED);
    }
}
