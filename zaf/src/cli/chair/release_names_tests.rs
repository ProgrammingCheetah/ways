//! A release labelled before it has a number is shown by its label wherever the chair names a
//! release (0.6.6 D9), never by its UUID key, which stays what the chair acts on; a release
//! numbered before labels reads as it did.

use std::time::{Duration, Instant};

use ratatui::text::Line;

use super::build::{self, Ask};
use super::keys::Key;
use super::layout::PaneId;
use super::modal::Came;
use super::model::{Chair, Command};
use super::panes::detail::Detail;
use super::panes::epics::Epics;
use super::panes::{DetailView, Pane};
use super::pings::{Notice, Ping, pings};
use super::support::{STEADIER, chair, release_row, steadier, ways};
use super::version_question::version_question;
use crate::app::chair::look::VersionRead;
use crate::app::chair::{ChairState, ReleaseVersion, WatchView};
use crate::app::epic::sign_version::VersionSigned;
use crate::domain::{BodyHash, EpicStage, TicketBody, TicketId};

fn key() -> ReleaseVersion {
    ReleaseVersion::from(STEADIER)
}

/// The chair over `state`, read.
fn over(state: ChairState) -> Chair {
    let mut chair = chair((160, 40));
    chair.gathered(crate::app::chair::gatherer::GatherEvent::Gathered(
        Box::new(state),
    ));
    chair
}

/// No scheduler runs.
fn idle(state: &mut ChairState) {
    state.now.watch = Some(WatchView {
        running: false,
        pid: None,
        version: None,
        end: None,
    });
}

