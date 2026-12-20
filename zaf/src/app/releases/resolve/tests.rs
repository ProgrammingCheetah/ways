//! Which release each name finds.

use std::fs;

use super::super::Releases;
use super::ResolveError;
use crate::app::release::ReleaseFolder;
use crate::composition::Composition;
use crate::fakes::FakeVcs;
use crate::ports::Vcs;

const ID: &str = "01a3185c-5000-7bab-abab-abababababab";

const PROJECT: &str = r#"
[project]
name = "bookshelf"

[board]
kind = "github-issues"
repo = "example/b"

[release]
tag = "v{version}"
"#;

/// The releases of a project with these folders, each with its `release.toml`, and these tags.
fn releases(folders: &[(&str, &str)], tags: &[&str]) -> Releases {
    let dir = tempfile::tempdir().expect("a folder");
    fs::write(dir.path().join(".zaf.toml"), PROJECT).expect("a manifest");
    let composition = Composition::load_with_home(dir.path(), None).expect("the project");
    for (name, file) in folders {
        let folder = ReleaseFolder::of(dir.path(), composition.manifest(), name);
        folder.ensure().expect("a release folder");
        fs::write(folder.path().join("release.toml"), file).expect("the release file");
    }
    let vcs = FakeVcs::default();
    for tag in tags {
        vcs.tag(tag);
    }
    Releases::read(
        dir.path(),
        composition.manifest(),
        &composition.state_dir(),
        Some(&vcs as &dyn Vcs),
        None,
    )
}

fn key_of(releases: &Releases, name: &str) -> String {
    match releases.resolve(name) {
        Ok(release) => release.key.as_str().to_owned(),
        Err(error) => panic!("{name:?}: {error:?}"),
    }
}

#[test]
fn resolve_finds_a_release_by_its_key() {
    let releases = releases(&[(ID, ""), ("0.6.6", "")], &["v0.6.5"]);

    for key in [ID, "0.6.6", "0.6.5"] {
        assert_eq!(key_of(&releases, key), key);
    }
}

#[test]
fn resolve_finds_a_release_by_its_given_number() {
    let releases = releases(&[(ID, "number = \"0.6.7\"\n")], &[]);

    assert_eq!(key_of(&releases, "0.6.7"), ID);
}

#[test]
fn resolve_prefers_a_given_number_to_a_tag_alone() {
    let releases = releases(&[(ID, "number = \"0.6.7\"\n")], &["v0.6.7"]);

    assert_eq!(key_of(&releases, "0.6.7"), ID);
}

#[test]
fn resolve_finds_a_release_by_its_label_ignoring_case() {
    let releases = releases(&[(ID, "label = \"Caf\u{e9} build\"\n")], &[]);

    for name in [
        "Caf\u{e9} build",
        "CAF\u{c9} BUILD",
        "  cafe\u{301} Build\n",
    ] {
        assert_eq!(key_of(&releases, name), ID, "{name:?}");
    }
}

#[test]
fn resolve_finds_a_stored_label_d6_would_refuse() {
    let releases = releases(&[(ID, "label = \"1st light\"\n")], &[]);

    for name in ["1st light", "1ST LIGHT", " 1st Light\n"] {
        assert_eq!(key_of(&releases, name), ID, "{name:?}");
    }
}

#[test]
fn resolve_refuses_a_name_no_release_has() {
    let releases = releases(&[(ID, "label = \"Steadier build\"\n")], &["v0.6.5"]);

    for name in ["0.6.9", "Steadier", "v0.6.5", ""] {
        assert_eq!(
            releases.resolve(name),
            Err(ResolveError::NoSuchRelease(name.to_owned())),
            "{name:?}"
        );
    }
}

#[test]
fn resolve_reports_an_unknown_release_as_unreadable() {
    let releases = releases(&[(ID, "number = \"six\"\n")], &[]);

    let found = releases.resolve(ID);

    assert!(
        matches!(&found, Err(ResolveError::Unreadable(why)) if why.contains("release.toml")),
        "got {found:?}"
    );
}
