//! Identifiers that cross every layer: ticket ids, design page ids and commit ids.

use std::str::FromStr;

use crate::newtype::text_newtype;

/// A rejected identifier, naming the text that failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    /// The text is not an issue number such as `#12` or `12`.
    #[error("`{0}` is not an issue number")]
    TicketId(String),
    /// The text is not a page id: empty, or holding whitespace, a comma or a parenthesis.
    #[error("`{0}` is not a page id")]
    PageId(String),
    /// The text is not an instance such as `programmer instance 3 on #12`.
    #[error("`{0}` is not an instance")]
    Instance(String),
}

/// The number of an issue on the board: an epic, a task or a question.
///
/// Parses from `#12` or `12`, displays as `#12`, and serializes as the bare number, which it
/// also reads back from.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    derive_more::From,
    derive_more::Display,
    serde::Serialize,
    serde::Deserialize,
)]
#[display("#{_0}")]
#[serde(transparent)]
pub struct TicketId(u64);

impl TicketId {
    /// The bare number, for adapters that address issues numerically.
    pub fn get(self) -> u64 {
        self.0
    }
}

impl FromStr for TicketId {
    type Err = IdError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let trimmed = text.trim();
        let digits = trimmed.strip_prefix('#').unwrap_or(trimmed);
        let all_digits = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
        if !all_digits {
            return Err(IdError::TicketId(text.to_owned()));
        }
        digits
            .parse::<u64>()
            .map(Self)
            .map_err(|_| IdError::TicketId(text.to_owned()))
    }
}

/// The id of a page in the project's design source.
///
/// Opaque to zaf: whatever the design adapter uses, as long as it is one token
/// (no whitespace, comma or parenthesis, which the answer format uses as separators).
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, derive_more::Display, derive_more::AsRef,
)]
#[as_ref(str)]
pub struct PageId(String);

impl FromStr for PageId {
    type Err = IdError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let is_separator =
            |character: char| character.is_whitespace() || matches!(character, ',' | '(' | ')');
        if text.is_empty() || text.contains(is_separator) {
            return Err(IdError::PageId(text.to_owned()));
        }
        Ok(Self(text.to_owned()))
    }
}

/// The id the operating system gave a process, or the process group it leads: one zaf made for a
/// run, or one a task's workspace left running.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    derive_more::From,
    derive_more::Display,
)]
pub struct Pid(u32);

impl Pid {
    /// The bare number, for adapters that signal processes by it.
    pub fn get(self) -> u32 {
        self.0
    }

    /// The id a line of text holds, such as a line of a run's `groups` file (design 0.6.1, I10).
    ///
    /// None for anything but a decimal number, and for 0 and 1: signalled as a group, 0 is the
    /// sender's own group and 1 is init's, so neither is ever a group zaf made (ruling #1646).
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.trim();
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        digits.parse::<u32>().ok().filter(|&id| id > 1).map(Self)
    }
}

text_newtype! {
    /// The id the VCS gave a commit: a pull request's head, or the head a phase run started at
    /// or left.
    CommitId
}

text_newtype! {
    /// The id the VCS gave the tree of a commit: two commits with the same tree hold the same
    /// files, whatever their own ids.
    TreeId
}

text_newtype! {
    /// A path in the repository, as the forge names it: a file a pull request changes.
    RepoPath
}

#[cfg(test)]
mod tests;
