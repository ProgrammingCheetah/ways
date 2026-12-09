//! zaf's checks on an answer set (design 0.6.2, D7): what the code holds of what the Bookkeeper
//! may rule. A set that fails any check is refused whole, and nothing of it is filed.
//!
//! The check is pure: the app gathers the facts from the run folder and the board, so it is tested
//! without a board.

use std::collections::HashSet;

use super::answer_set::{AnswerEntry, AnswerSet, Precedent};
use super::cause_marker::CauseMarker;
use crate::domain::{EscalationReason, Replan, RuledQuestion, RulingBy, TicketId};
use crate::newtype::text_newtype;

/// An epic as the check on a re-plan reads it (D7, check 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpicStanding {
    /// The epic.
    pub epic: TicketId,
    /// Whether it is signed.
    pub signed: bool,
    /// Whether it is done.
    pub done: bool,
}

/// What the check reads besides the set, gathered by the app from the run and the board.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AnswerFacts {
    /// The questions of the caller's run's batch.
    pub batch: Vec<TicketId>,
    /// The questions still open.
    pub open: Vec<TicketId>,
    /// The questions escalated, by zaf or by this run in an earlier set.
    pub escalated: Vec<TicketId>,
    /// The questions labelled `door`: the open ones, and each precedent the set names, read by its
    /// own label.
    pub doors: Vec<TicketId>,
    /// Every ruled question, for a precedent's door and quote.
    pub ruled: Vec<RuledQuestion>,
    /// The marker each question ends with, for those that end with one.
    pub markers: Vec<(TicketId, CauseMarker)>,
    /// Each question with the epic its ticket is filed under.
    pub epic_of: Vec<(TicketId, TicketId)>,
    /// Each question with the ticket it was raised on, for D10's getting-nowhere rule.
    pub raised_on: Vec<(TicketId, TicketId)>,
    /// The epics a re-plan may name, with their standing.
    pub epics: Vec<EpicStanding>,
    /// The entries this same run already filed, so filing again skips them.
    pub filed_by_this_run: Vec<AnswerEntry>,
}

text_newtype! {
    /// Why an answer set, or one of its entries, is refused: one line, as `zaf bookkeeper file`
    /// prints it.
    RefusalText
}

/// One refusal of an answer set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerRefusal {
    /// The question of the refused entry; none for a refusal of the set as a whole.
    pub question: Option<TicketId>,
    /// Why.
    pub why: RefusalText,
}

/// Checks `set` against `facts` by D7's checks 2 to 8 (check 1, the caller, is the app's; check
/// 9, a text's shape, is the parse's): every refusal, in the set's order, one per broken rule of
/// each entry, or none.
///
/// An entry equal to one this run already filed is skipped, so filing again after a board failure
/// completes the rest (check 2); a question that appears twice in the set is refused all the same.
/// An escalation of a question already escalated on the board, by zaf or by any run, is checked
/// only as check 2 checks it and then skipped: the question is the Engineer's already, and the
/// filing writes nothing for it (D13, written once). D7 refuses no escalation, so none is refused
/// for that.
/// A fact the check needs and does not have (a question's epic, an epic's standing, a precedent's
/// ruling, a getting-nowhere question's ticket) refuses the entry: the check fails closed.
pub fn check(set: &AnswerSet, facts: &AnswerFacts) -> Result<(), Vec<AnswerRefusal>> {
    let escalated: HashSet<TicketId> = facts
        .escalated
        .iter()
        .copied()
        .chain(set.entries.iter().filter_map(|entry| match entry {
            AnswerEntry::Escalate { question, .. } => Some(*question),
            AnswerEntry::Rule { .. } => None,
        }))
        .collect();
    let mut seen = HashSet::new();
    let mut refusals = Vec::new();
    for entry in &set.entries {
        let question = question_of(entry);
        let mut refuse = |why: String| {
            refusals.push(AnswerRefusal {
                question: Some(question),
                why: RefusalText::from(why),
            })
        };
        if !seen.insert(question) {
            refuse("appears twice in the set".to_owned());
            continue;
        }
        if facts.filed_by_this_run.contains(entry) {
            continue;
        }
        for why in the_runs_to_answer(question, facts) {
            refuse(why);
        }
        let reasons = match entry {
            AnswerEntry::Rule {
                precedent,
                rests_on,
                replan,
                ..
            } => ruling_refusals(question, precedent, rests_on, replan, facts, &escalated),
            AnswerEntry::Escalate { .. } if facts.escalated.contains(&question) => Vec::new(),
            AnswerEntry::Escalate {
                reason, rests_on, ..
            } => escalation_refusals(reason, rests_on, &escalated),
        };
        for why in reasons {
            refuse(why);
        }
    }
    if refusals.is_empty() {
        Ok(())
    } else {
        Err(refusals)
    }
}

