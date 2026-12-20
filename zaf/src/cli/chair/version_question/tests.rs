use std::time::{Duration, Instant, SystemTime};

use super::*;
use crate::app::chair::ChairState;
use crate::app::chair::load::{Had, Load};
use crate::app::chair::look::{Looked, number_offer, unnumbered};
use crate::app::epic::EpicError;
use crate::app::release::ReleaseFolder;
use crate::app::releases::{ReleaseFile, Releases, write_release_file};
use crate::cli::chair::layout::PaneId;
use crate::cli::chair::support;
use crate::composition::Composition;
use crate::domain::{BodyHash, Epic, EpicStage, Label, Signature, TicketBody};
use crate::fakes::{FakeBoard, OWN_LOGIN};
use crate::ports::{Board, PortError};

const LABELLED: &str = "01a3185c-5000-7bab-abab-abababababab";

/// What the look reads for a labelled release whose one epic is signed, beside 0.6.6.
fn number_read() -> NumberRead {
    labelled().0
}

/// [`number_read`], and the releases with no number.
fn labelled() -> (NumberRead, Vec<(ReleaseVersion, String)>) {
    let dir = tempfile::tempdir().expect("a folder");
    let text = "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";
    std::fs::write(dir.path().join(".zaf.toml"), text).expect("a manifest");
    let composition = Composition::load_with_home(dir.path(), None).expect("the project");
    for key in ["0.6.6", LABELLED] {
        let folder = ReleaseFolder::of(dir.path(), composition.manifest(), key);
        folder.ensure().expect("a release folder");
    }
    let file = ReleaseFile {
        label: Some(Label::parse("Steadier build").expect("a label")),
        ..ReleaseFile::default()
    };
    let folder = ReleaseFolder::of(dir.path(), composition.manifest(), LABELLED);
    write_release_file(folder.path(), &file).expect("the release file");
    let releases = Releases::read(
        dir.path(),
        composition.manifest(),
        &composition.state_dir(),
        None,
        None,
    );
    let board = FakeBoard::default();
    let id = TicketId::from(224);
    let body = format!("Release: {LABELLED}\n\nThe text.\n");
    board.add_epic(id, "an epic");
    board.set_body(id, &body);
    let signature = Signature::of(&body.as_str().into(), SystemTime::UNIX_EPOCH);
    board.sign_as(id, OWN_LOGIN, &signature);
    let epics: Vec<Epic> = board.epics().expect("the epics");
    let key = ReleaseVersion::from(LABELLED);
    let read = NumberRead {
        offer: Ok(number_offer(&releases, &epics, &key)),
        version: key,
    };
    (read, unnumbered(&releases))
}

#[test]
fn selected_release_without_a_number_waits_in_waiting_on_you() {
    let (read, unnumbered) = labelled();
    let mut chair = support::chair((120, 40));
    let state = chair.project.state.as_mut().expect("a state");
    let mut epic = state.epics[0].clone();
    epic.release = Some(read.version.clone());
    epic.stage = EpicStage::Signed;
    epic.closed = false;
    state.epics = vec![epic];
    let line = "Number for Steadier build: its epics are signed";
    let lines = |state: &ChairState| {
        let shown = state.with_number_lines(&unnumbered);
        shown.inbox.iter().filter(|item| item.title == line).count()
    };

    // An unsigned epic leaves the release not Selected.
    let mut unsigned = state.clone();
    unsigned.epics[0].stage = EpicStage::Unsigned;
    assert_eq!(lines(&unsigned), 0);
    assert_eq!(lines(state), 1);
    // Once the release has its number it is not listed, and the line is gone.
    assert_eq!(state.with_number_lines(&[]).inbox, state.inbox);

    *state = state.with_number_lines(&unnumbered);
    let found = state.inbox.iter().position(|item| item.title == line);
    chair.cursor.inbox = found.expect("the line");
    chair.set_focus(PaneId::Inbox);
    chair.project.load = Load::Fresh { at: at() };
    let now = Instant::now();
    let commands = chair.key(Key::Enter, now);
    assert_eq!(
        commands,
        [Command::Look(Look::Number(read.version.clone()))]
    );
    chair.number_read(read, now);
    let (question, ..) = chair.questions.shown().expect("the box asks");
    assert_eq!(question.title, "Steadier build");
    assert_eq!(question.came, Came::FromAKey);
}

/// The chair with the number box up, and a time its keys count at.
fn asking() -> (Chair, Instant) {
    let mut chair = support::chair((120, 40));
    let now = Instant::now();
    chair.number_read(number_read(), now);
    (chair, now + Duration::from_secs(5))
}

fn box_text(chair: &Chair) -> String {
    let (question, ..) = chair.questions.shown().expect("the box asks");
    crate::domain::screen::plain(&question.lines)
}

