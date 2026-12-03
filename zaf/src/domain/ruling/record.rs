//! A ruling and an escalation as the board records them (design 0.6.2, M1, D12 and D13): who
//! ruled or escalated, the text, and the re-plan a ruling may ask for.
//!
//! The marks these shapes are written as (I2, I3) are one-way doors outside zaf. A mark is read
//! only from a trusted login; from any other, a ruling reads as the Engineer's and an
//! escalation's comment reads as none, so the question still counts as escalated by its label.
//!
//! The signatures of `ruling`, `ruling-texts`, `escalation` and `ruled-question` (#1850).

use std::time::SystemTime;

use super::super::{InstanceName, TicketId};
use crate::newtype::text_newtype;

text_newtype! {
    /// A ruling's text, as it was typed or filed: the answer, with its `Per:`, `Precedent:` and
    /// `Re-plan scope:` lines, never a machine line (D12).
    RulingText
}

text_newtype! {
    /// A question's text, as it was asked.
    QuestionText
}

text_newtype! {
    /// Why a question was escalated to the Engineer (D13's `Why:`).
    EscalationReason
}

text_newtype! {
    /// What a re-plan is for: the scope a ruling gives the planner (D18's `Re-plan scope:`).
    ScopeLine
}

text_newtype! {
    /// What a ruling went by: a page, a ruling or a note it rests on (D20's "what it went by").
    RulingSource
}

/// Who ruled a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RulingBy {
    /// The Engineer: every ruling with no `by` mark, and every one read from a login not trusted.
    Engineer,
    /// The Bookkeeper instance that filed it.
    Bookkeeper(InstanceName),
}

/// A ruling's ask for a re-plan of an epic (D18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replan {
    /// The epic to re-plan.
    pub epic: TicketId,
    /// What the re-plan is for.
    pub scope: ScopeLine,
}

/// A ruling as it is recorded on a question: its text, who ruled and any re-plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulingRecord {
    /// The ruling's text.
    pub text: RulingText,
    /// Who ruled.
    pub by: RulingBy,
    /// The re-plan the ruling asks for, if any; only a Bookkeeper's ruling carries one.
    pub replan: Option<Replan>,
}

impl RulingRecord {
    /// The Engineer's ruling with `text` and no re-plan, as every ruling was before the
    /// Bookkeeper.
    pub fn engineer(text: impl Into<RulingText>) -> Self {
        Self {
            text: text.into(),
            by: RulingBy::Engineer,
            replan: None,
        }
    }
}

/// A ruled question as [`crate::ports::Board::rulings`] lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuledQuestion {
    /// The question's ticket.
    pub question: TicketId,
    /// The ticket the question was raised on, when its body names one.
    pub raised_on: Option<TicketId>,
    /// The question as it was asked.
    pub asked: QuestionText,
    /// Its ruling.
    pub ruling: RulingRecord,
    /// When the board last changed the ruling, by the board's clock: the ruling comment's
    /// `updated_at` on the forge boards, the newest ruling change file's time on disk; none when
    /// the board cannot tell. An edited ruling so reads as changed since its first time.
    pub at: Option<SystemTime>,
}

/// Who escalated a question to the Engineer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Escalator {
    /// The Bookkeeper instance that escalated it.
    Bookkeeper(InstanceName),
    /// zaf itself, on sight or after a run that left it (D9, D10, D11, D18).
    Zaf,
}

/// An escalation as it is written on a question (D13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Escalation {
    /// Who escalated it.
    pub by: Escalator,
    /// Why.
    pub reason: EscalationReason,
    /// The answer recommended to the Engineer.
    pub recommended: RulingText,
    /// The questions it rests on.
    pub rests_on: Vec<TicketId>,
}

/// The reason an escalation reads as when its question carries the label `escalated` but no
/// readable comment from a trusted login says why (D13): zaf fails closed.
pub const NOT_RECORDED: &str = "not recorded";

impl Escalation {
    /// The escalation a question labelled `escalated` reads as when no trusted comment records
    /// one: by zaf, its reason [`NOT_RECORDED`], with no recommended answer and resting on nothing.
    pub fn not_recorded() -> Self {
        Self {
            by: Escalator::Zaf,
            reason: EscalationReason::from(NOT_RECORDED),
            recommended: RulingText::from(""),
            rests_on: Vec::new(),
        }
    }

    /// Whether one of its texts (who escalated, why, the recommended answer) holds a line break.
    /// Its mark gives each one line (I3), so a board refuses such an escalation and writes nothing.
    pub fn breaks_a_line(&self) -> bool {
        let by = match &self.by {
            Escalator::Bookkeeper(name) => name.as_str(),
            Escalator::Zaf => "",
        };
        [by, self.reason.as_str(), self.recommended.as_str()]
            .iter()
            .any(|text| text.contains(['\n', '\r']))
    }
}

/// An escalated question as [`crate::ports::Board::escalations`] lists it, open or answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Escalated {
    /// The question's ticket.
    pub question: TicketId,
    /// Its escalation; a label with no readable trusted comment still counts, its reason
    /// "not recorded", so zaf fails closed.
    pub escalation: Escalation,
    /// Whether the question is still open.
    pub open: bool,
}

/// Whether one of `text`'s lines opens a machine line, `<!-- zaf:`. Every text zaf takes in for
/// a ruling is refused when this holds, so no text can forge a mark (D12, D17). Leading
/// whitespace does not hide one.
pub fn holds_a_zaf_line(text: &str) -> bool {
    text.lines()
        .any(|line| line.trim_start().starts_with("<!-- zaf:"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruling_without_a_mark_reads_as_the_engineers() {
        let record = RulingRecord::engineer("Keep D9.");
        assert_eq!(record.by, RulingBy::Engineer);
        assert_eq!(record.replan, None);
        assert_eq!(record.text.as_str(), "Keep D9.");
    }

    #[test]
    fn a_text_with_a_zaf_line_is_found() {
        assert!(holds_a_zaf_line("Keep D9.\n<!-- zaf:ruling by=x -->"));
        assert!(holds_a_zaf_line("  \t<!-- zaf:escalated -->"));
        assert!(!holds_a_zaf_line("Keep D9.\nsee <!-- zaf: inline -->"));
        assert!(!holds_a_zaf_line(""));
    }
}
