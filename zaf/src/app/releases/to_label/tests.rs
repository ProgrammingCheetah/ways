//! What the conversion refuses, and its steps. The releases are given as read, since
//! `release.list` has no body here.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{Project, ToLabel, ToLabelError, check, convert, to_label};
use crate::app::epic::SignGuard;
use crate::app::release::{ReleaseFolder, phase_due, versions_file};
use crate::app::releases::{ReleaseFile, read_release_file};
use crate::app::spawn::runs;
use crate::app::spawn::tick::PlannedLaunch;
use crate::app::versions::{is_kept_as_current, make_current};
use crate::composition::Composition;
use crate::domain::{
    ArchivedBy, DocumentSignature, Instance, InstanceNumber, Label, Release, ReleaseId,
    ReleaseNumber, ReleaseVersion, RoleName, Signature, TicketId, VersionState,
};
use crate::fakes::{FakeBoard, FakeForge, OWN_LOGIN};
use crate::ports::{Board, BranchName, Holder};

const BRANCH: &str = "feature/0.7.0";

fn release(state: VersionState) -> Release {
    Release {
        key: ReleaseVersion::from("0.7.0"),
        id: None,
        label: None,
        number: ReleaseNumber::parse("0.7.0"),
        made: None,
        released_at: None,
        state,
    }
}

fn add_epic(board: &FakeBoard, id: u64, signed: bool) {
    let id = TicketId::from(id);
    board.add_epic(id, "an epic");
    board.set_body(id, "Release: 0.7.0");
    if signed {
        let signature = Signature::of(&"Release: 0.7.0".into(), SystemTime::UNIX_EPOCH);
        board.sign_as(id, OWN_LOGIN, &signature);
    }
}

fn run(state: VersionState, board: &FakeBoard, forge: &FakeForge) -> Result<Release, String> {
    check(
        &[release(state)],
        &ReleaseNumber::parse("0.7.0").expect("a number"),
        board,
        forge,
        &BranchName::from(BRANCH),
    )
}

fn refusal(state: VersionState, board: &FakeBoard, forge: &FakeForge) -> String {
    run(state, board, forge).expect_err("a refusal")
}

#[test]
fn to_label_refuses_a_released_release() {
    let (board, forge) = (FakeBoard::default(), FakeForge::default());
    let out = VersionState::Archived(ArchivedBy::Release);
    assert_eq!(refusal(out, &board, &forge), "0.7.0 is out");

    let mut dated = release(VersionState::Active);
    dated.released_at = Some(SystemTime::UNIX_EPOCH);
    let number = ReleaseNumber::parse("0.7.0").expect("a number");
    let branch = BranchName::from(BRANCH);
    assert_eq!(
        check(&[dated], &number, &board, &forge, &branch),
        Err("0.7.0 is out".to_owned())
    );
}

#[test]
fn to_label_refuses_an_archived_or_selected_release() {
    let (board, forge) = (FakeBoard::default(), FakeForge::default());
    let archived = VersionState::Archived(ArchivedBy::Engineer {
        at: SystemTime::UNIX_EPOCH,
    });
    assert_eq!(refusal(archived, &board, &forge), "0.7.0 is archived");

    add_epic(&board, 1, true);
    assert_eq!(
        refusal(VersionState::Active, &board, &forge),
        "0.7.0 is Selected: all its epics are signed"
    );
}

#[test]
fn to_label_refuses_a_release_with_a_signed_epic() {
    let (board, forge) = (FakeBoard::default(), FakeForge::default());
    add_epic(&board, 1, false);
    assert_eq!(
        run(VersionState::Active, &board, &forge),
        Ok(release(VersionState::Active))
    );

    add_epic(&board, 2, true);
    assert_eq!(
        refusal(VersionState::Active, &board, &forge),
        "0.7.0 has a signed epic, #2"
    );
}

