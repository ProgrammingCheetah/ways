//! A fix brief's `## Why this run` (docs/zaf-actions.md §5.1): what an `on-fail` phase was started
//! for, and what was ruled since a model last worked on the ticket.
//!
//! [`why_this_run`] gathers the ticket as the tick does ([`gather_one`]) and reads, with nothing
//! stored: the current phase when it has failed at the head ([`failed_phase`]), with the exit code
//! of the run that failed it and that code's meaning as the action declares it, the checks that
//! failed, the questions the run raised, and what its run folder kept of its output (for an inline
//! `zaf`-kind run, its `FAIL` line and the last lines of its log: a merge whose base conflicts
//! names the paths there). Then every ruling made since the ticket's last model run started: each
//! ruled question raised on the ticket that a run since then recorded, closed after that start, or
//! closed at a time the board does not give, in full. With no model run before, every ruling is.
//! When the forge marks the pull request not mergeable, the section opens with one line naming
//! the conflict with the base and `zaf do sync-base <task>` ([`Conflict`]); nothing runs it.
//! [`WhyThisRun::render`] writes the section.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::RUNS_DIR;
use crate::app::actions::{ActionKind, SliceRecords, parse, resolve};
use crate::app::forge;
use crate::app::schedule::gather::{Beside, gather_one, integration_branch};
use crate::app::schedule::record::{PHASES_DIR, instance_of, output_of};
use crate::app::schedule::tick::{failed_phase, kind_of};
use crate::app::spawn::phase::Ports;
use crate::domain::schedule::{ActionName, RunRecord, TicketFacts};
use crate::domain::{CheckName, Instance, TicketId};
use crate::ports::NewQuestion;

/// The heading of the section.
pub const WHY_HEADING: &str = "## Why this run";

/// What the section says: the phase that failed, if one did, and the rulings since the last model
/// run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhyThisRun {
    /// Set when the forge says the pull request does not merge into its base.
    pub conflict: Option<Conflict>,
    /// The current phase, failed at the head; none when it has not failed.
    pub failed: Option<FailedRun>,
    /// The rulings made since the ticket's last model run started, oldest question first.
    pub rulings: Vec<Ruling>,
}

/// A pull request the forge marks not mergeable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// The task, whose number `zaf do sync-base` takes.
    pub task: TicketId,
    /// The base branch; none when the manifest's pattern names no one branch.
    pub base: Option<String>,
}

impl Conflict {
    /// The conflict `mergeable` says: only `Some(false)`; true and unknown leave the section as it
    /// was.
    #[must_use]
    pub fn of(mergeable: Option<bool>, task: TicketId, base: Option<String>) -> Option<Self> {
        (mergeable == Some(false)).then_some(Self { task, base })
    }

    fn render(&self, text: &mut String) {
        let base = self
            .base
            .as_deref()
            .map_or_else(|| "its base".to_owned(), |base| format!("`{base}`"));
        let _ = writeln!(
            text,
            "The pull request does not merge into {base}: run `zaf do sync-base {}` first.\n",
            self.task.get()
        );
    }
}

/// How the current phase failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedRun {
    /// The phase.
    pub phase: ActionName,
    /// The pull request's head it failed at; none without one.
    pub head: Option<String>,
    /// The exit code of the run that failed it; none when the checks alone did.
    pub exit: Option<i32>,
    /// What that code means, as the action's metadata declares it; none when it declares none.
    pub meaning: Option<String>,
    /// The checks that failed at the head.
    pub checks: Vec<String>,
    /// The questions the run raised, all ruled by now.
    pub asked: Vec<TicketId>,
    /// What the run folder kept of the run's output; none when it kept none.
    pub output: Option<String>,
    /// The log of each failed check the forge can show, written into the fix's run folder.
    pub logs: Vec<CheckLogFile>,
}

/// One failed check's log, as the brief names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckLogFile {
    /// The check.
    pub check: String,
    /// The file the log was written to, or why it could not be.
    pub file: Result<PathBuf, String>,
}

/// One ruled question, in full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ruling {
    /// The question's issue.
    pub question: TicketId,
    /// What it asked.
    pub text: String,
    /// The ruling.
    pub ruling: String,
}

