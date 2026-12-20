//! The one order of releases (D10, D11, D14, call 11).

use std::time::SystemTime;

use super::{Release, ReleaseNumber};
use crate::domain::{ArchivedBy, VersionState};

/// What releases are ordered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseOrder {
    /// The released ones by release date, then the ones not out by when they were made.
    ReleaseDate,
}

/// `releases` in the order `by` names.
pub fn ordered(mut releases: Vec<Release>, by: ReleaseOrder) -> Vec<Release> {
    match by {
        ReleaseOrder::ReleaseDate => releases.sort_by(|a, b| {
            by_release_date(a)
                .cmp(&by_release_date(b))
                .then_with(|| a.key.as_str().cmp(b.key.as_str()))
        }),
    }
    releases
}

/// Where a release stands before its key breaks a tie. The fields compare in this order.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Place<'a> {
    not_out: bool,
    undated: bool,
    date: Option<SystemTime>,
    /// Orders the undated ones alone; one with no number follows those with one.
    number: (bool, Option<&'a ReleaseNumber>),
}

/// Out by its date, or with none by what archived it; dated by its release when out, else by
/// when it was made.
fn by_release_date(release: &Release) -> Place<'_> {
    let out = release.released_at.is_some()
        || release.state == VersionState::Archived(ArchivedBy::Release);
    let date = if out {
        release.released_at
    } else {
        release.made
    };
    let number = release.number.as_ref().filter(|_| date.is_none());
    Place {
        not_out: !out,
        undated: date.is_none(),
        date,
        number: (date.is_none() && number.is_none(), number),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::domain::ReleaseVersion;

    fn at(seconds: u64) -> Option<SystemTime> {
        Some(UNIX_EPOCH + Duration::from_secs(seconds))
    }

    fn release(key: &str, made: Option<SystemTime>, state: VersionState) -> Release {
        Release {
            key: ReleaseVersion::from(key),
            id: None,
            label: None,
            number: ReleaseNumber::parse(key),
            made,
            released_at: None,
            state,
        }
    }

    fn out(key: &str, made: Option<SystemTime>, released_at: Option<SystemTime>) -> Release {
        Release {
            released_at,
            ..release(key, made, VersionState::Archived(ArchivedBy::Release))
        }
    }

    fn active(key: &str, made: Option<SystemTime>) -> Release {
        release(key, made, VersionState::Active)
    }

    fn keys(releases: Vec<Release>) -> Vec<String> {
        ordered(releases, ReleaseOrder::ReleaseDate)
            .iter()
            .map(|release| release.key.as_str().to_owned())
            .collect()
    }

    #[test]
    fn released_releases_come_first_by_release_date() {
        let releases = vec![
            active("0.1.0", at(1)),
            out("0.3.0", at(2), at(20)),
            out("0.5.0", at(3), at(10)),
            out("0.4.0", at(4), at(20)),
        ];
        assert_eq!(keys(releases), ["0.5.0", "0.3.0", "0.4.0", "0.1.0"]);
    }

    #[test]
    fn releases_not_out_follow_in_the_order_they_were_made() {
        let engineer = VersionState::Archived(ArchivedBy::Engineer { at: UNIX_EPOCH });
        let unknown = VersionState::Unknown("unreadable".to_owned());
        let releases = vec![
            active("0.9.0", None),
            active("0.2.0", at(30)),
            release("0.8.0", at(10), engineer),
            active("0.7.0", None),
            release("b", at(20), unknown),
            active("a", at(20)),
            active("c", None),
            out("0.6.0", at(40), at(50)),
        ];
        assert_eq!(
            keys(releases),
            ["0.6.0", "0.8.0", "a", "b", "0.2.0", "0.7.0", "0.9.0", "c"]
        );
    }

    #[test]
    fn released_release_with_no_date_follows_the_dated_ones_by_number() {
        let releases = vec![
            active("0.1.0", at(1)),
            out("0.10.0", at(2), None),
            out("0.9.0", at(3), None),
            out("0.11.0", at(4), at(100)),
        ];
        assert_eq!(keys(releases), ["0.11.0", "0.9.0", "0.10.0", "0.1.0"]);
    }

    #[test]
    fn order_has_release_date_as_its_one_value() {
        // A second value stops this match from compiling.
        match ReleaseOrder::ReleaseDate {
            ReleaseOrder::ReleaseDate => {}
        }
    }
}
