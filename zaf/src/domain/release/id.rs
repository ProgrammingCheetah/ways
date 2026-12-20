//! A release's ID: a UUIDv7 in its lowercase 36-character form (D2).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use uuid::{Builder, Uuid, Variant, Version};

/// The ID of a release made from 0.6.6 on, which is also its key.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReleaseId(Uuid, String);

impl ReleaseId {
    /// The ID `text` is; none when it is not a v7 ID in lowercase.
    pub fn parse(text: &str) -> Option<Self> {
        let id = Self::of(Uuid::try_parse(text).ok()?);
        let v7 = id.0.get_version() == Some(Version::SortRand);
        (v7 && id.0.get_variant() == Variant::RFC4122 && id.1 == text).then_some(id)
    }

    /// When the ID was made: its first 48 bits.
    pub fn made(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(self.millis())
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.1
    }

    fn millis(&self) -> u64 {
        (self.0.as_u128() >> 80) as u64
    }

    fn of(uuid: Uuid) -> Self {
        Self(uuid, uuid.hyphenated().to_string())
    }
}

/// A new ID made at `at`, one millisecond later for as long as an ID of `taken` holds it.
pub fn mint_id(at: SystemTime, random: [u8; 10], taken: &[ReleaseId]) -> ReleaseId {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let mut millis = since.as_millis() as u64;
    while taken.iter().any(|id| id.millis() == millis) {
        millis += 1;
    }
    ReleaseId::of(Builder::from_unix_timestamp_millis(millis, &random).into_uuid())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(millis: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(millis)
    }

    #[test]
    fn release_id_reads_back_the_time_it_was_made() {
        let id = mint_id(at(1_800_000_000_123), [0xAB; 10], &[]);
        assert_eq!(id.made(), at(1_800_000_000_123));
        assert_eq!(ReleaseId::parse(id.as_str()), Some(id));
    }

    #[test]
    fn release_id_refuses_a_text_that_is_not_a_v7_id() {
        for text in [
            "",
            "0.6.6",
            // A v4 ID, and a v7 ID of another variant.
            "01a3185c-5000-4bab-abab-abababababab",
            "01a3185c-5000-7bab-cbab-abababababab",
            // Other forms of a v7 ID.
            "01a3185c50007bababababababababab",
            "{01a3185c-5000-7bab-abab-abababababab}",
            "urn:uuid:01a3185c-5000-7bab-abab-abababababab",
            " 01a3185c-5000-7bab-abab-abababababab",
        ] {
            assert_eq!(ReleaseId::parse(text), None, "{text}");
        }
    }

    #[test]
    fn release_id_refuses_uppercase() {
        let text = "01a3185c-5000-7bab-abab-abababababab";
        assert!(ReleaseId::parse(text).is_some());
        assert_eq!(ReleaseId::parse(&text.to_uppercase()), None);
    }

    #[test]
    fn release_ids_made_in_one_millisecond_go_one_apart() {
        // The later IDs have smaller random bytes, so only their time can order them.
        let first = mint_id(at(5), [0xFF; 10], &[]);
        let second = mint_id(at(5), [0; 10], std::slice::from_ref(&first));
        let third = mint_id(at(5), [0; 10], &[second.clone(), first.clone()]);
        assert_eq!(second.made(), at(6));
        assert_eq!(third.made(), at(7));
        assert!(first < second && second < third);
    }
}
