//! zaf's one way to the `login` action (0.6.3 E10, D56, D58): every call holds
//! `<zaf home>/login.lock`, so no two calls reach the store at once.
//!
//! The call does not go through the action runner, which keeps everything a body prints in a log:
//! the token crosses pipes only, and neither what the action prints nor what it is told reaches a
//! log or an error. The action is the machine tier's alone, so no project's file is handed the
//! token. Its `ZAF_HOME` is the machine's zaf home, whose `login/` folder the profiles deny.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::app::actions::{Tier, resolve_in_for, spawn_when_free};
use crate::composition::{Composition, ZAF_HOME_VAR};
use crate::ports::PortError;

const ACTION: &str = "login";

/// The lock's file, in the zaf home.
pub(super) const LOCK_FILE: &str = "login.lock";

/// One call of the action.
#[derive(Debug, Clone, Copy)]
pub(super) enum Call<'a> {
    /// Prints the token.
    Get,
    /// Reads this token on stdin and keeps it.
    Save(&'a str),
}

impl Call<'_> {
    fn word(self) -> &'static str {
        match self {
            Self::Get => "get",
            Self::Save(_) => "save",
        }
    }
}

/// Makes `call` under the lock and hands back what the action printed; none when the machine has
/// no `login` action, or its `get` says it holds no token: exit 1 with nothing printed (I6).
///
/// # Errors
///
/// [`PortError::Backend`] when the lock cannot be taken, the action cannot be run or it ends any
/// other way than those and exit 0.
pub(super) fn call(
    composition: &Composition,
    call: Call<'_>,
) -> Result<Option<Vec<u8>>, PortError> {
    call_then(composition, call, |_, printed| Ok(printed))
}

/// [`call`], then `then` with the zaf home the action was given and what [`call`] would hand
/// back, the lock still held: what zaf keeps beside the store, the time its login was saved, is
/// read and written with the store, never between two calls. With no `login` action, `then` runs
/// with none and no lock, since there is no store.
///
/// # Errors
///
/// As [`call`], and whatever `then` gives.
pub(super) fn call_then<T>(
    composition: &Composition,
    call: Call<'_>,
    then: impl FnOnce(&Path, Option<Vec<u8>>) -> Result<T, PortError>,
) -> Result<T, PortError> {
    let failed = |why: String| PortError::Backend(format!("login {}: {why}", call.word()));
    let vcs = composition.manifest().vcs.as_ref().map(|vcs| vcs.kind);
    let actions_home = composition.home_dir();
    let home = composition
        .machine_home()
        .map_or_else(|| actions_home.clone(), PathBuf::from);
    let Some(action) = resolve_in_for(
        vcs,
        Tier::Machine,
        composition.root(),
        &actions_home,
        ACTION,
    )
    .map_err(|error| failed(error.to_string()))?
    else {
        return then(&home, None);
    };
    // Held to the end of this function: dropping the file lets it go.
    let _lock = lock(&home).map_err(|error| failed(format!("cannot lock: {error}")))?;

    let mut command = Command::new(&action.path);
    command
        .arg(call.word())
        .current_dir(composition.root())
        .env(ZAF_HOME_VAR, &home)
        .stdin(match call {
            Call::Get => Stdio::null(),
            Call::Save(_) => Stdio::piped(),
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for token in composition.manifest().token_env_names() {
        command.env_remove(token.as_ref());
    }
    let mut child = spawn_when_free(&mut command).map_err(|error| failed(error.to_string()))?;
    // Dropped once written, so the action reads an end of input.
    let told = match (call, child.stdin.take()) {
        (Call::Save(token), Some(mut stdin)) => writeln!(stdin, "{token}"),
        _ => Ok(()),
    };
    let output = child
        .wait_with_output()
        .map_err(|error| failed(error.to_string()))?;
    if matches!(call, Call::Get) && output.status.code() == Some(1) && output.stdout.is_empty() {
        return then(&home, None);
    }
    if !output.status.success() {
        return Err(failed(format!(
            "the action {} failed ({})",
            action.path.display(),
            output.status
        )));
    }
    told.map_err(|error| failed(format!("the action did not read the token: {error}")))?;
    then(&home, Some(output.stdout))
}

/// The lock on `<home>/login.lock`, taken once no one else holds it.
fn lock(home: &Path) -> io::Result<File> {
    fs::create_dir_all(home)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(home.join(LOCK_FILE))?;
    file.lock()?;
    Ok(file)
}
