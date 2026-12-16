//! Why an epic is held: the hold, from facts alone (0.6.3 design D5 to D9).

use std::time::SystemTime;

use crate::domain::TicketId;
use crate::domain::schedule::ExitCode;

/// Why an epic's planning is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EpicHold {
    /// A question on the epic is open.
    Questioned(TicketId),
    /// `runs` planning runs filed no task, the last of them exiting 0.
    PlannedNothing {
        /// The runs.
        runs: u32,
        /// The last message of the planner's run, when it left one.
        said: Option<String>,
    },
    /// The last `runs` planning runs failed, and none filed a task.
    PlanningFailed { runs: u32 },
    /// Planning of the version waits on `by`'s refusal on the design's vocabulary, held by
    /// `question`.
    VersionHeld { by: TicketId, question: TicketId },
    /// Planning from rulings filed no task `runs` times since the signature.
    ReplanCap { runs: u32 },
    /// A hold a screen read already worded, with its way out: what the chair keeps of one.
    Stated {
        /// The hold in words.
        reason: String,
        /// What to do to clear it.
        way_out: String,
    },
}

/// One planning run of an epic, as the hold reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanningRun {
    /// When it ended; none while it runs.
    pub ended_at: Option<SystemTime>,
    /// Its exit code; none while it runs.
    pub exit: Option<ExitCode>,
    /// It filed a task.
    pub filed: bool,
    /// Its folder holds a `vocabulary-refused` record.
    pub vocabulary_refused: bool,
    /// A ruling launched it.
    pub from_ruling: bool,
}

/// What the hold reads of an epic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicFacts {
    /// The epic.
    pub epic: TicketId,
    /// The open questions raised on it.
    pub open_questions: Vec<TicketId>,
    /// Its planning runs, oldest first.
    pub planning: Vec<PlanningRun>,
    /// A ruling or a plan-again mark is newer than the last planning run.
    pub newer_trigger: bool,
    /// A trusted `plan again` mark is newer than the last planning run.
    pub plan_again: bool,
    /// The planner and the question that hold the epic's version, when one does.
    pub version_held_by: Option<(TicketId, TicketId)>,
}

/// Why the epic is held, or none when it is not.
///
/// An open question holds it first, then a hold on its version ([`EpicHold::VersionHeld`]).
/// Else [`REPLAN_RUNS`] or more ended runs that a ruling
/// launched and that filed no task hold it as [`EpicHold::ReplanCap`].
/// Else, when no planning run filed a task, the last run
/// decides: one that exited 0 holds the epic as [`EpicHold::PlannedNothing`]; [`FAILED_RUNS`] or
/// more in a row that exited non-zero hold it as [`EpicHold::PlanningFailed`]; fewer leave it free,
/// so the run is retried. The other holds are read by their own arms, added with their
/// thresholds.
pub fn epic_hold(facts: &EpicFacts) -> Option<EpicHold> {
    if let Some(question) = facts.open_questions.first() {
        return Some(EpicHold::Questioned(*question));
    }
    if let Some((by, question)) = facts.version_held_by {
        return Some(EpicHold::VersionHeld { by, question });
    }
    let unfiled = facts
        .planning
        .iter()
        .filter(|run| run.from_ruling && !run.filed && run.exit.is_some())
        .count();
    if unfiled >= REPLAN_RUNS {
        return Some(EpicHold::ReplanCap {
            runs: unfiled as u32,
        });
    }
    if facts.planning.iter().any(|run| run.filed) {
        return None;
    }
    let succeeded = ExitCode::from(0);
    if facts.planning.last()?.exit == Some(succeeded) {
        let runs = facts.planning.len() as u32;
        return Some(EpicHold::PlannedNothing { runs, said: None });
    }
    let failed = facts
        .planning
        .iter()
        .rev()
        .take_while(|run| run.exit.is_some_and(|exit| exit != succeeded))
        .count();
    (failed >= FAILED_RUNS).then_some(EpicHold::PlanningFailed {
        runs: failed as u32,
    })
}

/// The failed planning runs in a row that hold an epic: the run and its one retry.
pub const FAILED_RUNS: usize = 2;

/// The planning runs from rulings that filed no task after which no ruling launches another.
pub const REPLAN_RUNS: usize = 3;

