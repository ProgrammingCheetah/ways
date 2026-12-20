//! The chair's question for a version (0.6.5 D50): its title, its unsigned epics by title and its
//! keys, asked in the box, and what its yes does. Signing logic stays in the app (`sign_version`);
//! this holds only what the chair asks, hashes and says.
//!
//! The epics' text is hashed when the box asks ([`Chair::ask_version`] reads it, then
//! [`Chair::version_read`] asks), never on the yes, so an epic edited between the two is left out
//! by `sign_version` and named here. Nothing is asked before the first fresh read (D25).
//!
//! Signing a release's last unsigned epic brings up the number box by itself (D20): the release
//! as shown and a field filled with the next number, which Enter gives and Esc leaves.

// The Ready to Sign line that calls `ask_version` is another task's (#2910).
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::time::Instant;

use super::keys::Key;
use super::modal::{AnswerKey, Answered, Came, Question};
use super::model::{Chair, Command};
use super::panes::Tone;
use super::panes::phase::QUIET_FOR;
use crate::app::chair::load::Load;
use crate::app::chair::look::{Look, VersionRead};
use crate::app::chair::look::{NumberOffer, NumberRead};
use crate::app::chair::{NumberGiving, VersionSigning};
use crate::app::epic::sign_version::{ShownEpic, VersionSigned};
use crate::domain::ReleaseVersion;
use crate::domain::TicketId;
use crate::domain::screen::{Line, Meaning, Text};

/// The box's title for the release `name`, as the Engineer reads it (0.6.6 D9).
pub fn title(name: &str) -> String {
    format!("Sign the epics of {name}")
}

/// What the chair holds between the box asking and the yes: the version and each epic as it read
/// when asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionAsk {
    /// The release's key.
    pub version: ReleaseVersion,
    /// The release as the box names it (D9), which its title holds.
    pub name: String,
    /// Each epic with the hash of its text when asked.
    pub shown: Vec<ShownEpic>,
}

/// The most characters the number field takes.
const NUMBER_LIMIT: usize = 32;

/// What the chair holds while the number box is up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberAsk {
    /// The release's key.
    pub version: ReleaseVersion,
    /// The box's title: the release as shown.
    pub title: String,
    /// The field as it reads.
    pub typed: String,
}

/// The number box's lines with `typed` in its field.
fn number_lines(typed: &str) -> Vec<Line> {
    let line = |meaning, text: &str| vec![(meaning, Text::from(text))];
    vec![
        line(Meaning::Plain, "All its epics are signed. Its number:"),
        line(Meaning::Bold, &format!("> {typed}_")),
    ]
}

/// The number box for `ask`: Enter gives the number, Esc leaves it.
fn number_question(ask: &NumberAsk, came: Came) -> Question {
    Question {
        title: ask.title.clone(),
        lines: number_lines(&ask.typed),
        keys: vec![
            AnswerKey {
                key: Key::Enter,
                words: Text::from("Enter  give it"),
            },
            AnswerKey {
                key: Key::Esc,
                words: Text::from("Esc  leave it"),
            },
        ],
        came,
    }
}

/// Interface `chair.version-question`: the question for the release `name`, as the Engineer
/// reads it (D9), the epics listed by title, one line each, and the keys: `y` signs, Esc leaves.
pub fn version_question(name: &str, epics: &[(TicketId, String)], came: Came) -> Question {
    let line = |text: String| vec![(Meaning::Plain, Text::from(text.as_str()))];
    let mut lines = vec![line(format!(
        "Signs each of these {} epics, one after the other, as they read now:",
        epics.len()
    ))];
    lines.extend(
        epics
            .iter()
            .map(|(id, title)| line(format!("{id}  {title}"))),
    );
    lines.push(line(
        "An epic that changes before the yes is left out, and named.".to_owned(),
    ));
    Question {
        title: title(name),
        lines,
        keys: vec![
            AnswerKey {
                key: Key::Char('y'),
                words: Text::from("y  sign them"),
            },
            AnswerKey {
                key: Key::Esc,
                words: Text::from("Esc  leave them"),
            },
        ],
        came,
    }
}

