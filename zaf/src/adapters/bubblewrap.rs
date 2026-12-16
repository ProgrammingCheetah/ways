//! Bubblewrap: the [`SessionLock`] port over `bwrap` (0.6.5 D37, D38).
//!
//! The box is closed unless named. `wrap` returns a `bwrap` command, in the order that matters
//! (a later mount covers an earlier one):
//!
//! 1. everything read-only (`--ro-bind / /`), a fresh `/dev` and `/proc`, and the processes of
//!    the box alone (`--unshare-pid`, so no other program is visible);
//! 2. a `/tmp` of the session's own, gone with it, and the project's root read-only over it
//!    (a root under `/tmp` stays), so `.jj`, `.git` and every commit are refused;
//! 3. each writable path bound writable, then each read-only path bound read-only over it (a
//!    settings file inside a writable folder), then each hidden path covered;
//! 4. each variable the plan unsets, and each key the box always hides ([`HIDDEN_KEYS`]: the push,
//!    board, hub link and launch keys), removed; the session bus is not reachable: its address
//!    is removed and its socket in the runtime folder is covered (D37).
//!
//! A path that does not exist is skipped: a box names what is there and is closed to the rest.
//! The wrapped command keeps its program, arguments, folder and environment.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use crate::ports::{LockPlan, NoLock, SessionLock};

/// The `bwrap` program.
const BWRAP: &str = "bwrap";

/// The keys a session in the box never sees (D37): the push key, the board key, the hub's link
/// key and the launch key.
pub const HIDDEN_KEYS: &[&str] = &[
    "GITHUB_TOKEN",
    "FORGE_TOKEN",
    "FORGEJO_TOKEN",
    "BOARD_TOKEN",
    "BUG_TOKEN",
    "ZAF_BROKER",
    "ZAF_SESSION_BROKER",
    "ZAF_KEY",
    "ZAF_SESSION_KEY",
    "CLAUDE_CODE_OAUTH_TOKEN",
];

/// The variable that names the session bus.
const BUS_VAR: &str = "DBUS_SESSION_BUS_ADDRESS";

/// The runtime folder variable, whose `bus` is the session bus socket.
const RUNTIME_VAR: &str = "XDG_RUNTIME_DIR";

/// The adapter that drives `bwrap`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bubblewrap;

fn push(args: &mut Vec<OsString>, flag: &str, paths: &[&Path]) {
    args.push(flag.into());
    args.extend(paths.iter().map(|p| p.as_os_str().to_owned()));
}

impl SessionLock for Bubblewrap {
    fn wrap(&self, command: Command, plan: &LockPlan) -> Result<Command, NoLock> {
        let mut args: Vec<OsString> = Vec::new();
        push(&mut args, "--ro-bind", &[Path::new("/"), Path::new("/")]);
        push(&mut args, "--dev", &[Path::new("/dev")]);
        push(&mut args, "--proc", &[Path::new("/proc")]);
        args.push("--unshare-pid".into());
        args.push("--die-with-parent".into());
        push(&mut args, "--tmpfs", &[Path::new("/tmp")]);
        if plan.root.exists() {
            push(&mut args, "--ro-bind", &[&plan.root, &plan.root]);
        }
        for path in plan.writable.iter().filter(|p| p.exists()) {
            push(&mut args, "--bind", &[path, path]);
        }
        for path in plan.read_only.iter().filter(|p| p.exists()) {
            push(&mut args, "--ro-bind", &[path, path]);
        }
        for path in plan.hidden.iter().filter(|p| p.exists()) {
            if path.is_dir() {
                push(&mut args, "--tmpfs", &[path]);
            } else {
                push(&mut args, "--ro-bind", &[Path::new("/dev/null"), path]);
            }
        }
        let runtime = command
            .get_envs()
            .find(|(k, _)| *k == RUNTIME_VAR)
            .map(|(_, v)| v.map(OsString::from))
            .unwrap_or_else(|| std::env::var_os(RUNTIME_VAR));
        if let Some(bus) = runtime.map(|r| Path::new(&r).join("bus"))
            && bus.exists()
            && !bus.is_dir()
        {
            push(&mut args, "--ro-bind", &[Path::new("/dev/null"), &bus]);
        }
        let hidden = HIDDEN_KEYS.iter().map(OsString::from);
        let bus_var = std::iter::once(OsString::from(BUS_VAR));
        for name in plan.unset.iter().cloned().chain(hidden).chain(bus_var) {
            args.push("--unsetenv".into());
            args.push(name);
        }
        args.push("--".into());
        args.push(command.get_program().to_owned());
        args.extend(command.get_args().map(OsString::from));

        let mut boxed = Command::new(BWRAP);
        boxed.args(args);
        if let Some(dir) = command.get_current_dir() {
            boxed.current_dir(dir);
        }
        for (key, value) in command.get_envs() {
            match value {
                Some(value) => boxed.env(key, value),
                None => boxed.env_remove(key),
            };
        }
        Ok(boxed)
    }
}

#[cfg(test)]
mod tests;