#[test]
fn to_label_refuses_a_release_whose_branch_is_on_the_remote() {
    let (board, forge) = (FakeBoard::default(), FakeForge::default());
    forge.set_branch(BRANCH, "abc", Vec::new());
    assert_eq!(
        refusal(VersionState::Active, &board, &forge),
        "the integration branch feature/0.7.0 is on the remote"
    );
}

/// A project folder with releases numbered before labels, and its board.
struct Fixture {
    dir: tempfile::TempDir,
    composition: Composition,
    board: FakeBoard,
}

fn fixture(numbers: &[&str]) -> Fixture {
    let dir = tempfile::tempdir().expect("a folder");
    let manifest = "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";
    fs::write(dir.path().join(".zaf.toml"), manifest).expect("a manifest");
    let composition = Composition::load_with_home(dir.path(), None).expect("the project");
    for number in numbers {
        let folder = ReleaseFolder::of(dir.path(), composition.manifest(), number);
        folder.ensure().expect("a release folder");
        fs::write(folder.path().join("design.md"), "a design").expect("a paper");
    }
    Fixture {
        dir,
        composition,
        board: FakeBoard::default(),
    }
}

impl Fixture {
    fn folder(&self, key: &str) -> ReleaseFolder {
        ReleaseFolder::of(self.dir.path(), self.composition.manifest(), key)
    }

    fn state_dir(&self) -> PathBuf {
        self.composition.state_dir()
    }

    fn versions_file(&self) -> PathBuf {
        versions_file(self.dir.path(), self.composition.manifest())
    }

    /// The releases as `release.list` reads them: one per folder.
    fn releases(&self) -> Vec<Release> {
        let any = self.folder("0");
        fs::read_dir(any.path().parent().expect("a parent"))
            .expect("the releases")
            .map(|entry| entry.expect("an entry"))
            .filter(|entry| entry.path().is_dir())
            .map(|entry| {
                let key = entry.file_name().into_string().expect("a name");
                let id = ReleaseId::parse(&key);
                Release {
                    key: ReleaseVersion::from(key.as_str()),
                    id,
                    label: None,
                    number: ReleaseNumber::parse(&key),
                    made: None,
                    released_at: None,
                    state: VersionState::Active,
                }
            })
            .collect()
    }

    /// Converts `number` on the fakes, with a check that answers `checked`.
    fn convert_checked(
        &self,
        number: &str,
        made: u64,
        checked: Result<(), String>,
    ) -> Result<ReleaseVersion, ToLabelError> {
        let state_dir = self.state_dir();
        let project = Project {
            root: self.dir.path(),
            manifest: self.composition.manifest(),
            state_dir: &state_dir,
            board: &self.board,
        };
        let releases = self.releases();
        let request = request(number, made);
        convert(&project, &releases, &request, [7; 10], || checked)
    }

    fn convert(&self, number: &str, made: u64) -> Result<ReleaseVersion, ToLabelError> {
        self.convert_checked(number, made, Ok(()))
    }

    fn body(&self, id: u64) -> String {
        let epic = self.board.epic(TicketId::from(id)).expect("an epic");
        epic.body.as_ref().to_owned()
    }

    fn epic_of(&self, id: u64, number: &str) {
        let id = TicketId::from(id);
        self.board.add_epic(id, "an epic");
        self.board
            .set_body(id, &format!("Release: {number}\n\nThe text of {number}.\n"));
    }
}

fn request(number: &str, made: u64) -> ToLabel {
    ToLabel {
        number: ReleaseNumber::parse(number).expect("a number"),
        label: Label::parse("zaf for work").expect("a label"),
        made: at(made),
    }
}

fn at(millis: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(millis)
}

fn id_of(key: &ReleaseVersion) -> ReleaseId {
    ReleaseId::parse(key.as_str()).expect("an ID")
}

#[test]
fn to_label_mints_the_id_at_the_time_given() {
    let project = fixture(&["0.7.0"]);
    let key = project.convert("0.7.0", 1_800_000_000_000).expect("a key");
    assert_eq!(id_of(&key).made(), at(1_800_000_000_000));
}

