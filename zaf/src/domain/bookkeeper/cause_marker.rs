//! The cause a scheduler question names by its marker, its last sentence (design 0.6.2, D9 and
//! D10): one function reads it, so the writer (`app/schedule/ask.rs`), the gather and the answer
//! set's check cannot drift apart.
//!
//! The gather honours a ruled question whose text, trimmed, ends with a marker
//! ([`CauseMarker::ends_with`]); [`CauseMarker::of`] reads the same trimmed text's last sentence.
//! It fails closed (#1897): a last sentence that names a marker's label in any form (its case,
//! its spacing, markup around it, no closing period) is read as that marker, and a gate's label
//! wins over a dead end's, and a dead end's over the rest, so a misread can only keep a question
//! from the Bookkeeper, never hand it one it may not rule.

use crate::domain::QuestionText;

/// The cause a question's marker names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CauseMarker {
    /// `No check: <head>.`: no check registered at a head (a gate, D9).
    NoCheck,
    /// `Base deadline: <head>.`: the integration branch's checks are overdue (a gate, D9).
    BaseDeadline,
    /// `Red base: <branch> at <head>.`: the integration branch is red (a gate, D9).
    RedBase,
    /// `Dead dependency: <ticket>.`: a ticket waits on one that cannot finish (a dead end, D10).
    DeadDependency,
    /// `Dependency cycle: <tickets>.`: tickets wait on each other (a dead end, D10).
    Cycle,
    /// `Challenge deadline: <n>.`: a planned epic had no challenge in time (a dead end, D10).
    ChallengeDeadline,
    /// `Last run: <n>.`: an action got nowhere three times at one head (D10).
    Nowhere,
    /// `Failed wait: <action> at <head>, <n>.`: a wait failed with no `on-fail`.
    FailedWait,
    /// `Check deadline: …`: a check at a head is overdue.
    CheckDeadline,
}

/// Each marker's label as [`words`] gives it, the gates first, then the dead ends, then the rest:
/// the first found in a last sentence is its marker, so a sentence that names two fails closed.
const LABELS: [(&str, CauseMarker); 9] = [
    ("no check:", CauseMarker::NoCheck),
    ("base deadline:", CauseMarker::BaseDeadline),
    ("red base:", CauseMarker::RedBase),
    ("dead dependency:", CauseMarker::DeadDependency),
    ("dependency cycle:", CauseMarker::Cycle),
    ("challenge deadline:", CauseMarker::ChallengeDeadline),
    ("last run:", CauseMarker::Nowhere),
    ("failed wait:", CauseMarker::FailedWait),
    ("check deadline:", CauseMarker::CheckDeadline),
];

impl CauseMarker {
    /// The marker `question` ends with, its text trimmed, as the gather tests it; none for a
    /// question whose last sentence names no marker's label.
    pub fn of(question: &QuestionText) -> Option<CauseMarker> {
        let words = words(last_sentence(question.as_str()));
        LABELS
            .iter()
            .find(|(label, _)| words.contains(&format!(" {label}")))
            .map(|&(_, marker)| marker)
    }

    /// Whether `question`, its text trimmed, ends with `marker`: the gather's test of a ruled
    /// question, and the form [`CauseMarker::of`] reads.
    pub fn ends_with(question: &str, marker: &str) -> bool {
        question.trim().ends_with(marker)
    }

    /// Whether a ruling on a question with this marker lets work go on past a check: a gate
    /// question (D9), which only the Engineer rules.
    pub fn lets_work_past_a_check(self) -> bool {
        matches!(self, Self::NoCheck | Self::BaseDeadline | Self::RedBase)
    }

    /// Whether a plain ruling on a question with this marker frees nothing, so the Bookkeeper may
    /// rule it only with a re-plan (D10).
    pub fn dead_end(self) -> bool {
        matches!(
            self,
            Self::DeadDependency | Self::Cycle | Self::ChallengeDeadline
        )
    }
}

