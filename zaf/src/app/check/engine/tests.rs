use std::sync::Mutex;
use std::time::SystemTime;

use super::*;
use crate::app::check::{CheckRecord, Target};
use crate::domain::{Location, Profile, RoleName};
use crate::fakes::{FakeForge, FakeRunner, PrRequest};
use crate::manifest::CommandLine;
use crate::ports::{
    BaseName, Check, CheckName, CheckState, GateRun, GateVerdict, PullRequest, ReviewComment,
    RunOutput, RunRequest, ScanningAlert, SliceName,
};

/// Lends a shared fake forge to a step's thread.
struct SharedForge(Arc<FakeForge>);

impl Forge for SharedForge {
    fn merged_from(
        &self,
        head: &crate::ports::BranchName,
        base: &crate::ports::BranchName,
    ) -> Result<Option<crate::ports::PrRef>, PortError> {
        self.0.merged_from(head, base)
    }

    fn checks(&self, pr: PrNumber) -> Result<Vec<Check>, PortError> {
        self.0.checks(pr)
    }

    fn branch_checks(
        &self,
        branch: &crate::ports::BranchName,
    ) -> Result<crate::ports::BranchChecks, PortError> {
        self.0.branch_checks(branch)
    }

    fn review_comments(&self, pr: PrNumber) -> Result<Vec<ReviewComment>, PortError> {
        self.0.review_comments(pr)
    }

    fn checks_at(&self, pr: PrNumber, head: Option<&str>) -> Result<Vec<Check>, PortError> {
        self.0.checks_at(pr, head)
    }