/// What the status line says of a signing of the release `name` (D9): each epic named under its
/// kind.
pub fn result_words(name: &str, result: &VersionSigned) -> String {
    let ids = |ids: &mut dyn Iterator<Item = TicketId>| {
        ids.map(|id| id.to_string()).collect::<Vec<_>>().join(", ")
    };
    let mut parts = Vec::new();
    if !result.signed.is_empty() {
        parts.push(format!(
            "signed {}",
            ids(&mut result.signed.iter().copied())
        ));
    }
    if !result.changed.is_empty() {
        parts.push(format!(
            "changed since shown, left out: {}",
            ids(&mut result.changed.iter().copied())
        ));
    }
    for (id, why) in &result.failed {
        parts.push(format!("refused {id}: {why}"));
    }
    if parts.is_empty() {
        return format!("{name}: no epic to sign");
    }
    format!("{name}: {}", parts.join("; "))
}

/// The tone of a signing's result: done only when nothing was left out or refused.
pub fn result_tone(result: &VersionSigned) -> Tone {
    if result.changed.is_empty() && result.failed.is_empty() {
        Tone::Done
    } else {
        Tone::Failed
    }
}

impl Chair {
    /// The unsigned epics of `version` in the tab on screen: the same set the Ready to Sign line
    /// counts.
    pub fn version_epics(&self, version: &ReleaseVersion) -> Vec<TicketId> {
        let Some(state) = self.project.state.as_ref() else {
            return Vec::new();
        };
        let hidden = BTreeSet::new();
        state
            .unsigned_epics(Some(version), &hidden)
            .map(|epic| epic.number)
            .collect()
    }

    /// The key for signing `version` is pressed under `load`. Before the first fresh read it asks
    /// nothing and says so (D25); after, it asks the board for the epics' text, hashed.
    pub fn ask_version(
        &mut self,
        version: &ReleaseVersion,
        load: &Load,
        now: Instant,
    ) -> Vec<Command> {
        if !load.may_act() {
            self.say(
                Tone::Plain,
                "signing waits for the first fresh read of the board",
                now,
            );
            return Vec::new();
        }
        let epics = self.version_epics(version);
        if epics.is_empty() {
            let name = self.release_name(version);
            self.say(Tone::Plain, format!("{name} has no unsigned epic"), now);
            return Vec::new();
        }
        vec![Command::Look(Look::Version(version.clone(), epics))]
    }

    /// After a read: once a design was signed, the question to sign the
    /// version's epics comes up by itself, once (D47). It waits for a fresh read, and is not
    /// asked again if dismissed: the Ready to Sign line keeps it in Waiting on You.
    pub(super) fn sign_epics_by_itself(&mut self) -> Vec<Command> {
        let Some(version) = self.phase.sign_epics.clone() else {
            return Vec::new();
        };
        if !self.project.load.may_act() {
            return Vec::new();
        }
        self.phase.sign_epics = None;
        let load = self.project.load.clone();
        let name = self.release_name(&version);
        if self.version_epics(&version).is_empty() || self.dismissed.contains(&title(&name)) {
            return Vec::new();
        }
        self.by_itself = Some(version.clone());
        self.ask_version(&version, &load, Instant::now())
    }

    /// The board's text of the version's epics came back: the box asks, listing each by title, and
    /// the chair keeps the hashes the yes will pass on. An epic that could not be read is said and
    /// left out of the question.
    pub fn version_read(&mut self, read: VersionRead, now: Instant) {
        let mut titles = Vec::new();
        let mut shown = Vec::new();
        for (id, epic) in read.epics {
            match epic {
                Ok((title, body)) => {
                    titles.push((id, title));
                    shown.push(ShownEpic { id, body });
                }
                Err(why) => self.say(Tone::Failed, format!("{id} cannot be read: {why}"), now),
            }
        }
        if shown.is_empty() {
            return;
        }
        let came = if self.by_itself.take().as_ref() == Some(&read.version) {
            // A question that came by itself takes no key for a moment (D48).
            self.phase.quiet_until = Some(now + QUIET_FOR);
            Came::ByItself
        } else {
            Came::FromAKey
        };
        let name = self.release_name(&read.version);
        self.questions
            .ask(version_question(&name, &titles, came), now);
        self.version_ask = Some(VersionAsk {
            version: read.version,
            name,
            shown,
        });
    }

