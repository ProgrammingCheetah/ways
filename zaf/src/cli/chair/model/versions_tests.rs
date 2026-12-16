//! The Epics pane's two switches: the title says what they hide, and `h` reads the archived
//! versions' closed epics once (design 0.6.5, D30).

use super::{Chair, Command};
use crate::app::chair::look::{Look, Looked};
use crate::app::chair::{ReleaseVersion, VersionView};
use crate::app::release::Phase;
use crate::cli::chair::keys::Key;
use crate::cli::chair::layout::PaneId;
use crate::cli::chair::panes::{Pane, epics::Epics};
use crate::cli::chair::support::{chair, start};
use crate::domain::{ArchivedBy, ClosedEpic, TicketId, VersionState};

fn with_versions() -> Chair {
    let mut chair = chair((80, 24));
    let mut state = chair.project.state.clone().expect("read");
    state.versions = vec![
        VersionView {
            version: ReleaseVersion::from("0.5.1"),
            state: VersionState::Archived(ArchivedBy::Release),
            phase: Phase::Nothing,
            current: false,
            unsigned: Vec::new(),
        },
        VersionView {
            version: ReleaseVersion::from("0.5.2"),
            state: VersionState::Active,
            phase: Phase::Nothing,
            current: true,
            unsigned: Vec::new(),
        },
    ];
    chair.project.state = Some(state);
    chair.set_focus(PaneId::Epics);
    chair
}

fn title(chair: &Chair) -> String {
    let state = chair.shown();
    Epics.title(&chair.view(state.as_ref(), PaneId::Epics)).text
}

#[test]
fn epics_title_says_what_is_hidden() {
    let mut chair = with_versions();
    let now = start();
    assert!(
        title(&chair).ends_with("archived hidden"),
        "{}",
        title(&chair)
    );
    chair.key(Key::Char('h'), now);
    assert!(!title(&chair).contains("hidden"), "{}", title(&chair));
    chair.key(Key::Char('c'), now);
    assert!(title(&chair).ends_with("only the current version"));
}

#[test]
fn archived_closed_epics_are_read_only_when_h_is_first_pressed() {
    let mut chair = with_versions();
    let now = start();
    let asked = Command::Look(Look::ArchivedClosed(vec![ReleaseVersion::from("0.5.1")]));
    assert_eq!(chair.key(Key::Char('h'), now), vec![asked]);
    // Hiding and showing again reads nothing more.
    assert!(chair.key(Key::Char('h'), now).is_empty());
    assert!(chair.key(Key::Char('h'), now).is_empty());
    chair.looked(Looked::ArchivedClosed(Ok(vec![ClosedEpic {
        id: TicketId::from(90),
        title: "old".to_owned(),
        version: ReleaseVersion::from("0.5.1"),
    }])));
    let shown = chair.shown().expect("state");
    assert!(shown.epic(TicketId::from(90)).is_some());
}