    fn pull_request(&self, pr: PrNumber) -> Result<PullRequest, PortError> {
        self.0.pull_request(pr)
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

    fn scanning_alerts(&self, pr: PrNumber) -> Result<Vec<ScanningAlert>, PortError> {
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

/// Lends a shared fake runner to a step's thread.
struct SharedRunner(Arc<FakeRunner>);

impl Runner for SharedRunner {
    fn run(&self, request: &RunRequest) -> Result<RunOutput, PortError> {
        self.0.run(request)
    }
}

type ShellScript = Box<dyn Fn(&CommandLine) -> Result<GateRun, PortError> + Send + Sync>;

/// The fakes behind the engine's ports, with a scripted shell.
struct FakePorts {
    forge: Arc<FakeForge>,
    runner: Arc<FakeRunner>,
    shell: ShellScript,
    shell_lines: Mutex<Vec<CommandLine>>,
    base_gate: Option<CheckState>,
}

impl FakePorts {
    fn new(shell: ShellScript) -> Self {
        Self {
            forge: Arc::new(FakeForge::default()),
            runner: Arc::new(FakeRunner::default()),
            shell,
            shell_lines: Mutex::new(Vec::new()),
            base_gate: None,
        }
    }
}

impl Shell for FakePorts {
    fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
        self.shell_lines.lock().expect("lock").push(line.clone());
        (self.shell)(line)
    }
}

impl StepPorts for FakePorts {
    fn base_branch(&self) -> Option<crate::ports::BranchName> {
        Some("feature/one".into())
    }

    fn base_gate(&self) -> Option<CheckState> {
        self.base_gate
    }

    fn forge(&self) -> Result<Box<dyn Forge>, PortError> {
        Ok(Box::new(SharedForge(Arc::clone(&self.forge))))
    }

    fn runner(&self, name: &RunnerName) -> Result<Box<dyn Runner>, PortError> {
        if name.as_ref() != "local" {
            return Err(PortError::Unavailable(format!("no runner {name}")));
        }
        Ok(Box::new(SharedRunner(Arc::clone(&self.runner))))
    }
}

fn passing() -> GateRun {
    GateRun {
        verdict: GateVerdict::Passed,
        output: String::new(),
    }
}

fn sleeping_shell(delay: Duration) -> ShellScript {
    Box::new(move |_| {
        thread::sleep(delay);
        Ok(passing())
    })
}

fn steps(texts: &[&str]) -> Vec<Step> {
    texts
        .iter()
        .map(|text| text.parse().expect("step parses"))
        .collect()
}

fn engine(ports: &Arc<FakePorts>, dir: &tempfile::TempDir, timeout: Duration) -> Engine {
    let settings = EngineSettings {
        root: dir.path().to_owned(),
        state_dir: dir.path().join(".zaf"),
        runs_dir: dir.path().join(".zaf/runs"),
        timeout,
        poll: Duration::from_millis(5),
        ci_grace: Duration::ZERO,
    };
    let shared: Arc<dyn StepPorts> = Arc::clone(ports) as Arc<dyn StepPorts>;
    Engine::new(shared, settings)
}

fn open_pr(forge: &FakeForge) -> PrNumber {
    let request = PrRequest {
        slice: SliceName::from("feature/one-task"),
        base: BaseName::from("feature/one"),
        title: "#7 one task".to_owned(),
        body: String::new(),
    };
    forge.open_pr(&request).expect("opens")
}

fn record_report(runner: &FakeRunner, role: &str, transcript: &str) {
    let output = RunOutput {
        exit_code: 0,
        transcript: transcript.to_owned(),
    };
    runner.record(RoleName::from(role), output);
}

fn temp_dir() -> tempfile::TempDir {
    tempfile::tempdir().expect("temp dir")
}

#[test]
fn independent_steps_run_in_parallel() {
    let ports = Arc::new(FakePorts::new(sleeping_shell(Duration::from_millis(300))));
    let dir = temp_dir();
    let engine = engine(&ports, &dir, Duration::from_secs(10));
    let started = Instant::now();
    let report = engine.run(
        &steps(&["command:first", "command:second", "command:third"]),
        PrNumber::from(1),
        false,
    );
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_millis(800), "took {elapsed:?}");
    assert_eq!(ports.shell_lines.lock().expect("lock").len(), 3);
    assert!(
        report
            .steps
            .iter()
            .all(|result| result.status == StepStatus::Ran)
    );
    assert_eq!(report.verdict(), Verdict::Clean);
    assert_eq!(report.verdict().code(), 0);
}

#[test]
fn a_step_past_the_timeout_fails_the_check_with_exit_two() {
    let ports = Arc::new(FakePorts::new(sleeping_shell(Duration::from_secs(3))));
    let dir = temp_dir();
    let engine = engine(&ports, &dir, Duration::from_millis(100));
    let started = Instant::now();
    let report = engine.run(&steps(&["command:slow"]), PrNumber::from(1), false);
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(report.steps[0].status, StepStatus::TimedOut);
    assert_eq!(report.verdict(), Verdict::StepFailed);
    assert_eq!(report.verdict().code(), 2);
}

#[test]
fn a_runner_report_becomes_must_and_note_findings() {
    let ports = Arc::new(FakePorts::new(sleeping_shell(Duration::ZERO)));
    let pr = open_pr(&ports.forge);
    ports
        .forge
        .set_changed_files(pr, &["README.md", "src/export.rs"])
        .expect("files");
    record_report(
        &ports.runner,
        "critique",
        "Looked at the diff.\nMUST: src/export.rs:12 the empty list is dropped\nNOTE: src/export.rs:30 name the constant\nREVIEWED: src/export.rs\n",
    );
    let dir = temp_dir();
    let report = engine(&ports, &dir, Duration::from_secs(10)).run(
        &steps(&["runner:local:critique"]),
        pr,
        false,
    );
    let source = FindingSource::from("runner:local:critique");
    let severities: Vec<(Severity, &str, Option<Location>)> = report
        .findings
        .iter()
        .map(|checked| {
            let finding = &checked.finding;
            assert_eq!(finding.source, source);
            (
                finding.severity,
                finding.message.as_str(),
                finding.location.clone(),
            )
        })
        .collect();
    let location = |line| {
        Some(Location {
            path: "src/export.rs".to_owned(),
            line: Some(line),
        })
    };
    let expected = [
        (Severity::MustFix, "the empty list is dropped", location(12)),
        (Severity::Advisory, "name the constant", location(30)),
    ];
    assert_eq!(severities, expected);
    assert_eq!(report.verdict(), Verdict::MustFix);
    assert_eq!(report.verdict().code(), 1);

    let requests = ports.runner.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].profile, Profile::Review);
    let brief_path = requests[0].dir.join(step::BRIEF_FILE);
    assert!(
        requests[0]
            .prompt
            .contains(&brief_path.display().to_string())
    );
    let brief = std::fs::read_to_string(&brief_path).expect("brief written");
    assert!(brief.contains(&pr.to_string()));
    assert!(brief.contains("MUST: <path>:<line> <title>"));
    assert!(requests[0].dir.starts_with(dir.path().join(".zaf/runs")));
}

