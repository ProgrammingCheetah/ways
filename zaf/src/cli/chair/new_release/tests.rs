use crate::app::chair::gatherer::GatherEvent;
use crate::app::chair::{ChairState, InboxItem, ReleaseRow, ReleaseVersion};
use crate::app::hub::next::NextKind;
use crate::app::releases::NewRelease;
use crate::cli::chair::keys::Key;
use crate::cli::chair::layout::PaneId;
use crate::cli::chair::model::{Chair, Command, Mode};
use crate::cli::chair::palette;
use crate::cli::chair::panes::phase::PhaseCommand;
use crate::cli::chair::support::{chair, root, start, ways};

const ID: &str = "01a3185c-5000-7bab-abab-abababababab";

/// ways as read, New Release ending Waiting on You, with one release in Releases.
fn read() -> ChairState {
    let mut state = ways();
    state.inbox.push(InboxItem::new_release());
    state.releases = vec![row("0.5.3", "0.5.3")];
    state
}

fn row(key: &str, name: &str) -> ReleaseRow {
    ReleaseRow {
        key: ReleaseVersion::from(key),
        name: name.to_owned(),
        label: None,
        out: false,
        active: true,
        standing: "understanding due".to_owned(),
        folder: Some(format!(".teams/releases/{key}")),
        current: false,
        unnumbered: false,
        number: None,
    }
}

/// The title of the release `ID`'s Understanding line: the release as shown, never its key.
const UNDERSTANDING_LINE: &str = "Release New Release: its Understanding is due";

/// The read after New Release made the release `ID`: its Understanding line due, before New
/// Release, named as shown with its key in a field of its own, and its row in Releases.
fn made() -> ChairState {
    let mut state = read();
    let at = state.inbox.len() - 1;
    state.inbox.insert(
        at,
        InboxItem {
            kind: NextKind::Phase,
            title: UNDERSTANDING_LINE.to_owned(),
            blocks: 0,
            how: "Run the session and sign the document it leaves.".to_owned(),
            command: Some(format!("cd /srv/ways && zaf begin --version {ID}")),
            link: None,
            number: None,
            question: None,
            release: Some(ReleaseVersion::from(ID)),
        },
    );
    state.releases.push(row(ID, "New Release"));
    state
}

fn opened() -> Chair {
    let mut chair = chair((100, 30));
    chair.gathered(GatherEvent::Gathered(Box::new(read())));
    chair
}

fn selected(chair: &Chair) -> InboxItem {
    let state = chair.shown().expect("read");
    state.inbox[chair.cursor.inbox].clone()
}

#[test]
fn enter_on_new_release_moves_to_its_understanding() {
    let mut chair = opened();
    let now = start();
    let last = chair.shown().expect("read").inbox.len() - 1;
    for _ in 0..last {
        chair.key(Key::Char('j'), now);
    }
    assert_eq!(selected(&chair), InboxItem::new_release());

    let commands = chair.key(Key::Enter, now);
    assert_eq!(commands, [Command::NewRelease(root())]);

    let made_key = ReleaseVersion::from(ID);
    let commands = chair.release_made(&Ok(NewRelease::Made(made_key.clone())), now);
    assert_eq!(commands, [Command::ReadNow]);

    // A read begun before the release was made does not list it: the cursor waits.
    chair.set_focus(PaneId::Epics);
    chair.gathered(GatherEvent::Gathered(Box::new(read())));
    assert_eq!(chair.focus, PaneId::Epics);

    chair.gathered(GatherEvent::Gathered(Box::new(made())));
    assert_eq!(chair.focus, PaneId::Inbox);
    assert_eq!(selected(&chair).title, UNDERSTANDING_LINE);

    // Enter there opens it.
    let commands = chair.key(Key::Enter, now);
    assert!(
        matches!(
            commands.as_slice(),
            [Command::Phase(PhaseCommand::Start { version, deliverable: None, .. })]
                if *version == made_key
        ),
        "{commands:?}"
    );

    // Only once: a later read leaves the cursor where the Engineer puts it.
    let mut chair = opened();
    chair.release_made(&Ok(NewRelease::There(made_key)), now);
    chair.gathered(GatherEvent::Gathered(Box::new(made())));
    chair.set_focus(PaneId::Epics);
    chair.gathered(GatherEvent::Gathered(Box::new(made())));
    assert_eq!(chair.focus, PaneId::Epics);
}

