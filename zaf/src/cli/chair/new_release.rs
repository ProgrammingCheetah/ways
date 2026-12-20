//! New Release in the chair (0.6.6 D33): the last line of Waiting on You, which Enter on it, or
//! `N` from anywhere, makes through `new_release`; once a read shows the release, the cursor goes
//! to its Understanding line, where Enter (or `o`) opens it. The chair adds no rule of its own:
//! whether a release is made or the one not archived handed back is `new_release`'s.

use std::time::Instant;

use super::layout::PaneId;
use super::model::{Chair, Command};
use super::panes::{self, Tone};
use crate::app::chair::ReleaseVersion;
use crate::app::hub::next::NextKind;
use crate::app::releases::NewRelease;

/// What `N` says while a New Release is being made.
const MAKING: &str = "a New Release is being made: N makes no other meanwhile";

/// The release New Release gave, whose Understanding line the cursor waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnderstandingWait {
    /// The release's key.
    key: ReleaseVersion,
    /// Whether the last read listed the release with no line for it.
    missed: bool,
}

impl UnderstandingWait {
    fn on(key: &ReleaseVersion) -> Self {
        Self {
            key: key.clone(),
            missed: false,
        }
    }
}

impl Chair {
    /// Asks for a New Release in the project on screen, once its first fresh read is in. While
    /// one is being made, `N` asks for no other and says so: two quick presses make one.
    pub(super) fn new_release(&mut self, now: Instant) -> Vec<Command> {
        if self.waits_for_fresh_read(now) {
            return Vec::new();
        }
        if self.making_release {
            self.say(Tone::Plain, MAKING, now);
            return Vec::new();
        }
        self.making_release = true;
        self.say(Tone::Plain, "making a New Release…", now);
        vec![Command::NewRelease(self.project.root.clone())]
    }

    /// `new_release` ended with `made`: it is said, and the project is read again; the cursor
    /// goes to the release's Understanding line once that read shows it.
    pub fn release_made(
        &mut self,
        made: &Result<NewRelease, String>,
        now: Instant,
    ) -> Vec<Command> {
        self.making_release = false;
        match made {
            Ok(NewRelease::Made(key)) => {
                self.say(
                    Tone::Done,
                    "New Release made: its Understanding is due",
                    now,
                );
                self.to_understanding = Some(UnderstandingWait::on(key));
            }
            Ok(NewRelease::There(key)) => {
                let words = "New Release is there already: no other was made";
                self.say(Tone::Plain, words, now);
                self.to_understanding = Some(UnderstandingWait::on(key));
            }
            Err(why) => {
                self.say(Tone::Failed, format!("no New Release was made: {why}"), now);
            }
        }
        vec![Command::ReadNow]
    }

    /// After a read: the cursor goes to the Understanding line of the release New Release gave,
    /// when the read shows that line, and the wait ends there.
    ///
    /// One read is not one moment: Waiting on You is read from the board before Releases is read
    /// from the folders, so a read may list the release with no line yet. The wait gives up only
    /// where no line can come: the release's row says no phase is due, or a second read in a row
    /// lists it with none.
    pub(super) fn go_to_understanding(&mut self) {
        let Some(wait) = self.to_understanding.clone() else {
            return;
        };
        let Some(state) = self.shown() else {
            return;
        };
        let line = state.inbox.iter().position(|item| {
            item.kind == NextKind::Phase
                && panes::inbox::flagged(item).is_none()
                && panes::phase::version_of(item).as_ref() == Some(&wait.key)
        });
        if let Some(at) = line {
            self.to_understanding = None;
            self.set_focus(PaneId::Inbox);
            self.cursor.inbox = at;
            return;
        }
        // A read that does not list it began before the release was made.
        let Some(row) = state.releases.iter().find(|row| row.key == wait.key) else {
            return;
        };
        self.to_understanding = (row.phase_is_due() && !wait.missed).then_some(UnderstandingWait {
            missed: true,
            ..wait
        });
    }
}

#[cfg(test)]
mod tests;