/// One critique step whose runner exits 0 and prints `transcript`.
fn review(transcript: &str) -> CheckReport {
    review_of(transcript, &["README.md", "src/export.rs"])
}

/// The same step over a pull request whose diff lists `files`.
fn review_of(transcript: &str, files: &[&str]) -> CheckReport {
    let ports = Arc::new(FakePorts::new(sleeping_shell(Duration::ZERO)));
    let pr = open_pr(&ports.forge);
    ports.forge.set_changed_files(pr, files).expect("files");
    record_report(&ports.runner, "critique", transcript);
    let dir = temp_dir();
    engine(&ports, &dir, Duration::from_secs(10)).run(&steps(&["runner:local:critique"]), pr, false)
}

#[test]
fn silent_runner_is_a_failed_step() {
    let report = review("");
    let StepStatus::Failed(why) = &report.steps[0].status else {
        panic!("not failed: {:?}", report.steps[0].status);
    };
    assert!(why.contains("REVIEWED"), "{why}");
    assert_eq!(report.verdict(), Verdict::StepFailed);
    assert_eq!(report.verdict().code(), 2);
}

#[test]
fn findings_without_reviewed_are_a_failed_step() {
    let report = review(
        "MUST: src/export.rs:12 the empty list is dropped\nNOTE: src/export.rs:30 name the constant\n",
    );
    let StepStatus::Failed(why) = &report.steps[0].status else {
        panic!("not failed: {:?}", report.steps[0].status);
    };
    assert!(
        !why.contains("the empty list") && !why.contains("name the constant"),
        "the reason stays short: {why}"
    );
    assert_eq!(report.verdict(), Verdict::StepFailed);
}

#[test]
fn reviewed_alone_is_clean() {
    let report = review("REVIEWED: src/export.rs\n");
    assert_eq!(report.steps[0].status, StepStatus::Ran);
    assert!(report.findings.is_empty());
    assert_eq!(report.verdict(), Verdict::Clean);
}

#[test]
fn wrong_reviewed_path_is_a_failed_step() {
    let transcript = "MUST: src/export.rs:12 the empty list is dropped\nREVIEWED: src/made_up.rs\n";
    for files in [
        &["README.md", "src/export.rs"][..],
        &["src/made_up.rs", "src/export.rs"][..],
        &[][..],
    ] {
        let report = review_of(transcript, files);
        let StepStatus::Failed(why) = &report.steps[0].status else {
            panic!("not failed for {files:?}: {:?}", report.steps[0].status);
        };
        assert!(why.contains("src/made_up.rs"), "{why}");
        assert!(report.findings.is_empty());
        assert_eq!(report.verdict(), Verdict::StepFailed);
        assert_eq!(report.verdict().code(), 2);
    }
    let clean = review_of("REVIEWED: src/z.rs\n", &["src/a.rs", "src/z.rs"]);
    assert_eq!(clean.steps[0].status, StepStatus::Ran);
    assert_eq!(clean.verdict(), Verdict::Clean);
}

