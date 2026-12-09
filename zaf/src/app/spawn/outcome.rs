//! What one tick did: [`TickOutcome`] (docs/zaf-actions.md §5.1).
//!
//! The tick fills it in steps, each a task of its own: the `zaf`-kind actions it ran inline
//! ([`TickOutcome::ran`], [`super::inline`]), the model phases it started
//! ([`TickOutcome::started`], [`TickOutcome::also_started`]), the waits it launched ([`TickOutcome::waits`]), the issues it
//! raised a question on ([`TickOutcome::questions`]) and each question with its cause
//! ([`TickOutcome::asked`], [`crate::app::schedule::ask`]). The post-tick step reads the whole. A
//! tick with nothing in any of them is idle.
//!
//! The outcome is a record of what was done, never a store: nothing reads it back to decide what
//! the next tick does, which is derived again from the forge and the run folders.

use crate::app::actions::ActionName;
use crate::domain::TicketId;

/// The model phase a tick started, and what it holds of the budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    /// The task.
    pub task: TicketId,
    /// The action it started: the first of a run of adjacent model actions.
    pub action: ActionName,
    /// The units the run costs: the task's size.
    pub units: u32,
}

/// A wait the tick launched, which costs nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launched {
    /// The task.
    pub task: TicketId,
    /// The wait's action.
    pub action: ActionName,
}

/// A `zaf`-kind action the tick ran inline with `zaf do`.
///
/// `exit` is the code `zaf do` gave: 0 when it passed, 125 when it never ran (`NOT_RUN`), and any
/// other code is the action's own failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    /// The task it ran for.
    pub task: TicketId,
    /// The action.
    pub action: ActionName,
    /// The exit code of `zaf do <action> <task>`.
    pub exit: u8,
}

impl Ran {
    /// Whether the action passed.
    pub fn passed(&self) -> bool {
        self.exit == 0
    }
}

/// A ready phase the tick passed over, and why: its slot went to a launch (D21). The tick names
/// it in its output and its trace line, and `zaf status` shows the last tick's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassedOver {
    /// The task.
    pub task: TicketId,
    /// The phase it is ready at.
    pub phase: ActionName,
    /// Whether that phase is the first model phase of the ticket's own list, the one whose ticks
    /// passed over make it owed a slot (D21, [`crate::app::schedule::tick::first_model_phase`]).
    pub first_model: bool,
    /// Why it was passed over, in a few words: [`SLOT_TO_A_LAUNCH`].
    pub reason: String,
}

/// Why a ready phase is passed over when a launch took the slot it would have had.
pub const SLOT_TO_A_LAUNCH: &str = "its slot went to a launch";

impl PassedOver {
    /// The line the tick's output and `zaf status` name it by: `passed over implement #7: its
    /// slot went to a launch`.
    pub fn line(&self) -> String {
        format!("passed over {} {}: {}", self.phase, self.task, self.reason)
    }
}

/// A question the tick raised, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// The issue it was raised on: a task, or an epic.
    pub task: TicketId,
    /// The question.
    pub question: TicketId,
    /// Its cause in a few words: `merge got nowhere three times at d962227`.
    pub cause: String,
}

impl Asked {
    /// The line the tick's output names it by: `asked #61 on #7: merge got nowhere three times at
    /// d962227`.
    pub fn line(&self) -> String {
        format!("asked {} on {}: {}", self.question, self.task, self.cause)
    }
}

