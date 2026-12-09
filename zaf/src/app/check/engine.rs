//! The step engine: every step in its own thread under one timeout, the findings
//! collected, deduplicated and judged.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::step::{self, LOGS_DIR, Step, StepContext};
use super::{CheckedFinding, Shell, Verdict, dedupe};
use crate::app::actions::RunOutcome;
use crate::app::brief::RUNS_DIR;
use crate::domain::{ChangedFiles, Finding, FindingSource, Severity};
use crate::manifest::RunnerName;
use crate::ports::{BranchName, CheckState, Forge, PortError, PrNumber, Runner};

/// How long a step may run before the check gives up on it. The manifest's
/// step list carries no timeout of its own, so one bound covers every step.
pub const STEP_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// How often a `ci` step looks at the forge's checks.
pub const CI_POLL: Duration = Duration::from_secs(30);

/// How long after a `ci` step starts the forge's empty check list still counts as
/// pending: right after a push the forge lists no checks for a while.
pub const CI_GRACE: Duration = Duration::from_secs(120);

/// The ports a step reaches, built inside the step's own thread.
///
/// A custom shape: the composition hands out boxed ports that are not `Send`,
/// so each thread asks for its own instead of sharing one.
pub trait StepPorts: Shell + Send + Sync {
    /// The forge; an absent one is [`PortError::Unavailable`].
    fn forge(&self) -> Result<Box<dyn Forge>, PortError>;

    /// The runner `[runners.<name>]` declares; an undeclared one is [`PortError::Unavailable`].
    fn runner(&self, name: &RunnerName) -> Result<Box<dyn Runner>, PortError>;

    /// Whether the record of passed trees holds a forge pass for the tree of commit `head`
    /// (D78). Ports with no record, or a head whose tree they cannot read, answer false: the
    /// step then waits as it always did.
    fn forge_passed(&self, _head: &str) -> bool {
        false
    }

    /// The branch pull requests build on. Ports that know none answer none, and no failed
    /// check is then found on the base.
    fn base_branch(&self) -> Option<BranchName> {
        None
    }

    /// How zaf's own gate ends on the base's tree (D12); none when it cannot be run.
    fn base_gate(&self) -> Option<CheckState> {
        None
    }

    /// Runs the action `name` through the one action runner, with no arguments. Ports that
    /// reach no actions never run it: the body did not run, and the step fails.
    fn action(&self, name: &str) -> RunOutcome {
        RunOutcome::not_run(name, None, "no action runner".to_owned())
    }
}

/// Where the engine runs and how patient it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineSettings {
    /// The project root.
    pub root: PathBuf,
    /// The project's state folder, whose `logs` keeps each step's log.
    pub state_dir: PathBuf,
    /// Where runs leave their files, `<state>/runs`.
    pub runs_dir: PathBuf,
    /// The bound on every step.
    pub timeout: Duration,
    /// How often `ci` polls.
    pub poll: Duration,
    /// How long after `ci` starts an empty check list still counts as pending.
    pub ci_grace: Duration,
}

impl EngineSettings {
    /// The defaults for the project at `root` keeping its state in `state_dir`: [`STEP_TIMEOUT`],
    /// [`CI_POLL`] and [`CI_GRACE`].
    pub fn new(root: PathBuf, state_dir: PathBuf) -> Self {
        Self {
            root,
            runs_dir: state_dir.join(RUNS_DIR),
            state_dir,
            timeout: STEP_TIMEOUT,
            poll: CI_POLL,
            ci_grace: CI_GRACE,
        }
    }
}

/// How one step ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepStatus {
    /// It ran to its findings.
    Ran,
    /// `?flagged` on a task that is not security-flagged.
    Skipped,
    /// It could not finish, and why.
    Failed(String),
    /// It outlived the timeout.
    TimedOut,
}

/// One step's line in the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepResult {
    /// The step as configured.
    pub step: Step,
    /// How it ended.
    pub status: StepStatus,
}

/// A finished pull request check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckReport {
    /// Every step, in configured order.
    pub steps: Vec<StepResult>,
    /// The findings, deduplicated, in step order.
    pub findings: Vec<CheckedFinding>,
    /// The files the pull request changes; none when the forge would not list them.
    pub changed_files: Option<ChangedFiles>,
    /// Whether every must-fix is a failed check the base has too (D13).
    pub base_has_the_failures: bool,
}

impl CheckReport {
    /// A failed or timed-out step outranks a must-fix: the result is incomplete.
    pub fn verdict(&self) -> Verdict {
        let step_failed = self
            .steps
            .iter()
            .any(|result| matches!(result.status, StepStatus::Failed(_) | StepStatus::TimedOut));
        let must_fix = self
            .findings
            .iter()
            .any(|checked| checked.finding.severity == Severity::MustFix);
        if step_failed {
            Verdict::StepFailed
        } else if self.every_must_fix_is_outside_the_diff() || self.base_has_the_failures {
            Verdict::BaseFails
        } else if must_fix {
            Verdict::MustFix
        } else {
            Verdict::Clean
        }
    }
}