#[test]
fn check_pr_says_base_fails_when_every_finding_is_outside_the_diff() {
    let files = &["src/export.rs", "src/z.rs"][..];
    let outside = review_of(
        "MUST: src/other.rs:3 broken on the base\nNOTE: docs/x.md:1 stale\nREVIEWED: src/z.rs\n",
        files,
    );
    assert_eq!(outside.steps[0].status, StepStatus::Ran);
    assert_eq!(outside.verdict(), Verdict::BaseFails);
    assert_eq!(outside.verdict().code(), 3);

    let mixed = review_of(
        "MUST: src/other.rs:3 broken on the base\nMUST: src/export.rs:1 ours\nREVIEWED: src/z.rs\n",
        files,
    );
    assert_eq!(mixed.verdict(), Verdict::MustFix);

    let mut unlisted = outside.clone();
    unlisted.changed_files = None;
    assert_eq!(unlisted.verdict(), Verdict::MustFix);
}

#[test]
fn a_note_outside_the_diff_alone_is_clean() {
    let files = &["src/export.rs", "src/z.rs"][..];
    let report = review_of("NOTE: docs/x.md:1 stale\nREVIEWED: src/z.rs\n", files);
    assert_eq!(report.steps[0].status, StepStatus::Ran);
    assert_eq!(report.findings.len(), 1, "{:?}", report.findings);
    assert_eq!(report.verdict(), Verdict::Clean);
    assert_eq!(report.verdict().code(), 0);
}

/// A failed check names no file; a note outside the diff beside it never makes it the base's.
#[test]
fn a_note_outside_the_diff_never_hides_a_failed_check() {
    let mut ports = FakePorts::new(sleeping_shell(Duration::ZERO));
    ports.base_gate = Some(CheckState::Passed);
    let pr = open_pr(&ports.forge);
    ports
        .forge
        .set_checks(pr, vec![check("test", CheckState::Failed)])
        .expect("set");
    ports.forge.set_branch(
        "feature/one",
        "base-head",
        vec![check("test", CheckState::Passed)],
    );
    ports
        .forge
        .set_changed_files(pr, &["src/export.rs"])
        .expect("files");
    record_report(
        &ports.runner,
        "critique",
        "NOTE: docs/x.md:1 stale\nREVIEWED: src/export.rs\n",
    );
    let ports = Arc::new(ports);
    let dir = temp_dir();
    let report = engine(&ports, &dir, Duration::from_secs(10)).run(
        &steps(&["ci", "runner:local:critique"]),
        pr,
        false,
    );
    assert!(
        report
            .findings
            .iter()
            .any(|checked| checked.finding.severity == Severity::MustFix
                && checked.finding.location.is_none()),
        "{:?}",
        report.findings
    );
    assert_eq!(report.verdict(), Verdict::MustFix);
}

fn check(name: &str, state: CheckState) -> Check {
    Check {
        name: CheckName::from(name),
        state,
        finished_at: Some(SystemTime::UNIX_EPOCH),
    }
}

/// The `ci` step over a pull request with `checks`, whose base has `at_base` and whose gate
/// on the base's tree ends as `gate`.
fn ci_over(checks: &[Check], at_base: &[Check], gate: Option<CheckState>) -> Verdict {
    let mut ports = FakePorts::new(sleeping_shell(Duration::ZERO));
    ports.base_gate = gate;
    let pr = open_pr(&ports.forge);
    ports.forge.set_checks(pr, checks.to_vec()).expect("set");
    ports
        .forge
        .set_branch("feature/one", "base-head", at_base.to_vec());
    let ports = Arc::new(ports);
    let dir = temp_dir();
    engine(&ports, &dir, Duration::from_secs(10))
        .run(&steps(&["ci"]), pr, false)
        .verdict()
}

