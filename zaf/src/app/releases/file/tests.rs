//! How `release.toml` is written and read.

use std::fs;
use std::path::Path;

use super::{ReleaseFile, read_release_file, write_release_file};
use crate::app::release::ReleaseFolder;
use crate::app::releases::Releases;
use crate::composition::Composition;
use crate::domain::{Label, ReleaseNumber, VersionState};

const PROJECT: &str = r#"
[project]
name = "bookshelf"

[board]
kind = "github-issues"
repo = "example/b"
"#;

fn number(text: &str) -> Option<ReleaseNumber> {
    Some(ReleaseNumber::parse(text).expect("a number"))
}

fn label(text: &str) -> Option<Label> {
    Some(Label::parse(text).expect("a label"))
}

/// The names in `folder`.
fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).expect("the folder");
    entries
        .map(|entry| entry.expect("an entry").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn release_file_is_written_whole_and_read_back() {
    let folder = tempfile::tempdir().expect("a folder");
    assert_eq!(read_release_file(folder.path()), Ok(None));
    let full = ReleaseFile {
        label: label("Steadier \"build\""),
        number: number("0.6.7"),
        was: number("0.6.61"),
    };

    write_release_file(folder.path(), &full).expect("written");
    assert_eq!(read_release_file(folder.path()), Ok(Some(full.clone())));
    assert_eq!(names(folder.path()), ["release.toml"]);

    // A later write changes the fields it gives and keeps the rest.
    let renamed = ReleaseFile {
        label: label("Through the night"),
        ..ReleaseFile::default()
    };
    write_release_file(folder.path(), &renamed).expect("written");
    let expected = ReleaseFile {
        label: label("Through the night"),
        ..full
    };
    assert_eq!(read_release_file(folder.path()), Ok(Some(expected)));
    assert_eq!(names(folder.path()), ["release.toml"]);
}

#[test]
fn release_file_keeps_what_a_later_zaf_wrote() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("release.toml");
    // A label and a `was` this zaf's rules would refuse, and fields it does not know.
    let text = "label = \"1st light of a release whose label is longer than this zaf takes\"\n\
        was = \"0.6.61-rc.1\"\ncolour = \"blue\"\n\n[later]\nfield = 1\n";
    fs::write(&path, text).expect("the file");

    let read = read_release_file(folder.path())
        .expect("it reads")
        .expect("there is one");
    assert_eq!(
        read.label.as_ref().map(Label::as_str),
        Some("1st light of a release whose label is longer than this zaf takes")
    );
    assert_eq!(read.was, None, "a record this zaf cannot read");

    let numbered = ReleaseFile {
        number: number("0.6.7"),
        ..read
    };
    write_release_file(folder.path(), &numbered).expect("written");

    let written = fs::read_to_string(&path).expect("the file");
    for kept in [
        "label = \"1st light",
        "was = \"0.6.61-rc.1\"",
        "colour = \"blue\"",
        "[later]\nfield = 1",
        "number = \"0.6.7\"",
    ] {
        assert!(written.contains(kept), "{kept:?} in {written}");
    }
    assert_eq!(read_release_file(folder.path()), Ok(Some(numbered)));
}

#[test]
fn release_file_that_is_not_toml_is_not_written_over() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("release.toml");
    fs::write(&path, "label = ").expect("the file");
    let file = ReleaseFile {
        number: number("0.6.7"),
        ..ReleaseFile::default()
    };

    assert!(write_release_file(folder.path(), &file).is_err());
    assert_eq!(fs::read_to_string(&path).expect("the file"), "label = ");
}

#[test]
fn release_file_skips_a_field_it_does_not_know() {
    let folder = tempfile::tempdir().expect("a folder");
    let text = "label = \"Steadier build\"\ncolour = \"blue\"\n\n[later]\nfield = 1\n";
    fs::write(folder.path().join("release.toml"), text).expect("the file");

    let read = read_release_file(folder.path());

    let expected = ReleaseFile {
        label: label("Steadier build"),
        ..ReleaseFile::default()
    };
    assert_eq!(read, Ok(Some(expected)));
}

#[test]
fn release_file_that_does_not_read_makes_its_release_unknown() {
    let dir = tempfile::tempdir().expect("a folder");
    fs::write(dir.path().join(".zaf.toml"), PROJECT).expect("a manifest");
    let composition = Composition::load_with_home(dir.path(), None).expect("the project");
    let folder = ReleaseFolder::of(dir.path(), composition.manifest(), "0.6.5");
    folder.ensure().expect("a release folder");

    for text in [
        "label = ",
        "label = 5\n",
        "label = \"Steady\\u001bbuild\"\n",
        "number = \"0.6\"\n",
        "number = \"0.6.7-rc.1\"\n",
    ] {
        fs::write(folder.path().join("release.toml"), text).expect("the file");

        let read = read_release_file(folder.path());
        let releases = Releases::read(
            dir.path(),
            composition.manifest(),
            &composition.state_dir(),
            None,
            None,
        );

        let why = read.expect_err(text);
        assert!(why.contains("release.toml"), "{text:?}: {why}");
        let states: Vec<_> = releases.all().iter().map(|one| &one.state).collect();
        assert_eq!(states, [&VersionState::Unknown(why)], "{text:?}");
    }
}
