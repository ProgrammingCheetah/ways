//! A login: who wrote on a board.

/// A user's login on a board: who posted a comment, or whose zaf comments are trusted (the
/// board port's `trusted_logins`).
///
/// Two logins that differ only in the case of their ASCII letters are the same login, as both
/// GitHub and Forgejo hold: `Zaf-Bot` equals `zaf-bot`. The text keeps the case it was given.
#[derive(
    Debug,
    Clone,
    derive_more::Display,
    derive_more::From,
    derive_more::AsRef,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(transparent)]
#[as_ref(str)]
pub struct Login(String);

impl From<&str> for Login {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl Login {
    /// The text, in the case it was given.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl PartialEq for Login {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}

impl Eq for Login {}
