use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;

const ID: &str = "019b3f2a-7c10-7abc-8def-0123456789ab";

fn manifest() -> Manifest {
    "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n"
        .parse()
        .expect("a manifest")
}

/// What `release` puts on a command: a removed variable as `None`, one left alone absent.
fn vars_of(release: &RunRelease) -> BTreeMap<String, Option<String>> {
    let mut command = Command::new("true");
    release.apply(&mut command);
    command
        .get_envs()
        .map(|(name, value)| {
            (
                name.to_string_lossy().into_owned(),
                value.map(|value| value.to_string_lossy().into_owned()),
            )
        })
        .collect()
}

/// A folder under `root` holding `release.toml` with `text`.
fn folder(root: &Path, key: &str, text: &str) -> PathBuf {
    let folder = root.join(key);
    std::fs::create_dir_all(&folder).expect("folder");
    std::fs::write(folder.join("release.toml"), text).expect("release.toml");
    folder
}

#[test]
fn zaf_version_is_set_only_for_a_numbered_release() {
    let root = tempfile::tempdir().expect("root");
    let numbered = folder(root.path(), ID, "number = \"0.6.7\"\n");
    let given = vars_of(&RunRelease::read(&numbered, ID));
    assert_eq!(given[VERSION_VAR].as_deref(), Some("0.6.7"));

    let unnumbered = RunRelease::read(&root.path().join("none"), ID);
    assert_eq!(vars_of(&unnumbered)[VERSION_VAR], None, "removed");

    let old = RunRelease::read(&root.path().join("0.6.5"), "0.6.5");
    assert_eq!(vars_of(&old)[VERSION_VAR].as_deref(), Some("0.6.5"));

    let broken = folder(root.path(), "0.6.4", "number = \"four\"\n");
    let unknown = RunRelease::read(&broken, "0.6.4");
    assert_eq!(vars_of(&unknown)[VERSION_VAR], None, "fails closed");
}

#[test]
fn zaf_release_names_the_key_on_every_release_run() {
    let root = tempfile::tempdir().expect("root");
    for key in [ID, "0.6.5"] {
        let release = RunRelease::read(&root.path().join(key), key);
        assert_eq!(vars_of(&release)[RELEASE_VAR].as_deref(), Some(key));
    }

    // A nested run is told the number and inherits the key.
    let manifest = manifest();
    let of_id = ReleaseFolder::of(root.path(), &manifest, ID);
    std::fs::create_dir_all(of_id.path()).expect("folder");
    std::fs::write(of_id.path().join("release.toml"), "number = \"0.6.7\"\n")
        .expect("release.toml");
    let of_run = |version, inherited| {
        RunRelease::of_run(root.path(), &manifest, version, inherited)
            .map(|release| release.key().to_owned())
    };
    assert_eq!(of_run(Some("0.6.7"), Some(ID)).as_deref(), Some(ID));
    assert_eq!(of_run(None, Some(ID)).as_deref(), Some(ID));
    // A brokered verb is told the number alone: it is resolved to the release's key (D8).
    assert_eq!(of_run(Some("0.6.7"), None).as_deref(), Some(ID));
    assert_eq!(of_run(Some("0.6.8"), None).as_deref(), Some("0.6.8"));
    assert_eq!(of_run(Some("0.6.5"), Some(ID)).as_deref(), Some("0.6.5"));
    assert_eq!(of_run(Some("0.6.5"), None).as_deref(), Some("0.6.5"));
    assert_eq!(of_run(Some(""), Some("")), None);
}

#[test]
fn zaf_release_label_carries_the_label() {
    let mut release = RunRelease::bare("0.6.6", "/releases/0.6.6");
    assert_eq!(vars_of(&release)[RELEASE_LABEL_VAR], None, "removed");
    release.label = Some("Labels before numbers".to_owned());
    assert_eq!(
        vars_of(&release)[RELEASE_LABEL_VAR].as_deref(),
        Some("Labels before numbers")
    );
}

#[test]
fn zaf_release_dir_is_the_keys_folder() {
    let root = tempfile::tempdir().expect("root");
    let manifest = manifest();
    let release = RunRelease::of_run(root.path(), &manifest, Some(ID), None).expect("a release");
    let expected = ReleaseFolder::of(root.path(), &manifest, ID);
    assert_eq!(
        vars_of(&release)[RELEASE_DIR_VAR].as_deref(),
        expected.path().to_str()
    );
}