/// Why `task`'s `on-fail` run was started, read as the tick reads the ticket. A ticket the tick
/// would not place (done, closed, of a type with no list) or one something about which cannot be
/// read is the error, in words. The log of each failed check is written into `run_dir`, the run
/// folder the brief goes to.
pub fn why_this_run(
    ports: &Ports<'_>,
    task: TicketId,
    run_dir: &Path,
) -> Result<WhyThisRun, String> {
    let (facts, beside) = gather_one(ports, task)
        .map_err(|skip| skip.reason().to_owned())?
        .ok_or_else(|| format!("{task} is not an open ticket with a phase list"))?;
    let failed = match failed_phase(&facts) {
        None => None,
        Some(failed) => {
            let exit = failed.failure.exit.map(|exit| exit.get());
            let output = match failed.run {
                Some(run) => output_of(&ports.state_dir.join(PHASES_DIR), task, run, ports.alive)?,
                None => None,
            };
            Some(FailedRun {
                phase: failed.phase.name.clone(),
                head: failed.failure.head.as_ref().map(ToString::to_string),
                exit,
                meaning: exit.and_then(|code| meaning(ports, &failed.phase.name, code)),
                checks: failed
                    .failure
                    .checks
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                asked: failed
                    .run
                    .map(|run| run.questions.iter().copied().collect())
                    .unwrap_or_default(),
                output,
                logs: check_logs(ports, task, &failed.failure.checks, run_dir),
            })
        }
    };
    let rulings = rulings_since(ports, task, &facts, &beside)?;
    let conflict = Conflict::of(
        facts.pull.as_ref().and_then(|pull| pull.mergeable),
        task,
        integration_branch(&ports.manifest.branches, ports.version)
            .map(|branch| branch.as_str().to_owned()),
    );
    Ok(WhyThisRun {
        conflict,
        failed,
        rulings,
    })
}

/// What exit `code` of `action` means, as its metadata declares it; none when the action cannot be
/// found or read, or declares no such code.
fn meaning(ports: &Ports<'_>, action: &ActionName, code: i32) -> Option<String> {
    let code = u8::try_from(code).ok()?;
    let found = resolve(ports.root, ports.home, action.as_str()).ok()??;
    let text = std::fs::read_to_string(&found.path).ok()?;
    let parsed = parse(&found.path, &text).ok()?;
    parsed.metadata.codes.get(&code).cloned()
}

/// The rulings made since the last model run of `facts` started (see the module above).
fn rulings_since(
    ports: &Ports<'_>,
    task: TicketId,
    facts: &TicketFacts,
    beside: &Beside,
) -> Result<Vec<Ruling>, String> {
    // The newest ended model run, except an `on_fail` run that built no brief: a `fix` that only
    // ran `ci-rerun` read no ruling, so it moves nothing.
    let mut since: Option<SystemTime> = None;
    for run in facts
        .runs
        .iter()
        .filter(|run| !run.live() && kind_of(&beside.list, &run.action) == ActionKind::Model)
    {
        if since.is_some_and(|since| run.started_at <= since) {
            continue;
        }
        let on_fail = facts
            .phases
            .iter()
            .any(|phase| phase.on_fail.as_ref() == Some(&run.action));
        if !on_fail || built_brief(ports, task, run)? {
            since = Some(run.started_at);
        }
    }
    let recorded_since: Vec<TicketId> = facts
        .runs
        .iter()
        .filter(|run| since.is_none_or(|since| run.started_at > since))
        .flat_map(|run| run.questions.iter().copied())
        .collect();
    let questions = ports
        .board
        .questions_on(task)
        .map_err(|error| error.to_string())?;
    let mut rulings = Vec::new();
    for (question, ruling) in questions {
        let Some(ruling) = ruling else {
            continue;
        };
        let counts = match since {
            None => true,
            Some(_) if recorded_since.contains(&question.id) => true,
            Some(since) => match ports.board.standing_at(question.id) {
                // A ruling closes the question; a time the board does not give is no reason to
                // leave a ruling out.
                Ok(at) => at.closed_at.is_none_or(|closed| closed > since),
                Err(_) => true,
            },
        };
        if counts {
            rulings.push(Ruling {
                question: question.id,
                text: NewQuestion::text_of(&question).to_owned(),
                ruling,
            });
        }
    }
    Ok(rulings)
}

/// Whether `run` built `task`'s brief: its instance's run folder holds one.
fn built_brief(ports: &Ports<'_>, task: TicketId, run: &RunRecord) -> Result<bool, String> {
    let phases = ports.state_dir.join(PHASES_DIR);
    let Some(instance) = instance_of(&phases, task, run, ports.alive)? else {
        return Ok(false);
    };
    Ok(ports
        .state_dir
        .join(RUNS_DIR)
        .join(Instance::slug_of(&instance))
        .join(format!("brief-{}.md", task.get()))
        .is_file())
}

