//! The escalations zaf makes itself (design 0.6.2, D13): the tick decides, the board port writes,
//! and [`Escalator::Zaf`] is who escalated.
//!
//! A re-plan planning did not file (D18, I10): each Bookkeeper's ruling whose re-plan of an epic
//! is not filed, or has no time to compare (the rule fails closed), gets one question on the epic,
//! raised and escalated at once with the re-plan as its recommended answer. The question's text
//! names the ruling, so a later tick finds it among the questions raised on the epic and raises no
//! second one: an open one is escalated again, which writes nothing when it already is (and labels
//! one a write that died left unlabelled), and a ruled one is left alone. The escalated question
//! holds the epic's launches until the Engineer answers, as any open question does. The
//! Engineer's answer as recommended (`Re-plan #<epic> …`) makes the re-plan due once more, with
//! the scope of the ruling the question names ([`with_answered_replans`]).
//!
//! The escalations of every gather ([`on_sight`]): a gate question while the Bookkeeper is on
//! (D9), and a question two empty Bookkeeper runs took (D11); and a getting-nowhere question
//! after a Bookkeeper ruling ([`nowhere`], D10); and first of all, an escalation comment left
//! without its label, labelled ([`heal`], D13).
//!
//! The scheduler's own, after a tick: ticks that keep failing ([`ticks`]), and a run that failed
//! on the model login ([`login`], 0.6.3 D59).

mod heal;
mod login;
mod nowhere;
mod on_sight;
mod ticks;

pub use ticks::{
    FAILED_TICKS_LIMIT, FAILED_TICKS_REASON, FAILED_TICKS_RECOMMENDED, escalate_failed_ticks,
    failed_ticks_marker, failed_ticks_question, is_failed_ticks,
};

pub use heal::heal_unlabelled_escalations;
pub use login::{
    LOGIN_FAILED_REASON, LOGIN_FAILED_RECOMMENDED, escalate_login_failure, is_login_failed,
    login_failed_marker, login_failed_question, login_failed_run,
};
pub use nowhere::{NOWHERE_AGAIN_REASON, NOWHERE_AGAIN_RECOMMENDED, escalate_nowhere_again};
pub use on_sight::{
    BASE_DEADLINE_REASON, BASE_DEADLINE_RECOMMENDED, DID_NOT_RUN_RECOMMENDED, NO_CHECK_REASON,
    NO_CHECK_RECOMMENDED, OnSight, RED_BASE_REASON, RED_BASE_RECOMMENDED, did_not_run_reason,
    escalate_on_sight, gate_escalation, pretty_escalation,
};

use std::path::Path;

use super::tick::{
    PastLaunch, asks_replan_of, failed_challenge, failed_planning, replan_capped, replan_facts,
};
use super::{RUNS_DIR, slug};
use crate::app::schedule::last_message::last_message;
use crate::domain::{
    CauseMarker, Epic, Escalation, EscalationReason, Escalator, Instance, ReplanState,
    RuledQuestion, RulingBy, RulingText, TicketId,
};
use crate::ports::{Board, NewQuestion, PortError};

/// I10, the re-plan question's text: `{ruling}` stands for the ruled question, as `#<q>`.
pub const REPLAN_QUESTION: &str = "Planning ran for the ruling on {ruling} and filed no re-plan.";

/// The re-plan question's recommended answer: `{epic}` the epic as `#<epic>`, `{scope}` the
/// ruling's re-plan scope.
pub const REPLAN_RECOMMENDED: &str = "Re-plan {epic} for: {scope}.";

/// Why a re-plan that is not filed is escalated.
pub const NOT_FILED_REASON: &str =
    "The planning run launched for the ruling ended with no plan record newer than the ruling.";

/// Why a re-plan whose ruling has no time is escalated.
pub const NO_TIME_REASON: &str =
    "The ruling has no time to compare with the epic's planning runs, so the re-plan fails closed.";

/// The re-plan question for the ruling on `ruling` (I10).
pub fn replan_question(ruling: TicketId) -> String {
    REPLAN_QUESTION.replace("{ruling}", &ruling.to_string())
}

