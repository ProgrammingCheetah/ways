//! `zaf begin window <record>`: the run of one handed phase session on its own terminal (0.6.4
//! D17, D18).
//!
//! The window is the Engineer's alone, as `zaf begin` is: it refuses inside an instance and where
//! there is no terminal. It claims the record once ([`claim`]), runs the phase's action with the
//! phase's environment and writes the action's pid into the record. Once the ready file exists and
//! a moment has passed it hangs the session up; the same when the window is closed. It writes the
//! end into the record and signs nothing: the chair asks for the signature.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use super::{WindowEnd, WindowRefusal, WindowState, claim, update};
use crate::app::actions::{PhaseEnv, RunOutcome, Terminal};
use crate::app::begin::{BeginRefusal, is_ready, phase_word};
use crate::app::epic::{EpicError, SignGuard, instance_above};
use crate::app::spawn::runs;
use crate::ports::Holder;

/// What `zaf begin window` is asked.
pub struct WindowRequest<'a> {
    /// The hand-off record.
    pub record: &'a Path,
    /// Whether this process has a terminal.
    pub terminal: Terminal,
    /// Who runs above this process.
    pub guard: &'a SignGuard<'a>,
    /// A process as a holder, with the start time the OS reports; none when it is gone.
    pub holder_of: &'a dyn Fn(u32) -> Option<Holder>,
    /// How long the ready file stands before the session is hung up.
    pub grace: Duration,
    /// How often the ready file and the closing of the window are looked at.
    pub poll: Duration,
}

/// The run of the phase's action: its name, the project's root, its environment, and who is told
/// its process once it has started.
pub type RunSession<'a> = dyn Fn(&str, &Path, PhaseEnv, &dyn Fn(u32)) -> RunOutcome + 'a;

/// What `zaf begin window` came to.
#[derive(Debug, Clone, PartialEq)]
pub enum WindowOutcome {
    /// No one may run a window here.
    Refused(BeginRefusal),
    /// The record could not be claimed.
    NotClaimed(WindowRefusal),
    /// The session ended and the end is in the record (or could not be written: `written`).
    Ended {
        /// How it ended.
        end: WindowEnd,
        /// The action's outcome, whose code the window exits with.
        outcome: RunOutcome,
        /// The sentence of the failure to write the end, if any.
        written: Option<String>,
    },
}

/// Runs the session of `request.record`. `run(name, root, env, started)` runs the named action in
/// the project at `root` with the phase's environment on the terminal, calling `started` with its
/// process once it has started; `hang_up(pid)` hangs that process up; `closed()` says whether the
/// window was closed.
pub fn run_window(
    request: &WindowRequest,
    run: &RunSession<'_>,
    hang_up: &(dyn Fn(u32) + Sync),
    closed: &(dyn Fn() -> bool + Sync),
) -> Result<WindowOutcome, EpicError> {
    let runs = runs::read_all(request.guard.state_dir)?;
    if let Some(instance) = instance_above(request.guard.ancestors, &runs, request.guard.alive) {
        return Ok(WindowOutcome::Refused(BeginRefusal::InsideInstance {
            instance,
        }));
    }
    if matches!(request.terminal, Terminal::Absent) {
        return Ok(WindowOutcome::Refused(BeginRefusal::NoTerminal));
    }
    if request.record.extension().is_none_or(|ext| ext != "window") {
        return Ok(WindowOutcome::NotClaimed(WindowRefusal::Io(format!(
            "{} is no .window record",
            request.record.display()
        ))));
    }
    let this = std::process::id();
    let record = match claim(
        request.record,
        (request.holder_of)(this).unwrap_or(Holder {
            pid: this,
            start: String::new(),
        }),
    ) {
        Ok(record) => record,
        Err(refusal) => return Ok(WindowOutcome::NotClaimed(refusal)),
    };
    let pid = AtomicU32::new(0);
    let done = AtomicBool::new(false);
    let hung = AtomicBool::new(false);
    let ready = record.env.ready.clone();
    let (grace, poll) = (request.grace, request.poll);
    let started = |child: u32| {
        pid.store(child, Ordering::SeqCst);
        let _ = update(
            request.record,
            WindowState::Running {
                process: (request.holder_of)(child).unwrap_or(Holder {
                    pid: child,
                    start: String::new(),
                }),
            },
        );
    };
    let outcome = std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut seen: Option<Instant> = None;
            while !done.load(Ordering::SeqCst) {
                let child = pid.load(Ordering::SeqCst);
                if child != 0 && !hung.load(Ordering::SeqCst) {
                    if ready.as_deref().is_some_and(is_ready) {
                        seen.get_or_insert_with(Instant::now);
                    }
                    let waited = seen.is_some_and(|at| at.elapsed() >= grace);
                    if waited || closed() {
                        hung.store(true, Ordering::SeqCst);
                        hang_up(child);
                    }
                }
                std::thread::sleep(poll);
            }
        });
        let outcome = run(
            phase_word(record.phase),
            &record.root,
            record.env.clone(),
            &started,
        );
        done.store(true, Ordering::SeqCst);
        // The end is written here, before the watcher's last sleep is waited out: the record
        // still names the session's pid, which is gone now, and a reader that finds it dead
        // with no end written takes the session as hung up.
        let end = if hung.load(Ordering::SeqCst) || closed() {
            WindowEnd::HungUp
        } else {
            WindowEnd::Code(i32::from(outcome.exit))
        };
        let written = update(request.record, WindowState::Ended { end })
            .err()
            .map(|error| error.to_string());
        (outcome, end, written)
    });
    let (outcome, end, written) = outcome;
    Ok(WindowOutcome::Ended {
        end,
        outcome,
        written,
    })
}

#[cfg(test)]
mod tests;
