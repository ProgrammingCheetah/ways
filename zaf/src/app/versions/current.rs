//! The current release: the one the chair shows first (D16).

use std::io;
use std::path::Path;

use crate::domain::{Release, ReleaseOrder, ReleaseVersion, VersionState, ordered};

/// The file in the state folder that keeps the current release's key.
const CURRENT_FILE: &str = "current-version";

/// Keeps `key` in `state_dir` as the current release.
///
/// # Errors
///
/// The file could not be written.
pub fn make_current(state_dir: &Path, key: &ReleaseVersion) -> io::Result<()> {
    std::fs::create_dir_all(state_dir)?;
    std::fs::write(state_dir.join(CURRENT_FILE), format!("{key}\n"))
}

/// The current release among `releases`: the one kept in `state_dir`, while it is among them and
/// not archived; else the first active one in the one order; none when no release is active.
pub fn current_release(state_dir: &Path, releases: &[Release]) -> Option<ReleaseVersion> {
    let kept = releases.iter().find(|release| {
        !matches!(release.state, VersionState::Archived(_))
            && is_kept_as_current(state_dir, &release.key)
    });
    if let Some(release) = kept {
        return Some(release.key.clone());
    }
    ordered(releases.to_vec(), ReleaseOrder::ReleaseDate)
        .into_iter()
        .find(|release| release.state == VersionState::Active)
        .map(|release| release.key)
}

/// Whether `key` is the one kept in `state_dir` as current, whatever its state.
pub fn is_kept_as_current(state_dir: &Path, key: &ReleaseVersion) -> bool {
    std::fs::read_to_string(state_dir.join(CURRENT_FILE))
        .is_ok_and(|kept| kept.trim() == key.as_str())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::domain::ArchivedBy;

    const ID: &str = "01a3185c-5000-7bab-abab-abababababab";

    fn release(key: &str, made: u64, state: VersionState) -> Release {
        Release {
            key: ReleaseVersion::from(key),
            id: None,
            label: None,
            number: None,
            made: Some(UNIX_EPOCH + Duration::from_secs(made)),
            released_at: None,
            state,
        }
    }

    /// Listed out of the one order, which here is by when each was made.
    fn releases() -> Vec<Release> {
        let archived = VersionState::Archived(ArchivedBy::Engineer { at: UNIX_EPOCH });
        vec![
            release("0.6.10", 3, VersionState::Active),
            release("0.6.4", 1, archived),
            release(ID, 2, VersionState::Active),
        ]
    }

    #[test]
    fn current_release_is_kept_as_its_key() {
        let dir = tempfile::tempdir().expect("a folder");
        let state = dir.path().join("state");
        let key = ReleaseVersion::from("0.6.10");
        make_current(&state, &key).expect("kept");
        assert_eq!(
            std::fs::read_to_string(state.join("current-version")).expect("the file"),
            "0.6.10\n"
        );
        assert_eq!(current_release(&state, &releases()), Some(key));
    }

    #[test]
    fn current_release_falls_back_to_the_first_active_in_order() {
        let dir = tempfile::tempdir().expect("a folder");
        let first = Some(ReleaseVersion::from(ID));
        assert_eq!(current_release(dir.path(), &releases()), first, "none kept");
        for (kept, why) in [("0.5.0", "gone"), ("0.6.4", "archived")] {
            make_current(dir.path(), &ReleaseVersion::from(kept)).expect("kept");
            assert_eq!(current_release(dir.path(), &releases()), first, "{why}");
        }
        assert_eq!(current_release(dir.path(), &[]), None);
    }
}
