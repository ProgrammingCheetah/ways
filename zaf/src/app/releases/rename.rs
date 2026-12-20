//! Renaming a release (D35).

use std::path::Path;

use super::{Releases, ResolveError, read_release_file, write_release_file};
use crate::app::release::ReleaseFolder;
use crate::domain::{Label, LabelRefusal, PLACEHOLDER_LABEL, Release, ReleaseVersion, unique};
use crate::manifest::Manifest;

/// Why a release is not renamed, in a sentence.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RenameError {
    /// No release has this name.
    #[error("no release is called {0}")]
    NoSuchRelease(String),
    /// The release is out.
    #[error("a release that is out keeps its label")]
    Out,
    /// The label is refused.
    #[error("{0}")]
    Label(LabelRefusal),
    /// The releases cannot be read or written.
    #[error("{0}")]
    Io(String),
}

/// Gives the release `name` names the label `label`. Only its `release.toml` is written, so no
/// epic's signature is touched (D5).
pub fn rename(
    root: &Path,
    manifest: &Manifest,
    releases: &Releases,
    name: &str,
    label: &str,
) -> Result<Release, RenameError> {
    let release = releases.resolve(name).map_err(|error| match error {
        ResolveError::NoSuchRelease(name) => RenameError::NoSuchRelease(name),
        ResolveError::Unreadable(why) => RenameError::Io(why),
    })?;
    if release.is_out() {
        return Err(RenameError::Out);
    }
    let label = judged(releases, release, label).map_err(RenameError::Label)?;
    let folder = ReleaseFolder::of(root, manifest, release.key.as_ref());
    let mut file = read_release_file(folder.path())
        .map_err(RenameError::Io)?
        .unwrap_or_default();
    file.label = Some(label.clone());
    write_release_file(folder.path(), &file).map_err(|error| RenameError::Io(error.to_string()))?;
    Ok(Release {
        label: Some(label),
        ..release.clone()
    })
}

/// The label `text` is, when `release` may take it.
fn judged(releases: &Releases, release: &Release, text: &str) -> Result<Label, LabelRefusal> {
    let label = Label::parse(text)?;
    may_take(releases.all(), &release.key, &label)?;
    Ok(label)
}

