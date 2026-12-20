//! Giving a number on the fakes: what is written, what still reads signed, and who is refused.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{GiveError, Project, give, give_number};
use crate::app::epic::SignGuard;
use crate::app::release::ReleaseFolder;
use crate::app::releases::{ReleaseFile, Releases, read_release_file, write_release_file};
use crate::app::spawn::runs;
use crate::app::spawn::tick::PlannedLaunch;
use crate::app::versions::refuse_build;
use crate::composition::Composition;
use crate::domain::{
    Instance, InstanceNumber, Label, NumberRefusal, Release, ReleaseNumber, RoleName, Signature,
    TicketId, all_signed,
};
use crate::fakes::{FakeBoard, FakeForge, OWN_LOGIN};
use crate::ports::{Board, Holder};

const KEY: &str = "01a3185c-5000-7bab-abab-abababababab";

fn number(text: &str) -> ReleaseNumber {
    ReleaseNumber::parse(text).expect("a number")
}

/// A project with 0.6.6, numbered before labels, and a labelled release with two signed epics.
struct Fixture {
    dir: tempfile::TempDir,
    composition: Composition,
    board: FakeBoard,
    forge: FakeForge,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().expect("a folder");
    let manifest = "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";
    fs::write(dir.path().join(".zaf.toml"), manifest).expect("a manifest");
    let composition = Composition::load_with_home(dir.path(), None).expect("the project");
    for key in ["0.6.6", KEY] {
        let folder = ReleaseFolder::of(dir.path(), composition.manifest(), key);
        folder.ensure().expect("a release folder");
        fs::write(folder.path().join("design.md"), "a design").expect("a paper");
    }
    let file = ReleaseFile {
        label: Some(Label::parse("Steadier build").expect("a label")),
        ..ReleaseFile::default()
    };
    let folder = ReleaseFolder::of(dir.path(), composition.manifest(), KEY);
    write_release_file(folder.path(), &file).expect("the release file");
    let board = FakeBoard::default();
    for id in [1, 2] {
        let id = TicketId::from(id);
        let body = format!("Release: {KEY}\n\nThe text of {id}.\n");
        board.add_epic(id, "an epic");
        board.set_body(id, &body);
        let signature = Signature::of(&body.as_str().into(), SystemTime::UNIX_EPOCH);
        board.sign_as(id, OWN_LOGIN, &signature);
    }
    Fixture {
        dir,
        composition,
        board,
        forge: FakeForge::default(),
    }
}

impl Fixture {
    fn releases(&self) -> Releases {
        Releases::read(
            self.dir.path(),
            self.composition.manifest(),
            &self.composition.state_dir(),
            None,
            None,
        )
    }

    fn give(&self, typed: Option<&str>) -> Result<Release, GiveError> {
        let project = Project {
            root: self.dir.path(),
            manifest: self.composition.manifest(),
            board: &self.board,
            forge: &self.forge,
        };
        give(
            &project,
            &self.releases(),
            Vec::new(),
            "steadier build",
            typed,
        )
    }

    fn file(&self) -> PathBuf {
        ReleaseFolder::of(self.dir.path(), self.composition.manifest(), KEY)
            .path()
            .join("release.toml")
    }
}

/// Every file under `folder`, with what it holds.
fn files(folder: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).expect("a folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            let text = fs::read(&path).expect("a file");
            found.insert(path, text);
        }
    }
    found
}

#[test]
fn epic_added_after_the_number_leaves_it() {
    let project = fixture();
    project.give(None).expect("given");
    let written = fs::read(project.file()).expect("the file");

    let id = TicketId::from(3);
    project.board.add_epic(id, "a later epic");
    project
        .board
        .set_body(id, &format!("Release: {KEY}\n\nAdded later.\n"));

    let releases = project.releases();
    let release = releases.resolve(KEY).expect("the release");
    assert_eq!(release.number, Some(number("0.6.7")));
    assert_eq!(fs::read(project.file()).expect("the file"), written);
    assert_eq!(refuse_build(&project.composition, KEY), None);
}

#[test]
fn giving_the_number_writes_only_the_release_file() {
    let project = fixture();
    let mut expected = files(project.dir.path());

    let release = project.give(None).expect("given");

    assert_eq!(release.number, Some(number("0.6.7")));
    let folder = project.file();
    let written = read_release_file(folder.parent().expect("its folder"));
    assert_eq!(
        written,
        Ok(Some(ReleaseFile {
            label: Some(Label::parse("Steadier build").expect("a label")),
            number: Some(number("0.6.7")),
            was: None,
        }))
    );
    expected.insert(folder.clone(), fs::read(&folder).expect("the file"));
    assert_eq!(files(project.dir.path()), expected);
}