/// The question an entry rules or escalates.
fn question_of(entry: &AnswerEntry) -> TicketId {
    match entry {
        AnswerEntry::Rule { question, .. } | AnswerEntry::Escalate { question, .. } => *question,
    }
}

/// Check 2: why `question` is not the run's to answer, if it is not.
fn the_runs_to_answer(question: TicketId, facts: &AnswerFacts) -> Vec<String> {
    let mut why = Vec::new();
    if !facts.batch.contains(&question) {
        why.push("not in this run's batch".to_owned());
    }
    if !facts.open.contains(&question) {
        why.push("not open".to_owned());
    }
    why
}

/// Checks 3 to 8 on a ruling of `question`: why it is not the Bookkeeper's to rule this way.
fn ruling_refusals(
    question: TicketId,
    precedent: &Option<Precedent>,
    rests_on: &[TicketId],
    replan: &Option<Replan>,
    facts: &AnswerFacts,
    escalated: &HashSet<TicketId>,
) -> Vec<String> {
    let mut why = Vec::new();
    if facts.escalated.contains(&question) {
        why.push("escalated: only the Engineer rules it".to_owned());
    }
    let marker = facts
        .markers
        .iter()
        .find(|(marked, _)| *marked == question)
        .map(|&(_, marker)| marker);
    if marker.is_some_and(CauseMarker::lets_work_past_a_check) {
        why.push("a gate question: only the Engineer rules it".to_owned());
    }
    if matches!(marker, Some(CauseMarker::Pretty(_))) {
        why.push("a pretty question: only the Engineer rules it".to_owned());
    }
    if marker == Some(CauseMarker::Nowhere) {
        match facts.raised_on.iter().find(|(asked, _)| *asked == question) {
            None => why.push(
                "a getting-nowhere question whose ticket is not known: escalate it".to_owned(),
            ),
            Some(&(_, on)) => {
                if let Some(last) = nowhere_again(question, on, &facts.ruled) {
                    why.push(format!(
                        "got nowhere again after the Bookkeeper ruled {}: only the Engineer \
                         rules it",
                        last.question
                    ));
                }
            }
        }
    }
    if facts.doors.contains(&question) {
        why.extend(door_refusal(precedent, facts));
    }
    for rested in rests_on.iter().filter(|rested| escalated.contains(rested)) {
        why.push(format!(
            "rests on {rested}, which is escalated: escalate it instead, naming {rested}"
        ));
    }
    match replan {
        Some(replan) => why.extend(replan_refusals(question, replan, facts)),
        None if marker.is_some_and(CauseMarker::dead_end) => {
            why.push("a dead end: rule it only with a re-plan".to_owned());
        }
        None => {}
    }
    why
}