fn text(lines: &[Line<'_>]) -> String {
    lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The chair drawn into a buffer of its size, as text rows.
fn drawn(chair: &Chair, now: Instant) -> Vec<String> {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    let (columns, rows) = chair.size;
    let area = Rect::new(0, 0, columns, rows);
    let mut buffer = Buffer::empty(area);
    let wall = ways().gathered_at + Duration::from_secs(7);
    super::draw::draw_into(chair, &mut buffer, area, now, wall);
    (0..rows)
        .map(|y| (0..columns).map(|x| buffer[(x, y)].symbol()).collect())
        .collect()
}

#[test]
fn sign_box_names_a_labelled_release() {
    let mut state = steadier();
    for epic in &mut state.epics {
        epic.stage = EpicStage::Unsigned;
    }
    let mut chair = over(state);
    let now = Instant::now();
    let body = BodyHash::of(&TicketBody::from("the text"));
    chair.version_read(
        VersionRead {
            version: key(),
            epics: vec![(TicketId::from(224), Ok(("one".to_owned(), body)))],
        },
        now,
    );
    let (question, ..) = chair.questions.shown().expect("the box asks");
    assert_eq!(question.title, "Sign the epics of Steadier build");

    // Its yes signs the release by its key.
    let commands = chair.key(Key::Char('y'), now);
    let [Command::SignVersion(signing)] = commands.as_slice() else {
        panic!("a yes signs: {commands:?}");
    };
    assert_eq!(signing.version, key());

    let result = VersionSigned {
        signed: vec![TicketId::from(224)],
        changed: Vec::new(),
        failed: Vec::new(),
    };
    chair.version_signed(&key(), &Ok(result), now);
    let said = chair.note.as_ref().map(|note| note.words.clone());
    assert_eq!(said.as_deref(), Some("Steadier build: signed #224"));

    // A release numbered before labels keeps its title.
    let numbered = version_question("0.5.2", &[], Came::FromAKey);
    assert_eq!(numbered.title, "Sign the epics of 0.5.2");
}

#[test]
fn build_picker_names_each_release() {
    let mut state = steadier();
    idle(&mut state);
    state.epics[1].release = Some(ReleaseVersion::from("0.5.3"));

    let ask = build::start(&state).expect("something to ask");
    let Ask::Version {
        versions, names, ..
    } = &ask
    else {
        panic!("which version: {ask:?}");
    };
    assert_eq!(*versions, [key(), ReleaseVersion::from("0.5.3")]);
    assert_eq!(*names, ["Steadier build", "0.5.3"]);

    let question = build::question(&ask).expect("the box asks");
    let words: Vec<String> = question
        .keys
        .iter()
        .map(|key| key.words.to_string())
        .collect();
    assert_eq!(words, ["Steadier build", "0.5.3"]);
    let spans: String = build::spans(&ask, chair((80, 24)).theme)
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    assert!(spans.contains("1 Steadier build  2 0.5.3"), "{spans}");
    assert!(!spans.contains(STEADIER), "{spans}");
}

#[test]
fn epics_pane_title_names_a_labelled_release() {
    let chair = over(steadier());
    let state = chair.shown();
    let title = Epics.title(&chair.view(state.as_ref(), PaneId::Epics)).text;
    assert_eq!(title, "Epics of Steadier build, archived hidden");

    let chair = over(ways());
    let state = chair.shown();
    let title = Epics.title(&chair.view(state.as_ref(), PaneId::Epics)).text;
    assert_eq!(title, "Epics of 0.5.2, archived hidden");
}

#[test]
fn epic_detail_names_a_labelled_release_and_says_its_number_is_due() {
    let detail = |state: ChairState| {
        let mut chair = over(state);
        chair.cursor.detail = DetailView::Epic;
        let state = chair.shown();
        text(&Detail.body(&chair.view(state.as_ref(), PaneId::Detail), 200, 40))
    };
    let mut state = steadier();
    state.now.watch = None;

    let page = detail(state.clone());
    assert!(page.contains("· release Steadier build"), "{page}");
    assert!(
        page.contains("Every epic of Steadier build is signed: its number is due."),
        "{page}"
    );
    assert!(!page.contains("b starts the build"), "{page}");
    assert!(!page.contains(STEADIER), "{page}");

    // Once numbered, b builds it.
    state.releases = vec![release_row(STEADIER, "0.6.7 Steadier build", false)];
    let page = detail(state);
    assert!(
        page.contains("Every epic of 0.6.7 Steadier build is signed: b starts the build."),
        "{page}"
    );
}

#[test]
fn phase_pane_names_a_labelled_release() {
    let mut chair = over(steadier());
    let now = Instant::now();
    chair.key(Key::Char('o'), now);
    let rows = drawn(&chair, now);
    assert!(
        rows.iter()
            .any(|row| row.contains("starting the phase of Steadier build…")),
        "{rows:#?}"
    );
    assert!(
        rows.iter().any(|row| row.contains("Steadier build")
            && row.contains("claude")
            && !row.contains(STEADIER)),
        "{rows:#?}"
    );
    assert!(rows.iter().all(|row| !row.contains(STEADIER)), "{rows:#?}");
}

#[test]
fn now_and_waiting_on_you_name_a_labelled_release() {
    let chair = over(steadier());
    let rows = drawn(&chair, Instant::now());
    assert!(
        rows.iter()
            .any(|row| row.contains("▶ Steadier build design due")),
        "{rows:#?}"
    );
    assert!(
        rows.iter()
            .any(|row| row.contains("Release Steadier build")),
        "{rows:#?}"
    );
    assert!(rows.iter().all(|row| !row.contains(STEADIER)), "{rows:#?}");
}

#[test]
fn a_finished_labelled_release_pings_by_its_label() {
    let previous = steadier();
    let mut next = previous.clone();
    for epic in &mut next.epics {
        epic.stage = EpicStage::Done;
        epic.done = epic.total;
    }
    let notice = Notice {
        title: "zaf · ways".to_owned(),
        body: "Release Steadier build: every epic is done".to_owned(),
    };
    assert_eq!(
        pings(Some(&previous), &next),
        [Ping::Bell, Ping::Notify(notice)]
    );
}

#[test]
fn signing_the_last_epic_says_what_is_next_by_the_release_as_shown() {
    use crate::app::chair::{ChairAction, Outcome, Signing};
    let mut chair = over(steadier());
    let now = Instant::now();
    let action = ChairAction::Sign(Signing {
        root: chair.project.root.clone(),
        epic: TicketId::from(224),
        version: Some(key()),
        last: true,
    });
    let outcome = Outcome::Signed {
        epic: TicketId::from(224),
        already: false,
        builds: Some(key()),
    };
    chair.written(&action, &outcome, now);
    let said = chair.note.as_ref().map(|note| note.words.clone());
    assert_eq!(
        said.as_deref(),
        Some("epic #224 signed; every epic of Steadier build is signed: its number is due")
    );
    // Read alone, with no release listed, the line names the key as before.
    assert_eq!(
        outcome.line(),
        format!("epic #224 signed; every epic of {STEADIER} is signed: b starts the build")
    );
}

/// A rename changes the title of every line about the release, and none of them is new: no bell,
/// no notification. A flag on the same release is new, told from its phase line by its command.
#[test]
fn a_rename_pings_nothing() {
    use crate::app::chair::InboxItem;
    use crate::app::hub::next::NextKind;

    let line = |kind: NextKind, title: &str, command: Option<&str>| InboxItem {
        kind,
        title: title.to_owned(),
        blocks: 2,
        how: String::new(),
        command: command.map(str::to_owned),
        link: None,
        number: None,
        question: None,
        release: Some(key()),
    };
    let number = format!("zaf release number {STEADIER}");
    let mut before = steadier();
    before.inbox.push(line(
        NextKind::Sign,
        "Ready to Sign: Steadier build (2 epics)",
        None,
    ));
    before.inbox.push(line(
        NextKind::Number,
        "Give Steadier build its number",
        Some(&number),
    ));

    let mut after = before.clone();
    after.releases = vec![release_row(STEADIER, "Faster build", true)];
    for item in &mut after.inbox {
        item.title = item.title.replace("Steadier build", "Faster build");
    }
    assert!(
        after
            .inbox
            .iter()
            .any(|item| item.title.contains("Faster build")),
        "the rename shows"
    );
    assert_eq!(pings(Some(&before), &after), [], "a rename is no new item");

    let flag = format!("cd /srv/ways && zaf begin --version {STEADIER} --phase understanding");
    after.inbox.push(line(
        NextKind::Phase,
        "Release Faster build: the objectives flags DL3 as unclear",
        Some(&flag),
    ));
    let notice = Notice {
        title: "zaf · ways".to_owned(),
        body: "Release Faster build: the objectives flags DL3 as unclear".to_owned(),
    };
    assert_eq!(
        pings(Some(&before), &after),
        [Ping::Bell, Ping::Notify(notice)]
    );
}

/// The last signature of a release, waiting to be written, names the release as shown and what
/// follows: its number when it has none, the build once it has one. The status line reads it.
#[test]
fn the_last_signature_waiting_names_the_release_and_what_follows() {
    use super::model::Status;
    use crate::app::chair::{ChairAction, Signing};

    let mut chair = over(steadier());
    let now = Instant::now();
    let action = ChairAction::Sign(Signing {
        root: chair.project.root.clone(),
        epic: TicketId::from(224),
        version: Some(key()),
        last: true,
    });
    chair.pending.push(action.clone(), now);
    chair.note = None;
    let Status::Pending { words, .. } = chair.status(now) else {
        panic!("the signature waits");
    };
    assert_eq!(
        words,
        "epic #224 signed, the last of Steadier build: then its number is due"
    );

    let mut numbered = steadier();
    numbered.releases = vec![release_row(STEADIER, "0.6.7 Steadier build", false)];
    assert_eq!(
        action.done_words(Some(&numbered)),
        "epic #224 signed, the last of 0.6.7 Steadier build: then b starts the build"
    );
    // Before a read: its key, then the build.
    assert_eq!(
        action.done_words(None),
        format!("epic #224 signed, the last of {STEADIER}: then b starts the build")
    );
}

/// What `b`, `A`, `B` and `t` ask and say name the release as shown; the controls carry the key.
#[test]
fn the_build_controls_name_a_labelled_release() {
    use super::build::Control;

    let mut state = steadier();
    idle(&mut state);
    let ask = build::start(&state).expect("b asks");
    let Ask::Confirm { words, control, .. } = &ask else {
        panic!("b asks to start: {ask:?}");
    };
    assert_eq!(
        words,
        "Start the build of Steadier build? It runs on after zaf closes."
    );
    assert_eq!(
        control.doing_words(),
        "starting the build of Steadier build…"
    );
    assert_eq!(control.not_words(), "the build was not started");
    assert!(
        matches!(control, Control::StartBuild { version, .. } if *version == key()),
        "the control starts the key: {control:?}"
    );

    let ask = build::archive(&state, state.epics.first()).expect("A asks");
    let question = build::question(&ask).expect("in the box");
    let lines: Vec<String> = question
        .lines
        .iter()
        .map(|line| line.iter().map(|(_, text)| text.to_string()).collect())
        .collect();
    assert_eq!(lines[0], "Archive Steadier build?");
    let spans: String = build::spans(&ask, chair((80, 24)).theme)
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    assert!(
        spans.contains("Archive Steadier build? This is final."),
        "{spans}"
    );
    let super::build::Answered::Run(archive) = build::answer(&ask, Key::Char('y')) else {
        panic!("y archives");
    };
    assert_eq!(archive.doing_words(), "archiving Steadier build…");
    assert!(
        matches!(&archive, Control::Archive { version, .. } if *version == key()),
        "{archive:?}"
    );

    // A scheduler that builds it, by its key or by the number it was started with.
    for (builds, row, shown) in [
        (
            STEADIER,
            release_row(STEADIER, "Steadier build", true),
            "Steadier build",
        ),
        (
            "0.6.7",
            release_row(STEADIER, "0.6.7 Steadier build", false),
            "0.6.7 Steadier build",
        ),
    ] {
        let mut running = steadier();
        running.releases = vec![row];
        running.now.watch = Some(WatchView {
            running: true,
            pid: Some(4242),
            version: Some(ReleaseVersion::from(builds)),
            end: None,
        });
        let Ok(Ask::Confirm { words, .. }) = build::stop(&running) else {
            panic!("B asks");
        };
        assert_eq!(
            words,
            format!("Stop the scheduler of {shown} (pid 4242) after its tick?")
        );
        let Ok(Ask::Confirm { words, .. }) = build::tick(&running) else {
            panic!("t asks");
        };
        assert_eq!(
            words,
            format!("Ask the scheduler of {shown} for a tick now?")
        );
        assert_eq!(
            build::start(&running),
            Err(format!(
                "a scheduler already builds {shown}; B stops it after its tick"
            ))
        );

        let rows = drawn(&over(running), Instant::now());
        assert!(
            rows[0].contains(&format!("{shown} ")) && rows[0].contains(" building "),
            "the top bar: {}",
            rows[0]
        );
        assert!(
            rows.iter()
                .any(|row| row.contains(&format!("scheduler builds {shown}"))),
            "Now: {rows:#?}"
        );
        assert!(rows.iter().all(|row| !row.contains(STEADIER)), "{rows:#?}");
    }
}

/// The page of a release's phase line is headed by the release as shown, read by the key the line
/// carries: a label may hold a `:`, which the title also uses.
#[test]
fn a_phase_page_is_headed_by_the_release_as_shown() {
    use crate::app::hub::next::NextKind;

    let mut state = steadier();
    state.releases = vec![release_row(STEADIER, "Steadier: build", true)];
    let at = state
        .inbox
        .iter()
        .position(|item| item.kind == NextKind::Phase)
        .expect("a phase line");
    state.inbox[at].title = "Release Steadier: build: its design is due".to_owned();
    let mut chair = over(state);
    chair.cursor.inbox = at;
    chair.cursor.detail = DetailView::Item;
    let shown = chair.shown();
    let title = Detail
        .title(&chair.view(shown.as_ref(), PaneId::Detail))
        .text;
    assert_eq!(title, "Release Steadier: build");
}