impl CheckReport {
    /// Whether there is a must-fix and every one names a file the pull request does not change
    /// (E4, D13): the failure is the base's. An advisory finding blocks nothing, so it never makes
    /// a clean review the base's; a must-fix that names no file, a failed check, may be the pull
    /// request's own, so it is never the base's by this rule. A diff list that is missing or cut
    /// short proves nothing, so it never says so.
    fn every_must_fix_is_outside_the_diff(&self) -> bool {
        let Some(changed) = self.changed_files.as_ref().filter(|files| !files.cut_short) else {
            return false;
        };
        let mut must = self
            .findings
            .iter()
            .filter(|checked| checked.finding.severity == Severity::MustFix)
            .peekable();
        must.peek().is_some()
            && must.all(|checked| {
                checked.finding.location.as_ref().is_some_and(|location| {
                    !changed
                        .paths
                        .iter()
                        .any(|path| path.to_string() == location.path)
                })
            })
    }
}

/// Runs a pull request's steps.
pub struct Engine {
    ports: Arc<dyn StepPorts>,
    settings: EngineSettings,
}

type StepMessage = (usize, Result<Vec<Finding>, PortError>);

impl Engine {
    /// An engine over the given ports.
    pub fn new(ports: Arc<dyn StepPorts>, settings: EngineSettings) -> Self {
        Self { ports, settings }
    }

    /// Runs every step that applies in parallel and waits for each, at most the timeout.
    ///
    /// A step still running at the deadline is reported [`StepStatus::TimedOut`]
    /// and left to finish on its own; its result is discarded.
    pub fn run(&self, steps: &[Step], pr: PrNumber, flagged: bool) -> CheckReport {
        let started = Instant::now();
        let deadline = started + self.settings.timeout;
        let run_dir = self.settings.runs_dir.join(format!("check-{}", stamp()));
        let mut statuses: Vec<Option<StepStatus>> = vec![None; steps.len()];
        let (sender, receiver) = mpsc::channel::<StepMessage>();
        for (index, step) in steps.iter().enumerate() {
            if step.flagged_only && !flagged {
                statuses[index] = Some(StepStatus::Skipped);
                continue;
            }
            let context = StepContext {
                pr,
                root: self.settings.root.clone(),
                logs: self.settings.state_dir.join(LOGS_DIR),
                dir: run_dir.join(format!("step-{index}")),
                deadline,
                poll: self.settings.poll,
                grace: self.settings.ci_grace,
            };
            let ports = Arc::clone(&self.ports);
            let step = step.clone();
            let sender = sender.clone();
            thread::spawn(move || {
                let outcome = step::run(&step, ports.as_ref(), &context);
                // The engine may have stopped listening after a timeout; nothing to do then.
                let _ = sender.send((index, outcome));
            });
        }
        drop(sender);

        let mut found: Vec<Vec<Finding>> = vec![Vec::new(); steps.len()];
        while statuses.iter().any(Option::is_none) {
            let left = deadline.saturating_duration_since(Instant::now());
            let (index, outcome) = match receiver.recv_timeout(left) {
                Ok(message) => message,
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    for status in statuses.iter_mut().filter(|status| status.is_none()) {
                        *status = Some(StepStatus::Failed(
                            "the step stopped without a result".to_owned(),
                        ));
                    }
                    break;
                }
            };
            statuses[index] = Some(match outcome {
                Ok(findings) => {
                    found[index] = findings;
                    StepStatus::Ran
                }
                Err(error) => StepStatus::Failed(error.to_string()),
            });
        }

        let results = steps
            .iter()
            .zip(statuses)
            .map(|(step, status)| StepResult {
                step: step.clone(),
                status: status.unwrap_or(StepStatus::TimedOut),
            })
            .collect();
        let findings = dedupe(found.into_iter().flatten().collect());
        CheckReport {
            steps: results,
            base_has_the_failures: self.base_has_the_failures(&findings, pr),
            findings,
            changed_files: self
                .ports
                .forge()
                .and_then(|forge| forge.changed_files(pr))
                .ok(),
        }
    }

    /// Asked only when there is a must-fix and each one is `ci`'s, so a clean check or a finding
    /// of the slice's own never costs a gate run on the base.
    fn base_has_the_failures(&self, findings: &[CheckedFinding], pr: PrNumber) -> bool {
        let ci = FindingSource::from("ci");
        let mut must = findings
            .iter()
            .filter(|checked| checked.finding.severity == Severity::MustFix)
            .peekable();
        must.peek().is_some()
            && must.all(|checked| checked.finding.source == ci)
            && self.ports.forge().is_ok_and(|forge| {
                step::ci::failures_are_the_bases(forge.as_ref(), self.ports.as_ref(), pr)
            })
    }
}

impl StepResult {
    /// The step's source.
    pub fn source(&self) -> FindingSource {
        self.step.source()
    }
}

fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos())
}

#[cfg(test)]
mod tests;
