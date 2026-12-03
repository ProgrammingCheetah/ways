//! `[forge] ci_slots` and `[forge] keep` (0.6.1 D6, Q4): read on the local forge, with one
//! checkout by default, and refused where zaf cannot honour them.

use super::isolated::{checkout, isolated_with};
use super::{load, with};
use crate::domain::RepoPath;
use crate::manifest::{Manifest, ManifestError};

/// An isolated manifest, whose forge is local, with `keys` in its `[forge]`.
fn local(keys: &str) -> Result<Manifest, ManifestError> {
    let source = checkout();
    load(&isolated_with(source.path(), "", keys))
}

#[test]
fn local_ci_keys_default_to_one_checkout_and_no_folder() {
    let manifest = local("").expect("a local forge loads");
    let forge = manifest.forge.expect("the section is read");
    assert_eq!(forge.ci_slots(), 1);
    assert!(forge.keep.is_empty());
}

#[test]
fn local_ci_keys_read_on_the_local_forge() {
    let manifest = local("ci_slots = 3\nkeep = [\"target\", \"web/node_modules\"]\n")
        .expect("a local forge with its CI keys loads");
    let forge = manifest.forge.expect("the section is read");
    assert_eq!(forge.ci_slots(), 3);
    assert_eq!(
        forge.keep,
        [RepoPath::from("target"), RepoPath::from("web/node_modules")]
    );
}

#[test]
fn local_ci_keys_are_refused_on_another_forge() {
    for key in ["ci_slots = 2", "keep = [\"target\"]"] {
        let message = load(&with(&format!(
            "[forge]\nkind = \"github\"\nrepo = \"example/b\"\n{key}\n"
        )))
        .expect_err("a local CI key on github refuses the manifest")
        .to_string();
        let name = key.split(' ').next().expect("a key");
        assert!(
            message.contains(name) && message.contains("local CI"),
            "the error names the key and why: {message}"
        );
    }
}

#[test]
fn local_ci_refuses_no_checkout_and_a_folder_outside() {
    let message = local("ci_slots = 0\n")
        .expect_err("no checkout refuses the manifest")
        .to_string();
    assert!(message.contains("ci_slots"), "{message}");
    for path in ["../cache", "/tmp/cache"] {
        let message = local(&format!("keep = [\"{path}\"]\n"))
            .expect_err("a folder outside the repository refuses the manifest")
            .to_string();
        assert!(
            message.contains("keep") && message.contains(path),
            "{message}"
        );
    }
}