/// The ruled question a re-plan question names, when `asked` is one ([`replan_question`]); none
/// for any other text.
pub fn replan_question_of(asked: &str) -> Option<TicketId> {
    let (before, after) = REPLAN_QUESTION.split_once("{ruling}")?;
    let named = asked.trim().strip_prefix(before)?.strip_suffix(after)?;
    if !named.starts_with('#') {
        return None;
    }
    named.parse().ok()
}

/// Whether the Engineer's `text` answers the re-plan question on `epic` as recommended: it opens
/// `Re-plan #<epic>`, as [`REPLAN_RECOMMENDED`] does.
fn answers_replan(text: &str, epic: TicketId) -> bool {
    text.trim_start()
        .strip_prefix(&format!("Re-plan {epic}"))
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// `rulings`, each Engineer's answer to a re-plan question zaf raised (I10) given the re-plan it
/// answers: the epic and the scope of the ruling the question names, so that re-plan is due once
/// more, from the Engineer's ruling (D18), and the planning brief quotes its scope. Only an answer
/// as recommended ([`answers_replan`]) re-plans; any other leaves the epic as it is. An answer to
/// the re-plan question of an answer takes that answer's re-plan in turn. A `replan` line the
/// board gave such an answer is not zaf's and is dropped.
pub fn with_answered_replans(mut rulings: Vec<RuledQuestion>) -> Vec<RuledQuestion> {
    let answers: Vec<usize> = rulings
        .iter()
        .enumerate()
        .filter(|(_, ruled)| {
            ruled.ruling.by == RulingBy::Engineer
                && replan_question_of(ruled.asked.as_str()).is_some()
        })
        .map(|(index, _)| index)
        .collect();
    for &index in &answers {
        rulings[index].ruling.replan = None;
    }
    // Each pass gives the answers whose named ruling has its re-plan by now theirs; a chain of
    // answers takes one pass per link, and a pass that gives none ends it.
    loop {
        let mut gave = false;
        for &index in &answers {
            let ruled = &rulings[index];
            let (Some(named), Some(epic)) =
                (replan_question_of(ruled.asked.as_str()), ruled.raised_on)
            else {
                continue;
            };
            if ruled.ruling.replan.is_some() || !answers_replan(ruled.ruling.text.as_str(), epic) {
                continue;
            }
            let replan = rulings
                .iter()
                .find(|other| other.question == named && asks_replan_of(other, epic))
                .and_then(|other| other.ruling.replan.clone());
            if let Some(replan) = replan {
                rulings[index].ruling.replan = Some(replan);
                gave = true;
            }
        }
        if !gave {
            return rulings;
        }
    }
}

/// A re-plan question this tick raised and escalated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplanEscalated {
    /// The epic it was raised on.
    pub epic: TicketId,
    /// The ruled question whose re-plan was not filed.
    pub ruling: TicketId,
    /// The question raised.
    pub question: TicketId,
}

impl ReplanEscalated {
    /// The tick's line for it.
    pub fn line(&self) -> String {
        format!(
            "escalated {} on {}: no re-plan filed for the ruling on {}",
            self.question, self.epic, self.ruling
        )
    }
}

/// What the tick's re-plan escalations did: the questions raised, and one line for each ruling a
/// board call failed on, which the next tick tries again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplanEscalations {
    /// The questions raised and escalated.
    pub raised: Vec<ReplanEscalated>,
    /// What failed, one line each.
    pub failed: Vec<String>,
}

