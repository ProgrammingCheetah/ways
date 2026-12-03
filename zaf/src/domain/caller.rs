//! Who asks zaf for something: the Engineer by hand, or an instance.
//!
//! The shape lives here so that every layer can name it; what an action's mode lets a caller do
//! is the app's (`app::actions`).

use super::{Instance, RoleName};

/// Who asks for a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// A hand run: no `ZAF_INSTANCE`.
    Engineer,
    /// The role `ZAF_INSTANCE` names, whatever its name: there is no fixed list of roles, and a
    /// role called `engineer` is still a role.
    Role(RoleName),
    /// An instance whose call came through the broker, named by the key the broker holds
    /// (0.6.1 D10). It is its role for every rule a [`Caller::Role`] meets; nothing builds one
    /// until the broker does.
    Brokered(Instance),
}

impl Caller {
    /// The role the caller runs as, brokered or not; `None` for the Engineer.
    pub fn role(&self) -> Option<&RoleName> {
        match self {
            Self::Engineer => None,
            Self::Role(role) | Self::Brokered(Instance { role, .. }) => Some(role),
        }
    }
}