#[test]
fn every_epic_reads_signed_after_the_number_is_given() {
    let project = fixture();
    let before = project.board.epics().expect("the epics");

    project.give(Some("0.7.0")).expect("given");

    let after = project.board.epics().expect("the epics");
    assert!(all_signed(&after, KEY));
    let bodies = |epics: &[crate::domain::Epic]| {
        epics
            .iter()
            .map(|epic| epic.body.as_ref().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(bodies(&after), bodies(&before));
}

#[test]
fn giving_the_number_is_refused_inside_an_instance() {
    let project = fixture();
    let holder = Holder {
        pid: 4242,
        start: "1000".to_owned(),
    };
    let launch = PlannedLaunch {
        instance: Instance {
            role: RoleName::from("team"),
            epic: TicketId::from(10),
            number: InstanceNumber::from(3),
        },
    };
    let state_dir = project.composition.state_dir();
    runs::reserve(&state_dir, &launch, &holder, "2026-11-09T08:00:00Z").expect("reserves");
    let ancestors = [holder];
    let guard = SignGuard {
        state_dir: &state_dir,
        ancestors: &ancestors,
        alive: &|_| true,
    };
    let before = files(project.dir.path());

    let refused = give_number(&project.composition, KEY, Some("0.6.7"), &guard);

    assert_eq!(
        refused,
        Err(GiveError::InsideInstance(
            "team instance 3 on #10".to_owned()
        ))
    );
    assert_eq!(files(project.dir.path()), before);
}

#[test]
fn giving_a_number_waits_for_the_lock_another_giving_holds() {
    let project = fixture();
    let state_dir = project.composition.state_dir();
    let held = super::number_lock(&state_dir).expect("the lock");
    let root = project.dir.path().to_owned();
    let (said, heard) = std::sync::mpsc::channel();

    std::thread::spawn(move || {
        let composition = Composition::load_with_home(&root, None).expect("the project");
        let state_dir = composition.state_dir();
        let guard = SignGuard {
            state_dir: &state_dir,
            ancestors: &[],
            alive: &|_| false,
        };
        let given = give_number(&composition, KEY, Some("0.6.7"), &guard);
        let _ = said.send(given);
    });

    let waiting = heard.recv_timeout(std::time::Duration::from_millis(300));
    assert!(
        waiting.is_err(),
        "it waits while the lock is held: {waiting:?}"
    );
    drop(held);
    // Let go, it goes on: this project names no forge, so it stops there.
    let given = heard
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("it went on");
    assert!(
        matches!(&given, Err(GiveError::Io(why)) if why.contains("remote")),
        "{given:?}"
    );
}

#[test]
fn a_number_held_twice_makes_both_releases_unknown_and_neither_builds() {
    const OTHER: &str = "01a3185c-6000-7bab-abab-abababababab";
    let project = fixture();
    project.give(Some("0.6.7")).expect("given");
    let folder = ReleaseFolder::of(project.dir.path(), project.composition.manifest(), OTHER);
    folder.ensure().expect("a release folder");
    let file = ReleaseFile {
        label: Some(Label::parse("Through the night").expect("a label")),
        number: Some(number("0.6.7")),
        was: None,
    };
    write_release_file(folder.path(), &file).expect("written past the lock");

    let releases = project.releases();
    for key in [KEY, OTHER] {
        let release = releases
            .all()
            .iter()
            .find(|release| release.key.as_str() == key)
            .expect("listed");
        assert!(
            matches!(&release.state, crate::domain::VersionState::Unknown(why) if why.contains("0.6.7")),
            "{key}: {:?}",
            release.state
        );
        let why = refuse_build(&project.composition, key).expect("refused");
        assert!(why.contains("also given to"), "{why}");
    }
}

#[test]
fn a_release_whose_file_does_not_read_builds_nothing_and_the_refusal_names_the_file() {
    let project = fixture();
    fs::write(project.file(), "number = \"0.6\"\n").expect("the file");

    let why = refuse_build(&project.composition, KEY).expect("refused");

    assert!(why.contains(&project.file().display().to_string()), "{why}");
}

#[test]
fn giving_a_number_whose_branch_is_on_the_remote_writes_nothing() {
    let project = fixture();
    project.forge.set_branch("feature/0.6.7", "abc", Vec::new());
    let before = files(project.dir.path());

    assert_eq!(
        project.give(None),
        Err(GiveError::Refused(NumberRefusal::Taken(number("0.6.7"))))
    );
    assert_eq!(files(project.dir.path()), before);
}

#[test]
fn giving_a_number_with_an_unsigned_epic_is_refused() {
    let project = fixture();
    project.board.set_body(
        TicketId::from(2),
        &format!("Release: {KEY}\n\nChanged since it was signed.\n"),
    );

    assert_eq!(
        project.give(None),
        Err(GiveError::Refused(NumberRefusal::NotSelected))
    );
}