/// What one tick did, as the ticket states it (a task's id is [`TicketId`] here):
///
/// TickOutcome { started: Option<Started { task, action, units }>, also_started: Vec<Started>, waits: Vec<Launched { task, action }>, ran: Vec<Ran { task, action, exit }>, questions: Vec<TaskId>, asked: Vec<Asked { task, question, cause }> }
///
/// It is idle when all of them are empty. Beside them it names the ready phases it passed over
/// ([`TickOutcome::passed_over`]), which is no act: a tick that only passed one over is idle.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickOutcome {
    /// The first model phase it started, if any.
    pub started: Option<Started>,
    /// The model phases it started after the first, in the order they started: a tick starts one
    /// for each slot that is free and fits the budget. Empty when it started one or none.
    pub also_started: Vec<Started>,
    /// The waits it launched.
    pub waits: Vec<Launched>,
    /// The `zaf`-kind actions it ran inline, in the order they ran.
    pub ran: Vec<Ran>,
    /// The issues a question was raised on, in order.
    pub questions: Vec<TicketId>,
    /// The questions raised, each with its cause, in order: the issue of each is in
    /// [`TickOutcome::questions`].
    pub asked: Vec<Asked>,
    /// The ready phases it passed over because their slot went to a launch, lowest task first.
    pub passed_over: Vec<PassedOver>,
}

impl TickOutcome {
    /// Whether the tick did nothing at all.
    pub fn is_idle(&self) -> bool {
        self.started.is_none()
            && self.waits.is_empty()
            && self.ran.is_empty()
            && self.questions.is_empty()
            && self.asked.is_empty()
    }

    /// Every model phase the tick started, in the order they started: the first, then the others.
    pub fn starts(&self) -> impl Iterator<Item = &Started> {
        self.started.iter().chain(&self.also_started)
    }

    /// The units the tick added to the budget in use: those of the phases it started. A wait and a
    /// `zaf`-kind action add none.
    pub fn units(&self) -> u32 {
        self.starts()
            .fold(0, |units, started| units.saturating_add(started.units))
    }

    /// The outcome as `--json` prints it and the `post-tick` hook reads it. The phases passed over
    /// are not in it: they are in the text and the trace line, and the hook's input keeps its shape.
    /// `started` stays the first model phase started; `also_started` lists the others, and is left
    /// out when there are none.
    pub fn to_json(&self) -> serde_json::Value {
        let started_json = |started: &Started| {
            serde_json::json!({
                "task": started.task.get(),
                "action": started.action.as_str(),
                "units": started.units,
            })
        };
        let mut json = serde_json::json!({
            "idle": self.is_idle(),
            "started": self.started.as_ref().map(started_json),
            "waits": self.waits.iter().map(|wait| serde_json::json!({
                "task": wait.task.get(),
                "action": wait.action.as_str(),
            })).collect::<Vec<_>>(),
            "ran": self.ran.iter().map(|ran| serde_json::json!({
                "task": ran.task.get(),
                "action": ran.action.as_str(),
                "exit": ran.exit,
            })).collect::<Vec<_>>(),
            "questions": self.questions.iter().map(|task| task.get()).collect::<Vec<_>>(),
            "asked": self.asked.iter().map(|asked| serde_json::json!({
                "task": asked.task.get(),
                "question": asked.question.get(),
                "cause": asked.cause,
            })).collect::<Vec<_>>(),
        });
        if !self.also_started.is_empty() {
            json["also_started"] = self.also_started.iter().map(started_json).collect();
        }
        json
    }

    /// The outcome as text, one line each: what ran, what started, what waits and what was asked,
    /// then each question with its cause ([`Asked::line`]), then each phase passed over
    /// ([`PassedOver::line`]). A tick that did nothing and passed nothing over gives no text: the
    /// tick's block says `nothing to do` ([`super::digest`]).
    pub fn render_text(&self) -> String {
        let mut text = String::new();
        for ran in &self.ran {
            text.push_str(&format!(
                "ran {} {}: exit {}\n",
                ran.action, ran.task, ran.exit
            ));
        }
        for started in self.starts() {
            text.push_str(&format!(
                "started {} {}: {} units\n",
                started.action, started.task, started.units
            ));
        }
        for wait in &self.waits {
            text.push_str(&format!("wait {} {}\n", wait.action, wait.task));
        }
        for task in &self.questions {
            text.push_str(&format!("question on {task}\n"));
        }
        for asked in &self.asked {
            text.push_str(&format!("{}\n", asked.line()));
        }
        for passed in &self.passed_over {
            text.push_str(&format!("{}\n", passed.line()));
        }
        text
    }
}
