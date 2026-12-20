//! A release's number: exactly `x.y.z` (D7).

use semver::Version;

/// A release's number, ordered as a version is.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReleaseNumber(Version, String);

impl ReleaseNumber {
    /// The number `text` is: three numbers with no leading zero, no pre-release or build part
    /// and nothing around them; else none.
    pub fn parse(text: &str) -> Option<Self> {
        let version = Version::parse(text).ok()?;
        (version.pre.is_empty() && version.build.is_empty()).then(|| Self::of(version))
    }

    /// The number offered when none was given: 0.1.0.
    pub fn first() -> Self {
        Self::of(Version::new(0, 1, 0))
    }

    /// The patch after this one.
    pub fn next_patch(&self) -> Self {
        let Version {
            major,
            minor,
            patch,
            ..
        } = self.0;
        Self::of(Version::new(major, minor, patch.saturating_add(1)))
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.1
    }

    /// The number as a version.
    pub fn version(&self) -> &Version {
        &self.0
    }

    fn of(version: Version) -> Self {
        let text = version.to_string();
        Self(version, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_number_takes_three_numbers() {
        let number = ReleaseNumber::parse("0.6.9").expect("three numbers");
        assert_eq!(number.as_str(), "0.6.9");
        assert_eq!(number.next_patch().as_str(), "0.6.10");
        assert!(number < number.next_patch());
    }

    #[test]
    fn release_number_refuses_a_suffix_or_two_numbers() {
        for text in [
            "0.6",
            "0.6.6.1",
            "0.6.6-rc.1",
            "0.6.6+build",
            "0.6.6a",
            "v0.6.6",
            "0.06.6",
            "0.6.6 ",
        ] {
            assert_eq!(ReleaseNumber::parse(text), None, "{text}");
        }
    }
}
