//! The report as Markdown and as JSON (D20): the same fields, each section with its count line.

use std::fmt::Write as _;
use std::time::Duration;

use serde_json::{Value, json};

use super::{BookkeeperReport, QuestionNotes, RunTally};
use crate::app::chair::ReleaseVersion;
use crate::domain::{Escalated, Escalator, ReplanState, RuledQuestion, RulingBy, TicketId};

/// What a wait that is not known reads as.
const NO_WAIT: &str = "not known";

impl BookkeeperReport {
    /// The report as Markdown: a section for each of the five, each with a count line. Every text
    /// a model or the board wrote stands on one line, so none can open a heading or end a list.
    pub fn markdown(&self, version: &ReleaseVersion) -> String {
        let mut out = format!("# The Bookkeeper's report for {version}\n");
        section(
            &mut out,
            "Ruled by the Bookkeeper",
            self.ruled.len(),
            "ruled",
        );
        for ruled in &self.ruled {
            let notes = self.notes_of(ruled.question);
            let instance = match &ruled.ruling.by {
                RulingBy::Bookkeeper(name) => name.as_str(),
                RulingBy::Engineer => "the Engineer",
            };
            let _ = writeln!(
                out,
                "\n### {}: {}",
                ruled.question,
                one_line(ruled.asked.as_str())
            );
            let _ = writeln!(out, "- Ruling: {}", one_line(ruled.ruling.text.as_str()));
            let _ = writeln!(out, "- Held: {}", held(ruled.raised_on));
            let _ = writeln!(out, "- Ruled by: {instance}");
            let _ = writeln!(out, "- Went by: {}", went_by_text(&notes));
            if let Some(replan) = &ruled.ruling.replan {
                let state = notes.replan.map_or("not read", state_word);
                let _ = writeln!(
                    out,
                    "- Re-plan: {} ({}), {state}",
                    replan.epic, replan.scope
                );
            }
            let _ = writeln!(out, "- Waited: {}", wait_text(notes.wait));
        }
        section(&mut out, "Escalated", self.escalated.len(), "escalated");
        for escalated in &self.escalated {
            let notes = self.notes_of(escalated.question);
            let _ = writeln!(out, "\n### {}", escalated.question);
            let _ = writeln!(
                out,
                "- Escalated by: {}",
                escalator(&escalated.escalation.by)
            );
            let _ = writeln!(out, "- Why: {}", escalated.escalation.reason);
            let _ = writeln!(
                out,
                "- Recommended: {}",
                one_line(escalated.escalation.recommended.as_str())
            );
            let _ = match &notes.engineer_ruling {
                Some(ruled) => writeln!(
                    out,
                    "- The Engineer's ruling: {}",
                    one_line(ruled.ruling.text.as_str())
                ),
                None => writeln!(out, "- The Engineer's ruling: none yet"),
            };
            let _ = writeln!(out, "- Waited: {}", wait_text(notes.wait));
        }
        section(
            &mut out,
            "Ruled by the Engineer without escalation",
            self.engineer_ruled.len(),
            "ruled by the Engineer",
        );
        for ruled in &self.engineer_ruled {
            let _ = writeln!(
                out,
                "- {}: {} — {}",
                ruled.question,
                one_line(ruled.asked.as_str()),
                one_line(ruled.ruling.text.as_str())
            );
        }
        section(&mut out, "Still open", self.open.len(), "open");
        for question in &self.open {
            let _ = writeln!(out, "- {question}");
        }
        section(&mut out, "Runs", self.runs.len(), "runs");
        for run in &self.runs {
            let _ = writeln!(out, "\n### {}", run.run);
            let _ = writeln!(out, "- Batch ({}): {}", run.batch.len(), list(&run.batch));
            let _ = writeln!(out, "- Ruled ({}): {}", run.ruled.len(), list(&run.ruled));
            let _ = writeln!(
                out,
                "- Escalated ({}): {}",
                run.escalated.len(),
                list(&run.escalated)
            );
            let _ = writeln!(out, "- Left ({}): {}", run.left.len(), list(&run.left));
        }
        out
    }