impl EpicHold {
    /// The hold in words, for the status line and the chair: D5's "reason shown".
    pub fn reason(&self) -> String {
        match self {
            Self::Questioned(question) => format!("question {question} is open on the epic"),
            Self::PlannedNothing { runs, .. } => format!(
                "planning ran {} since the signature and filed no task",
                times(*runs)
            ),
            Self::PlanningFailed { runs } => format!("planning failed {}", times(*runs)),
            Self::VersionHeld { by, question } => {
                format!("{by}'s planner was refused on the design's vocabulary ({question})")
            }
            Self::ReplanCap { runs } => {
                format!("planning from rulings filed nothing {}", times(*runs))
            }
            Self::Stated { reason, .. } => reason.clone(),
        }
    }

    /// What to do to clear the hold on `epic`: D5's "way out shown". A command names the epic by
    /// its bare number, as a shell takes it (a `#` would start a comment there).
    pub fn way_out(&self, epic: TicketId) -> String {
        let epic = epic.get();
        match self {
            Self::Questioned(question) | Self::VersionHeld { question, .. } => {
                format!("rule {question}")
            }
            Self::PlannedNothing { .. } => {
                format!("rule its question, or zaf plan again {epic}")
            }
            Self::PlanningFailed { .. } => format!("fix the cause, then zaf plan again {epic}"),
            Self::ReplanCap { .. } => format!("zaf plan again {epic}"),
            Self::Stated { way_out, .. } => way_out.clone(),
        }
    }
}

/// How many times, in words: `once`, `twice`, `three times`, then `<n> times`.
fn times(count: u32) -> String {
    match count {
        1 => "once".to_owned(),
        2 => "twice".to_owned(),
        3 => "three times".to_owned(),
        _ => format!("{count} times"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> EpicFacts {
        EpicFacts {
            epic: TicketId::from(1),
            open_questions: Vec::new(),
            planning: Vec::new(),
            newer_trigger: false,
            plan_again: false,
            version_held_by: None,
        }
    }

    fn run(filed: bool) -> PlanningRun {
        PlanningRun {
            ended_at: None,
            exit: Some(ExitCode::from(0)),
            filed,
            vocabulary_refused: false,
            from_ruling: false,
        }
    }

    #[test]
    fn epic_hold_is_the_ticks_own_reading() {
        assert_eq!(epic_hold(&facts()), None);
        let mut f = facts();
        f.open_questions = vec![TicketId::from(7)];
        f.planning = vec![run(false)];
        assert_eq!(epic_hold(&f), Some(EpicHold::Questioned(TicketId::from(7))));
        f.open_questions.clear();
        let held = EpicHold::PlannedNothing {
            runs: 1,
            said: None,
        };
        assert_eq!(epic_hold(&f), Some(held));
        f.planning = vec![run(false), run(true)];
        assert_eq!(epic_hold(&f), None);
    }

    /// Each hold's reason and way out are D5's words, the epic named by its bare number in a
    /// command.
    #[test]
    fn each_hold_says_why_and_its_way_out() {
        let epic = TicketId::from(4);
        let said = |hold: EpicHold| (hold.reason(), hold.way_out(epic));
        assert_eq!(
            said(EpicHold::Questioned(TicketId::from(9))),
            (
                "question #9 is open on the epic".to_owned(),
                "rule #9".to_owned()
            )
        );
        assert_eq!(
            said(EpicHold::PlannedNothing {
                runs: 2,
                said: None,
            }),
            (
                "planning ran twice since the signature and filed no task".to_owned(),
                "rule its question, or zaf plan again 4".to_owned()
            )
        );
        assert_eq!(
            said(EpicHold::PlanningFailed { runs: 2 }),
            (
                "planning failed twice".to_owned(),
                "fix the cause, then zaf plan again 4".to_owned()
            )
        );
        assert_eq!(
            said(EpicHold::VersionHeld {
                by: TicketId::from(5),
                question: TicketId::from(12),
            }),
            (
                "#5's planner was refused on the design's vocabulary (#12)".to_owned(),
                "rule #12".to_owned()
            )
        );
        assert_eq!(
            said(EpicHold::ReplanCap { runs: 3 }),
            (
                "planning from rulings filed nothing three times".to_owned(),
                "zaf plan again 4".to_owned()
            )
        );
    }

    #[test]
    fn times_are_counted_in_words() {
        assert_eq!(times(1), "once");
        assert_eq!(times(3), "three times");
        assert_eq!(times(4), "4 times");
        assert_eq!(
            EpicHold::PlannedNothing {
                runs: 1,
                said: None,
            }
            .reason(),
            "planning ran once since the signature and filed no task"
        );
    }
}
