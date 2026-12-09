//! A run that failed on zaf's model login (release 0.6.3, D59): what in a run's text says so, and
//! the name of the run that did. Not [`super::Login`], which is who wrote on a board.
//!
//! [`failed_on_login`] is the one place that knows the CLI's failure texts. `claude -p` prints
//! them on stdout (a run's `report.md`), each at the start of a line, so a line that only quotes
//! one is not read as one.

use crate::newtype::text_newtype;

text_newtype! {
    /// A run as the mark `Login failed: <run>.` names it.
    RunId
}

/// What the CLI prints when its login fails, each at the start of its line.
const FAILURES: [&str; 3] = [
    "Failed to authenticate",
    "OAuth session expired and could not be refreshed",
    "Invalid API key",
];

/// Whether `text`, what a run printed, holds one of the CLI's login failures: a line that opens
/// with one, as the CLI prints it (`Failed to authenticate: OAuth session expired …`). A line that
/// only quotes one, as a test's output or a model's words would, is no login failure.
#[must_use]
pub fn failed_on_login(text: &str) -> bool {
    text.lines()
        .any(|line| FAILURES.iter().any(|failure| line.starts_with(failure)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_failure_opens_its_line() {
        for said in [
            "Failed to authenticate: OAuth session expired and could not be refreshed\n",
            "starting\nInvalid API key · Please run /login\n",
            "OAuth session expired and could not be refreshed",
        ] {
            assert!(failed_on_login(said), "{said}");
        }
        for quoted in [
            "test auth::rejects_a_bad_key ... FAILED\nexpected `Invalid API key`, got `ok`\n",
            "  Invalid API key\n",
            "The CLI says \"Failed to authenticate\" when the token is dead.\n",
            "",
        ] {
            assert!(!failed_on_login(quoted), "{quoted}");
        }
    }
}
