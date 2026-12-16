use std::path::Path;

use crate::domain::{ArchivedBy, ReleaseVersion, VersionState};
use crate::fakes::{FakeForge, FakeVcs, PrRequest};
use crate::manifest::Manifest;
use crate::ports::{BaseName, SliceName};

use super::*;

const MINIMAL: &str =
    "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

fn manifest(extra: &str) -> Manifest {
    format!("{MINIMAL}\n{extra}")
        .parse()
        .expect("the manifest loads")
}

fn entries(root: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(root)
        .expect("the root reads")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    found
}

#[test]
fn tagging_a_release_archives_its_version_with_no_entry_written() {
    let root = tempfile::tempdir().expect("a root");
    let manifest = manifest("[release]\ntag = \"v{version}\"\n");
    let vcs = FakeVcs::default();
    let version = ReleaseVersion::from("0.6.0".to_owned());
    let before = entries(root.path());

    let untagged = Versions::read(root.path(), &manifest, Some(&vcs), None);
    assert!(!matches!(
        untagged.state(&version),
        VersionState::Archived(_)
    ));

    vcs.tag("v0.6.0");
    let tagged = Versions::read(root.path(), &manifest, Some(&vcs), None);
    assert_eq!(
        tagged.state(&version),
        VersionState::Archived(ArchivedBy::Release)
    );
    assert_eq!(entries(root.path()), before, "no entry was written");
}

#[test]
fn merging_a_release_pull_request_archives_its_version_with_no_entry_written() {
    let root = tempfile::tempdir().expect("a root");
    let manifest = manifest("[branches]\nintegration = \"feature/{version}\"\n");
    let forge = FakeForge::default();
    let version = ReleaseVersion::from("0.6.0".to_owned());
    // The version is known by its release folder.
    let folder = root.path().join(".teams/releases/0.6.0");
    std::fs::create_dir_all(&folder).expect("the folder");
    let before = entries(&folder);

    let pr = forge
        .open_pr(&PrRequest {
            slice: SliceName::from("feature/0.6.0"),
            base: BaseName::from("main"),
            title: "Release 0.6.0".to_owned(),
            body: String::new(),
        })
        .expect("the pull request opens");
    let open = Versions::read(root.path(), &manifest, None, Some(&forge));
    assert!(!matches!(open.state(&version), VersionState::Archived(_)));

    forge.merge(pr).expect("the pull request merges");
    let merged = Versions::read(root.path(), &manifest, None, Some(&forge));
    assert_eq!(
        merged.state(&version),
        VersionState::Archived(ArchivedBy::Release)
    );
    assert_eq!(entries(&folder), before, "no entry was written");
    assert!(!root.path().join(".teams/releases/versions.toml").exists());
}

fn view(name: &str, state: VersionState) -> VersionView {
    VersionView {
        version: ReleaseVersion::from(name),
        state,
        phase: crate::app::release::Phase::Nothing,
        current: false,
        unsigned: Vec::new(),
    }
}

fn views() -> Vec<VersionView> {
    vec![
        view("0.6.4", VersionState::Archived(ArchivedBy::Release)),
        view("0.6.10", VersionState::Active),
        view("0.6.5", VersionState::Active),
    ]
}

#[test]
fn current_version_is_the_lowest_active_until_one_is_selected() {
    let dir = tempfile::tempdir().expect("a folder");
    assert_eq!(
        current_version(dir.path(), &views()),
        Some(ReleaseVersion::from("0.6.5")),
        "not 0.6.4, which is archived, and by number not letters"
    );
    assert_eq!(current_version(dir.path(), &[]), None);
}

#[test]
fn selected_version_is_the_current_one_after_a_restart() {
    let dir = tempfile::tempdir().expect("a folder");
    select_current(dir.path(), &ReleaseVersion::from("0.6.10")).expect("kept");
    // A restart reads it again from the folder alone.
    assert_eq!(
        current_version(dir.path(), &views()),
        Some(ReleaseVersion::from("0.6.10"))
    );
    // A selection that is no longer active gives way to the lowest active one.
    select_current(dir.path(), &ReleaseVersion::from("0.6.4")).expect("kept");
    assert_eq!(
        current_version(dir.path(), &views()),
        Some(ReleaseVersion::from("0.6.5"))
    );
}

