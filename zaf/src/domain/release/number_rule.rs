//! Which number a release may be given (D19).

use std::fmt;

use super::{Release, ReleaseNumber};
use crate::domain::{VersionState, printable};

/// What the rule reads besides the release itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberFacts {
    /// Every number given, out or not.
    pub given: Vec<ReleaseNumber>,
    /// The numbers whose tag or integration branch exists.
    pub taken: Vec<ReleaseNumber>,
    /// Whether the release is Selected: every open epic of it is signed.
    pub selected: bool,
}

/// Why a number is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumberRefusal {
    /// The text typed is not `x.y.z`.
    NotThreeNumbers(String),
    /// It is not higher than this number, already given.
    NotHigher(ReleaseNumber),
    /// Its tag or integration branch exists.
    Taken(ReleaseNumber),
    /// The release already has this number.
    HasOne(ReleaseNumber),
    /// Not every epic of the release is signed.
    NotSelected,
    /// The release is out or archived.
    NotActive,
}

impl fmt::Display for NumberRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotThreeNumbers(typed) => write!(
                f,
                "`{}` is not a release number: give three numbers, such as 0.6.7",
                printable(typed)
            ),
            Self::NotHigher(highest) => write!(
                f,
                "the number must be higher than {}, already given",
                highest.as_str()
            ),
            Self::Taken(number) => write!(
                f,
                "{} is taken: its tag or integration branch exists",
                number.as_str()
            ),
            Self::HasOne(number) => {
                write!(f, "the release already has the number {}", number.as_str())
            }
            Self::NotSelected => {
                f.write_str("the release is not Selected: sign every open epic of it first")
            }
            Self::NotActive => f.write_str(
                "the release is not active: it is out, archived or its state cannot be read",
            ),
        }
    }
}

/// The number `typed` is, when `release` may be given it.
///
/// What is wrong with the release is said before what is wrong with the number, and a taken
/// number before one that is only not higher.
pub fn check_number(
    typed: &str,
    release: &Release,
    facts: &NumberFacts,
) -> Result<ReleaseNumber, NumberRefusal> {
    if release.state != VersionState::Active {
        return Err(NumberRefusal::NotActive);
    }
    if let Some(number) = &release.number {
        return Err(NumberRefusal::HasOne(number.clone()));
    }
    if !facts.selected {
        return Err(NumberRefusal::NotSelected);
    }
    let number = ReleaseNumber::parse(typed)
        .ok_or_else(|| NumberRefusal::NotThreeNumbers(typed.to_owned()))?;
    if facts.taken.contains(&number) {
        return Err(NumberRefusal::Taken(number));
    }
    match facts.given.iter().max() {
        Some(highest) if number <= *highest => Err(NumberRefusal::NotHigher(highest.clone())),
        _ => Ok(number),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{ArchivedBy, ReleaseVersion};

    fn number(text: &str) -> ReleaseNumber {
        ReleaseNumber::parse(text).expect("a number")
    }

    fn release() -> Release {
        Release {
            key: ReleaseVersion::from("01a3185c-5000-7bab-abab-abababababab"),
            id: None,
            label: None,
            number: None,
            made: None,
            released_at: None,
            state: VersionState::Active,
        }
    }

    fn facts() -> NumberFacts {
        NumberFacts {
            given: vec![number("0.6.6"), number("0.6.5")],
            taken: Vec::new(),
            selected: true,
        }
    }

    fn refusal(typed: &str, release: &Release, facts: &NumberFacts) -> NumberRefusal {
        let refused = check_number(typed, release, facts).expect_err("refused");
        let sentence = refused.to_string();
        assert!(
            !sentence.is_empty() && !sentence.contains('\n'),
            "{sentence}"
        );
        refused
    }

    #[test]
    fn number_not_three_numbers_is_refused() {
        for typed in [
            "",
            "0.7",
            "v0.7.0",
            "0.7.0-rc.1",
            " 0.7.0",
            "0.7.0\u{1b}[2J",
        ] {
            let refused = refusal(typed, &release(), &facts());
            assert_eq!(refused, NumberRefusal::NotThreeNumbers(typed.to_owned()));
            assert!(!refused.to_string().contains('\u{1b}'));
        }
        assert_eq!(
            check_number("0.6.7", &release(), &facts()),
            Ok(number("0.6.7"))
        );
    }

    #[test]
    fn number_not_higher_than_every_one_given_is_refused() {
        for typed in ["0.6.6", "0.6.5", "0.1.0"] {
            assert_eq!(
                refusal(typed, &release(), &facts()),
                NumberRefusal::NotHigher(number("0.6.6"))
            );
        }
    }

    #[test]
    fn number_whose_tag_or_branch_exists_is_refused() {
        let mut facts = facts();
        facts.taken = vec![number("0.6.6"), number("0.6.8")];
        for typed in ["0.6.6", "0.6.8"] {
            assert_eq!(
                refusal(typed, &release(), &facts),
                NumberRefusal::Taken(number(typed))
            );
        }
    }

    #[test]
    fn number_for_a_release_with_one_is_refused() {
        let mut release = release();
        release.number = Some(number("0.6.4"));
        assert_eq!(
            refusal("0.6.7", &release, &facts()),
            NumberRefusal::HasOne(number("0.6.4"))
        );
    }

    #[test]
    fn number_for_a_release_not_selected_is_refused() {
        let mut facts = facts();
        facts.selected = false;
        assert_eq!(
            refusal("0.6.7", &release(), &facts),
            NumberRefusal::NotSelected
        );
    }

    #[test]
    fn number_for_a_release_out_or_archived_is_refused() {
        for by in [
            ArchivedBy::Release,
            ArchivedBy::Engineer {
                at: std::time::UNIX_EPOCH,
            },
        ] {
            let mut release = release();
            release.state = VersionState::Archived(by);
            assert_eq!(
                refusal("0.6.7", &release, &facts()),
                NumberRefusal::NotActive
            );
        }
    }
}