/// The last sentence of `text`, trimmed: what follows the last line break, or the last `.`, `?`
/// or `!` that whitespace follows. A marker holds none of them, whatever head, branch or action
/// it names.
fn last_sentence(text: &str) -> &str {
    let text = text.trim();
    let mut start = 0;
    let mut previous = None;
    for (at, character) in text.char_indices() {
        if character == '\n'
            || (character.is_whitespace() && matches!(previous, Some('.' | '?' | '!')))
        {
            start = at;
        }
        previous = Some(character);
    }
    text[start..].trim()
}

/// `sentence` as its words: lower case, every run of characters that are neither alphanumeric nor
/// a colon one space, no space before a colon, and a space in front, so a label is found only
/// at a word's start.
fn words(sentence: &str) -> String {
    let mut words = String::from(" ");
    for character in sentence.chars() {
        if character == ':' {
            if words.ends_with(' ') && words.len() > 1 {
                words.pop();
            }
            words.push(':');
            words.push(' ');
        } else if character.is_alphanumeric() {
            words.extend(character.to_lowercase());
        } else if !words.ends_with(' ') {
            words.push(' ');
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Option<CauseMarker> {
        CauseMarker::of(&QuestionText::from(text))
    }

    #[test]
    fn cause_marker_unreadable_fails_closed() {
        for (text, marker) in [
            ("Rule it. No check: abc", CauseMarker::NoCheck),
            ("Rule it. no check: abc.", CauseMarker::NoCheck),
            ("Rule it.\n**No check:** `abc`.", CauseMarker::NoCheck),
            ("Rule it. No check : abc.", CauseMarker::NoCheck),
            ("Rule it. No check:.", CauseMarker::NoCheck),
            ("Rule it. BASE DEADLINE: abc.", CauseMarker::BaseDeadline),
            ("Rule it. Red base: feature/0.6.2 at.", CauseMarker::RedBase),
            ("Rule it. Last run: 3. Red base: x", CauseMarker::RedBase),
            (
                "Rule it. Dead dependency: #3 and no check: abc.",
                CauseMarker::NoCheck,
            ),
            (
                "Rule it. Failed wait: ci, dependency cycle: #3.",
                CauseMarker::Cycle,
            ),
            (
                "Rule it. _Challenge deadline_: x",
                CauseMarker::ChallengeDeadline,
            ),
            ("dead  dependency:#9", CauseMarker::DeadDependency),
        ] {
            let read = of(text);
            assert_eq!(read, Some(marker), "{text:?}");
            let read = read.expect("read");
            assert!(read.lets_work_past_a_check() || read.dead_end(), "{text:?}");
        }
    }

    #[test]
    fn a_question_with_no_marker_names_none() {
        for text in [
            "",
            "Should the plan split this ticket?",
            "No check: abc. Should I go on anyway?",
            "It cannot check: the runner is down.",
            "The red base check failed.",
        ] {
            assert_eq!(of(text), None, "{text:?}");
        }
    }

    #[test]
    fn gates_and_dead_ends_are_apart() {
        let gates = [
            CauseMarker::NoCheck,
            CauseMarker::BaseDeadline,
            CauseMarker::RedBase,
        ];
        let dead_ends = [
            CauseMarker::DeadDependency,
            CauseMarker::Cycle,
            CauseMarker::ChallengeDeadline,
        ];
        for (_, marker) in LABELS {
            assert_eq!(marker.lets_work_past_a_check(), gates.contains(&marker));
            assert_eq!(marker.dead_end(), dead_ends.contains(&marker));
        }
    }

    #[test]
    fn the_gathers_test_trims_the_text() {
        assert!(CauseMarker::ends_with(
            " Rule it. No check: abc.\n",
            "No check: abc."
        ));
        assert!(!CauseMarker::ends_with(
            "No check: abc. Thanks.",
            "No check: abc."
        ));
    }
}