    /// The box was answered. A yes to a version's question hands back what signs it; anything else
    /// forgets it.
    pub fn version_answered(&mut self, answered: &Answered) -> Vec<Command> {
        let asked = match answered {
            Answered::Chosen { question, key } => {
                let Some(ask) = self.version_ask.clone() else {
                    return Vec::new();
                };
                if question.title != title(&ask.name) {
                    return Vec::new();
                }
                self.version_ask = None;
                if *key != Key::Char('y') {
                    return Vec::new();
                }
                ask
            }
            Answered::Dismissed(question) => {
                if self
                    .version_ask
                    .as_ref()
                    .is_some_and(|ask| question.title == title(&ask.name))
                {
                    self.version_ask = None;
                }
                return Vec::new();
            }
            Answered::Nothing => return Vec::new(),
        };
        vec![Command::SignVersion(VersionSigning {
            root: self.project.root.clone(),
            version: asked.version,
            shown: asked.shown,
        })]
    }

    /// `sign_version` ended: the status line gives the result, each epic named. With every epic
    /// asked about signed, the release is read for whether it asks for its number.
    pub fn version_signed(
        &mut self,
        version: &ReleaseVersion,
        result: &Result<VersionSigned, String>,
        now: Instant,
    ) -> Vec<Command> {
        let name = self.release_name(version);
        match result {
            Ok(result) => {
                self.say(result_tone(result), result_words(&name, result), now);
                let all = !result.signed.is_empty()
                    && result.changed.is_empty()
                    && result.failed.is_empty();
                all.then(|| Command::Look(Look::Number(version.clone())))
                    .into_iter()
                    .collect()
            }
            Err(why) => {
                self.say(Tone::Failed, format!("{name} not signed: {why}"), now);
                Vec::new()
            }
        }
    }

    /// The release was read after its last signature, or on Enter on its line in Waiting on
    /// You: when it asks for a number the box comes up. By itself, it takes no key for a moment
    /// (D48).
    pub fn number_read(&mut self, read: NumberRead, now: Instant) {
        let came = if self
            .number_by_key
            .take_if(|version| *version == read.version)
            .is_some()
        {
            Came::FromAKey
        } else {
            Came::ByItself
        };
        let NumberOffer { shown, next } = match read.offer {
            Ok(Some(offer)) => offer,
            Ok(None) => return,
            Err(why) => {
                let name = self.release_name(&read.version);
                let words = format!("whether {name} asks for a number: {why}");
                self.say(Tone::Failed, words, now);
                return;
            }
        };
        if self.number_ask.is_some() {
            return;
        }
        let ask = NumberAsk {
            version: read.version,
            title: shown,
            typed: next.as_str().to_owned(),
        };
        if came == Came::ByItself {
            self.phase.quiet_until = Some(now + QUIET_FOR);
        }
        self.questions.ask(number_question(&ask, came), now);
        self.number_ask = Some(ask);
    }

    /// Types `key` into the number box's field when that box is the one shown. False when the key
    /// is for the box itself: its answers, or any key of another box. Enter on an empty field is
    /// taken and does nothing.
    pub(super) fn number_typed(&mut self, key: Key, now: Instant) -> bool {
        let Some(ask) = self.number_ask.as_mut() else {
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
            Key::Char(c) if c.is_ascii_digit() || c == '.' => {
                if typed.len() < NUMBER_LIMIT {
                    typed.push(c);
                }
            }
            Key::Backspace => {
                typed.pop();
            }
            Key::CtrlU => typed.clear(),
            Key::Enter => return typed.is_empty(),
            _ => return false,
        }
        if self
            .questions
            .rewrite(&ask.title, number_lines(&typed), now)
        {
            ask.typed = typed;
        }
        true
    }

    /// The number box was answered: Enter gives what the field reads, Esc leaves the release
    /// without a number.
    pub fn number_answered(&mut self, key: Key) -> Vec<Command> {
        let Some(ask) = self.number_ask.take() else {
            return Vec::new();
        };
        if key != Key::Enter {
            return Vec::new();
        }
        vec![Command::GiveNumber(NumberGiving {
            root: self.project.root.clone(),
            version: ask.version,
            number: ask.typed,
        })]
    }

    /// `give_number` ended: the status line says the release as shown, and the project is read
    /// again. Nothing is started.
    pub fn number_given(
        &mut self,
        version: &ReleaseVersion,
        result: &Result<String, String>,
        now: Instant,
    ) -> Vec<Command> {
        match result {
            Ok(shown) => self.say(Tone::Done, shown.clone(), now),
            Err(why) => {
                let name = self.release_name(version);
                self.say(Tone::Failed, format!("{name} got no number: {why}"), now);
            }
        }
        vec![Command::ReadNow]
    }
}

#[cfg(test)]
mod tests;
