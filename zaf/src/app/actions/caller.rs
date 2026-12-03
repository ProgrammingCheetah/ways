//! Who asks for an action, and whether its mode lets them run or read it (docs/zaf-actions.md §3).
//!
//! The caller comes from `ZAF_INSTANCE`, which a body inherits, so a nested call is decided for
//! the same role as the call above it. Modes guard against mistakes, not against a process that
//! sets the variable itself; the guard that holds is the phase.

use std::ffi::OsStr;
use std::fmt;
use std::str::FromStr;

use super::metadata::{ActionMode, Bits};
pub use crate::domain::Caller;
use crate::domain::{Instance, RoleName};

/// Names the instance a process runs as; absent on a hand run.
pub const INSTANCE_VAR: &str = "ZAF_INSTANCE";

/// Set to [`BROKERED`] on a verb the broker runs for an instance (0.6.1 D10), beside
/// [`INSTANCE_VAR`]: the process then runs as [`Caller::Brokered`]. Like the instance's name, it
/// guards against mistakes, not against a process that sets it itself.
pub const BROKERED_VAR: &str = "ZAF_BROKERED";

/// The one value of [`BROKERED_VAR`].
pub const BROKERED: &str = "1";

impl Caller {
    /// The caller this process runs as.
    pub fn from_env() -> Result<Self, String> {
        Self::from_values(
            std::env::var_os(INSTANCE_VAR).as_deref(),
            std::env::var_os(BROKERED_VAR).as_deref(),
        )
    }

    /// The caller values of `ZAF_INSTANCE` and `ZAF_BROKERED` name: [`Caller::from_value`]'s
    /// when `brokered` is absent, else the instance as [`Caller::Brokered`]. A brokered value
    /// that is not [`BROKERED`], or one with no instance that parses, is an error: fail closed.
    pub fn from_values(instance: Option<&OsStr>, brokered: Option<&OsStr>) -> Result<Self, String> {
        let Some(brokered) = brokered else {
            return Self::from_value(instance);
        };
        if brokered != BROKERED {
            return Err(format!("{BROKERED_VAR} is {brokered:?}, not {BROKERED:?}"));
        }
        instance
            .and_then(OsStr::to_str)
            .and_then(|text| Instance::from_str(text).ok())
            .map(Self::Brokered)
            .ok_or_else(|| {
                format!(
                    "{BROKERED_VAR} is set, but {INSTANCE_VAR} is {instance:?}, not `<role> instance <n> on #<epic>`"
                )
            })
    }

    /// The caller a value of `ZAF_INSTANCE` names. Only an absent value is the Engineer: one
    /// that does not parse, blank included, is an error, so the guard fails closed.
    pub fn from_value(value: Option<&OsStr>) -> Result<Self, String> {
        let Some(value) = value else {
            return Ok(Self::Engineer);
        };
        value
            .to_str()
            .and_then(|text| Instance::from_str(text).ok())
            .map(|instance| Self::Role(instance.role))
            .ok_or_else(|| {
                format!("{INSTANCE_VAR} is {value:?}, not `<role> instance <n> on #<epic>`")
            })
    }

    /// Whether `mode` lets this caller run an action naming `group`. Only the caller's own digit
    /// counts, as with a file: a group member the group digit refuses is refused, whatever the
    /// others digit says.
    pub fn permits(&self, mode: ActionMode, group: &[String]) -> bool {
        self.digit(mode, group).run()
    }

    /// Whether `mode` lets this caller list and show an action naming `group`, by the same one
    /// digit: running and reading are separate bits, and neither implies the other.
    pub fn permits_read(&self, mode: ActionMode, group: &[String]) -> bool {
        self.digit(mode, group).read()
    }

    /// The one digit of `mode` that speaks for this caller.
    fn digit(&self, mode: ActionMode, group: &[String]) -> Bits {
        match self.role() {
            None => mode.owner(),
            Some(role) if in_group(role, group) => mode.group(),
            Some(_) => mode.others(),
        }
    }
}

/// Whether the group digit covers `role`: `group` names it.
fn in_group(role: &RoleName, group: &[String]) -> bool {
    let role: &str = role.as_ref();
    group.iter().any(|named| named == role)
}

/// The word a refusal prints. A role is whatever the variable held, so it is escaped: it stays
/// on the one line a refusal is.
impl fmt::Display for Caller {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.role() {
            None => formatter.write_str("the Engineer"),
            Some(role) => {
                let role: &str = role.as_ref();
                write!(formatter, "{}", role.escape_debug())
            }
        }
    }
}
