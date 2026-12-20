//! The number offered for a release (D18).

use super::ReleaseNumber;

/// The patch after the highest of `given`, or 0.1.0 with none given.
pub fn next_number(given: &[ReleaseNumber]) -> ReleaseNumber {
    given
        .iter()
        .max()
        .map_or_else(ReleaseNumber::first, ReleaseNumber::next_patch)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(texts: &[&str]) -> Vec<ReleaseNumber> {
        texts
            .iter()
            .map(|text| ReleaseNumber::parse(text).expect("a number"))
            .collect()
    }

    #[test]
    fn next_number_is_the_patch_after_the_highest_given() {
        for (given, next) in [
            (&["0.6.6"][..], "0.6.7"),
            (&["0.6.10", "0.6.9", "0.5.12"], "0.6.11"),
            (&["0.6.6", "1.0.0", "0.9.9"], "1.0.1"),
            (&[], "0.1.0"),
        ] {
            assert_eq!(next_number(&numbers(given)).as_str(), next, "{given:?}");
        }
    }
}