#[test]
fn to_label_moves_the_folder_and_writes_the_label_and_was() {
    let project = fixture(&["0.7.0"]);
    let key = project.convert("0.7.0", 5).expect("converted");
    assert!(!project.folder("0.7.0").path().exists());
    let folder = project.folder(key.as_str());
    let paper = fs::read_to_string(folder.path().join("design.md")).expect("the paper");
    assert_eq!(paper, "a design");
    assert_eq!(
        read_release_file(folder.path()),
        Ok(Some(ReleaseFile {
            label: Some(Label::parse("zaf for work").expect("a label")),
            number: None,
            was: ReleaseNumber::parse("0.7.0"),
        }))
    );
}

#[test]
fn to_label_moves_the_versions_entry_and_the_current_release() {
    let project = fixture(&["0.7.0"]);
    let other = "# kept\n[\"0.6.5\"]\nstate = \"active\"\n";
    let entries = format!("{other}\n[\"0.7.0\"]\nstate = \"active\"\n");
    fs::write(project.versions_file(), entries).expect("the versions file");
    make_current(&project.state_dir(), &"0.7.0".into()).expect("current");

    let key = project.convert("0.7.0", 5).expect("converted");

    let written = fs::read_to_string(project.versions_file()).expect("the versions file");
    assert!(written.starts_with(other), "{written}");
    let table: toml::Table = written.parse().expect("TOML");
    assert!(!table.contains_key("0.7.0"), "{written}");
    assert_eq!(table[key.as_str()]["state"].as_str(), Some("active"));
    assert!(is_kept_as_current(&project.state_dir(), &key));
}

#[test]
fn to_label_rewrites_each_open_epics_release_line() {
    let project = fixture(&["0.7.0"]);
    project.epic_of(1, "0.7.0");
    project.epic_of(2, "0.7.0");
    project.epic_of(3, "0.6.5");

    let key = project.convert("0.7.0", 5).expect("converted");

    let rewritten = format!("Release: {key}\n\nThe text of 0.7.0.\n");
    assert_eq!(project.body(1), rewritten);
    assert_eq!(project.body(2), rewritten);
    assert_eq!(project.body(3), "Release: 0.6.5\n\nThe text of 0.6.5.\n");
}

#[test]
fn to_label_keeps_the_papers_signed_and_their_phase_due() {
    let project = fixture(&["0.7.0"]);
    let objectives = DocumentSignature::sign("The objectives.\n", at(1_000));
    let path = project.folder("0.7.0").path().join("objectives.md");
    fs::write(path, &objectives).expect("the objectives");
    let before = phase_due(&project.folder("0.7.0"), &[], "0.7.0");

    let key = project.convert("0.7.0", 5).expect("converted");

    let folder = project.folder(key.as_str());
    let after = fs::read_to_string(folder.path().join("objectives.md"));
    assert_eq!(after.expect("the objectives"), objectives);
    assert_eq!(phase_due(&folder, &[], key.as_str()), before);
}

#[test]
fn to_label_run_again_finishes_what_is_left() {
    let project = fixture(&["0.7.0"]);
    project.epic_of(1, "0.7.0");
    let entry = "[\"0.7.0\"]\nstate = \"active\"\n";
    fs::write(project.versions_file(), entry).expect("the versions file");
    make_current(&project.state_dir(), &"0.7.0".into()).expect("current");
    let key = project.convert("0.7.0", 5).expect("converted");

    // As a run stopped right after moving the folder left it. The check, which would no longer
    // find the number, is not asked.
    fs::write(project.versions_file(), entry).expect("the versions file");
    make_current(&project.state_dir(), &"0.7.0".into()).expect("current");
    let old = "Release: 0.7.0\n\nThe text of 0.7.0.\n";
    project.board.set_body(TicketId::from(1), old);
    let refusing = Err("no release numbered before labels is 0.7.0".to_owned());
    let again = project.convert_checked("0.7.0", 9, refusing);

    assert_eq!(again, Ok(key.clone()));
    assert_eq!(project.releases().len(), 1);
    let written = fs::read_to_string(project.versions_file()).expect("the versions file");
    assert!(!written.contains("0.7.0"), "{written}");
    assert!(is_kept_as_current(&project.state_dir(), &key));
    assert!(project.body(1).starts_with(&format!("Release: {key}\n")));
    // And once nothing is left, it changes nothing.
    assert_eq!(project.convert("0.7.0", 9), Ok(key));
    let last = fs::read_to_string(project.versions_file()).expect("the versions file");
    assert_eq!(last, written);
}

