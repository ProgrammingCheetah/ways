use super::{Cursor, first_shown, step};
use crate::cli::chair::keys::Key;
use crate::cli::chair::support::ways;

#[test]
fn the_window_follows_the_selection() {
    assert_eq!(first_shown(0, 5), 0);
    assert_eq!(first_shown(4, 5), 0);
    assert_eq!(first_shown(5, 5), 1);
    assert_eq!(first_shown(9, 0), 0);
}

#[test]
fn a_step_stays_inside_the_list() {
    assert_eq!(step(Key::Char('j'), 0, 3), Some(1));
    assert_eq!(step(Key::Down, 2, 3), Some(2));
    assert_eq!(step(Key::Up, 0, 3), Some(0));
    assert_eq!(step(Key::Char('k'), 2, 3), Some(1));
    assert_eq!(step(Key::Char('j'), 0, 0), Some(0));
    assert_eq!(step(Key::Enter, 1, 3), None);
}

#[test]
fn a_cursor_is_brought_back_inside_a_smaller_state() {
    let mut cursor = Cursor {
        inbox: 9,
        problem: 9,
        running: 9,
        epic: 1,
        ticket: 9,
        ..Cursor::default()
    };

    cursor.clamp(&ways());

    assert_eq!(
        (
            cursor.inbox,
            cursor.problem,
            cursor.running,
            cursor.epic,
            cursor.ticket
        ),
        (2, 1, 0, 1, 1)
    );
}

mod load {
    use std::time::SystemTime;

    use ratatui::text::Line;

    use super::super::{Looks, Pane, View};
    use crate::app::chair::ChairState;
    use crate::app::chair::load::{Had, Load};
    use crate::cli::chair::panes::{Cursor, epics::Epics, inbox::Inbox, now::Now};
    use crate::cli::chair::support::ways;
    use crate::cli::chair::theme::Theme;

    fn text(lines: &[Line<'_>]) -> String {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// What each of the three panes draws over `state` read as `load`.
    fn drawn(state: Option<&ChairState>, load: &Load) -> [String; 3] {
        let cursor = Cursor::default();
        let looks = Looks::default();
        let view = View {
            state,
            project: "ways",
            theme: Theme::new(false),
            focused: true,
            frame: 0,
            cursor: &cursor,
            answer: None,
            session: None,
            looks: &looks,
            load,
        };
        [
            text(&Epics.body(&view, 100, 20)),
            text(&Inbox.body(&view, 100, 20)),
            text(&Now.body(&view, 100, 20)),
        ]
    }

    fn empty() -> ChairState {
        let mut state = ways();
        state.epics.clear();
        state.inbox.clear();
        state.bookkeeper.questions.clear();
        state.now.running.clear();
        state
    }

    const SAYINGS: [&str; 3] = ["no epic is open", "nothing waits on you", "nothing running"];

    #[test]
    fn chair_says_it_is_loading_before_the_first_read() {
        for pane in drawn(None, &Load::Loading) {
            assert!(pane.contains("reading ways"), "{pane}");
            assert!(SAYINGS.iter().all(|said| !pane.contains(said)), "{pane}");
        }
    }

    #[test]
    fn empty_section_is_said_only_after_a_fresh_read() {
        let at = SystemTime::UNIX_EPOCH;
        let state = empty();
        let fresh = drawn(Some(&state), &Load::Fresh { at });
        for (pane, said) in fresh.iter().zip(SAYINGS) {
            assert!(pane.contains(said), "{pane}");
        }
        for load in [
            Load::Loading,
            Load::LastKnown { at },
            Load::Failed {
                why: "the board is down".to_owned(),
                had: Had::LastKnown { at },
            },
        ] {
            for (pane, said) in drawn(Some(&state), &load).iter().zip(SAYINGS) {
                assert!(!pane.contains(said), "{load:?}: {pane}");
            }
        }
        // A last-known section with something in it is drawn as it was.
        let full = ways();
        let last = drawn(Some(&full), &Load::LastKnown { at });
        assert!(SAYINGS.iter().all(|said| !last[0].contains(said)));
        assert!(!last[0].contains("reading ways"), "{}", last[0]);
    }
}

mod start_step {
    use std::time::SystemTime;

    use ratatui::text::Line;

    use super::super::{Looks, Pane, View};
    use crate::app::chair::load::Load;
    use crate::app::chair::start_view;
    use crate::app::spawn::start_record::{self, StartEnd, StartRecord, StartStep};
    use crate::cli::chair::panes::{Cursor, now::Now};
    use crate::cli::chair::support::ways;
    use crate::cli::chair::theme::Theme;
    use crate::domain::{ReleaseVersion, TestName};
    use crate::ports::Holder;

    /// What the Now pane draws after a record is written and read back from a state folder, as
    /// the chair gathers it.
    fn drawn(step: StartStep, end: Option<StartEnd>) -> String {
        let folder = tempfile::tempdir().expect("folder");
        let record = StartRecord {
            version: ReleaseVersion::from("0.6.5"),
            // A process that is not running: a record with no end reads as died.
            process: Holder {
                pid: u32::MAX - 1,
                start: "1".to_owned(),
            },
            step,
            since: SystemTime::UNIX_EPOCH,
            end,
        };
        start_record::write(folder.path(), &record).expect("written");
        let read = start_record::read(folder.path()).expect("read");
        let mut state = ways();
        state.now.start = Some(start_view(&read));
        let (cursor, looks, load) = (Cursor::default(), Looks::default(), Load::Loading);
        let view = View {
            state: Some(&state),
            project: "ways",
            theme: Theme::new(false),
            focused: true,
            frame: 0,
            cursor: &cursor,
            answer: None,
            session: None,
            looks: &looks,
            load: &load,
        };
        Now.body(&view, 100, 20)
            .iter()
            .map(|line: &Line<'_>| {
                line.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn now_pane_shows_the_start_step() {
        assert!(drawn(StartStep::Up, Some(StartEnd::Up)).contains("start: up"));
        let refused = drawn(
            StartStep::CheckingBase,
            Some(StartEnd::Refused {
                why: "the base is red".to_owned(),
                failing: vec![TestName::from("it_works".to_owned())],
                output: None,
            }),
        );
        assert!(
            refused.contains("start refused: the base is red (it_works)"),
            "{refused}"
        );
        let died = drawn(StartStep::PlacingPapers, None);
        assert!(died.contains("died while placing the papers"), "{died}");
    }
}