/// Raises and escalates one question on its epic for each ruling among `rulings` whose re-plan of
/// one of `epics` is not filed or has no time (D18), read with `launched` and `running` as the
/// tick's re-plan launch reads them ([`replan_facts`]). A ruling with a question already raised
/// for it raises none.
pub fn escalate_unfiled_replans(
    board: &dyn Board,
    epics: &[Epic],
    rulings: &[RuledQuestion],
    launched: &[PastLaunch],
    running: &[Instance],
) -> ReplanEscalations {
    let mut done = ReplanEscalations::default();
    for epic in epics {
        let unfiled: Vec<(&RuledQuestion, ReplanState)> = rulings
            .iter()
            .filter(|ruled| asks_replan_of(ruled, epic.id))
            .map(|ruled| (ruled, replan_facts(epic, ruled, launched, running).state()))
            .filter(|(_, state)| matches!(state, ReplanState::NotFiled | ReplanState::NoTime))
            .collect();
        // At the re-plan cap an answer launches nothing: the cap's own question stands instead.
        if unfiled.is_empty() || replan_capped(epic, launched, running).is_some() {
            continue;
        }
        let raised = match board.questions_on(epic.id) {
            Ok(raised) => raised,
            Err(error) => {
                done.failed.push(format!(
                    "the questions on {} could not be read, so no re-plan was escalated: {error}",
                    epic.id
                ));
                continue;
            }
        };
        for (ruled, state) in unfiled {
            let text = replan_question(ruled.question);
            let escalation = replan_escalation(epic.id, ruled, state);
            let existing = raised
                .iter()
                .find(|(ticket, _)| NewQuestion::text_of(ticket) == text);
            let outcome = match existing {
                Some((_, Some(_))) => continue,
                Some((ticket, None)) => board.escalate(ticket.id, &escalation),
                None => raise(board, epic.id, text, &escalation).map(|question| {
                    done.raised.push(ReplanEscalated {
                        epic: epic.id,
                        ruling: ruled.question,
                        question,
                    });
                }),
            };
            if let Err(error) = outcome {
                done.failed.push(format!(
                    "the re-plan of {} for the ruling on {} could not be escalated: {error}",
                    epic.id, ruled.question
                ));
            }
        }
    }
    done
}

/// Opens the question `text` on `epic` and escalates it, handing back its number.
fn raise(
    board: &dyn Board,
    epic: TicketId,
    text: String,
    escalation: &Escalation,
) -> Result<TicketId, PortError> {
    let question = board.open_question(&NewQuestion {
        on: epic,
        text,
        door: false,
    })?;
    board.escalate(question, escalation)?;
    Ok(question)
}

/// zaf's escalation of the re-plan `ruled` asks of `epic`, in `state`: the re-plan recommended,
/// resting on the ruled question.
fn replan_escalation(epic: TicketId, ruled: &RuledQuestion, state: ReplanState) -> Escalation {
    let scope = ruled
        .ruling
        .replan
        .as_ref()
        .map_or("", |replan| replan.scope.as_str());
    let reason = match state {
        ReplanState::NoTime => NO_TIME_REASON,
        _ => NOT_FILED_REASON,
    };
    Escalation {
        by: Escalator::Zaf,
        reason: EscalationReason::from(reason),
        recommended: RulingText::from(
            REPLAN_RECOMMENDED
                .replace("{epic}", &epic.to_string())
                .replace("{scope}", one_line(scope).trim_end_matches('.')),
        ),
        rests_on: vec![ruled.question],
    }
}

/// Why a challenge that failed is escalated (D43).
pub const CHALLENGE_FAILED_REASON: &str =
    "The challenger ran twice on the epic and both runs ended with no report.";

/// The recommended answer to a failed challenge.
pub const CHALLENGE_FAILED_RECOMMENDED: &str =
    "Look at why the challenger ends with no report; a re-plan of the epic launches it again.";

/// The question a failed challenge raises on its epic, ending with its marker (D43):
/// `Challenge failed: <run>.`, `run` being the second run that ended with no report.
pub fn challenge_failed_question(run: &Instance) -> String {
    format!(
        "The challenger ended twice with no report, so the epic waits for a ruling. \
         Challenge failed: {run}."
    )
}

/// A failed-challenge question this tick raised and escalated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChallengeEscalated {
    /// The epic it was raised on.
    pub epic: TicketId,
    /// The second run that ended with no report.
    pub run: Instance,
    /// The question raised.
    pub question: TicketId,
}

impl ChallengeEscalated {
    /// The tick's line for it.
    pub fn line(&self) -> String {
        format!(
            "escalated {} on {}: the challenger ended with no report twice, last {}",
            self.question, self.epic, self.run
        )
    }
}

/// What the tick's failed-challenge escalations did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChallengeEscalations {
    /// The questions raised and escalated.
    pub raised: Vec<ChallengeEscalated>,
    /// What failed, one line each.
    pub failed: Vec<String>,
}