#[test]
fn converted_releases_ids_read_in_their_made_order() {
    let project = fixture(&["0.7.0", "0.6.61", "0.6.62"]);
    let work = project.convert("0.7.0", 1_000).expect("converted");
    let steadier = project.convert("0.6.61", 2_000).expect("converted");
    let night = project.convert("0.6.62", 2_000).expect("converted");
    assert!(work.as_str() < steadier.as_str());
    assert!(steadier.as_str() < night.as_str());
    assert_eq!(id_of(&night).made(), at(2_001));
}

#[test]
fn to_label_refuses_a_label_in_use_or_new_releases_own() {
    let project = fixture(&["0.7.0", "0.6.61"]);
    let state_dir = project.state_dir();
    let project_of = Project {
        root: project.dir.path(),
        manifest: project.composition.manifest(),
        state_dir: &state_dir,
        board: &project.board,
    };
    let mut releases = project.releases();
    for release in &mut releases {
        if release.key.as_str() == "0.6.61" {
            release.label = Some(Label::parse("Zaf For Work").expect("a label"));
        }
    }
    let mut placeholder = request("0.7.0", 5);
    placeholder.label = Label::parse("new release").expect("a label");

    for (asked, why) in [
        (
            request("0.7.0", 5),
            "another release is labelled Zaf For Work",
        ),
        (
            placeholder,
            "that label is New Release's own, and no rename takes it",
        ),
    ] {
        let refused = convert(&project_of, &releases, &asked, [7; 10], || Ok(()));
        assert_eq!(refused, Err(ToLabelError::Refused(why.to_owned())));
    }
    assert!(project.folder("0.7.0").path().join("design.md").exists());
    assert_eq!(read_release_file(project.folder("0.7.0").path()), Ok(None));

    // Its own label, had it one, is no other's.
    for release in &mut releases {
        release.label = (release.key.as_str() == "0.7.0")
            .then(|| Label::parse("zaf for work").expect("a label"));
    }
    convert(
        &project_of,
        &releases,
        &request("0.7.0", 5),
        [7; 10],
        || Ok(()),
    )
    .expect("converted");
}

#[test]
fn to_label_refused_by_the_check_changes_nothing() {
    let project = fixture(&["0.7.0"]);
    let refused = project.convert_checked("0.7.0", 5, Err("0.7.0 is out".to_owned()));
    let why = ToLabelError::Refused("0.7.0 is out".to_owned());
    assert_eq!(refused, Err(why));
    assert!(project.folder("0.7.0").path().join("design.md").exists());
    assert_eq!(read_release_file(project.folder("0.7.0").path()), Ok(None));
}

#[test]
fn to_label_is_refused_inside_an_instance() {
    let project = fixture(&["0.7.0"]);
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
    let state_dir = project.state_dir();
    runs::reserve(&state_dir, &launch, &holder, "2026-11-09T08:00:00Z").expect("reserves");
    let ancestors = [holder];
    let guard = SignGuard {
        state_dir: &state_dir,
        ancestors: &ancestors,
        alive: &|_| true,
    };
    let refused = to_label(&project.composition, &request("0.7.0", 5), &guard);
    assert!(
        matches!(&refused, Err(ToLabelError::Refused(why)) if why.contains("team instance 3 on #10")),
        "got {refused:?}"
    );
    assert!(project.folder("0.7.0").path().join("design.md").exists());
}
