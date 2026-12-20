//! The one box for every question the chair asks (0.6.5 design D45 to D48, I10): the queue of
//! questions waiting and the keys each takes. It is pure, with no terminal in it. What a yes runs
//! stays with whoever asks, who reads it off what [`Questions::key`] hands back.
//!

// Nothing calls the queue until the tasks of the box wire it into the chair.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::keys::Key;
use crate::domain::screen::{Line, Text};

/// A question the chair asks in the box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The box's title.
    pub title: String,
    /// What it is about and what it will do.
    pub lines: Vec<Line>,
    /// The keys that answer it.
    pub keys: Vec<AnswerKey>,
    /// How it came up.
    pub came: Came,
}

/// How a question came up (D47).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Came {
    /// The chair brought it up unasked.
    ByItself,
    /// A key of the Engineer's asked for it.
    FromAKey,
}

/// How long a question that came by itself ignores keys (D48).
pub const HUSH: Duration = Duration::from_secs(1);

/// A key that answers a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerKey {
    /// The key.
    pub key: Key,
    /// The words the box shows for it.
    pub words: Text,
}

/// What a key did to the box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answered {
    /// It answered the question shown.
    Chosen {
        /// The question answered.
        question: Question,
        /// The key that answered it.
        key: Key,
    },
    /// It dismissed the question shown.
    Dismissed(Question),
    /// It did nothing.
    Nothing,
}

/// The questions waiting, shown one at a time, the oldest first (D46).
#[derive(Debug, Default, Clone)]
pub struct Questions {
    waiting: VecDeque<(Question, Instant)>,
    /// Until when the question shown ignores keys, when it came by itself.
    hushed_until: Option<Instant>,
}

impl Questions {
    /// Adds `question`, asked at `now`, behind those already waiting.
    pub fn ask(&mut self, question: Question, now: Instant) {
        if self.waiting.is_empty() {
            self.hushed_until = Self::hush(&question, now);
        }
        self.waiting.push_back((question, now));
    }

    /// Until when `question`, taking the box at `now`, ignores keys.
    fn hush(question: &Question, now: Instant) -> Option<Instant> {
        (question.came == Came::ByItself).then(|| now + HUSH)
    }

    /// What `key`, pressed at `now`, does to the question shown: a key it lists answers it, Esc
    /// and Ctrl-C dismiss it (D45), any other does nothing.
    ///
    /// A key timed before the question was asked answers nothing, and one that came by itself
    /// ignores keys for [`HUSH`] after it took the box (D48).
    pub fn key(&mut self, key: Key, now: Instant) -> Answered {
        let Some((shown, asked)) = self.waiting.front() else {
            return Answered::Nothing;
        };
        if now < *asked || self.hushed_until.is_some_and(|until| now < until) {
            return Answered::Nothing;
        }
        let chosen = shown.keys.iter().any(|k| k.key == key);
        if !chosen && !matches!(key, Key::Esc | Key::CtrlC) {
            return Answered::Nothing;
        }
        let Some((question, _)) = self.waiting.pop_front() else {
            return Answered::Nothing;
        };
        self.hushed_until = self
            .waiting
            .front()
            .and_then(|(next, _)| Self::hush(next, now));
        if chosen {
            Answered::Chosen { question, key }
        } else {
            Answered::Dismissed(question)
        }
    }

    /// Puts `lines` on the question shown, when it is the one titled `title` and takes keys at
    /// `now`: a field typed into keeps the box's place. Whether it did.
    pub fn rewrite(&mut self, title: &str, lines: Vec<Line>, now: Instant) -> bool {
        if self.hushed_until.is_some_and(|until| now < until) {
            return false;
        }
        match self.waiting.front_mut() {
            Some((shown, asked)) if shown.title == title && now >= *asked => {
                shown.lines = lines;
                true
            }
            _ => false,
        }
    }

    /// Whether a question is up.
    pub fn is_up(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The question shown, its position counted from 1, and how many there are, as in "1 of 3".
    pub fn shown(&self) -> Option<(&Question, usize, usize)> {
        self.waiting
            .front()
            .map(|(q, _)| (q, 1, self.waiting.len()))
    }

    /// Drops, at `now`, each question for which `holds`, the asker's test against the fresh
    /// state, is false.
    pub fn drop_stale(&mut self, holds: impl Fn(&Question) -> bool, _now: Instant) {
        self.waiting.retain(|(q, _)| holds(q));
    }
}

#[cfg(test)]
mod tests;
