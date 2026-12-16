use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use super::*;
use crate::app::check::step::tests::{ForgePorts, SharedForge, context, forge_with_pr};
use crate::app::check::{Shell, StepPorts};
use crate::fakes::FakeForge;
use crate::manifest::{CommandLine, RunnerName};
use crate::ports::{
    Check, CheckName, Forge, GateRun, PrNumber, PullRequest, ReviewComment, Runner, ScanningAlert,
};

fn source() -> FindingSource {
    FindingSource::from("ci")
}

fn check(name: &str, state: CheckState) -> Check {
    let finished_at = match state {
        CheckState::Pending => None,
        CheckState::Passed | CheckState::Failed => Some(SystemTime::UNIX_EPOCH),
    };
    Check {
        name: CheckName::from(name),
        state,
        finished_at,
    }
}

/// A forge whose `checks` answers come from a script, the last one repeating, and that
/// counts the polls; everything else is the shared fake.
struct ScriptedForge {
    inner: SharedForge,
    script: Mutex<VecDeque<Vec<Check>>>,
    polls: Arc<Mutex<usize>>,
}

impl Forge for ScriptedForge {
    fn merged_from(
        &self,
        _head: &crate::ports::BranchName,
        _base: &crate::ports::BranchName,
    ) -> Result<Option<crate::ports::PrRef>, PortError> {
        Err(crate::ports::cannot_tell_a_merge())
    }

    fn checks(&self, _pr: PrNumber) -> Result<Vec<Check>, PortError> {
        *self.polls.lock().expect("polls") += 1;
        let mut script = self.script.lock().expect("script");
        let answer = if script.len() > 1 {
            script.pop_front().unwrap_or_default()
        } else {
            script.front().cloned().unwrap_or_default()
        };
        Ok(answer)
    }

    fn branch_checks(
        &self,
        branch: &crate::ports::BranchName,
    ) -> Result<crate::ports::BranchChecks, PortError> {
        self.inner.branch_checks(branch)
    }

    fn review_comments(&self, pr: PrNumber) -> Result<Vec<ReviewComment>, PortError> {
        self.inner.review_comments(pr)
    }

    fn checks_at(&self, pr: PrNumber, _head: Option<&str>) -> Result<Vec<Check>, PortError> {
        self.checks(pr)
    }

    fn pull_request(&self, pr: PrNumber) -> Result<PullRequest, PortError> {
        self.inner.pull_request(pr)
    }

    fn head(&self, pr: PrNumber) -> Result<Option<String>, PortError> {
        self.inner.head(pr)
    }

    fn merged(&self, pr: PrNumber) -> Result<bool, PortError> {
        self.inner.merged(pr)
    }

    fn changed_files(&self, pr: PrNumber) -> Result<crate::domain::ChangedFiles, PortError> {
        self.inner.changed_files(pr)
    }

    fn scanning_alerts(&self, pr: PrNumber) -> Result<Vec<ScanningAlert>, PortError> {
        self.inner.scanning_alerts(pr)
    }

    fn handoff(&self, pr: PrNumber) -> Result<Option<String>, PortError> {
        self.inner.handoff(pr)
    }

    fn set_handoff(&self, pr: PrNumber, text: &str) -> Result<(), PortError> {
        self.inner.set_handoff(pr, text)
    }

    fn open_pull_request(
        &self,
        request: &crate::ports::NewPullRequest,
    ) -> Result<crate::ports::Opened, PortError> {
        self.inner.open_pull_request(request)
    }

    fn default_branch(&self) -> Result<crate::ports::BranchName, PortError> {
        self.inner.default_branch()
    }

    fn merge_pull_request(
        &self,
        pr: PrNumber,
        strategy: crate::ports::MergeStrategy,
        head: Option<&crate::ports::CommitId>,
    ) -> Result<crate::ports::MergeOutcome, PortError> {
        self.inner.merge_pull_request(pr, strategy, head)
    }

    fn check_runs(&self, pr: PrNumber) -> Result<Vec<crate::ports::CheckRun>, PortError> {
        self.inner.check_runs(pr)
    }

    fn check_log(
        &self,
        link: &crate::ports::CheckLink,
    ) -> Result<crate::ports::CheckLog, PortError> {
        self.inner.check_log(link)
    }
}

struct ScriptedPorts {
    forge: Arc<FakeForge>,
    script: Vec<Vec<Check>>,
    polls: Arc<Mutex<usize>>,
}

impl Shell for ScriptedPorts {
    fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
        ForgePorts(Arc::clone(&self.forge)).run(line)
    }
}

impl StepPorts for ScriptedPorts {
    fn forge(&self) -> Result<Box<dyn Forge>, PortError> {
        Ok(Box::new(ScriptedForge {
            inner: SharedForge(Arc::clone(&self.forge)),
            script: Mutex::new(self.script.clone().into()),
            polls: Arc::clone(&self.polls),
        }))
    }

    fn runner(&self, name: &RunnerName) -> Result<Box<dyn Runner>, PortError> {
        ForgePorts(Arc::clone(&self.forge)).runner(name)
    }
}

