//! The box a phase session opened in the chair's window or pane runs in (0.6.5 D38).
//!
//! The window and the pane ask here for the port that makes the box; they never build a box's
//! arguments themselves. No adapter of [`SessionLock`](crate::ports::SessionLock) is composed yet,
//! so [`provide`] has none to hand back and a session runs unboxed until one is.

use std::path::Path;

use crate::app::actions::{PhaseEnv, SessionBox};

/// The box for a session of the project at `root`; none while no adapter is composed.
pub fn provide(_root: &Path) -> Option<SessionBox> {
    None
}

/// `phase` with the box for the project at `root` on it, when there is one.
pub fn boxed(root: &Path, phase: PhaseEnv) -> PhaseEnv {
    match provide(root) {
        Some(lock) => phase.with_lock(lock),
        None => phase,
    }
}
