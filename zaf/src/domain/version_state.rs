//! A version's state and what each state answers (0.6.5 design D27, D28).

use std::time::SystemTime;

/// The state of a release's version.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum VersionState {
    /// Work goes on.
    Active,
    /// Put away, and by whom.
    Archived(ArchivedBy),
    /// The state cannot be read, with the reason.
    Unknown(String),
}

/// What archived a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ArchivedBy {
    /// Its release.
    Release,
    /// The Engineer.
    Engineer {
        /// When.
        at: SystemTime,
    },
}

/// The four questions every state answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateAnswers {
    /// When it is shown.
    pub shown: Shown,
    /// Whether work may start.
    pub may_start_work: bool,
    /// Whether it may ask the Engineer things.
    pub may_ask: bool,
    /// Whether the state is final.
    pub is_final: bool,
}

/// When a version is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// Always.
    Always,
    /// Only with the chair's switch.
    WithSwitch,
}

impl VersionState {
    /// The state's answers: the one table that looks at which state it is (D28).
    ///
    /// An active version is shown, starts work and asks; an archived one is shown only with the
    /// switch, starts and asks nothing, and is final; a state zaf cannot read is shown and
    /// starts nothing.
    pub fn answers(&self) -> StateAnswers {
        match self {
            Self::Active => StateAnswers {
                shown: Shown::Always,
                may_start_work: true,
                may_ask: true,
                is_final: false,
            },
            Self::Archived(_) => StateAnswers {
                shown: Shown::WithSwitch,
                may_start_work: false,
                may_ask: false,
                is_final: true,
            },
            Self::Unknown(_) => StateAnswers {
                shown: Shown::Always,
                may_start_work: false,
                may_ask: false,
                is_final: false,
            },
        }
    }

    /// The one sentence every start prints when `version` in this state may not start work
    /// (D36); none when it may. The hub, `zaf spawn start` and `zaf begin` share it.
    pub fn start_refusal(&self, version: &str) -> Option<String> {
        if self.answers().may_start_work {
            return None;
        }
        Some(match self {
            Self::Archived(_) => format!("{version} is archived: no work starts in it"),
            Self::Unknown(why) => {
                format!("the state of {version} cannot be read, so no work starts in it: {why}")
            }
            Self::Active => format!("{version} may not start work"),
        })
    }
}