/// Raises and escalates one question on each of `epics` whose challenger ended twice with no
/// report ([`failed_challenge`], D43), read with `launched` and `running`. An epic that has the
/// question already, open or ruled, raises none; an open one left unescalated is escalated.
pub fn escalate_failed_challenges(
    board: &dyn Board,
    epics: &[Epic],
    launched: &[PastLaunch],
    running: &[Instance],
) -> ChallengeEscalations {
    let mut done = ChallengeEscalations::default();
    for epic in epics {
        let Some(second) = failed_challenge(epic, epics, launched, running) else {
            continue;
        };
        let text = challenge_failed_question(&second.instance);
        let raised = match board.questions_on(epic.id) {
            Ok(raised) => raised,
            Err(error) => {
                done.failed.push(format!(
                    "the questions on {} could not be read, so its failed challenge was not \
                     escalated: {error}",
                    epic.id
                ));
                continue;
            }
        };
        let escalation = Escalation {
            by: Escalator::Zaf,
            reason: EscalationReason::from(CHALLENGE_FAILED_REASON),
            recommended: RulingText::from(CHALLENGE_FAILED_RECOMMENDED),
            rests_on: Vec::new(),
        };
        let existing = raised
            .iter()
            .find(|(ticket, _)| NewQuestion::text_of(ticket) == text);
        let outcome = match existing {
            Some((_, Some(_))) => continue,
            Some((ticket, None)) => board.escalate(ticket.id, &escalation),
            None => raise(board, epic.id, text, &escalation).map(|question| {
                done.raised.push(ChallengeEscalated {
                    epic: epic.id,
                    run: second.instance.clone(),
                    question,
                });
            }),
        };
        if let Err(error) = outcome {
            done.failed.push(format!(
                "the failed challenge of {} could not be escalated: {error}",
                epic.id
            ));
        }
    }
    done
}

/// Why planning that failed is escalated (0.6.3 design D9).
pub const PLANNING_FAILED_REASON: &str =
    "Planning failed twice in a row on the epic and filed no task.";

/// The recommended answer to failed planning: a ruling on the epic launches planning once.
pub const PLANNING_FAILED_RECOMMENDED: &str =
    "Fix what the last message names, then rule this question: planning runs once more.";

/// The marker of the question the failure of `run` raises: its last sentence.
fn planning_failed_marker(run: &Instance) -> String {
    format!("Planning failed: {run}.")
}

/// The question failed planning raises on its epic: it carries the last message of `run`, the
/// newest run that failed, and ends with its marker.
pub fn planning_failed_question(run: &Instance, message: Option<&str>) -> String {
    let message = message.map_or_else(
        || "The last run left no message.".to_owned(),
        |message| format!("The last run's last message: \"{message}\"."),
    );
    format!(
        "Planning failed twice and filed no task, so the epic waits for a ruling. {message} {}",
        planning_failed_marker(run)
    )
}

/// A failed-planning question this tick raised and escalated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanningEscalated {
    /// The epic it was raised on.
    pub epic: TicketId,
    /// The newest run that failed.
    pub run: Instance,
    /// The question raised.
    pub question: TicketId,
}

impl PlanningEscalated {
    /// The tick's line for it.
    pub fn line(&self) -> String {
        format!(
            "escalated {} on {}: planning failed twice, last {}",
            self.question, self.epic, self.run
        )
    }
}

/// What the tick's failed-planning escalations did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanningEscalations {
    /// The questions raised and escalated.
    pub raised: Vec<PlanningEscalated>,
    /// What failed, one line each.
    pub failed: Vec<String>,
}

