//! Renaming a release from the chair (0.6.6 D35): `R` on a release's phase due, Ready to Sign or
//! number line in Waiting on You, or on any release in Releases, a building one included, asks
//! its new label in the box, filled with the one it has. Enter runs `rename` and the status line
//! shows the release as it is now shown (D9), or why it was refused; Esc leaves it as it was. The
//! chair adds no rule of its own: which label is taken, and which release, is `rename`'s.

use std::time::Instant;

use super::keys::Key;
use super::modal::{AnswerKey, Came, Question};
use super::model::{Chair, Command};
use super::panes::Tone;
use crate::app::chair::{ChairState, Renaming};
use crate::domain::ReleaseVersion;
use crate::domain::screen::{Line, Meaning, Text};

/// The most characters the label field takes; `rename` refuses one longer than a label may be.
const LABEL_LIMIT: usize = 64;

/// What the chair holds while the rename box is up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenameAsk {
    /// The release's key.
    pub version: ReleaseVersion,
    /// The box's title: `Rename` and the release as shown.
    pub title: String,
    /// The field as it reads.
    pub typed: String,
}

/// The rename box's lines with `typed` in its field.
fn rename_lines(typed: &str) -> Vec<Line> {
    let line = |meaning, text: &str| vec![(meaning, Text::from(text))];
    vec![
        line(Meaning::Plain, "Its new label:"),
        line(Meaning::Bold, &format!("> {typed}_")),
    ]
}

/// The rename box for `ask`: Enter renames, Esc leaves it.
fn rename_question(ask: &RenameAsk) -> Question {
    Question {
        title: ask.title.clone(),
        lines: rename_lines(&ask.typed),
        keys: vec![
            AnswerKey {
                key: Key::Enter,
                words: Text::from("Enter  rename it"),
            },
            AnswerKey {
                key: Key::Esc,
                words: Text::from("Esc  leave it"),
            },
        ],
        came: Came::FromAKey,
    }
}

impl Chair {
    /// Opens the rename box on the release `key` of `state`: its title names the release as
    /// shown, its field holds the label it has. Nothing opens before the first fresh read, nor
    /// while another rename box is up.
    pub(super) fn open_rename(&mut self, state: &ChairState, key: &ReleaseVersion, now: Instant) {
        if self.waits_for_fresh_read(now) || self.rename_ask.is_some() {
            return;
        }
        let row = state.releases.iter().find(|row| &row.key == key);
        let ask = RenameAsk {
            version: key.clone(),
            title: format!(
                "Rename {}",
                row.map_or_else(|| key.to_string(), |row| row.name.clone())
            ),
            typed: row.and_then(|row| row.label.clone()).unwrap_or_default(),
        };
        self.questions.ask(rename_question(&ask), now);
        self.rename_ask = Some(ask);
    }

    /// Types `key` into the rename box's field when that box is the one shown. False when the key
    /// is for the box itself: its answers, or any key of another box.
    pub(super) fn rename_typed(&mut self, key: Key, now: Instant) -> bool {
        let Some(ask) = self.rename_ask.as_mut() else {
            return false;
        };
        if self
            .questions
            .shown()
            .is_none_or(|(question, ..)| question.title != ask.title)
        {
            return false;
        }
        let mut typed = ask.typed.clone();
        match key {
            Key::Char(c) if !c.is_control() => {
                if typed.chars().count() < LABEL_LIMIT {
                    typed.push(c);
                }
            }
            Key::Backspace => {
                typed.pop();
            }
            Key::CtrlU => typed.clear(),
            _ => return false,
        }
        if self
            .questions
            .rewrite(&ask.title, rename_lines(&typed), now)
        {
            ask.typed = typed;
        }
        true
    }

    /// Whether `title` is the rename box's.
    pub(super) fn renames(&self, title: &str) -> bool {
        self.rename_ask
            .as_ref()
            .is_some_and(|ask| ask.title == title)
    }

    /// The rename box was answered: Enter renames to what the field reads, Esc leaves the
    /// release as it was.
    pub(super) fn rename_answered(&mut self, key: Key, now: Instant) -> Vec<Command> {
        let Some(ask) = self.rename_ask.take() else {
            return Vec::new();
        };
        if key != Key::Enter {
            self.say(Tone::Plain, "not renamed", now);
            return Vec::new();
        }
        self.say(Tone::Plain, "renaming…", now);
        vec![Command::Rename(Renaming {
            root: self.project.root.clone(),
            version: ask.version,
            label: ask.typed,
        })]
    }

    /// `rename` ended: the status line shows the release as it is now shown, or why it was
    /// refused, and the project is read again.
    pub fn renamed(&mut self, result: &Result<String, String>, now: Instant) -> Vec<Command> {
        match result {
            Ok(shown) => self.say(Tone::Done, format!("renamed: {shown}"), now),
            Err(why) => self.say(Tone::Failed, format!("not renamed: {why}"), now),
        }
        vec![Command::ReadNow]
    }
}

#[cfg(test)]
mod tests;