/// Writes the log of each of `checks`, failed at the pull request's head, into `run_dir` as
/// `ci-log-<task>-<n>.txt`. A check the forge shows no log of (it gives no link, or the link names
/// no job) gets no file.
fn check_logs(
    ports: &Ports<'_>,
    task: TicketId,
    checks: &[CheckName],
    run_dir: &Path,
) -> Vec<CheckLogFile> {
    if checks.is_empty() {
        return Vec::new();
    }
    let unread = |why: String| -> Vec<CheckLogFile> {
        checks
            .iter()
            .map(|check| CheckLogFile {
                check: check.to_string(),
                file: Err(why.clone()),
            })
            .collect()
    };
    let pr = match SliceRecords::in_state_dir(ports.state_dir).pr(task) {
        Ok(Some(pr)) => pr,
        Ok(None) => return Vec::new(),
        Err(error) => return unread(error.to_string()),
    };
    let runs = match ports.forge.check_runs(pr) {
        Ok(runs) => runs,
        Err(error) => return unread(error.to_string()),
    };
    let mut logs = Vec::new();
    for (index, check) in checks.iter().enumerate() {
        let Some(link) = runs
            .iter()
            .find(|run| &run.name == check)
            .and_then(|run| run.link.as_ref())
        else {
            continue;
        };
        let file = match forge::log(ports.forge, check, link) {
            Ok(Some(text)) => {
                let path = run_dir.join(format!("ci-log-{}-{}.txt", task.get(), index + 1));
                std::fs::create_dir_all(run_dir)
                    .and_then(|()| std::fs::write(&path, text))
                    .map(|()| path.clone())
                    .map_err(|error| format!("cannot write {}: {error}", path.display()))
            }
            Ok(None) => continue,
            Err(error) => Err(error.to_string()),
        };
        logs.push(CheckLogFile {
            check: check.to_string(),
            file,
        });
    }
    logs
}

impl WhyThisRun {
    /// The section, its heading first and a blank line after it.
    #[must_use]
    pub fn render(&self) -> String {
        let mut text = format!("{WHY_HEADING}\n\n");
        if let Some(conflict) = &self.conflict {
            conflict.render(&mut text);
        }
        match &self.failed {
            None => text.push_str(
                "No phase has failed at the pull request's head: this run was started by hand, \
                 or for a ruling alone.\n\n",
            ),
            Some(failed) => failed.render(&mut text),
        }
        text.push_str("### Rulings since the last model run\n\n");
        if self.rulings.is_empty() {
            text.push_str("— none\n\n");
        }
        for ruling in &self.rulings {
            let _ = writeln!(
                text,
                "{} {}\nruling: {}\n",
                ruling.question, ruling.text, ruling.ruling
            );
        }
        text
    }

    /// The section when it cannot be read: why, so the programmer still learns a reason was
    /// looked for.
    #[must_use]
    pub fn unread(reason: &str) -> String {
        format!("{WHY_HEADING}\n\nzaf could not read why this run was started: {reason}\n\n")
    }
}

impl FailedRun {
    fn render(&self, text: &mut String) {
        let at = self.head.as_deref().map_or_else(
            || "with no pull request head".to_owned(),
            |head| format!("at {head}"),
        );
        let _ = write!(text, "Phase `{}` failed {at}", self.phase);
        match (self.exit, &self.meaning) {
            (Some(code), Some(meaning)) => {
                let _ = write!(text, ": exit {code}, {meaning}");
            }
            (Some(code), None) => {
                let _ = write!(text, ": exit {code}");
            }
            (None, _) => {}
        }
        text.push_str(".\n");
        if !self.checks.is_empty() {
            let _ = writeln!(text, "Failed checks: {}.", self.checks.join(", "));
        }
        for log in &self.logs {
            match &log.file {
                Ok(path) => {
                    let _ = writeln!(text, "The log of `{}` is in {}.", log.check, path.display());
                }
                Err(why) => {
                    let _ = writeln!(text, "The log of `{}` could not be read: {why}.", log.check);
                }
            }
        }
        if !self.asked.is_empty() {
            let asked: Vec<String> = self.asked.iter().map(ToString::to_string).collect();
            let _ = writeln!(
                text,
                "Its run raised {}, ruled since: the ruling is below.",
                asked.join(", ")
            );
        }
        text.push('\n');
        if let Some(output) = self.output.as_deref().map(str::trim_end)
            && !output.is_empty()
        {
            let _ = writeln!(text, "What its run printed last:\n\n```\n{output}\n```\n");
        }
    }
}

#[cfg(test)]
mod tests;
