//! Signing a version: one yes signs each of its epics (0.6.5 D50).

use std::time::SystemTime;

use super::{EpicError, SignGuard, sign};
use crate::domain::{BodyHash, Signature, TicketId};
use crate::ports::{Board, PortError};

/// An epic as it read when the Engineer was asked to sign it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownEpic {
    /// Its id.
    pub id: TicketId,
    /// The hash of its body as it read then.
    pub body: BodyHash,
}

/// What signing a version's epics did.
#[derive(Debug)]
pub struct VersionSigned {
    /// The epics signed.
    pub signed: Vec<TicketId>,
    /// The epics left out because their body changed since they were shown.
    pub changed: Vec<TicketId>,
    /// The epics that could not be signed, each with why.
    pub failed: Vec<(TicketId, EpicError)>,
}

/// Signs each epic of `epics` whose body still reads as shown, at `at`, under `guard`.
///
/// Interface: `sign_version(board, epics, guard, at) -> VersionSigned`.
///
/// Each epic is signed on its own by [`sign`], so each signature is that epic's and the sign
/// check is today's; the version stores nothing. An epic whose body no longer hashes as shown is
/// left out and named in `changed`; one the board or the guard refused is named in `failed`, and
/// the loop goes on to the next.
pub fn sign_version(
    board: &dyn Board,
    epics: &[ShownEpic],
    guard: &SignGuard,
    at: SystemTime,
) -> VersionSigned {
    let mut done = VersionSigned {
        signed: Vec::new(),
        changed: Vec::new(),
        failed: Vec::new(),
    };
    for shown in epics {
        let now = match board.epic(shown.id) {
            Ok(read) => Signature::of(&read.body, at).hash,
            Err(PortError::NotFound(_)) => {
                done.failed.push((shown.id, EpicError::NotAnEpic(shown.id)));
                continue;
            }
            Err(error) => {
                done.failed.push((shown.id, EpicError::Board(error)));
                continue;
            }
        };
        if now != shown.body {
            done.changed.push(shown.id);
            continue;
        }
        match sign(board, shown.id, guard, at) {
            Ok(_) => done.signed.push(shown.id),
            Err(error) => done.failed.push((shown.id, error)),
        }
    }
    done
}

#[cfg(test)]
mod tests;