/// A scripted run of the step: the outcome, how many times the forge was asked and how
/// long the step took.
fn scripted(
    script: Vec<Vec<Check>>,
    grace: Duration,
    wait: Duration,
) -> (Result<Vec<Finding>, PortError>, usize, Duration) {
    let (forge, pr) = forge_with_pr();
    let polls = Arc::new(Mutex::new(0));
    let ports = ScriptedPorts {
        forge,
        script,
        polls: Arc::clone(&polls),
    };
    let mut step_context = context(pr, wait);
    step_context.grace = grace;
    let started = Instant::now();
    let outcome = run(&source(), &ports, &step_context);
    let took = started.elapsed();
    let polled = *polls.lock().expect("polls");
    (outcome, polled, took)
}

#[test]
fn an_empty_list_is_pending_until_a_check_registers_and_passes() {
    let script = vec![vec![], vec![], vec![check("gate", CheckState::Passed)]];
    let (outcome, polled, _) = scripted(script, Duration::from_secs(5), Duration::from_secs(5));
    assert_eq!(outcome, Ok(Vec::new()));
    assert_eq!(polled, 3);
}

#[test]
fn an_empty_list_is_clean_only_after_the_grace_window() {
    let grace = Duration::from_millis(60);
    let (outcome, polled, took) = scripted(vec![vec![]], grace, Duration::from_secs(5));
    assert_eq!(outcome, Ok(Vec::new()));
    assert!(took >= grace, "returned after {took:?}, before the grace");
    assert!(polled > 1, "polled {polled} times");
}

#[test]
fn a_check_that_registers_and_fails_is_one_must_fix() {
    let script = vec![vec![], vec![check("gate", CheckState::Failed)]];
    let (outcome, polled, _) = scripted(script, Duration::from_secs(5), Duration::from_secs(5));
    let findings = outcome.expect("the step finishes");
    assert_eq!(polled, 2);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].severity, Severity::MustFix);
    assert_eq!(findings[0].message, "check `gate` failed");
}

#[test]
fn a_listed_check_that_stays_pending_runs_into_the_deadline() {
    let script = vec![vec![check("gate", CheckState::Pending)]];
    let (outcome, _, _) = scripted(script, Duration::ZERO, Duration::from_millis(40));
    assert!(
        matches!(outcome, Err(PortError::Unavailable(_))),
        "{outcome:?}"
    );
}

#[test]
fn without_grace_an_empty_list_is_clean_at_once() {
    let (outcome, polled, _) = scripted(vec![vec![]], Duration::ZERO, Duration::from_secs(5));
    assert_eq!(outcome, Ok(Vec::new()));
    assert_eq!(polled, 1);
}

/// Scripted ports whose record of passed trees is a real one under `state`, and whose only
/// commit, `head-1`, has the tree `tree-1`.
struct RecordPorts {
    inner: ScriptedPorts,
    state: std::path::PathBuf,
}

impl Shell for RecordPorts {
    fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
        self.inner.run(line)
    }
}

impl StepPorts for RecordPorts {
    fn forge(&self) -> Result<Box<dyn Forge>, PortError> {
        self.inner.forge()
    }

    fn runner(&self, name: &RunnerName) -> Result<Box<dyn Runner>, PortError> {
        self.inner.runner(name)
    }

    fn forge_passed(&self, head: &str) -> bool {
        head == "head-1"
            && crate::app::local_ci::passed_tree(
                &self.state,
                crate::app::local_ci::PassKind::Forge,
                &crate::ports::TreeId::from("tree-1"),
            )
    }
}

/// A run of the step against a pending check, the head at `head-1`, and a record under `state`.
fn with_record(state: &std::path::Path) -> (Result<Vec<Finding>, PortError>, usize) {
    let (forge, pr) = forge_with_pr();
    forge.set_head(pr, Some("head-1")).expect("head");
    let polls = Arc::new(Mutex::new(0));
    let ports = RecordPorts {
        inner: ScriptedPorts {
            forge,
            script: vec![vec![check("gate", CheckState::Pending)]],
            polls: Arc::clone(&polls),
        },
        state: state.to_owned(),
    };
    let outcome = run(&source(), &ports, &context(pr, Duration::from_millis(40)));
    let polled = *polls.lock().expect("polls");
    (outcome, polled)
}

#[test]
fn check_pr_ci_step_takes_a_forge_pass_by_tree() {
    use crate::app::local_ci::{GateKey, InputsDigest, PassKind, record_pass};
    let state = tempfile::tempdir().expect("temp dir");
    let forge_pass = GateKey {
        kind: PassKind::Forge,
        tree: crate::ports::TreeId::from("tree-1"),
        inputs: InputsDigest::from("any"),
    };

    // A gate pass of the tree does not stand in for the forge's.
    let gate_pass = GateKey {
        kind: PassKind::Gate,
        ..forge_pass.clone()
    };
    record_pass(state.path(), &gate_pass).expect("record");
    let (outcome, _) = with_record(state.path());
    assert!(
        matches!(outcome, Err(PortError::Unavailable(_))),
        "{outcome:?}"
    );

    // A forge pass of the tree answers clean at once, without asking for the checks.
    record_pass(state.path(), &forge_pass).expect("record");
    let (outcome, polled) = with_record(state.path());
    assert_eq!(outcome, Ok(Vec::new()));
    assert_eq!(polled, 0);
}
