//! The Releases box `V` opens (0.6.6 design D15): every release in the one order, the cursor on
//! one by its key. Enter makes an active one current and does nothing on another; `R` asks the
//! new label of the one under the cursor, a building one included (D35); `N` leaves it for a New
//! Release (D33); Esc leaves. No key types a new number: a release is made only by New Release.

use std::time::Instant;

use super::build::Control;
use super::keys::Key;
use super::model::{Chair, Command, Mode};
use super::panes::Tone;
use crate::app::chair::{ChairState, ReleaseRow, ReleaseVersion};

/// The row the cursor is on: the one of `key`, else the first.
pub fn selected(state: &ChairState, key: Option<&ReleaseVersion>) -> usize {
    state
        .releases
        .iter()
        .position(|row| Some(&row.key) == key)
        .unwrap_or(0)
}

/// The first of the rows the box shows, `shown` at a time, its cursor on row `at`: the row of
/// `top`, or as high as the list allows, and moved only as far as keeps the cursor in sight. The
/// box opens with `top` the current release, so the ones not out after it, the ones Enter can
/// make current, show below it (D15).
pub fn first_row(
    state: &ChairState,
    top: Option<&ReleaseVersion>,
    at: usize,
    shown: usize,
) -> usize {
    let rows = &state.releases;
    let top = rows
        .iter()
        .position(|row| Some(&row.key) == top)
        .unwrap_or(0);
    let first = top.min(rows.len().saturating_sub(shown));
    if at < first {
        at
    } else if shown > 0 && at >= first + shown {
        at + 1 - shown
    } else {
        first
    }
}

impl Chair {
    /// Opens the box on the current release, shown at the top of its rows.
    pub(super) fn open_releases(&mut self, state: &ChairState) {
        let on = state
            .releases
            .iter()
            .find(|row| row.current)
            .or_else(|| state.releases.first())
            .map(|row| row.key.clone());
        self.releases_top.clone_from(&on);
        self.mode = Mode::Releases(on);
    }

    /// What `key` does in the box, its cursor on `on`.
    pub(super) fn releases_key(
        &mut self,
        key: Key,
        on: Option<&ReleaseVersion>,
        now: Instant,
    ) -> Vec<Command> {
        let Some(state) = self.shown() else {
            self.mode = Mode::Normal;
            return Vec::new();
        };
        let rows: &[ReleaseRow] = &state.releases;
        let at = selected(&state, on);
        let move_to = |index: usize| Mode::Releases(rows.get(index).map(|row| row.key.clone()));
        match key {
            Key::Char('j') | Key::Down => {
                self.mode = move_to((at + 1).min(rows.len().saturating_sub(1)));
            }
            Key::Char('k') | Key::Up => {
                let up = at.saturating_sub(1);
                // Above the top row, the rows follow the cursor up.
                let top = self.releases_top.as_ref();
                if rows
                    .iter()
                    .position(|row| Some(&row.key) == top)
                    .is_some_and(|top| up < top)
                {
                    self.releases_top = rows.get(up).map(|row| row.key.clone());
                }
                self.mode = move_to(up);
            }
            Key::Esc => self.mode = Mode::Normal,
            Key::CtrlC => return vec![Command::Quit],
            Key::Char('N') => {
                self.mode = Mode::Normal;
                return self.new_release(now);
            }
            // The box stays open under the question, to show the release renamed.
            Key::Char('R') => {
                if let Some(row) = rows.get(at) {
                    let key = row.key.clone();
                    self.open_rename(&state, &key, now);
                }
            }
            Key::Enter => {
                if let Some(row) = rows.get(at).filter(|row| row.active) {
                    let control = Control::KeepVersion {
                        root: state.root.clone(),
                        version: row.key.clone(),
                        name: row.name.clone(),
                    };
                    self.mode = Mode::Normal;
                    self.say(Tone::Plain, control.doing_words(), now);
                    return vec![Command::Control(control)];
                }
            }
            _ => {}
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests;
