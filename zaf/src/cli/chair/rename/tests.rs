use std::path::Path;
use std::time::Instant;

use crate::app::chair::gatherer::GatherEvent;
use crate::app::chair::{
    ChairActions, ChairState, InboxItem, NUMBER_COMMAND, ReleaseRow, ReleaseVersion, Renaming,
};
use crate::app::hub::next::NextKind;
use crate::app::release::ReleaseFolder;
use crate::app::releases::{ReleaseFile, read_release_file, write_release_file};
use crate::cli::chair::keys::Key;
use crate::cli::chair::layout::PaneId;
use crate::cli::chair::model::{Chair, Command, Mode, Project};
use crate::cli::chair::palette;
use crate::cli::chair::source::Writes;
use crate::cli::chair::support::{root, start, ways};
use crate::cli::chair::theme::Theme;
use crate::domain::{Label, ReleaseNumber};
use crate::manifest::{Manifest, ProjectName};

const ID: &str = "01a3185c-5000-7bab-abab-abababababab";
const BUILDING: &str = "01a3185c-5001-7bab-abab-abababababab";

fn row(key: &str, name: &str, label: Option<&str>, standing: &str) -> ReleaseRow {
    ReleaseRow {
        key: ReleaseVersion::from(key),
        name: name.to_owned(),
        label: label.map(str::to_owned),
        out: false,
        active: true,
        standing: standing.to_owned(),
        folder: Some(format!(".teams/releases/{key}")),
        current: false,
        unnumbered: false,
        number: None,
    }
}

/// A line of Steadier build, `ID`, its title naming it as shown, its key in a field of its own.
fn line(kind: NextKind, title: String, command: Option<String>) -> InboxItem {
    InboxItem {
        kind,
        title,
        blocks: 0,
        how: String::new(),
        command,
        link: None,
        number: None,
        question: None,
        release: Some(ReleaseVersion::from(ID)),
    }
}

/// ways at `root`, with Steadier build's phase, Ready to Sign and number lines before New
/// Release, and in Releases Steadier build and the building 0.6.7 Labels before numbers.
fn state(root: &Path) -> ChairState {
    let mut state = ways();
    state.root = root.to_owned();
    state.inbox.extend([
        line(
            NextKind::Phase,
            "Release Steadier build: its objectives are due".to_owned(),
            Some(format!("cd /srv/ways && zaf begin --version {ID}")),
        ),
        line(
            NextKind::Sign,
            "Ready to Sign: Steadier build (2 epics)".to_owned(),
            None,
        ),
        line(
            NextKind::Number,
            "Number for Steadier build: its epics are signed".to_owned(),
            Some(format!("{NUMBER_COMMAND}{ID}")),
        ),
        InboxItem::new_release(),
    ]);
    state.releases = vec![
        row(
            ID,
            "Steadier build",
            Some("Steadier build"),
            "objectives due",
        ),
        row(
            BUILDING,
            "0.6.7 Labels before numbers",
            Some("Labels before numbers"),
            "build",
        ),
    ];
    state
}

fn opened(root: &Path) -> Chair {
    let project = Project::new(ProjectName::from("ways"), root.to_owned());
    let mut chair = Chair::new(project, Theme::new(true), (100, 30));
    chair.gathered(GatherEvent::Gathered(Box::new(state(root))));
    chair
}

/// The box's title and the field's line, while a question is up.
fn shown_box(chair: &Chair) -> Option<(String, String)> {
    let (question, ..) = chair.questions.shown()?;
    let field = question.lines.get(1)?;
    let text = field.iter().map(|(_, text)| text.to_string()).collect();
    Some((question.title.clone(), text))
}

fn retype(chair: &mut Chair, text: &str, now: Instant) {
    chair.key(Key::CtrlU, now);
    for c in text.chars() {
        assert_eq!(chair.key(Key::Char(c), now), [], "{c} is typed");
    }
}

