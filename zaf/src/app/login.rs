//! zaf's own model login (release 0.6.3, D56 to D59): the token a run is launched with, when it
//! was saved and when it ends. Callers reach the token and the saved time through here only,
//! never the store behind the `login` action.
//!
//! Every call reaches the action through `login/action.rs`, which holds the login's lock around
//! it. The action's contract (I6) holds no time, so zaf keeps the time it saved the login itself,
//! in `<zaf home>/login.saved`, written and read under the same lock as the store. [`status`]
//! asks the action whether it holds a token (`get`), and reads that time; the token goes no
//! further than the check that it is one.

use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::composition::Composition;
use crate::ports::PortError;

mod action;
mod failure;

use action::Call;
pub use failure::{latest_login_failure, run_failed_on_login};

/// How long a token of `claude setup-token` lives: the documented one year (D55, D56).
const LIFE: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// The file in the zaf home where zaf keeps when it last saved its login: one RFC 3339 time.
const SAVED_FILE: &str = "login.saved";

/// Where the pack's own `login` action keeps the token, under the zaf home (D56). Its time is the
/// saved time of a token saved with no time kept beside it (before zaf kept one, or by the action
/// alone); its contents are never read here.
const DEFAULT_STORE: &str = "login/token";

/// The model login zaf holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelLogin {
    /// When its token was saved.
    pub saved_at: SystemTime,
}

impl ModelLogin {
    /// When the login ends, about: one year after it was saved.
    pub fn ends_at(&self) -> SystemTime {
        self.saved_at + LIFE
    }
}

/// The login zaf holds; none when it has none: no `login` action, or a `get` that exits 1 and
/// prints nothing. Its saved time is the one zaf kept, else the time of the pack's default store,
/// else the earliest time there is, so a login of unknown age reads as ended and holds after a
/// failure until it is saved again.
///
/// # Errors
///
/// [`PortError::Backend`] when the action fails, or exits 0 without printing exactly one token.
pub fn status(composition: &Composition) -> Result<Option<ModelLogin>, PortError> {
    action::call_then(composition, Call::Get, |home, printed| {
        let Some(printed) = printed else {
            return Ok(None);
        };
        // Only checked: the token is dropped here, never kept, printed or logged.
        drop(one_token(printed)?);
        Ok(Some(ModelLogin {
            saved_at: saved_at(home),
        }))
    })
}

/// Saves `token` as zaf's login, through the `login` action, and keeps the time it was saved.
///
/// # Errors
///
/// [`PortError::Unavailable`] when the machine has no `login` action, [`PortError::Backend`] when
/// it fails or the time cannot be kept.
pub fn save(composition: &Composition, token: &str) -> Result<ModelLogin, PortError> {
    action::call_then(composition, Call::Save(token), |home, printed| {
        printed.ok_or_else(|| {
            PortError::Unavailable("the machine has no `login` action to save it with".to_owned())
        })?;
        let saved_at = SystemTime::now();
        keep_saved_at(home, saved_at).map_err(|error| {
            PortError::Backend(format!(
                "login save: the token is saved, but not when ({SAVED_FILE}: {error})"
            ))
        })?;
        Ok(ModelLogin { saved_at })
    })
}

/// The token a launch hands its runner; none when zaf has no login: no `login` action, or a `get`
/// that exits 1 and prints nothing.
///
/// # Errors
///
/// [`PortError::Backend`] when the action fails any other way, or exits 0 without printing exactly
/// one token.
pub fn token_for_launch(composition: &Composition) -> Result<Option<String>, PortError> {
    action::call(composition, Call::Get)?
        .map(one_token)
        .transpose()
}

/// The one token `get` printed.
///
/// # Errors
///
/// [`PortError::Backend`] for anything else; what was printed is never part of the error.
fn one_token(printed: Vec<u8>) -> Result<String, PortError> {
    let not_one = || PortError::Backend("login get: it did not print one token".to_owned());
    let printed = String::from_utf8(printed).map_err(|_| not_one())?;
    let token = printed.trim();
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_graphic()) {
        return Err(not_one());
    }
    Ok(token.to_owned())
}

/// When the login in `home` was saved: the time zaf kept, else the modification time of the
/// pack's default store, else the earliest time there is.
fn saved_at(home: &Path) -> SystemTime {
    fs::read_to_string(home.join(SAVED_FILE))
        .ok()
        .and_then(|kept| humantime::parse_rfc3339(kept.trim()).ok())
        .or_else(|| {
            fs::metadata(home.join(DEFAULT_STORE))
                .and_then(|store| store.modified())
                .ok()
        })
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Keeps `at` as the time the login in `home` was saved: written beside the file and renamed
/// over it, so a reader sees the old time or the new one.
fn keep_saved_at(home: &Path, at: SystemTime) -> io::Result<()> {
    let new = home.join(format!("{SAVED_FILE}.new"));
    fs::write(&new, format!("{}\n", humantime::format_rfc3339_nanos(at)))?;
    fs::rename(new, home.join(SAVED_FILE))
}

#[cfg(test)]
mod tests;
