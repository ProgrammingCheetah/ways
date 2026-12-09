//! When nothing can move: the one rule behind the `stuck: nothing can move` line (0.6.3 design D5).
//!
//! Pure: the screen hands in what it read and prints the answer. It says nothing of why: the
//! holds it lists beside it do.

/// The line the screen prints; the JSON's `stuck` field stands for it.
pub const LINE: &str = "stuck: nothing can move";

/// Whether nothing can move: nothing runs, nothing is ready, nothing waits on CI or a clock
/// (a check, a merge or the base, each of which ends by itself), and the version is not built.
pub fn nothing_can_move(
    running: usize,
    ready: usize,
    waiting_on_outside: usize,
    version_built: bool,
) -> bool {
    running == 0 && ready == 0 && waiting_on_outside == 0 && !version_built
}