#[test]
fn check_pr_says_base_fails_when_the_base_check_failed_too() {
    use CheckState::{Failed, Passed};
    let ours = [check("build", Failed), check("test", Failed)];
    let verdict = ci_over(&ours, &ours, Some(Passed));
    assert_eq!(verdict, Verdict::BaseFails);
    assert_eq!(verdict.code(), 3);

    // One failure the base does not have, or has no result for, is the slice's.
    let one_green = [check("build", Failed), check("test", Passed)];
    assert_eq!(ci_over(&ours, &one_green, Some(Passed)), Verdict::MustFix);
    assert_eq!(ci_over(&ours, &ours[..1], None), Verdict::MustFix);

    // The base's own gate failing says it alone, of a pull request with a failed check.
    assert_eq!(ci_over(&ours, &[], Some(Failed)), Verdict::BaseFails);
    let green = [check("test", Passed)];
    assert_eq!(ci_over(&green, &[], Some(Failed)), Verdict::Clean);

    // Forgejo ends a check's name with the event that ran it.
    let on_pr = [check("ci / test (pull_request)", Failed)];
    let on_push = [check("ci / test (push)", Failed)];
    assert_eq!(ci_over(&on_pr, &on_push, None), Verdict::BaseFails);
}

#[test]
fn reviewed_with_must_is_must_fix() {
    let report = review_of(
        "MUST: src/export.rs:12 the empty list is dropped\nREVIEWED: src/z.rs\n",
        &["src/export.rs", "src/z.rs"],
    );
    assert_eq!(report.steps[0].status, StepStatus::Ran);
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].finding.severity, Severity::MustFix);
    assert_eq!(report.verdict(), Verdict::MustFix);
    let target = Target::Pr {
        pr: PrNumber::from(1),
        task: None,
    };
    let printed = CheckRecord::from_report(&target, &report, None, UNIX_EPOCH).to_string();
    assert!(
        printed
            .contains("must      runner:local:critique src/export.rs:12 the empty list is dropped"),
        "{printed}"
    );
}

#[test]
fn the_same_finding_from_two_sources_is_reported_once() {
    let ports = Arc::new(FakePorts::new(Box::new(|_| {
        let gate_run = GateRun {
            verdict: GateVerdict::Failed,
            output: "MUST: src/parse.rs:41 Unchecked input reaches the shell.\n".to_owned(),
        };
        Ok(gate_run)
    })));
    let pr = open_pr(&ports.forge);
    ports
        .forge
        .set_changed_files(pr, &["src/parse.rs"])
        .expect("files");
    record_report(
        &ports.runner,
        "critique",
        "MUST: src/parse.rs:40 unchecked input reaches the shell\nREVIEWED: src/parse.rs\n",
    );
    let dir = temp_dir();
    let report = engine(&ports, &dir, Duration::from_secs(10)).run(
        &steps(&["runner:local:critique", "command:lint"]),
        pr,
        false,
    );
    assert_eq!(report.findings.len(), 1);
    let checked = &report.findings[0];
    assert_eq!(
        checked.finding.source,
        FindingSource::from("runner:local:critique")
    );
    assert_eq!(checked.also_found_by, [FindingSource::from("command:lint")]);
}

#[test]
fn a_flagged_step_is_skipped_for_an_unflagged_task_and_run_for_a_flagged_one() {
    let ports = Arc::new(FakePorts::new(sleeping_shell(Duration::ZERO)));
    let pr = open_pr(&ports.forge);
    let configured = steps(&["runner:local:security?flagged"]);
    let dir = temp_dir();
    let engine = engine(&ports, &dir, Duration::from_secs(10));

    let unflagged = engine.run(&configured, pr, false);
    assert_eq!(unflagged.steps[0].status, StepStatus::Skipped);
    assert!(ports.runner.requests().is_empty());
    assert_eq!(unflagged.verdict(), Verdict::Clean);

    ports
        .forge
        .set_changed_files(pr, &["src/net.rs"])
        .expect("files");
    record_report(
        &ports.runner,
        "security",
        "NOTE: src/net.rs:3 pin the version\nREVIEWED: src/net.rs\n",
    );
    let flagged = engine.run(&configured, pr, true);
    assert_eq!(flagged.steps[0].status, StepStatus::Ran);
    assert_eq!(ports.runner.requests().len(), 1);
    assert_eq!(flagged.findings.len(), 1);
    let brief = std::fs::read_to_string(ports.runner.requests()[0].dir.join(step::BRIEF_FILE))
        .expect("brief");
    assert!(brief.starts_with("# Security review brief"));
}