/// The getting-nowhere question that makes `question`, a getting-nowhere question raised on `on`,
/// one the Bookkeeper may not rule (design 0.6.2, D10): the last getting-nowhere question raised
/// on `on` before it among `ruled`, when the Bookkeeper ruled it. None when there is none, or the
/// Engineer ruled it: then `question` is the Bookkeeper's as any other.
pub fn nowhere_again(
    question: TicketId,
    on: TicketId,
    ruled: &[RuledQuestion],
) -> Option<&RuledQuestion> {
    ruled
        .iter()
        .filter(|ruled| ruled.raised_on == Some(on) && ruled.question < question)
        .filter(|ruled| CauseMarker::of(&ruled.asked) == Some(CauseMarker::Nowhere))
        .max_by_key(|ruled| ruled.question)
        .filter(|ruled| matches!(ruled.ruling.by, RulingBy::Bookkeeper(_)))
}

/// Check 5: why a ruling on a door question does not go by a ruled door, if it does not. The
/// precedent must be labelled `door`, ruled and closed.
fn door_refusal(precedent: &Option<Precedent>, facts: &AnswerFacts) -> Option<String> {
    let Some(precedent) = precedent else {
        return Some("a door: its ruling needs a precedent, a ruled door question".to_owned());
    };
    let named = precedent.question;
    let ruled = facts
        .ruled
        .iter()
        .find(|ruled| ruled.question == named)
        .filter(|_| facts.doors.contains(&named) && !facts.open.contains(&named));
    match ruled {
        None => Some(format!(
            "its precedent {named} is not a ruled door question"
        )),
        Some(ruled) if !precedent.quote.is_found_in(ruled.ruling.text.as_str()) => Some(format!(
            "its precedent's quote is not in {named}'s ruling word for word"
        )),
        Some(_) => None,
    }
}

/// Check 7: why a ruling's re-plan is wrong, if it is.
fn replan_refusals(question: TicketId, replan: &Replan, facts: &AnswerFacts) -> Vec<String> {
    let mut why = Vec::new();
    let named = replan.epic;
    match facts.epic_of.iter().find(|(asked, _)| *asked == question) {
        None => {
            why.push("its re-plan cannot be checked: its ticket's epic is not known".to_owned())
        }
        Some(&(_, epic)) if epic != named => why.push(format!(
            "its re-plan names {named}, not {epic}, the epic its ticket is filed under"
        )),
        Some(_) => {}
    }
    match facts.epics.iter().find(|standing| standing.epic == named) {
        None => why.push(format!(
            "its re-plan's epic {named} is not known to be signed"
        )),
        Some(standing) => {
            if !standing.signed {
                why.push(format!("its re-plan's epic {named} is not signed"));
            }
            if standing.done {
                why.push(format!("its re-plan's epic {named} is done"));
            }
        }
    }
    why
}

/// Check 6 on an escalation: why its reason does not name each escalated question it rests on.
fn escalation_refusals(
    reason: &EscalationReason,
    rests_on: &[TicketId],
    escalated: &HashSet<TicketId>,
) -> Vec<String> {
    rests_on
        .iter()
        .filter(|rested| escalated.contains(rested) && !names(reason.as_str(), **rested))
        .map(|rested| {
            format!("rests on {rested}, which is escalated: its reason must name {rested}")
        })
        .collect()
}