#[test]
fn n_makes_a_new_release_from_anywhere() {
    let now = start();
    for pane in [
        PaneId::Inbox,
        PaneId::Problems,
        PaneId::Now,
        PaneId::Epics,
        PaneId::Detail,
        PaneId::Live,
    ] {
        let mut chair = opened();
        chair.set_focus(pane);
        assert_eq!(
            chair.key(Key::Char('N'), now),
            [Command::NewRelease(root())],
            "N in {pane:?}"
        );
    }

    // In Releases, it leaves the box for New Release.
    let mut chair = opened();
    chair.key(Key::Char('V'), now);
    assert!(matches!(chair.mode, Mode::Releases(_)));
    assert_eq!(
        chair.key(Key::Char('N'), now),
        [Command::NewRelease(root())]
    );
    assert_eq!(chair.mode, Mode::Normal);

    // The palette names it.
    let entry = palette::entries()
        .find(|entry| entry.key == "N")
        .expect("N is listed");
    assert_eq!(entry.name, "New Release");

    // Refused, it says why.
    chair.release_made(&Err("refused inside planning instance 1".to_owned()), now);
    let said = chair.note.as_ref().map(|note| note.words.clone());
    assert_eq!(
        said.as_deref(),
        Some("no New Release was made: refused inside planning instance 1")
    );
}

#[test]
fn n_twice_makes_one_new_release() {
    let mut chair = opened();
    let now = start();
    assert_eq!(
        chair.key(Key::Char('N'), now),
        [Command::NewRelease(root())]
    );

    // While it is being made, N makes no other and says so.
    assert_eq!(chair.key(Key::Char('N'), now), []);
    let said = chair.note.as_ref().map(|note| note.words.clone());
    assert_eq!(
        said.as_deref(),
        Some("a New Release is being made: N makes no other meanwhile")
    );

    // Once it is made, or refused, N asks again.
    let key = ReleaseVersion::from(ID);
    chair.release_made(&Ok(NewRelease::Made(key)), now);
    assert_eq!(
        chair.key(Key::Char('N'), now),
        [Command::NewRelease(root())]
    );
    chair.release_made(&Err("refused".to_owned()), now);
    assert_eq!(
        chair.key(Key::Char('N'), now),
        [Command::NewRelease(root())]
    );
}

#[test]
fn releases_has_no_new_number() {
    let mut chair = opened();
    let now = start();
    chair.key(Key::Char('V'), now);
    let open = chair.mode.clone();
    assert!(matches!(open, Mode::Releases(_)));

    // No key in the box types a number: `+`, a digit or a dot does nothing.
    for key in [
        Key::Char('+'),
        Key::Char('0'),
        Key::Char('.'),
        Key::Char('7'),
    ] {
        assert_eq!(chair.key(key, now), [], "{key:?}");
        assert_eq!(chair.mode, open, "{key:?}");
        assert!(!chair.questions.is_up(), "{key:?} asks nothing");
    }
    let hints: Vec<&str> = chair.hints().iter().map(|hint| hint.key).collect();
    assert!(!hints.iter().any(|key| key.contains('+')), "{hints:?}");
    assert!(hints.contains(&"N"), "{hints:?}");

    // Nor does `+` outside it.
    chair.key(Key::Esc, now);
    assert_eq!(chair.key(Key::Char('+'), now), []);
    assert_eq!(chair.mode, Mode::Normal);
}

/// A read that raced the new release: Releases lists it, with `standing`, but Waiting on You was
/// read before its folder was there, so it has no line for it.
fn raced(standing: &str) -> ChairState {
    let mut state = read();
    state.releases.push(ReleaseRow {
        standing: standing.to_owned(),
        ..row(ID, "New Release")
    });
    state
}

#[test]
fn a_read_that_lists_the_release_before_its_line_keeps_the_cursor_waiting() {
    let now = start();
    let key = ReleaseVersion::from(ID);
    let on_line =
        |chair: &Chair| chair.focus == PaneId::Inbox && selected(chair).title == UNDERSTANDING_LINE;

    // The racing read moves nothing and ends nothing; the next read's line takes the cursor.
    let mut chair = opened();
    chair.release_made(&Ok(NewRelease::Made(key.clone())), now);
    chair.set_focus(PaneId::Epics);
    chair.gathered(GatherEvent::Gathered(Box::new(raced("understanding due"))));
    assert_eq!(chair.focus, PaneId::Epics);
    assert!(chair.to_understanding.is_some(), "still waiting");
    chair.gathered(GatherEvent::Gathered(Box::new(made())));
    assert!(on_line(&chair));
    assert!(chair.to_understanding.is_none());

    // Its row saying no phase is due ends the wait: no line can come.
    let mut chair = opened();
    chair.release_made(&Ok(NewRelease::There(key.clone())), now);
    chair.set_focus(PaneId::Epics);
    chair.gathered(GatherEvent::Gathered(Box::new(raced("epics"))));
    assert!(chair.to_understanding.is_none());
    chair.gathered(GatherEvent::Gathered(Box::new(made())));
    assert_eq!(chair.focus, PaneId::Epics);

    // So does a second read in a row that lists it with no line.
    let mut chair = opened();
    chair.release_made(&Ok(NewRelease::Made(key)), now);
    chair.set_focus(PaneId::Epics);
    for _ in 0..2 {
        chair.gathered(GatherEvent::Gathered(Box::new(raced("understanding due"))));
    }
    assert!(chair.to_understanding.is_none());
    chair.gathered(GatherEvent::Gathered(Box::new(made())));
    assert_eq!(chair.focus, PaneId::Epics);
}
