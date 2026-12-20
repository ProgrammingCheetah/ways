//! Lower numbers ship first (D24).

use super::Release;
use crate::domain::{ReleaseVersion, VersionState};

/// The release of `others` that `release` waits for before it may ship, the lowest numbered when
/// several hold it; none when it may. `selected` says whether the release of a key has every open
/// epic signed.
///
/// A lower number holds when it was given by the ask or its release is Selected, until that
/// release is out or archived; one whose state cannot be read is neither, so it holds too. A
/// release numbered before labels was never asked its number, so it holds only while Selected.
pub fn waits_to_ship<'a>(
    release: &Release,
    others: &'a [Release],
    selected: &dyn Fn(&ReleaseVersion) -> bool,
) -> Option<&'a Release> {
    let own = release.number.as_ref()?;
    others
        .iter()
        .filter(|other| {
            other.number.as_ref().is_some_and(|number| number < own)
                && !matches!(other.state, VersionState::Archived(_))
                && (other.id.is_some() || selected(&other.key))
        })
        .min_by_key(|other| other.number.as_ref())
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;
    use crate::domain::{ArchivedBy, ReleaseId, ReleaseNumber};

    const FIRST: &str = "01a3185c-5000-7bab-abab-abababababab";
    const SECOND: &str = "01a3185c-5001-7bab-abab-abababababab";

    fn release(key: &str, number: Option<&str>) -> Release {
        Release {
            key: ReleaseVersion::from(key),
            id: ReleaseId::parse(key),
            label: None,
            number: number.map(|text| ReleaseNumber::parse(text).expect("a number")),
            made: None,
            released_at: None,
            state: VersionState::Active,
        }
    }

    fn held_by<'a>(one: &Release, others: &'a [Release], selected: &[&str]) -> Option<&'a str> {
        waits_to_ship(one, others, &|key| selected.contains(&key.as_str()))
            .map(|other| other.key.as_str())
    }

    #[test]
    fn release_waits_to_ship_while_a_lower_numbered_one_is_not_out() {
        let one = release(SECOND, Some("0.6.10"));

        // Numbered by the ask, whether or not it is still Selected.
        let asked = [release(FIRST, Some("0.6.9"))];
        assert_eq!(held_by(&one, &asked, &[]), Some(FIRST));

        // Numbered before labels: only while Selected.
        let older = [release("0.6.8", Some("0.6.8"))];
        assert_eq!(held_by(&one, &older, &["0.6.8"]), Some("0.6.8"));
        assert_eq!(held_by(&one, &older, &[]), None);

        // A state that cannot be read is neither out nor archived.
        let mut unknown = release(FIRST, Some("0.6.9"));
        unknown.state = VersionState::Unknown("no forge".to_owned());
        assert_eq!(held_by(&one, &[unknown], &[]), Some(FIRST));

        // The lowest one is named; the release itself and higher ones never hold it.
        let several = [
            release(FIRST, Some("0.6.9")),
            one.clone(),
            release("0.6.7", Some("0.6.7")),
            release("0.6.11", Some("0.6.11")),
        ];
        let all_selected = ["0.6.7", "0.6.11", SECOND];
        assert_eq!(held_by(&one, &several, &all_selected), Some("0.6.7"));
        assert_eq!(held_by(&several[2], &several, &all_selected), None);
    }

    #[test]
    fn release_ships_once_the_lower_one_is_out_or_archived() {
        let one = release(SECOND, Some("0.6.10"));
        for by in [ArchivedBy::Release, ArchivedBy::Engineer { at: UNIX_EPOCH }] {
            let mut lower = release(FIRST, Some("0.6.9"));
            lower.state = VersionState::Archived(by);
            assert_eq!(held_by(&one, &[lower], &[FIRST]), None, "{by:?}");
        }
        // A release with no number is lower than none.
        let unnumbered = [release(FIRST, None)];
        assert_eq!(held_by(&one, &unnumbered, &[FIRST]), None);
    }
}