/// Whether `text` names `ticket` as `#<n>`, with no digit after it, so `#18` is not `#185`.
fn names(text: &str, ticket: TicketId) -> bool {
    let name = ticket.to_string();
    text.match_indices(name.as_str()).any(|(at, _)| {
        !text[at + name.len()..]
            .chars()
            .next()
            .is_some_and(|after| after.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{QuestionText, Quote, RulingBy, RulingRecord, RulingText, ScopeLine};

    const QUESTION: u64 = 1850;
    const EPIC: u64 = 1414;

    fn id(number: u64) -> TicketId {
        TicketId::from(number)
    }

    /// A plain ruling of `question`, with nothing it rests on and no re-plan.
    fn rule(question: u64) -> AnswerEntry {
        AnswerEntry::Rule {
            question: id(question),
            text: RulingText::from("Go on as filed."),
            per: Vec::new(),
            precedent: None,
            rests_on: Vec::new(),
            replan: None,
        }
    }

    /// An escalation of `question` with `reason`, resting on `rests_on`.
    fn escalate(question: u64, reason: &str, rests_on: &[u64]) -> AnswerEntry {
        AnswerEntry::Escalate {
            question: id(question),
            reason: EscalationReason::from(reason),
            recommended: RulingText::from("Keep D9."),
            rests_on: rests_on.iter().copied().map(id).collect(),
        }
    }

    /// `entry` with `edit` applied to its ruling's fields.
    fn ruling(
        mut entry: AnswerEntry,
        edit: impl FnOnce(&mut Option<Precedent>, &mut Vec<TicketId>, &mut Option<Replan>),
    ) -> AnswerEntry {
        if let AnswerEntry::Rule {
            precedent,
            rests_on,
            replan,
            ..
        } = &mut entry
        {
            edit(precedent, rests_on, replan);
        }
        entry
    }

    fn replan_of(epic: u64) -> Option<Replan> {
        Some(Replan {
            epic: id(epic),
            scope: ScopeLine::from("Add a task for the gate's environment."),
        })
    }

    /// A ruling of `QUESTION` that asks for a re-plan of `epic`.
    fn replanning(epic: u64) -> AnswerEntry {
        ruling(rule(QUESTION), |_, _, replan| *replan = replan_of(epic))
    }

    /// A ruling of `QUESTION` that goes by `quote` from `question`'s ruling.
    fn quoting(question: u64, quote: &str) -> AnswerEntry {
        ruling(rule(QUESTION), |precedent, _, _| {
            *precedent = Some(Precedent {
                question: id(question),
                quote: Quote::from(quote),
            })
        })
    }

    /// The facts of a run whose batch holds the open questions `questions`, each filed under
    /// `EPIC`, which is signed and not done.
    fn facts(questions: &[u64]) -> AnswerFacts {
        AnswerFacts {
            batch: questions.iter().copied().map(id).collect(),
            open: questions.iter().copied().map(id).collect(),
            epic_of: questions.iter().map(|&q| (id(q), id(EPIC))).collect(),
            epics: vec![EpicStanding {
                epic: id(EPIC),
                signed: true,
                done: false,
            }],
            ..AnswerFacts::default()
        }
    }

    fn ruled(question: u64, text: &str) -> RuledQuestion {
        RuledQuestion {
            question: id(question),
            raised_on: None,
            asked: QuestionText::from("Is this a stored format?"),
            ruling: RulingRecord::engineer(text),
            at: None,
        }
    }

    fn passes(entries: Vec<AnswerEntry>, facts: &AnswerFacts) -> bool {
        check(&AnswerSet { entries }, facts).is_ok()
    }

    /// The refusals of the set of `entries`, as `#<question>: <why>` lines.
    fn refusals(entries: Vec<AnswerEntry>, facts: &AnswerFacts) -> Vec<String> {
        match check(&AnswerSet { entries }, facts) {
            Ok(()) => Vec::new(),
            Err(refusals) => refusals
                .iter()
                .map(|refusal| {
                    let question = refusal.question.map(|q| q.to_string()).unwrap_or_default();
                    format!("{question}: {}", refusal.why)
                })
                .collect(),
        }
    }

    #[test]
    fn a_set_inside_the_run_passes() {
        let facts = facts(&[QUESTION, 1851]);
        assert!(passes(
            vec![rule(QUESTION), escalate(1851, "It changes D9.", &[])],
            &facts
        ));
    }

    #[test]
    fn answer_set_refuses_a_question_outside_the_batch() {
        let mut facts = facts(&[QUESTION]);
        facts.open.push(id(1851));
        assert_eq!(
            refusals(vec![rule(QUESTION), rule(1851)], &facts),
            ["#1851: not in this run's batch"]
        );
    }

    #[test]
    fn answer_set_refuses_a_closed_question() {
        let mut facts = facts(&[QUESTION]);
        facts.open.clear();
        assert_eq!(refusals(vec![rule(QUESTION)], &facts), ["#1850: not open"]);
    }

    #[test]
    fn answer_set_refuses_a_question_twice() {
        let mut facts = facts(&[QUESTION]);
        assert_eq!(
            refusals(
                vec![rule(QUESTION), escalate(QUESTION, "Two ways.", &[])],
                &facts
            ),
            ["#1850: appears twice in the set"]
        );
        // The same entry twice, even one this run filed, is refused too.
        facts.filed_by_this_run.push(rule(QUESTION));
        assert_eq!(
            refusals(vec![rule(QUESTION), rule(QUESTION)], &facts),
            ["#1850: appears twice in the set"]
        );
    }

    #[test]
    fn answer_set_skips_what_this_run_already_filed() {
        // #1850 was ruled by this run, so it is closed now; filing the set again completes #1851.
        let mut ruled_by_run = facts(&[QUESTION, 1851]);
        ruled_by_run.open.retain(|&q| q != id(QUESTION));
        ruled_by_run.filed_by_this_run.push(rule(QUESTION));
        assert!(passes(vec![rule(QUESTION), rule(1851)], &ruled_by_run));

        // An escalation this run filed is escalated now, and is skipped the same way.
        let mut escalated_by_run = facts(&[QUESTION]);
        let filed = escalate(QUESTION, "It changes D9.", &[]);
        escalated_by_run.escalated.push(id(QUESTION));
        escalated_by_run.filed_by_this_run.push(filed.clone());
        assert!(passes(vec![filed], &escalated_by_run));

        // Filed another way, it is not skipped.
        let other = ruling(rule(QUESTION), |_, rests_on, _| rests_on.push(id(1851)));
        assert_eq!(refusals(vec![other], &ruled_by_run), ["#1850: not open"]);
    }

    #[test]
    fn answer_set_refuses_an_escalated_question() {
        let mut facts = facts(&[QUESTION]);
        facts.escalated.push(id(QUESTION));
        assert_eq!(
            refusals(vec![rule(QUESTION)], &facts),
            ["#1850: escalated: only the Engineer rules it"]
        );
    }

    #[test]
    fn bookkeeper_may_not_rule_a_pretty_question() {
        let mut facts = facts(&[QUESTION]);
        facts
            .markers
            .push((id(QUESTION), CauseMarker::Pretty(id(7))));
        assert_eq!(
            refusals(vec![rule(QUESTION)], &facts),
            ["#1850: a pretty question: only the Engineer rules it"]
        );
    }

    #[test]
    fn answer_set_refuses_a_gate_question() {
        for marker in [
            CauseMarker::NoCheck,
            CauseMarker::BaseDeadline,
            CauseMarker::RedBase,
        ] {
            let mut facts = facts(&[QUESTION]);
            facts.markers.push((id(QUESTION), marker));
            assert_eq!(
                refusals(vec![rule(QUESTION)], &facts),
                ["#1850: a gate question: only the Engineer rules it"],
                "{marker:?}"
            );
        }
        // A marker that is neither a gate nor a dead end leaves the ruling the Bookkeeper's.
        let mut facts = facts(&[QUESTION]);
        facts.markers.push((id(QUESTION), CauseMarker::FailedWait));
        assert!(passes(vec![rule(QUESTION)], &facts));
    }

    #[test]
    fn answer_set_refuses_a_door_without_a_precedent() {
        let mut facts = facts(&[QUESTION]);
        facts.doors.push(id(QUESTION));
        facts
            .ruled
            .push(ruled(1799, "A stored format is the Engineer's."));
        assert_eq!(
            refusals(vec![rule(QUESTION)], &facts),
            ["#1850: a door: its ruling needs a precedent, a ruled door question"]
        );
        // A precedent whose question is not labelled door, or not ruled, is no precedent.
        assert_eq!(
            refusals(vec![quoting(1799, "A stored format is")], &facts),
            ["#1850: its precedent #1799 is not a ruled door question"]
        );
        facts.doors.push(id(1800));
        assert_eq!(
            refusals(vec![quoting(1800, "A stored format is")], &facts),
            ["#1850: its precedent #1800 is not a ruled door question"]
        );
        facts.doors.push(id(1799));
        assert!(passes(vec![quoting(1799, "A stored format is")], &facts));
        // A door whose ruling comment posted and whose close died is open: no precedent yet.
        facts.open.push(id(1799));
        assert_eq!(
            refusals(vec![quoting(1799, "A stored format is")], &facts),
            ["#1850: its precedent #1799 is not a ruled door question"]
        );
    }

    /// A getting-nowhere question raised on #11, ruled by `by`.
    fn ruled_nowhere(question: u64, by: RulingBy) -> RuledQuestion {
        RuledQuestion {
            question: id(question),
            raised_on: Some(id(11)),
            asked: QuestionText::from("Three runs got nowhere. Last run: abc123."),
            ruling: RulingRecord {
                text: RulingText::from("Go on as filed."),
                by,
                replan: None,
            },
            at: None,
        }
    }

    #[test]
    fn answer_set_refuses_a_question_that_got_nowhere_again() {
        let mut facts = facts(&[QUESTION]);
        facts.markers.push((id(QUESTION), CauseMarker::Nowhere));
        facts.raised_on.push((id(QUESTION), id(11)));
        // The first getting-nowhere question on its ticket is the Bookkeeper's.
        assert!(passes(vec![rule(QUESTION)], &facts));
        // One the Engineer last ruled leaves it the Bookkeeper's.
        facts.ruled.push(ruled_nowhere(1801, RulingBy::Engineer));
        assert!(passes(vec![rule(QUESTION)], &facts));
        // One the Bookkeeper last ruled makes it the Engineer's, though zaf has not escalated it.
        let bookkeeper = RulingBy::Bookkeeper(crate::domain::InstanceName::from(
            "bookkeeper instance 1 on #1801",
        ));
        facts.ruled.push(ruled_nowhere(1802, bookkeeper));
        assert_eq!(
            refusals(vec![rule(QUESTION)], &facts),
            [
                "#1850: got nowhere again after the Bookkeeper ruled #1802: only the Engineer rules it"
            ]
        );
        assert!(passes(vec![escalate(QUESTION, "Again.", &[])], &facts));
        // A question whose ticket the app could not tell fails closed.
        facts.raised_on.clear();
        assert_eq!(
            refusals(vec![rule(QUESTION)], &facts),
            ["#1850: a getting-nowhere question whose ticket is not known: escalate it"]
        );
    }

    #[test]
    fn answer_set_skips_an_escalation_of_a_question_already_escalated() {
        let mut facts = facts(&[QUESTION]);
        facts.escalated.extend([id(QUESTION), id(1849)]);
        // zaf escalated it on sight; the run's escalation is no refusal, though it would be one
        // were the question not escalated (its reason does not name #1849).
        let late = escalate(QUESTION, "Unsure.", &[1849]);
        assert!(passes(vec![late.clone()], &facts));
        // Check 2 still holds.
        facts.open.clear();
        assert_eq!(refusals(vec![late], &facts), ["#1850: not open"]);
    }

    #[test]
    fn answer_set_refuses_a_precedent_whose_quote_is_not_in_its_ruling() {
        let mut facts = facts(&[QUESTION]);
        facts.doors.extend([id(QUESTION), id(1799)]);
        facts
            .ruled
            .push(ruled(1799, "A stored format is the Engineer's."));
        for quote in [
            "A stored format is mine",
            "stored form",
            "a stored format",
            "",
        ] {
            assert_eq!(
                refusals(vec![quoting(1799, quote)], &facts),
                ["#1850: its precedent's quote is not in #1799's ruling word for word"],
                "{quote:?}"
            );
        }
    }

    #[test]
    fn answer_set_refuses_a_ruling_resting_on_an_escalated_question() {
        let resting = ruling(rule(QUESTION), |_, rests_on, _| rests_on.push(id(1849)));
        let why = "#1850: rests on #1849, which is escalated: escalate it instead, naming #1849";
        // Escalated on the board.
        let mut on_board = facts(&[QUESTION]);
        on_board.escalated.push(id(1849));
        assert_eq!(refusals(vec![resting.clone()], &on_board), [why]);
        // Escalated in this same set.
        let in_set = facts(&[QUESTION, 1849]);
        assert_eq!(
            refusals(
                vec![escalate(1849, "It changes D9.", &[]), resting.clone()],
                &in_set
            ),
            [why]
        );
        // Resting on a question that is not escalated is the Bookkeeper's to rule.
        assert!(passes(vec![rule(1849), resting], &in_set));
    }

    #[test]
    fn answer_set_refuses_an_escalation_that_does_not_name_what_it_rests_on() {
        let why = "#1850: rests on #1849, which is escalated: its reason must name #1849";
        let mut on_board = facts(&[QUESTION]);
        on_board.escalated.push(id(1849));
        for reason in ["It rests on an escalated question.", "It rests on #18490."] {
            assert_eq!(
                refusals(vec![escalate(QUESTION, reason, &[1849])], &on_board),
                [why],
                "{reason:?}"
            );
        }
        assert!(passes(
            vec![escalate(QUESTION, "It rests on #1849.", &[1849])],
            &on_board
        ));
        // Escalated in this same set too.
        let in_set = facts(&[QUESTION, 1849]);
        let both = |reason: &str| {
            vec![
                escalate(1849, "It changes D9.", &[]),
                escalate(QUESTION, reason, &[1849]),
            ]
        };
        assert_eq!(refusals(both("It rests on the launcher."), &in_set), [why]);
        assert!(passes(both("As #1849 goes."), &in_set));
    }

    #[test]
    fn answer_set_refuses_a_replan_of_another_epic() {
        let mut facts = facts(&[QUESTION]);
        facts.epics.push(EpicStanding {
            epic: id(1415),
            signed: true,
            done: false,
        });
        assert_eq!(
            refusals(vec![replanning(1415)], &facts),
            ["#1850: its re-plan names #1415, not #1414, the epic its ticket is filed under"]
        );
        assert!(passes(vec![replanning(EPIC)], &facts));
        // A question whose epic the app could not tell fails closed.
        facts.epic_of.clear();
        assert_eq!(
            refusals(vec![replanning(EPIC)], &facts),
            ["#1850: its re-plan cannot be checked: its ticket's epic is not known"]
        );
    }

    #[test]
    fn answer_set_refuses_a_replan_of_a_done_or_unsigned_epic() {
        for (signed, done, why) in [
            (
                false,
                false,
                "#1850: its re-plan's epic #1414 is not signed",
            ),
            (true, true, "#1850: its re-plan's epic #1414 is done"),
        ] {
            let mut facts = facts(&[QUESTION]);
            facts.epics = vec![EpicStanding {
                epic: id(EPIC),
                signed,
                done,
            }];
            assert_eq!(refusals(vec![replanning(EPIC)], &facts), [why]);
        }
        let mut facts = facts(&[QUESTION]);
        facts.epics.clear();
        assert_eq!(
            refusals(vec![replanning(EPIC)], &facts),
            ["#1850: its re-plan's epic #1414 is not known to be signed"]
        );
    }

    #[test]
    fn answer_set_refuses_a_dead_end_ruled_without_a_replan() {
        for marker in [
            CauseMarker::DeadDependency,
            CauseMarker::Cycle,
            CauseMarker::ChallengeDeadline,
            CauseMarker::ChallengeFailed,
        ] {
            let mut facts = facts(&[QUESTION]);
            facts.markers.push((id(QUESTION), marker));
            assert_eq!(
                refusals(vec![rule(QUESTION)], &facts),
                ["#1850: a dead end: rule it only with a re-plan"],
                "{marker:?}"
            );
            assert!(passes(vec![replanning(EPIC)], &facts), "{marker:?}");
            // Escalating it is always the Bookkeeper's to do.
            assert!(passes(vec![escalate(QUESTION, "Stuck.", &[])], &facts));
        }
    }
}
