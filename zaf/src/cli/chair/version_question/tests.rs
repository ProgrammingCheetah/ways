use std::time::{Duration, Instant, SystemTime};

use super::*;
use crate::app::chair::load::{Had, Load};
use crate::app::epic::EpicError;
use crate::cli::chair::support;
use crate::domain::{BodyHash, EpicStage, TicketBody};
use crate::ports::PortError;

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
        question: version_question(&ask.version, &[], Came::FromAKey),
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
    let question = version_question(&version(), &epics, Came::FromAKey);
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
    let question = version_question(&version(), &[], Came::FromAKey);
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
