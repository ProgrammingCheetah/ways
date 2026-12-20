//! A release as zaf knows it (D1, D9).

use std::time::SystemTime;

use super::{Label, ReleaseId, ReleaseNumber};
use crate::domain::{ArchivedBy, ReleaseVersion, VersionState};

/// One release of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// What zaf stores it under: its ID, or its number when numbered before labels.
    pub key: ReleaseVersion,
    /// Its ID, when its key is one.
    pub id: Option<ReleaseId>,
    /// What the Engineer reads.
    pub label: Option<Label>,
    /// Its number, once given.
    pub number: Option<ReleaseNumber>,
    /// When it was made.
    pub made: Option<SystemTime>,
    /// When it was released.
    pub released_at: Option<SystemTime>,
    /// Active, archived or unknown.
    pub state: VersionState,
}

impl Release {
    /// What the Engineer reads: the number and the label (D9). A release numbered before labels
    /// has its key for its number; one with neither a number nor a label shows its key.
    pub fn shown(&self) -> String {
        let number = match (&self.number, &self.id) {
            (Some(number), _) => Some(number.as_str()),
            (None, None) => Some(self.key.as_str()),
            (None, Some(_)) => None,
        };
        match (number, &self.label) {
            (Some(number), Some(label)) => format!("{number} {}", label.as_str()),
            (Some(number), None) => number.to_owned(),
            (None, Some(label)) => label.as_str().to_owned(),
            (None, None) => self.key.as_str().to_owned(),
        }
    }

    /// Whether it has been released: its release archived it, whether or not its date is known.
    pub fn is_out(&self) -> bool {
        self.state == VersionState::Archived(ArchivedBy::Release)
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;

    const ID: &str = "01a3185c-5000-7bab-abab-abababababab";

    fn release(key: &str, label: Option<&str>, number: Option<&str>) -> Release {
        Release {
            key: ReleaseVersion::from(key),
            id: ReleaseId::parse(key),
            label: label.map(|text| Label::parse(text).expect("a label")),
            number: number.map(|text| ReleaseNumber::parse(text).expect("a number")),
            made: None,
            released_at: None,
            state: VersionState::Active,
        }
    }

    #[test]
    fn release_shows_number_and_label_once_numbered() {
        let numbered = release(ID, Some("Steadier build"), Some("0.6.7"));
        assert_eq!(numbered.shown(), "0.6.7 Steadier build");
    }

    #[test]
    fn release_shows_its_label_alone_before_its_number() {
        let unnumbered = release(ID, Some("Steadier build"), None);
        assert_eq!(unnumbered.shown(), "Steadier build");
    }

    #[test]
    fn release_numbered_before_labels_shows_its_number() {
        assert_eq!(release("0.6.5", None, None).shown(), "0.6.5");
    }

    #[test]
    fn release_numbered_before_labels_shows_the_label_its_file_gives() {
        let labelled = release("0.6.6", Some("Labels before numbers"), None);
        assert_eq!(labelled.shown(), "0.6.6 Labels before numbers");
    }

    #[test]
    fn release_is_out_once_its_release_archived_it() {
        let mut one = release("0.6.5", None, None);
        assert!(!one.is_out());
        one.state = VersionState::Archived(ArchivedBy::Engineer { at: UNIX_EPOCH });
        assert!(!one.is_out());
        one.state = VersionState::Archived(ArchivedBy::Release);
        assert!(one.is_out());
    }
}