#[test]
fn signing_the_last_epic_asks_the_number() {
    use crate::app::chair::{ChairAction, Outcome, Signing};

    let mut chair = support::chair((120, 40));
    let now = Instant::now();
    let look = Command::Look(Look::Number(version()));

    // One epic signed in its box, the last of its release.
    let action = ChairAction::Sign(Signing {
        root: chair.project.root.clone(),
        epic: TicketId::from(224),
        version: Some(version()),
        last: true,
    });
    let signed = |builds| Outcome::Signed {
        epic: TicketId::from(224),
        already: false,
        builds,
    };
    let commands = chair.written(&action, &signed(Some(version())), now);
    assert!(commands.contains(&look), "{commands:?}");
    let commands = chair.written(&action, &signed(None), now);
    assert!(!commands.contains(&look), "not the last: {commands:?}");

    // All of them signed in the version's box.
    let mut chair = unsigned_pair();
    chair.version_read(read_of(&[(224, "one", "a")]), now);
    let commands = chair.key(Key::Char('y'), now + Duration::from_secs(5));
    assert!(
        matches!(commands.first(), Some(Command::SignVersion(_))),
        "{commands:?}"
    );
    let result = VersionSigned {
        signed: vec![TicketId::from(224)],
        changed: Vec::new(),
        failed: Vec::new(),
    };
    assert_eq!(chair.version_signed(&version(), &Ok(result), now), [look]);

    // What the look reads brings the box up by itself.
    chair.looked(Looked::Number(number_read()));
    let (question, ..) = chair.questions.shown().expect("the box asks");
    assert_eq!(question.title, "Steadier build");
    assert_eq!(question.came, Came::ByItself);
}

#[test]
fn number_box_is_filled_with_the_next_number() {
    let (mut chair, later) = asking();
    let text = box_text(&chair);
    assert!(
        text.contains("All its epics are signed. Its number:"),
        "{text}"
    );
    assert!(text.contains("> 0.6.7_"), "{text}");

    // The field is edited; Enter on an empty one does nothing.
    chair.key(Key::CtrlU, later);
    assert_eq!(chair.key(Key::Enter, later), Vec::new());
    for c in "0.7.01".chars() {
        chair.key(Key::Char(c), later);
    }
    chair.key(Key::Backspace, later);
    assert!(box_text(&chair).contains("> 0.7.0_"));
    let commands = chair.key(Key::Enter, later);
    let [Command::GiveNumber(giving)] = commands.as_slice() else {
        panic!("Enter gives it: {commands:?}");
    };
    assert_eq!(giving.number, "0.7.0");

    // Esc leaves it.
    let (mut chair, later) = asking();
    assert_eq!(chair.key(Key::Esc, later), Vec::new());
    assert!(!chair.questions.is_up());
    assert!(chair.number_ask.is_none());
}

#[test]
fn giving_the_number_starts_no_build() {
    let (mut chair, later) = asking();
    let commands = chair.key(Key::Enter, later);
    let [Command::GiveNumber(giving)] = commands.as_slice() else {
        panic!("the number alone is given: {commands:?}");
    };
    assert_eq!(giving.version.as_str(), LABELLED);
    assert_eq!(giving.number, "0.6.7");

    let commands = chair.number_given(
        &giving.version,
        &Ok("0.6.7 Steadier build".to_owned()),
        later,
    );
    assert_eq!(commands, [Command::ReadNow]);
    assert!(!chair.questions.is_up(), "nothing asks to start a build");
    let note = chair.note.as_ref().expect("a result");
    assert_eq!(note.words, "0.6.7 Steadier build");
}

fn version() -> ReleaseVersion {
    ReleaseVersion::from("0.5.2")
}

fn at() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(60)
}

fn hash(text: &str) -> BodyHash {
    BodyHash::of(&TicketBody::from(text))
}

/// The chair over ways with epics #224 and #226 of 0.5.2 unsigned.
fn unsigned_pair() -> Chair {
    let mut chair = support::chair((120, 40));
    let state = chair.project.state.as_mut().expect("a state");
    for epic in &mut state.epics {
        epic.stage = EpicStage::Unsigned;
    }
    chair
}

fn read_of(texts: &[(u64, &str, &str)]) -> VersionRead {
    VersionRead {
        version: version(),
        epics: texts
            .iter()
            .map(|(id, title, body)| (TicketId::from(*id), Ok(((*title).to_owned(), hash(body)))))
            .collect(),
    }
}

fn yes(chair: &Chair) -> Answered {
    let ask = chair.version_ask.as_ref().expect("a question asked");
    Answered::Chosen {
        question: version_question(&ask.name, &[], Came::FromAKey),
        key: Key::Char('y'),
    }
}

