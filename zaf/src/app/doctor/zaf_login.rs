//! zaf's own model login (0.6.3 D56): its end date, a warning from a month before it, and a
//! warning when there is none. It reads what [`crate::app::login::status`] answers, the saved
//! time alone, never the token; no state of it fails the report.

use std::time::{Duration, SystemTime};

use super::paint::{bold, piece};
use crate::app::login::ModelLogin;
use crate::domain::screen::{Line, Meaning};
use crate::ports::PortError;

/// How long before its end a login is warned about: a month.
const NOTICE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The command that gives zaf a new login.
const SAVE: &str = "zaf login save";

/// How zaf's own login stands.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ZafLoginCheck {
    /// More than a month from its end.
    Ok {
        /// The day it ends, about, in UTC: `YYYY-MM-DD`.
        ends: String,
    },
    /// A month or less from its end.
    Ending {
        /// As for `ok`.
        ends: String,
    },
    /// Past its end.
    Ended {
        /// As for `ok`.
        ends: String,
    },
    /// zaf has no login of its own.
    Missing,
    /// Whether there is a login could not be read.
    Unread {
        /// Why not.
        why: String,
    },
}

impl ZafLoginCheck {
    /// Judges what `status` answered at `now`.
    ///
    /// An inherent constructor: it takes the clock beside the answer, which `From` cannot.
    pub fn judge(status: Result<Option<ModelLogin>, PortError>, now: SystemTime) -> Self {
        let login = match status {
            Ok(Some(login)) => login,
            Ok(None) => return Self::Missing,
            Err(error) => {
                return Self::Unread {
                    why: error.to_string(),
                };
            }
        };
        let ends_at = login.ends_at();
        let mut ends = humantime::format_rfc3339_seconds(ends_at).to_string();
        ends.truncate("YYYY-MM-DD".len());
        match ends_at.duration_since(now) {
            Ok(left) if left > NOTICE => Self::Ok { ends },
            Ok(left) if !left.is_zero() => Self::Ending { ends },
            _ => Self::Ended { ends },
        }
    }

    /// The one line the check prints: a warning waits, and names the command that fixes it.
    pub fn painted(&self) -> Line {
        let head = bold("zaf login: ");
        let warning = |state: String| {
            vec![
                head.clone(),
                piece(Meaning::Waiting, format!("{state} (warning)")),
                bold(": run "),
                piece(Meaning::Verb, SAVE),
            ]
        };
        match self {
            Self::Ok { ends } => vec![
                head,
                piece(Meaning::Done, "ok"),
                bold(format!(", ends about {ends}")),
            ],
            Self::Ending { ends } => warning(format!("ends about {ends}")),
            Self::Ended { ends } => warning(format!("ended about {ends}")),
            Self::Missing => vec![
                piece(Meaning::Waiting, "zaf has no login of its own"),
                bold(": run "),
                piece(Meaning::Verb, SAVE),
            ],
            Self::Unread { why } => vec![
                head,
                piece(Meaning::Waiting, "not read (warning)"),
                piece(Meaning::Dim, format!(": {why}")),
            ],
        }
    }
}
