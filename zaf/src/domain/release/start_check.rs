//! Nothing builds without a number (D22).

use super::Release;

/// The sentence that refuses to start work on `release` while it has no number; none once it
/// may start. A release numbered before labels, which has no ID, has its key for its number.
pub fn unnumbered_refusal(release: &Release) -> Option<String> {
    (release.number.is_none() && release.id.is_some()).then(|| {
        format!(
            "{} has no number yet: give it one in Waiting on You",
            release.shown()
        )
    })
}