/// Refuses `label`, which passed D6, for the release stored under `key` among `releases`: New
/// Release's own label, and one another release has, ignoring case (D6, D35). Renaming and
/// turning a release into a label both judge by it.
pub(super) fn may_take(
    releases: &[Release],
    key: &ReleaseVersion,
    label: &Label,
) -> Result<(), LabelRefusal> {
    if label.same(&Label::parse(PLACEHOLDER_LABEL)?) {
        return Err(LabelRefusal::Placeholder);
    }
    let others: Vec<Label> = releases
        .iter()
        .filter(|other| &other.key != key)
        .filter_map(|other| other.label.clone())
        .collect();
    unique(label, &others)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::UNIX_EPOCH;

    use super::*;
    use crate::app::releases::ReleaseFile;
    use crate::domain::{
        Epic, ReleaseNumber, Signature, TicketBody, TicketId, TicketTitle, all_signed, with_release,
    };
    use crate::fakes::FakeVcs;

    const ID: &str = "01a3185c-5000-7bab-abab-abababababab";
    const MANIFEST: &str = concat!(
        "[project]\nname = \"bookshelf\"\n\n",
        "[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n\n",
        "[release]\ntag = \"v{version}\"\n",
    );

    fn manifest() -> Manifest {
        MANIFEST.parse().expect("the manifest loads")
    }

    fn folder(root: &Path, key: &str) -> PathBuf {
        ReleaseFolder::of(root, &manifest(), key).path().to_owned()
    }

    /// A release folder, with a `release.toml` when a label is given.
    fn add(root: &Path, key: &str, label: Option<&str>) {
        let folder = folder(root, key);
        fs::create_dir_all(&folder).expect("a folder");
        if let Some(label) = label {
            let file = ReleaseFile {
                label: Some(Label::parse(label).expect("a label")),
                ..ReleaseFile::default()
            };
            write_release_file(&folder, &file).expect("write");
        }
    }

    /// Renames in the project at `root`, whose released versions are `tags`.
    fn try_rename(
        root: &Path,
        tags: &[&str],
        name: &str,
        label: &str,
    ) -> Result<Release, RenameError> {
        let vcs = FakeVcs::default();
        for tag in tags {
            vcs.tag_at(tag, UNIX_EPOCH);
        }
        let releases = Releases::read(root, &manifest(), &root.join("state"), Some(&vcs), None);
        rename(root, &manifest(), &releases, name, label)
    }

    fn text(root: &Path, key: &str) -> String {
        fs::read_to_string(folder(root, key).join("release.toml")).expect("the file")
    }

    #[test]
    fn rename_to_a_label_in_use_is_refused() {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path();
        add(root, ID, Some("Steadier build"));
        add(root, "0.6.6", Some("Labels before numbers"));
        let before = text(root, ID);
        let refused = try_rename(root, &[], ID, "LABELS before numbers");
        let held = "Labels before numbers".to_owned();
        assert_eq!(refused, Err(RenameError::Label(LabelRefusal::InUse(held))));
        assert_eq!(text(root, ID), before);
        // Its own label is not another's.
        try_rename(root, &[], ID, "Steadier Build").expect("renamed");
    }

    #[test]
    fn rename_to_new_release_is_refused() {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path();
        add(root, ID, Some("Steadier build"));
        let before = text(root, ID);
        for typed in [PLACEHOLDER_LABEL, "  new release "] {
            assert_eq!(
                try_rename(root, &[], ID, typed),
                Err(RenameError::Label(LabelRefusal::Placeholder))
            );
        }
        assert_eq!(
            try_rename(root, &[], ID, "0.7.0"),
            Err(RenameError::Label(LabelRefusal::NotALetterFirst))
        );
        assert_eq!(text(root, ID), before);
    }

    #[test]
    fn rename_of_a_release_out_is_refused() {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path();
        add(root, "0.6.5", None);
        assert_eq!(
            try_rename(root, &["v0.6.5"], "0.6.5", "Steadier build"),
            Err(RenameError::Out)
        );
        assert!(!folder(root, "0.6.5").join("release.toml").exists());
        assert_eq!(
            try_rename(root, &[], "Nothing", "Steadier build"),
            Err(RenameError::NoSuchRelease("Nothing".to_owned()))
        );
        // Before it is out, one numbered before labels gets a file.
        try_rename(root, &[], "0.6.5", "Steadier build").expect("renamed");
        assert_eq!(text(root, "0.6.5"), "label = \"Steadier build\"\n");
    }

    #[test]
    fn renaming_a_selected_release_leaves_every_epic_signed() {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path();
        add(root, ID, None);
        let number = |text| Some(ReleaseNumber::parse(text).expect("a number"));
        let file = ReleaseFile {
            label: Some(Label::parse("Steadier build").expect("a label")),
            number: number("0.6.7"),
            was: number("0.6.61"),
        };
        write_release_file(&folder(root, ID), &file).expect("write");
        let body = TicketBody::from(with_release(ID, "The goal.").as_str());
        let epics = [Epic {
            id: TicketId::from(12_u64),
            title: TicketTitle::from("An epic"),
            signature: Some(Signature::of(&body, UNIX_EPOCH)),
            body,
            tasks: Vec::new(),
            planned_at: None,
            challengers: Vec::new(),
            records: Vec::new(),
            plan_again: None,
        }];

        let renamed =
            try_rename(root, &[], "steadier build", "Through the night").expect("renamed");

        assert!(all_signed(&epics, renamed.key.as_ref()));
        assert_eq!(renamed.shown(), "0.6.7 Through the night");
        let label = Some(Label::parse("Through the night").expect("a label"));
        assert_eq!(
            read_release_file(&folder(root, ID)),
            Ok(Some(ReleaseFile { label, ..file }))
        );
    }
}