#[test]
fn signing_a_version_waits_for_the_first_fresh_read() {
    let mut chair = unsigned_pair();
    let now = Instant::now();
    let waiting = [
        Load::Loading,
        Load::LastKnown { at: at() },
        Load::Failed {
            why: "the board is down".to_owned(),
            had: Had::LastKnown { at: at() },
        },
    ];
    for load in waiting {
        assert_eq!(chair.ask_version(&version(), &load, now), Vec::new());
        assert!(chair.version_ask.is_none());
        let note = chair.note.as_ref().expect("the status line says why");
        assert!(note.words.contains("first fresh read"), "{}", note.words);
    }
    let commands = chair.ask_version(&version(), &Load::Fresh { at: at() }, now);
    assert_eq!(
        commands,
        [Command::Look(Look::Version(
            version(),
            vec![TicketId::from(224), TicketId::from(226)]
        ))]
    );
}

#[test]
fn version_question_lists_the_epics_by_title() {
    let epics = [
        (TicketId::from(224), "the screens and setup".to_owned()),
        (TicketId::from(226), "begin and the build start".to_owned()),
    ];
    let question = version_question("0.5.2", &epics, Came::FromAKey);
    assert_eq!(question.title, "Sign the epics of 0.5.2");
    let text = crate::domain::screen::plain(&question.lines);
    assert!(text.contains("the screens and setup"), "{text}");
    assert!(text.contains("begin and the build start"), "{text}");
    let keys: Vec<Key> = question.keys.iter().map(|key| key.key).collect();
    assert_eq!(keys, [Key::Char('y'), Key::Esc]);
}

#[test]
fn version_question_takes_the_text_when_it_asks() {
    let mut chair = unsigned_pair();
    chair.version_read(
        read_of(&[(224, "one", "text as asked"), (226, "two", "other")]),
        Instant::now(),
    );
    // The epic is edited after the box asked: nothing read later reaches the yes.
    let edited = hash("text as edited after");
    let commands = chair.version_answered(&yes(&chair));
    let [Command::SignVersion(signing)] = commands.as_slice() else {
        panic!("a yes signs: {commands:?}");
    };
    let first = &signing.shown[0];
    assert_eq!(first.id, TicketId::from(224));
    assert_eq!(first.body, hash("text as asked"));
    assert_ne!(first.body, edited);
    assert!(chair.version_ask.is_none(), "a yes is used once");
}

#[test]
fn version_dismissed_signs_nothing() {
    let mut chair = unsigned_pair();
    chair.version_read(read_of(&[(224, "one", "a")]), Instant::now());
    let question = version_question("0.5.2", &[], Came::FromAKey);
    assert_eq!(
        chair.version_answered(&Answered::Dismissed(question)),
        Vec::new()
    );
    assert!(chair.version_ask.is_none());
}

#[test]
fn version_yes_names_signed_changed_and_refused() {
    let mut chair = unsigned_pair();
    let result = VersionSigned {
        signed: vec![TicketId::from(224)],
        changed: vec![TicketId::from(226)],
        failed: vec![(
            TicketId::from(230),
            EpicError::Board(PortError::Rejected("the board said no".to_owned())),
        )],
    };
    chair.version_signed(&version(), &Ok(result), Instant::now());
    let note = chair.note.as_ref().expect("a result");
    assert!(note.words.contains("signed #224"), "{}", note.words);
    assert!(note.words.contains("left out: #226"), "{}", note.words);
    assert!(note.words.contains("refused #230"), "{}", note.words);
    assert_eq!(note.tone, Tone::Failed);
}

#[test]
fn signing_the_design_brings_up_the_versions_epics() {
    use crate::app::chair::gatherer::GatherEvent;
    use crate::cli::chair::panes::phase::{PhaseEvent, Session};

    let mut chair = unsigned_pair();
    let now = Instant::now();
    let mut session = Session::new(chair.project.root.clone(), version());
    session.phase = Some("design".to_owned());
    chair.phase.session = Some(session);
    chair.phase_event(
        PhaseEvent::Done {
            tone: Tone::Done,
            words: "signed .teams/releases/0.5.2/design.md".to_owned(),
            next: None,
        },
        now,
    );
    assert!(!chair.questions.is_up(), "nothing asks before a fresh read");

    let state = chair.project.state.clone().expect("a state");
    let commands = chair.gathered(GatherEvent::Gathered(Box::new(state.clone())));
    assert!(
        commands.contains(&Command::Look(Look::Version(
            version(),
            vec![TicketId::from(224), TicketId::from(226)]
        ))),
        "{commands:?}"
    );
    chair.version_read(read_of(&[(224, "one", "a"), (226, "two", "b")]), now);
    let came = chair.questions.shown().map(|(question, ..)| question.came);
    assert_eq!(came, Some(Came::ByItself));

    // Dismissed, it does not come up again by itself.
    chair.questions.key(Key::Esc, now + Duration::from_secs(5));
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    assert!(!chair.questions.is_up());
    assert!(chair.phase.sign_epics.is_none());
}