#[test]
fn ci_turns_each_failed_check_into_a_must_fix() {
    let ports = Arc::new(FakePorts::new(sleeping_shell(Duration::ZERO)));
    let pr = open_pr(&ports.forge);
    let checks = vec![
        Check {
            name: CheckName::from("build"),
            state: CheckState::Passed,
            finished_at: Some(SystemTime::UNIX_EPOCH),
        },
        Check {
            name: CheckName::from("test"),
            state: CheckState::Failed,
            finished_at: Some(SystemTime::UNIX_EPOCH),
        },
    ];
    ports.forge.set_checks(pr, checks).expect("set");
    let dir = temp_dir();
    let report = engine(&ports, &dir, Duration::from_secs(10)).run(&steps(&["ci"]), pr, false);
    assert_eq!(report.findings.len(), 1);
    let finding = &report.findings[0].finding;
    assert_eq!(finding.source, FindingSource::from("ci"));
    assert_eq!(finding.severity, Severity::MustFix);
    assert!(finding.message.contains("test"));
    assert_eq!(report.verdict(), Verdict::MustFix);
}

#[test]
fn ci_waits_on_pending_checks_and_gives_up_at_the_deadline() {
    let ports = Arc::new(FakePorts::new(sleeping_shell(Duration::ZERO)));
    let pr = open_pr(&ports.forge);
    let pending = vec![Check {
        name: CheckName::from("build"),
        state: CheckState::Pending,
        finished_at: None,
    }];
    ports.forge.set_checks(pr, pending).expect("set");
    let dir = temp_dir();
    let report = engine(&ports, &dir, Duration::from_millis(100)).run(&steps(&["ci"]), pr, false);
    assert!(matches!(
        report.steps[0].status,
        StepStatus::Failed(_) | StepStatus::TimedOut
    ));
    assert_eq!(report.verdict().code(), 2);
}

#[test]
fn an_unavailable_runner_or_failing_run_is_a_failed_step() {
    let ports = Arc::new(FakePorts::new(sleeping_shell(Duration::ZERO)));
    let pr = open_pr(&ports.forge);
    let failing = RunOutput {
        exit_code: 3,
        transcript: String::new(),
    };
    ports.runner.record(RoleName::from("critique"), failing);
    let dir = temp_dir();
    let report = engine(&ports, &dir, Duration::from_secs(10)).run(
        &steps(&["runner:offline:critique", "runner:local:critique"]),
        pr,
        false,
    );
    assert!(matches!(report.steps[0].status, StepStatus::Failed(_)));
    assert!(matches!(report.steps[1].status, StepStatus::Failed(_)));
    assert_eq!(report.verdict(), Verdict::StepFailed);
}

#[test]
fn a_failing_command_without_report_lines_is_one_must_fix() {
    let ports = Arc::new(FakePorts::new(Box::new(|_| {
        let gate_run = GateRun {
            verdict: GateVerdict::Failed,
            output: "error: something broke\n".to_owned(),
        };
        Ok(gate_run)
    })));
    let dir = temp_dir();
    let report = engine(&ports, &dir, Duration::from_secs(10)).run(
        &steps(&["command:lint"]),
        PrNumber::from(1),
        false,
    );
    assert_eq!(report.findings.len(), 1);
    assert_eq!(report.findings[0].finding.severity, Severity::MustFix);
    assert_eq!(report.verdict(), Verdict::MustFix);
}