/// Raises and escalates one question on each of `epics` whose planning failed
/// ([`failed_planning`]), read with `launched` and `running`; the run's last message is read from
/// its folder under `state_dir`. A run that has its question already, open or ruled, raises none;
/// an open one left unescalated is escalated.
pub fn escalate_failed_planning(
    board: &dyn Board,
    state_dir: &Path,
    epics: &[Epic],
    launched: &[PastLaunch],
    running: &[Instance],
) -> PlanningEscalations {
    let mut done = PlanningEscalations::default();
    for epic in epics {
        let Some(last) = failed_planning(epic, launched, running) else {
            continue;
        };
        let run = &last.instance;
        let raised = match board.questions_on(epic.id) {
            Ok(raised) => raised,
            Err(error) => {
                done.failed.push(format!(
                    "the questions on {} could not be read, so its failed planning was not \
                     escalated: {error}",
                    epic.id
                ));
                continue;
            }
        };
        let escalation = Escalation {
            by: Escalator::Zaf,
            reason: EscalationReason::from(PLANNING_FAILED_REASON),
            recommended: RulingText::from(PLANNING_FAILED_RECOMMENDED),
            rests_on: Vec::new(),
        };
        let marker = planning_failed_marker(run);
        let existing = raised
            .iter()
            .find(|(ticket, _)| CauseMarker::ends_with(NewQuestion::text_of(ticket), &marker));
        let outcome = match existing {
            Some((_, Some(_))) => continue,
            Some((ticket, None)) => board.escalate(ticket.id, &escalation),
            None => {
                let message = last_message(&state_dir.join(RUNS_DIR).join(slug(run)));
                let text = planning_failed_question(run, message.as_deref());
                raise(board, epic.id, text, &escalation).map(|question| {
                    done.raised.push(PlanningEscalated {
                        epic: epic.id,
                        run: run.clone(),
                        question,
                    });
                })
            }
        };
        if let Err(error) = outcome {
            done.failed.push(format!(
                "the failed planning of {} could not be escalated: {error}",
                epic.id
            ));
        }
    }
    done
}

/// Why the re-plan cap is escalated (0.6.3 design D7).
pub const REPLAN_CAP_REASON: &str =
    "Planning from rulings filed no task three times since the epic was signed.";

/// The recommended answer at the cap: no ruling launches planning, `zaf plan again` does.
pub const REPLAN_CAP_RECOMMENDED: &str =
    "Fix what stops planning from filing, rule this question, then run `zaf plan again`.";

/// The question the re-plan cap raises on its epic: it names `run`, the newest of the `runs`
/// counted, and ends with its marker.
pub fn replan_cap_question(run: &Instance, runs: u32) -> String {
    format!(
        "Planning from rulings filed no task, last as {run}, so no further ruling plans the \
         epic. Replan cap: {runs}."
    )
}

/// A re-plan cap question this tick raised and escalated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplanCapEscalated {
    /// The epic it was raised on.
    pub epic: TicketId,
    /// The runs counted.
    pub runs: u32,
    /// The question raised.
    pub question: TicketId,
}

impl ReplanCapEscalated {
    /// The tick's line for it.
    pub fn line(&self) -> String {
        format!(
            "escalated {} on {}: replan cap, {} runs from rulings filed no task",
            self.question, self.epic, self.runs
        )
    }
}

/// What the tick's re-plan cap escalations did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplanCapEscalations {
    /// The questions raised and escalated.
    pub raised: Vec<ReplanCapEscalated>,
    /// What failed, one line each.
    pub failed: Vec<String>,
}

/// Raises and escalates one question on each of `epics` at the re-plan cap ([`replan_capped`]).
/// A cap that has its question already, open or ruled, raises none; an open one left unescalated
/// is escalated.
pub fn escalate_replan_caps(
    board: &dyn Board,
    epics: &[Epic],
    launched: &[PastLaunch],
    running: &[Instance],
) -> ReplanCapEscalations {
    let mut done = ReplanCapEscalations::default();
    for epic in epics {
        let Some((last, runs)) = replan_capped(epic, launched, running) else {
            continue;
        };
        let raised = match board.questions_on(epic.id) {
            Ok(raised) => raised,
            Err(error) => {
                done.failed.push(format!(
                    "the questions on {} could not be read, so its replan cap was not \
                     escalated: {error}",
                    epic.id
                ));
                continue;
            }
        };
        let escalation = Escalation {
            by: Escalator::Zaf,
            reason: EscalationReason::from(REPLAN_CAP_REASON),
            recommended: RulingText::from(REPLAN_CAP_RECOMMENDED),
            rests_on: Vec::new(),
        };
        let text = replan_cap_question(&last.instance, runs);
        let existing = raised
            .iter()
            .find(|(ticket, _)| NewQuestion::text_of(ticket) == text);
        let outcome = match existing {
            Some((_, Some(_))) => continue,
            Some((ticket, None)) => board.escalate(ticket.id, &escalation),
            None => raise(board, epic.id, text, &escalation).map(|question| {
                done.raised.push(ReplanCapEscalated {
                    epic: epic.id,
                    runs,
                    question,
                });
            }),
        };
        if let Err(error) = outcome {
            done.failed.push(format!(
                "the replan cap of {} could not be escalated: {error}",
                epic.id
            ));
        }
    }
    done
}

