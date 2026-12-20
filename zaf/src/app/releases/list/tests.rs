//! What is a release, and what each one carries.

use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::Releases;
use crate::app::release::released::time::keep;
use crate::composition::Composition;
use crate::domain::{
    ArchivedBy, DocumentSignature, Label, Release, ReleaseId, ReleaseNumber, ReleaseVersion,
    VersionState,
};
use crate::fakes::FakeVcs;
use crate::ports::Vcs;

const ID: &str = "01a3185c-5000-7bab-abab-abababababab";

const PROJECT: &str =
    "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

const TAGS: &str = "\n[release]\ntag = \"v{version}\"\n";

/// A project folder, and the manifest it holds.
struct Project {
    dir: tempfile::TempDir,
    composition: Composition,
    vcs: FakeVcs,
}

impl Project {
    fn new(manifest: &str) -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        fs::write(dir.path().join(".zaf.toml"), manifest).expect("a manifest");
        let composition = Composition::load_with_home(dir.path(), None).expect("the project");
        Self {
            dir,
            composition,
            vcs: FakeVcs::default(),
        }
    }

    /// Makes the release folder `name`, with `file` as its `release.toml` when given.
    fn folder(&self, name: &str, file: Option<&str>) {
        let manifest = self.composition.manifest();
        let folder = crate::app::release::ReleaseFolder::of(self.dir.path(), manifest, name);
        folder.ensure().expect("a release folder");
        if let Some(text) = file {
            fs::write(folder.path().join("release.toml"), text).expect("the release file");
        }
    }

    /// Writes the paper `name` of the release `key`, last written at `written`.
    fn paper(&self, key: &str, name: &str, text: &str, written: SystemTime) {
        let manifest = self.composition.manifest();
        let folder = crate::app::release::ReleaseFolder::of(self.dir.path(), manifest, key);
        let path = folder.path().join(name);
        fs::write(&path, text).expect("a paper");
        let file = fs::File::options().write(true).open(&path).expect("opened");
        file.set_modified(written).expect("its file time");
    }

    fn read(&self) -> Releases {
        Releases::read(
            self.dir.path(),
            self.composition.manifest(),
            &self.composition.state_dir(),
            Some(&self.vcs as &dyn Vcs),
            None,
        )
    }
}

fn number(text: &str) -> ReleaseNumber {
    ReleaseNumber::parse(text).expect("a number")
}

fn label(text: &str) -> Label {
    Label::parse(text).expect("a label")
}

fn release<'a>(releases: &'a Releases, key: &str) -> &'a Release {
    let found = releases.all().iter().find(|one| one.key.as_str() == key);
    found.unwrap_or_else(|| panic!("no release {key}: {releases:?}"))
}

const OUT: VersionState = VersionState::Archived(ArchivedBy::Release);

#[test]
fn release_folder_named_by_an_id_is_a_release() {
    let project = Project::new(&format!("{PROJECT}{TAGS}"));
    let file = "label = \"Steadier build\"\nnumber = \"0.6.7\"\nwas = \"0.6.61\"\n";
    project.folder(ID, Some(file));
    project.vcs.tag("v0.6.7");

    let releases = project.read();

    assert_eq!(releases.all().len(), 1, "a held tag is no second release");
    let one = release(&releases, ID);
    assert_eq!(one.id, ReleaseId::parse(ID));
    assert_eq!(one.label, Some(label("Steadier build")));
    assert_eq!(one.number, Some(number("0.6.7")));
    assert_eq!(one.state, OUT);
    assert_eq!(releases.numbers_given(), [number("0.6.7")]);
    assert_eq!(releases.labels(), [label("Steadier build")]);
}

#[test]
fn release_with_an_id_was_made_at_its_ids_time() {
    let project = Project::new(PROJECT);
    project.folder(ID, None);

    let releases = project.read();

    let made = ReleaseId::parse(ID).expect("an ID").made();
    assert_eq!(release(&releases, ID).made, Some(made));
    assert_eq!(release(&releases, ID).number, None);
    assert_eq!(releases.numbers_given(), []);
}

#[test]
fn release_folder_named_by_a_number_reads_as_today() {
    let project = Project::new(&format!("{PROJECT}{TAGS}"));
    project.folder("0.6.5", None);
    project.folder("0.6.6", Some("label = \"Labels before numbers\"\n"));
    project.vcs.tag("v0.6.4");
    project.vcs.tag("v0.6.5");

    let releases = project.read();

    assert_eq!(releases.all().len(), 3);
    for (key, state) in [
        ("0.6.4", OUT),
        ("0.6.5", OUT),
        ("0.6.6", VersionState::Active),
    ] {
        let one = release(&releases, key);
        assert_eq!(one.key, ReleaseVersion::from(key));
        assert_eq!((&one.id, one.made), (&None, None));
        assert_eq!(one.number, Some(number(key)));
        assert_eq!(one.state, state, "{key}");
    }
    assert_eq!(releases.labels(), [label("Labels before numbers")]);
    assert_eq!(
        releases.numbers_given(),
        [number("0.6.4"), number("0.6.5"), number("0.6.6")]
    );
}

