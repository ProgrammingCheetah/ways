//! When nothing can move: the one rule behind the `stuck: nothing can move` line (0.6.3 design D5),
//! and each cause with its way out (0.6.5 design D15).
//!
//! Pure: the caller hands in what it read and prints the answer.

use crate::app::spawn::papers::PapersPlaced;
use crate::domain::TicketId;
use crate::domain::spawn::hold::EpicHold;

#[cfg(test)]
mod tests;

/// The line the screen prints; the JSON's `stuck` field stands for it.
pub const LINE: &str = "stuck: nothing can move";

/// Whether nothing can move: nothing runs, nothing is ready, nothing waits on CI or a clock
/// (a check, a merge or the base, each of which ends by itself), and the version is not built.
pub fn nothing_can_move(
    running: usize,
    ready: usize,
    waiting_on_outside: usize,
    version_built: bool,
) -> bool {
    running == 0 && ready == 0 && waiting_on_outside == 0 && !version_built
}

/// What [`why_stuck`] reads: the state its caller already has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StuckFacts {
    /// The phases and instances that run now.
    pub running: usize,
    /// The tasks ready to start.
    pub ready: usize,
    /// What waits on CI or a clock, each of which ends by itself.
    pub waiting_on_outside: usize,
    /// The open epics of the version; with none there is nothing to build.
    pub open_epics: usize,
    /// Whether the version is built.
    pub version_built: bool,
    /// The tickets with an open question.
    pub open_questions: Vec<TicketId>,
    /// The held epics, each with why.
    pub held_epics: Vec<(TicketId, EpicHold)>,
    /// The tasks that wait on an open question or a held epic.
    pub waiting_tasks: Vec<TicketId>,
    /// Whether a run failed on the login.
    pub login_failed: bool,
    /// Whether the budget stops new starts.
    pub budget_stopped: bool,
    /// What the integration branch holds of the signed papers; none when it was not read.
    pub papers: Option<PapersPlaced>,
    /// Whether a scheduler runs.
    pub scheduler_runs: bool,
}

/// One reason nothing can move.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct StuckCause {
    /// What is in the way.
    pub what: String,
    /// The way out.
    pub way_out: String,
}

/// Why a build that should move cannot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stuck {
    /// Each cause.
    pub causes: Vec<StuckCause>,
}

/// Why nothing can move; none when something can, or there is nothing to build.
#[must_use]
pub fn why_stuck(facts: &StuckFacts) -> Option<Stuck> {
    let nothing_to_build = facts.version_built || facts.open_epics == 0;
    if nothing_to_build
        || !nothing_can_move(
            facts.running,
            facts.ready,
            facts.waiting_on_outside,
            facts.version_built,
        )
    {
        return None;
    }
    let mut causes = Vec::new();
    for ticket in &facts.open_questions {
        causes.push(StuckCause {
            what: format!("a question on {ticket} is open"),
            way_out: format!(
                "the Engineer answers it: `zaf bookkeeper escalations` lists it, {ticket}"
            ),
        });
    }
    for (epic, hold) in &facts.held_epics {
        causes.push(StuckCause {
            what: format!("epic {epic} is held: {}", hold_reason(hold)),
            way_out: hold_way_out(*epic, hold),
        });
    }
    if !facts.waiting_tasks.is_empty() {
        let names: Vec<String> = facts
            .waiting_tasks
            .iter()
            .map(ToString::to_string)
            .collect();
        causes.push(StuckCause {
            what: format!(
                "{} wait on an open question or a held epic",
                names.join(", ")
            ),
            way_out: "answer the open question or free the held epic they wait on".to_string(),
        });
    }
    if facts.login_failed {
        causes.push(StuckCause {
            what: "a run failed on the login".to_string(),
            way_out: "run `zaf login save` in a terminal, then start the build again".to_string(),
        });
    }
    if facts.budget_stopped {
        causes.push(StuckCause {
            what: "the budget stops new starts".to_string(),
            way_out: "raise the budget in the manifest, or wait for its window to reset"
                .to_string(),
        });
    }
    if let Some(PapersPlaced::No { missing, differ }) = &facts.papers {
        let named: Vec<&str> = missing.iter().chain(differ).map(String::as_str).collect();
        causes.push(StuckCause {
            what: format!(
                "the signed papers are not on the integration branch: {}",
                named.join(", ")
            ),
            way_out: "put the signed papers on the branch as signed, then start the build again"
                .to_string(),
        });
    }
    if !facts.scheduler_runs {
        causes.push(StuckCause {
            what: "no scheduler runs".to_string(),
            way_out: "start it with `zaf spawn`".to_string(),
        });
    }
    if causes.is_empty() {
        None
    } else {
        Some(Stuck { causes })
    }
}

fn hold_reason(hold: &EpicHold) -> String {
    match hold {
        EpicHold::Questioned(q) => format!("question {q} on it is open"),
        EpicHold::PlannedNothing { runs, said } => {
            let tail = said
                .as_deref()
                .map(|m| format!(", the planner said: {m}"))
                .unwrap_or_default();
            format!("{runs} planning runs filed no task{tail}")
        }
        EpicHold::PlanningFailed { runs } => format!("the last {runs} planning runs failed"),
        EpicHold::Stated { reason, .. } => reason.clone(),
        EpicHold::VersionHeld { by, question } => {
            format!("planning waits on {by}'s refusal, held by question {question}")
        }
        EpicHold::ReplanCap { runs } => format!("planning from rulings filed no task {runs} times"),
    }
}

fn hold_way_out(epic: TicketId, hold: &EpicHold) -> String {
    match hold {
        EpicHold::Questioned(q) => format!("answer question {q}"),
        EpicHold::PlannedNothing { .. } | EpicHold::ReplanCap { .. } => {
            format!("have it planned once more: `zaf plan again {epic} <note>`")
        }
        EpicHold::PlanningFailed { .. } => {
            format!("fix what failed the planner, then `zaf plan again {epic} <note>`")
        }
        EpicHold::VersionHeld { question, .. } => format!("answer question {question}"),
        EpicHold::Stated { way_out, .. } => way_out.clone(),
    }
}
