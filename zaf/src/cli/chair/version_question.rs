//! The chair's question for a version (0.6.5 D50): its title, its unsigned epics by title and its
//! keys, asked in the box, and what its yes does. Signing logic stays in the app (`sign_version`);
//! this holds only what the chair asks, hashes and says.
//!
//! The epics' text is hashed when the box asks ([`Chair::ask_version`] reads it, then
//! [`Chair::version_read`] asks), never on the yes, so an epic edited between the two is left out
//! by `sign_version` and named here. Nothing is asked before the first fresh read (D25).

// The Ready to Sign line that calls `ask_version` is another task's (#2910).
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::time::Instant;

use super::keys::Key;
use super::modal::{AnswerKey, Answered, Came, Question};
use super::model::{Chair, Command};
use super::panes::Tone;
use super::panes::phase::QUIET_FOR;
use crate::app::chair::VersionSigning;
use crate::app::chair::load::Load;
use crate::app::chair::look::{Look, VersionRead};
use crate::app::epic::sign_version::{ShownEpic, VersionSigned};
use crate::domain::ReleaseVersion;
use crate::domain::TicketId;
use crate::domain::screen::{Meaning, Text};

/// The box's title for `version`.
pub fn title(version: &ReleaseVersion) -> String {
    format!("Sign the epics of {version}")
}

/// What the chair holds between the box asking and the yes: the version and each epic as it read
/// when asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionAsk {
    /// The version.
    pub version: ReleaseVersion,
    /// Each epic with the hash of its text when asked.
    pub shown: Vec<ShownEpic>,
}

/// Interface `chair.version-question`: the question for `version`, the epics listed by
/// title, one line each, and the keys: `y` signs, Esc leaves.
pub fn version_question(
    version: &ReleaseVersion,
    epics: &[(TicketId, String)],
    came: Came,
) -> Question {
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
        title: title(version),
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

/// What the status line says of a signing: each epic named under its kind.
pub fn result_words(version: &ReleaseVersion, result: &VersionSigned) -> String {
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
        return format!("{version}: no epic to sign");
    }
    format!("{version}: {}", parts.join("; "))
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
            self.say(Tone::Plain, format!("{version} has no unsigned epic"), now);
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
        if self.version_epics(&version).is_empty() || self.dismissed.contains(&title(&version)) {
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
        self.questions
            .ask(version_question(&read.version, &titles, came), now);
        self.version_ask = Some(VersionAsk {
            version: read.version,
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
                if question.title != title(&ask.version) {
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
                    .is_some_and(|ask| question.title == title(&ask.version))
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

    /// `sign_version` ended: the status line gives the result, each epic named.
    pub fn version_signed(
        &mut self,
        version: &ReleaseVersion,
        result: &Result<VersionSigned, String>,
        now: Instant,
    ) {
        match result {
            Ok(result) => self.say(result_tone(result), result_words(version, result), now),
            Err(why) => self.say(Tone::Failed, format!("{version} not signed: {why}"), now),
        }
    }
}

#[cfg(test)]
mod tests;