fn write_versions_file(root: &Path, text: &str) -> std::path::PathBuf {
    let path = root.join(".teams/releases/versions.toml");
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("the folder");
    std::fs::write(&path, text).expect("the file");
    path
}

fn version(text: &str) -> ReleaseVersion {
    ReleaseVersion::from(text.to_owned())
}

#[test]
fn versions_file_reads_each_entry() {
    let root = tempfile::tempdir().expect("a root");
    write_versions_file(
        root.path(),
        "[\"0.5.0\"]\nstate = \"archived\"\nat = 2026-12-14T10:00:00Z\n\n[\"0.6.0\"]\nstate = \"active\"\n",
    );
    let versions = Versions::read(root.path(), &manifest(""), None, None);
    let at = humantime::parse_rfc3339("2026-12-14T10:00:00Z").expect("a time");
    assert_eq!(
        versions.state(&version("0.5.0")),
        VersionState::Archived(ArchivedBy::Engineer { at })
    );
    assert_eq!(versions.state(&version("0.6.0")), VersionState::Active);
    assert_eq!(versions.state(&version("0.7.0")), VersionState::Active);
}

#[test]
fn missing_versions_file_reads_as_no_entry() {
    let root = tempfile::tempdir().expect("a root");
    let versions = Versions::read(root.path(), &manifest(""), None, None);
    assert_eq!(versions.state(&version("0.6.0")), VersionState::Active);
    assert!(!root.path().join(".teams/releases/versions.toml").exists());
}

#[test]
fn unknown_state_starts_nothing_and_says_to_update() {
    let root = tempfile::tempdir().expect("a root");
    write_versions_file(root.path(), "[\"0.6.0\"]\nstate = \"paused\"\n");
    let versions = Versions::read(root.path(), &manifest(""), None, None);
    let state = versions.state(&version("0.6.0"));
    let VersionState::Unknown(reason) = &state else {
        panic!("expected unknown, got {state:?}");
    };
    assert!(
        reason.contains("paused") && reason.contains("update zaf"),
        "{reason}"
    );
    assert!(!state.answers().may_start_work);
}

#[test]
fn versions_file_that_does_not_parse_starts_nothing_and_is_not_written_over() {
    let root = tempfile::tempdir().expect("a root");
    for text in [
        "[\"0.6.0\"\nstate = ",
        "[\"0.6.0\"]\nstate = \"archived\"\n",
        "[\"0.6.0\"]\nstate = \"archived\"\nat = \"yesterday\"\n",
        "[\"0.6.0\"]\nstate = \"archived\"\nat = 2026-12-14\n",
    ] {
        let path = write_versions_file(root.path(), text);
        let versions = Versions::read(root.path(), &manifest(""), None, None);
        for name in ["0.6.0", "0.7.0"] {
            let state = versions.state(&version(name));
            assert!(
                matches!(state, VersionState::Unknown(_)),
                "{text:?}: {state:?}"
            );
            assert!(!state.answers().may_start_work);
        }
        assert_eq!(std::fs::read_to_string(&path).expect("read"), text);
    }
}

#[test]
fn version_control_that_does_not_answer_starts_nothing() {
    let root = tempfile::tempdir().expect("a root");
    let manifest = manifest("[release]\ntag = \"v{version}\"\n");
    let vcs = FakeVcs::default();
    vcs.set_root(Path::new("/elsewhere"));
    let versions = Versions::read(root.path(), &manifest, Some(&vcs), None);
    let state = versions.state(&version("0.6.0"));
    let VersionState::Unknown(reason) = &state else {
        panic!("expected unknown, got {state:?}");
    };
    assert!(reason.contains("version control"), "{reason}");
    assert!(!state.answers().may_start_work);
}

#[test]
fn versions_file_is_no_release_folder() {
    let root = tempfile::tempdir().expect("a root");
    write_versions_file(root.path(), "[\"0.6.0\"]\nstate = \"active\"\n");
    std::fs::create_dir_all(root.path().join(".teams/releases/0.6.0")).expect("a folder");
    assert_eq!(
        crate::app::release::release_versions(root.path(), &manifest("")),
        vec!["0.6.0".to_owned()]
    );
}