    /// The report as JSON with the fields of the Markdown: each section's entries and its count.
    pub fn to_json(&self, version: &ReleaseVersion) -> Value {
        json!({
            "version": version.as_str(),
            "counts": {
                "ruled": self.ruled.len(),
                "escalated": self.escalated.len(),
                "engineer_ruled": self.engineer_ruled.len(),
                "open": self.open.len(),
                "runs": self.runs.len(),
            },
            "ruled": self.ruled.iter().map(|ruled| self.ruled_json(ruled)).collect::<Vec<_>>(),
            "escalated": self
                .escalated
                .iter()
                .map(|escalated| self.escalated_json(escalated))
                .collect::<Vec<_>>(),
            "engineer_ruled": self
                .engineer_ruled
                .iter()
                .map(|ruled| {
                    json!({
                        "question": ruled.question,
                        "asked": ruled.asked,
                        "ruling": ruled.ruling.text,
                    })
                })
                .collect::<Vec<_>>(),
            "open": self.open,
            "runs": self.runs.iter().map(run_json).collect::<Vec<_>>(),
        })
    }

    fn ruled_json(&self, ruled: &RuledQuestion) -> Value {
        let notes = self.notes_of(ruled.question);
        let instance = match &ruled.ruling.by {
            RulingBy::Bookkeeper(name) => Some(name.as_str()),
            RulingBy::Engineer => None,
        };
        let replan = ruled.ruling.replan.as_ref().map(|replan| {
            json!({
                "epic": replan.epic,
                "scope": replan.scope,
                "state": notes.replan.map(state_word),
            })
        });
        json!({
            "question": ruled.question,
            "asked": ruled.asked,
            "ruling": ruled.ruling.text,
            "held": ruled.raised_on,
            "instance": instance,
            "went_by": notes.went_by,
            "replan": replan,
            "wait_seconds": notes.wait.map(|wait| wait.as_secs()),
        })
    }

    fn escalated_json(&self, escalated: &Escalated) -> Value {
        let notes = self.notes_of(escalated.question);
        json!({
            "question": escalated.question,
            "by": escalator(&escalated.escalation.by),
            "why": escalated.escalation.reason,
            "recommended": escalated.escalation.recommended,
            "open": escalated.open,
            "engineer_ruling": notes.engineer_ruling.as_ref().map(|ruled| &ruled.ruling.text),
            "wait_seconds": notes.wait.map(|wait| wait.as_secs()),
        })
    }
}

fn run_json(run: &RunTally) -> Value {
    json!({
        "run": run.run.as_str(),
        "batch": run.batch,
        "ruled": run.ruled,
        "escalated": run.escalated,
        "left": run.left,
    })
}

/// A section's heading and its count line.
fn section(out: &mut String, title: &str, count: usize, noun: &str) {
    let _ = write!(out, "\n## {title}\n\n{count} {noun}\n");
}

/// The ticket a question held, or that it is not known.
fn held(raised_on: Option<TicketId>) -> String {
    raised_on.map_or_else(|| "not known".to_owned(), |ticket| ticket.to_string())
}

fn escalator(by: &Escalator) -> String {
    match by {
        Escalator::Bookkeeper(name) => name.as_str().to_owned(),
        Escalator::Zaf => "zaf".to_owned(),
    }
}

fn went_by_text(notes: &QuestionNotes) -> String {
    if notes.went_by.is_empty() {
        "nothing named".to_owned()
    } else {
        notes
            .went_by
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    }
}

/// The word a re-plan's state reads as.
const fn state_word(state: ReplanState) -> &'static str {
    match state {
        ReplanState::Due => "due",
        ReplanState::Launched => "launched",
        ReplanState::Filed => "filed",
        ReplanState::NotFiled => "not filed",
        ReplanState::NoTime => "no time to compare",
    }
}

/// A wait in whole minutes, or in seconds under one.
fn wait_text(wait: Option<Duration>) -> String {
    match wait {
        None => NO_WAIT.to_owned(),
        Some(wait) if wait.as_secs() < 60 => format!("{} s", wait.as_secs()),
        Some(wait) => format!("{} min", wait.as_secs() / 60),
    }
}

/// A text on one line, so a list item stays one.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The questions as a comma-separated list, or `none`.
fn list(questions: &[TicketId]) -> String {
    if questions.is_empty() {
        "none".to_owned()
    } else {
        questions
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }
}
