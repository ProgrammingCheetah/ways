//! New Release (D32).

use std::io;
use std::path::Path;
use std::time::SystemTime;

use super::{ReleaseFile, Releases, write_release_file};
use crate::app::release::ReleaseFolder;
use crate::domain::{Label, PLACEHOLDER_LABEL, ReleaseId, ReleaseVersion, VersionState, mint_id};
use crate::manifest::Manifest;

/// The key of the release New Release gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewRelease {
    /// A release made now.
    Made(ReleaseVersion),
    /// The new release already there, which is handed back.
    There(ReleaseVersion),
}

/// Makes a release labelled New Release, its ID minted from `at` and `random`, unless one not
/// archived is there: that one is handed back. One archived, by the Engineer or its release, does
/// not count: its Understanding would never come. One whose state cannot be read counts, so a
/// failed read makes no other each time.
pub fn new_release(
    root: &Path,
    manifest: &Manifest,
    releases: &Releases,
    at: SystemTime,
    random: [u8; 10],
) -> io::Result<NewRelease> {
    let placeholder = Label::parse(PLACEHOLDER_LABEL)
        .map_err(|why| io::Error::other(format!("the placeholder label is refused: {why:?}")))?;
    let there = releases.all().iter().find(|release| {
        !matches!(release.state, VersionState::Archived(_))
            && release
                .label
                .as_ref()
                .is_some_and(|label| label.same(&placeholder))
    });
    if let Some(release) = there {
        return Ok(NewRelease::There(release.key.clone()));
    }
    let taken: Vec<ReleaseId> = releases
        .all()
        .iter()
        .filter_map(|release| release.id.clone())
        .collect();
    let id = mint_id(at, random, &taken);
    let folder = ReleaseFolder::of(root, manifest, id.as_str());
    folder.ensure()?;
    let file = ReleaseFile {
        label: Some(placeholder),
        ..ReleaseFile::default()
    };
    write_release_file(folder.path(), &file)?;
    Ok(NewRelease::Made(ReleaseVersion::from(id.as_str())))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::app::release::{Phase, phase_due};
    use crate::app::releases::read_release_file;
    use crate::fakes::FakeVcs;

    const MANIFEST: &str = concat!(
        "[project]\nname = \"bookshelf\"\n\n",
        "[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n\n",
        "[release]\ntag = \"v{version}\"\n",
    );

    fn manifest() -> Manifest {
        MANIFEST.parse().expect("the manifest loads")
    }

    fn make(root: &Path, millis: u64) -> NewRelease {
        let vcs = FakeVcs::default();
        let releases = Releases::read(root, &manifest(), &root.join("state"), Some(&vcs), None);
        let at = UNIX_EPOCH + Duration::from_millis(millis);
        new_release(root, &manifest(), &releases, at, [7; 10]).expect("new release")
    }

    fn made(root: &Path) -> ReleaseVersion {
        match make(root, 1_800_000_000_000) {
            NewRelease::Made(key) => key,
            there => panic!("{there:?}"),
        }
    }

    fn folder(root: &Path, key: &ReleaseVersion) -> ReleaseFolder {
        ReleaseFolder::of(root, &manifest(), key.as_ref())
    }

    fn names(path: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(path)
            .expect("a folder")
            .map(|entry| entry.expect("an entry").file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn release_new_makes_an_id_folder_labelled_new_release() {
        let temp = tempfile::tempdir().expect("temp dir");
        let key = made(temp.path());
        let id = ReleaseId::parse(key.as_ref()).expect("an ID");
        let at = UNIX_EPOCH + Duration::from_millis(1_800_000_000_000);
        assert_eq!(id.made(), at);
        let path = folder(temp.path(), &key).path().to_owned();
        assert_eq!(names(&path), ["release.toml"]);
        assert_eq!(
            fs::read_to_string(path.join("release.toml")).expect("the file"),
            "label = \"New Release\"\n"
        );
    }

    #[test]
    fn release_new_hands_back_the_new_release_there() {
        let temp = tempfile::tempdir().expect("temp dir");
        let key = made(temp.path());
        let again = make(temp.path(), 1_900_000_000_000);
        assert_eq!(again, NewRelease::There(key.clone()));
        let releases = temp.path().join(".teams/releases");
        let first: &str = key.as_ref();
        assert_eq!(names(&releases), [first]);

        // Once it has another label, New Release makes one again.
        let path = folder(temp.path(), &key);
        let mut file = read_release_file(path.path())
            .expect("it reads")
            .expect("a file");
        file.label = Some(Label::parse("Steadier build").expect("a label"));
        write_release_file(path.path(), &file).expect("write");
        let next = make(temp.path(), 1_900_000_000_000);
        assert!(matches!(next, NewRelease::Made(_)));
        assert_eq!(names(&releases).len(), 2);
    }

    /// One archived by the Engineer is not handed back: its Understanding line would never
    /// come, so New Release makes another.
    #[test]
    fn release_new_does_not_hand_back_an_archived_one() {
        let temp = tempfile::tempdir().expect("temp dir");
        let key = made(temp.path());
        let entry = format!("[\"{key}\"]\nstate = \"archived\"\nat = 2026-12-14T10:00:00Z\n");
        fs::write(temp.path().join(".teams/releases/versions.toml"), entry).expect("archived");

        let next = make(temp.path(), 1_900_000_000_000);

        let NewRelease::Made(other) = next else {
            panic!("an archived one is handed back: {next:?}");
        };
        assert_ne!(other, key);
        // The new one is handed back, being active.
        assert_eq!(
            make(temp.path(), 1_950_000_000_000),
            NewRelease::There(other)
        );
    }

    /// One whose state cannot be read counts: a versions file that does not read makes no other
    /// New Release each time it is asked for.
    #[test]
    fn release_new_hands_back_one_whose_state_cannot_be_read() {
        let temp = tempfile::tempdir().expect("temp dir");
        let key = made(temp.path());
        fs::write(
            temp.path().join(".teams/releases/versions.toml"),
            "this is [not toml",
        )
        .expect("unreadable");

        assert_eq!(make(temp.path(), 1_900_000_000_000), NewRelease::There(key));
    }

    #[test]
    fn new_release_has_its_understanding_due() {
        let temp = tempfile::tempdir().expect("temp dir");
        let key = made(temp.path());
        let due = phase_due(&folder(temp.path(), &key), &[], key.as_ref());
        assert_eq!(due.phase, Phase::Understanding);
    }
}
