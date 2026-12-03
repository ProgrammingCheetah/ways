//! Who wrote a change on the board on disk (0.6.1 D4, Q3 as amended by QA C1).
//!
//! The local board is the one board that records its authors itself, so its rule for who wrote
//! lives beside it, not in the port.
//!
//! In 0.6.1's plan this module, with `[board] login` in the manifest, is `board-author.working`:
//! the working [`authored`] that the local board and its kind wait for.

use crate::domain::{Caller, InstanceName, Login};
use crate::manifest::BoardSection;

/// The author a change on the board on disk records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authored {
    /// The login zaf writes with, `[board] login`.
    pub login: Login,
    /// The instance's name, only when the write came through the broker.
    pub instance: Option<InstanceName>,
}

/// The author of a write `caller` makes on the board `board` declares: always `[board] login`,
/// and the instance's name only when the call came through the broker, the one caller whose
/// name zaf holds the key for (0.6.1 D10). A `ZAF_INSTANCE` a caller set itself names no one.
pub fn authored(board: &BoardSection, caller: &Caller) -> Authored {
    Authored::by(board.login.clone(), caller)
}

impl Authored {
    /// The author of a write `caller` makes as `login`, by [`authored`]'s rule: the board on
    /// disk holds its login, not the whole `[board]`.
    pub fn by(login: Login, caller: &Caller) -> Self {
        let instance = match caller {
            Caller::Brokered(instance) => Some(InstanceName::from(instance.to_string())),
            Caller::Engineer | Caller::Role(_) => None,
        };
        Self { login, instance }
    }
}

#[cfg(test)]
mod tests;