/// `text` on one line: an escalation's texts each hold one (I3).
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replan_question_names_the_ruling() {
        assert_eq!(
            replan_question(TicketId::from(1852)),
            "Planning ran for the ruling on #1852 and filed no re-plan."
        );
    }

    #[test]
    fn replan_question_of_reads_the_ruling_it_names() {
        assert_eq!(
            replan_question_of(&replan_question(TicketId::from(1852))),
            Some(TicketId::from(1852))
        );
        assert_eq!(
            replan_question_of("Planning ran for the ruling on 1852 and filed no re-plan."),
            None
        );
        assert_eq!(replan_question_of("Which lock?"), None);
        assert!(
            REPLAN_RECOMMENDED.starts_with("Re-plan {epic}"),
            "answers_replan reads the recommendation's opening"
        );
    }

    #[test]
    fn an_answer_to_an_answers_replan_question_takes_its_replan_and_a_board_replan_is_dropped() {
        use crate::domain::{InstanceName, QuestionText, Replan, RulingBy, RulingRecord};
        let replan = |scope: &str| Replan {
            epic: TicketId::from(2),
            scope: scope.into(),
        };
        let ruled = |question: u64, asked: &str, text: &str, by: RulingBy, replan| RuledQuestion {
            question: TicketId::from(question),
            raised_on: Some(TicketId::from(2)),
            asked: QuestionText::from(asked),
            ruling: RulingRecord {
                text: RulingText::from(text),
                by,
                replan,
            },
            at: None,
        };
        let bookkeeper = RulingBy::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #9"));
        let rulings = with_answered_replans(vec![
            // The second answer comes first: the order the board lists them in does not matter.
            ruled(
                60,
                &replan_question(TicketId::from(50)),
                "Re-plan #2 for: add the lock's task.",
                RulingBy::Engineer,
                Some(replan("a scope the board gave")),
            ),
            ruled(
                41,
                "Which lock?",
                "A file lock.",
                bookkeeper,
                Some(replan("add the lock's task")),
            ),
            ruled(
                50,
                &replan_question(TicketId::from(41)),
                "Re-plan #2 for: add the lock's task.",
                RulingBy::Engineer,
                None,
            ),
            // `Re-plan #23` is not a re-plan of #2.
            ruled(
                70,
                &replan_question(TicketId::from(41)),
                "Re-plan #23 for: something else.",
                RulingBy::Engineer,
                Some(replan("a scope the board gave")),
            ),
        ]);
        let scopes: Vec<Option<&str>> = rulings
            .iter()
            .map(|ruled| {
                ruled
                    .ruling
                    .replan
                    .as_ref()
                    .map(|replan| replan.scope.as_str())
            })
            .collect();
        assert_eq!(
            scopes,
            [
                Some("add the lock's task"),
                Some("add the lock's task"),
                Some("add the lock's task"),
                None,
            ]
        );
    }

    #[test]
    fn replan_recommended_is_one_line_with_one_full_stop() {
        use crate::domain::{InstanceName, QuestionText, Replan, RulingBy, RulingRecord};
        let ruled = RuledQuestion {
            question: TicketId::from(1852),
            raised_on: None,
            asked: QuestionText::from("Which lock?"),
            ruling: RulingRecord {
                text: RulingText::from("A file lock."),
                by: RulingBy::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #9")),
                replan: Some(Replan {
                    epic: TicketId::from(1414),
                    scope: "The gate runs\nwith its own env.".into(),
                }),
            },
            at: None,
        };
        let escalation = replan_escalation(TicketId::from(1414), &ruled, ReplanState::NoTime);
        assert_eq!(
            escalation.recommended.as_str(),
            "Re-plan #1414 for: The gate runs with its own env."
        );
        assert!(!escalation.breaks_a_line());
        assert_eq!(escalation.rests_on, [TicketId::from(1852)]);
    }
}