#[test]
fn release_numbered_before_labels_was_made_at_its_first_signature() {
    let project = Project::new(&format!("{PROJECT}{TAGS}"));
    for name in ["0.6.5", "0.6.6"] {
        project.folder(name, None);
        let signed = |seconds| DocumentSignature::sign("A paper\n", at(seconds));
        project.paper(name, "understanding.md", "Unsigned\n", at(1_000));
        project.paper(name, "objectives.md", &signed(1_700_000_000), at(2_000));
        project.paper(name, "design.md", &signed(1_750_000_000), at(3_000));
    }
    project.vcs.tag_at("v0.6.5", at(1_800_000_000));

    let releases = project.read();

    assert_eq!(release(&releases, "0.6.6").made, Some(at(1_700_000_000)));
    assert_eq!(release(&releases, "0.6.5").made, None, "a release out");
}

#[test]
fn release_numbered_before_labels_with_no_signature_was_made_at_its_oldest_paper() {
    let project = Project::new(PROJECT);
    project.folder("0.6.6", None);
    project.folder("0.6.7", None);
    project.paper("0.6.6", "understanding.md", "Later\n", at(3_000));
    project.paper("0.6.6", "scope.md", "Oldest\n", at(2_000));
    project.paper("0.6.6", "design.md", "Latest\n", at(4_000));
    project.paper("0.6.6", "notes.md", "No paper\n", at(1_000));

    let releases = project.read();

    assert_eq!(release(&releases, "0.6.6").made, Some(at(2_000)));
    assert_eq!(release(&releases, "0.6.7").made, None, "no paper");
}

#[test]
fn folder_of_another_name_is_no_release() {
    let project = Project::new(PROJECT);
    for name in ["drafts", "v0.6.6", "New Release"] {
        project.folder(name, Some("label = \"Stray\"\nnumber = \"9.9.9\"\n"));
    }

    let releases = project.read();

    assert_eq!(releases.all(), []);
    assert_eq!(releases.numbers_given(), []);
    assert_eq!(releases.labels(), []);
}

#[test]
fn release_whose_file_is_refused_reads_unknown() {
    let project = Project::new(&format!("{PROJECT}{TAGS}"));
    project.folder("0.6.5", Some("number = \"six\"\n"));
    project.vcs.tag("v0.6.5");

    let releases = project.read();

    assert_eq!(releases.all().len(), 1);
    let state = &release(&releases, "0.6.5").state;
    assert!(
        matches!(state, VersionState::Unknown(why) if why.contains("release.toml")),
        "got {state:?}"
    );
}

#[test]
fn release_seen_released_stays_out_with_no_forge_to_ask() {
    let project = Project::new(PROJECT);
    project.folder(ID, None);
    let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let key = ReleaseVersion::from(ID);
    keep(&project.composition.state_dir(), &key, at).expect("kept");

    assert_eq!(release(&project.read(), ID).state, OUT);
}

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

#[test]
fn released_labelled_release_is_listed_once() {
    let project = Project::new(&format!("{PROJECT}{TAGS}"));
    let file = "label = \"Steadier build\"\nnumber = \"0.6.7\"\n";
    project.folder(ID, Some(file));
    project.vcs.tag_at("v0.6.7", at(1_800_000_000));

    let releases = project.read();

    assert_eq!(releases.all().len(), 1, "a held tag is no second release");
    let one = releases.resolve("0.6.7").expect("found by its number");
    assert_eq!(one.key, ReleaseVersion::from(ID));
    assert_eq!(one.released_at, Some(at(1_800_000_000)));
}

#[test]
fn released_release_is_dated_by_its_tags_committer_time() {
    let project = Project::new(&format!("{PROJECT}{TAGS}"));
    project.folder("0.6.5", None);
    project.folder("0.6.6", None);
    project.vcs.tag_at("v0.6.4", at(1_700_000_000));
    project.vcs.tag_at("v0.6.5", at(1_750_000_000));

    let releases = project.read();

    let dated = |key| release(&releases, key).released_at;
    assert_eq!(dated("0.6.4"), Some(at(1_700_000_000)));
    assert_eq!(dated("0.6.5"), Some(at(1_750_000_000)));
    assert_eq!(dated("0.6.6"), None);
}

#[test]
fn untagged_released_release_is_dated_from_the_released_cache() {
    let project = Project::new(PROJECT);
    for name in [ID, "0.6.5", "0.6.6"] {
        project.folder(name, None);
    }
    let state_dir = project.composition.state_dir();
    keep(&state_dir, &ReleaseVersion::from(ID), at(1_800_000_000)).expect("kept");
    // As an older zaf kept it: released, at no time.
    fs::write(state_dir.join("cache/released/0.6.5"), "released\n").expect("an old file");

    let releases = project.read();

    assert_eq!(release(&releases, ID).released_at, Some(at(1_800_000_000)));
    assert_eq!(release(&releases, "0.6.5").state, OUT);
    assert_eq!(release(&releases, "0.6.5").released_at, None);
    assert_eq!(release(&releases, "0.6.6").released_at, None);
}