#[test]
fn r_renames_a_release_from_waiting_on_you() {
    let now = start();
    let mut chair = opened(&root());
    let inbox = chair.shown().expect("read").inbox;
    let at = |kind: NextKind| {
        inbox
            .iter()
            .position(|item| item.kind == kind && item.release == Some(ReleaseVersion::from(ID)))
            .expect("the line")
    };

    // On each of its lines: its phase due, Ready to Sign and its number.
    for kind in [NextKind::Phase, NextKind::Sign, NextKind::Number] {
        chair.set_focus(PaneId::Inbox);
        chair.cursor.inbox = at(kind);
        assert_eq!(chair.key(Key::Char('R'), now), [], "{kind:?}");
        assert_eq!(
            shown_box(&chair),
            Some((
                "Rename Steadier build".to_owned(),
                "> Steadier build_".to_owned()
            )),
            "{kind:?}: the box is filled with its label"
        );
        // Esc leaves it as it was.
        assert_eq!(chair.key(Key::Esc, now), [], "{kind:?}");
        assert!(!chair.questions.is_up());
        assert!(chair.rename_ask.is_none());
    }

    chair.cursor.inbox = at(NextKind::Phase);
    chair.key(Key::Char('R'), now);
    retype(&mut chair, "Through the night", now);
    assert_eq!(
        shown_box(&chair).map(|(_, field)| field),
        Some("> Through the night_".to_owned())
    );
    assert_eq!(
        chair.key(Key::Enter, now),
        [Command::Rename(Renaming {
            root: root(),
            version: ReleaseVersion::from(ID),
            label: "Through the night".to_owned(),
        })]
    );
    assert!(!chair.questions.is_up());

    // The release as shown, or the refusal's reason.
    assert_eq!(
        chair.renamed(&Ok("Through the night".to_owned()), now),
        [Command::ReadNow]
    );
    let said = |chair: &Chair| chair.note.as_ref().map(|note| note.words.clone());
    assert_eq!(said(&chair).as_deref(), Some("renamed: Through the night"));
    chair.renamed(
        &Err("another release is labelled Labels before numbers".to_owned()),
        now,
    );
    assert_eq!(
        said(&chair).as_deref(),
        Some("not renamed: another release is labelled Labels before numbers")
    );

    // On another line, R says what it renames and asks nothing.
    chair.cursor.inbox = 0;
    assert_eq!(chair.key(Key::Char('R'), now), []);
    assert!(!chair.questions.is_up());
    assert!(said(&chair).is_some_and(|words| words.starts_with("R renames a release")));

    // The palette names it.
    let entry = palette::entries()
        .find(|entry| entry.key == "R")
        .expect("R is listed");
    assert_eq!(entry.name, "Rename the cursor's release");
}

#[test]
fn r_renames_a_building_release_from_releases() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = std::fs::canonicalize(dir.path()).expect("real path");
    std::fs::write(
        root.join(".zaf.toml"),
        "[project]\nname = \"ways\"\n[board]\nkind = \"local\"\nlogin = \"zuri\"\n\
         [release]\ntag = \"v{version}\"\n",
    )
    .expect("manifest");
    let manifest: Manifest = std::fs::read_to_string(root.join(".zaf.toml"))
        .expect("manifest")
        .parse()
        .expect("it reads");
    let folder = ReleaseFolder::of(&root, &manifest, BUILDING);
    folder.ensure().expect("its folder");
    let file = ReleaseFile {
        label: Some(Label::parse("Labels before numbers").expect("a label")),
        number: ReleaseNumber::parse("0.6.7"),
        was: None,
    };
    write_release_file(folder.path(), &file).expect("its file");

    // In Releases, on the one that builds: it has no line in Waiting on You.
    let now = start();
    let mut chair = opened(&root);
    chair.key(Key::Char('V'), now);
    chair.key(Key::Down, now);
    assert_eq!(
        chair.mode,
        Mode::Releases(Some(ReleaseVersion::from(BUILDING)))
    );
    assert_eq!(chair.key(Key::Char('R'), now), []);
    assert_eq!(
        shown_box(&chair),
        Some((
            "Rename 0.6.7 Labels before numbers".to_owned(),
            "> Labels before numbers_".to_owned()
        ))
    );
    retype(&mut chair, "Through the night", now);
    let renaming = Renaming {
        root: root.clone(),
        version: ReleaseVersion::from(BUILDING),
        label: "Through the night".to_owned(),
    };
    assert_eq!(
        chair.key(Key::Enter, now),
        [Command::Rename(renaming.clone())]
    );
    assert!(
        matches!(chair.mode, Mode::Releases(_)),
        "the box stays open to show it renamed"
    );

    // What Enter asked for renames it: only its file changes.
    let writes = Writes::new(None);
    let shown = writes.rename(&renaming);
    assert_eq!(shown, Ok("0.6.7 Through the night".to_owned()));
    let label = Some(Label::parse("Through the night").expect("a label"));
    assert_eq!(
        read_release_file(folder.path()),
        Ok(Some(ReleaseFile { label, ..file }))
    );
    let result = shown.map_err(|_| String::new());
    chair.renamed(&result, now);
    assert_eq!(
        chair.note.as_ref().map(|note| note.words.as_str()),
        Some("renamed: 0.6.7 Through the night")
    );

    // A label `rename` refuses is said with why, and the file stays as it was.
    let before = read_release_file(folder.path());
    let refused = writes.rename(&Renaming {
        label: "New Release".to_owned(),
        ..renaming
    });
    assert_eq!(
        refused.map_err(|failure| match failure {
            crate::app::hub::controls::Failure::Refused(why) => why,
            crate::app::hub::controls::Failure::Failed(why) => format!("failed: {why}"),
        }),
        Err("that label is New Release's own, and no rename takes it".to_owned())
    );
    assert_eq!(read_release_file(folder.path()), before);
}
