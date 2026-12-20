//! A release's label: what the Engineer reads (D6). The one place a label is judged: every edge
//! that takes one parses it here, since a model's text reaches it and the terminal prints it.

use std::fmt;

use icu_properties::props::{DefaultIgnorableCodePoint, GeneralCategory, GeneralCategoryGroup};
use icu_properties::{CodePointMapData, CodePointSetData};
use unicode_normalization::UnicodeNormalization;

/// The label `zaf release new` gives, which no rename may take.
pub const PLACEHOLDER_LABEL: &str = "New Release";

/// The most characters a label may have, counted in NFC.
const MAX_CHARS: usize = 48;

/// The most characters a stored label may have, counted in NFC: far more than any label a later
/// zaf would take, and few enough that a label on every launch's command line never makes it too
/// long to start.
const MAX_STORED_CHARS: usize = 256;

/// A label that passed D6.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label(String);

/// Why a label is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelRefusal {
    /// Nothing is left once trimmed.
    Empty,
    /// It has this many characters, more than a label may.
    TooLong(usize),
    /// It holds this character, which a label may not.
    Unprintable(char),
    /// Its first character is not a letter.
    NotALetterFirst,
    /// Another release has this label.
    InUse(String),
    /// It is [`PLACEHOLDER_LABEL`].
    Placeholder,
}

impl fmt::Display for LabelRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the label is empty"),
            Self::TooLong(count) => {
                write!(f, "the label has {count} characters, more than a label may")
            }
            Self::Unprintable(refused) => write!(
                f,
                "the label holds a character it may not, U+{:04X}",
                u32::from(*refused)
            ),
            Self::NotALetterFirst => f.write_str("a label starts with a letter"),
            Self::InUse(held) => write!(f, "another release is labelled {held}"),
            Self::Placeholder => {
                f.write_str("that label is New Release's own, and no rename takes it")
            }
        }
    }
}

impl Label {
    /// The label `text` is, trimmed and in NFC.
    pub fn parse(text: &str) -> Result<Self, LabelRefusal> {
        let label: String = text.trim().nfc().collect();
        let Some(first) = label.chars().next() else {
            return Err(LabelRefusal::Empty);
        };
        if let Some(refused) = label.chars().find(|c| !printable(*c)) {
            return Err(LabelRefusal::Unprintable(refused));
        }
        if !GeneralCategoryGroup::Letter.contains(category(first)) {
            return Err(LabelRefusal::NotALetterFirst);
        }
        let count = label.chars().count();
        if count > MAX_CHARS {
            return Err(LabelRefusal::TooLong(count));
        }
        Ok(Self(label))
    }

    /// The label a `release.toml` holds (D4, I1), which a later zaf may have judged by rules wider
    /// than D6: its first character and the kinds of character it shows are not judged, and it
    /// may be longer than D6 allows, up to [`MAX_STORED_CHARS`], so a label that zaf took still
    /// reads. It is trimmed and put in NFC, and refused when nothing is left, when it is longer
    /// still, or when it holds a character that would reach the terminal unseen or move it: a
    /// control, format or line-breaking character, one that draws nothing over text or is
    /// default-ignorable, or a space other than the plain one. A label the Engineer or a model
    /// gives is judged by [`Label::parse`].
    pub fn stored(text: &str) -> Result<Self, LabelRefusal> {
        let label: String = text.trim().nfc().collect();
        if label.is_empty() {
            return Err(LabelRefusal::Empty);
        }
        if let Some(refused) = label.chars().find(|c| unsafe_to_show(*c)) {
            return Err(LabelRefusal::Unprintable(refused));
        }
        let count = label.chars().count();
        if count > MAX_STORED_CHARS {
            return Err(LabelRefusal::TooLong(count));
        }
        Ok(Self(label))
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the two are one label, ignoring case.
    pub fn same(&self, other: &Label) -> bool {
        folded(&self.0) == folded(&other.0)
    }

    /// Whether `typed`, trimmed and in NFC, is this label, ignoring case. The typed text is not
    /// judged as a label, so a stored label D6 would refuse can still be named.
    pub fn is_named(&self, typed: &str) -> bool {
        let typed: String = typed.trim().nfc().collect();
        !typed.is_empty() && folded(&typed) == folded(&self.0)
    }
}

/// Refuses `label` when one of `others` is the same label.
pub fn unique(label: &Label, others: &[Label]) -> Result<(), LabelRefusal> {
    match others.iter().find(|other| label.same(other)) {
        Some(other) => Err(LabelRefusal::InUse(other.0.clone())),
        None => Ok(()),
    }
}

fn category(c: char) -> GeneralCategory {
    CodePointMapData::<GeneralCategory>::new().get(c)
}

/// Whether a label may hold `c`: a letter, mark, number, punctuation, symbol or the plain space,
/// and one that shows. What is left out is control, format, private-use, unassigned and every
/// other separator.
fn printable(c: char) -> bool {
    let shown = GeneralCategoryGroup::Letter
        .union(GeneralCategoryGroup::Mark)
        .union(GeneralCategoryGroup::Number)
        .union(GeneralCategoryGroup::Punctuation)
        .union(GeneralCategoryGroup::Symbol);
    c == ' '
        || (shown.contains(category(c))
            && !CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(c))
}

/// Whether `c` may not be shown even in a label a later zaf took: a control, format, line or
/// paragraph separator, a space other than U+0020, a default-ignorable character (the Hangul
/// fillers, the variation selectors) or one that draws nothing over text.
fn unsafe_to_show(c: char) -> bool {
    let category = category(c);
    matches!(
        category,
        GeneralCategory::Control
            | GeneralCategory::Format
            | GeneralCategory::LineSeparator
            | GeneralCategory::ParagraphSeparator
    ) || (category == GeneralCategory::SpaceSeparator && c != ' ')
        || CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(c)
        || crate::domain::text::is_hidden_format(c)
}

/// `text` with its case taken out. Lowering, raising and lowering again brings together what one
/// lowering keeps apart: `ß`, `ẞ` and `SS`, or the two small sigmas.
fn folded(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .nfc()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(text: &str) -> Label {
        Label::parse(text).unwrap_or_else(|refusal| panic!("{text:?}: {refusal:?}"))
    }

    fn refuses_each(characters: &[char]) {
        for &c in characters {
            assert_eq!(
                Label::parse(&format!("Steady{c}build")),
                Err(LabelRefusal::Unprintable(c)),
                "U+{:04X}",
                u32::from(c)
            );
        }
    }

    #[test]
    fn label_takes_printable_text_starting_with_a_letter() {
        for text in [
            "a",
            "Labels before numbers",
            "Release 2: the \"fast\" one, at 50% + €1 (½)",
            "Über Ωμέγα 发布 हिन्दी",
            PLACEHOLDER_LABEL,
        ] {
            assert_eq!(label(text).as_str(), text);
        }
        assert_eq!(label("  Steadier build\n").as_str(), "Steadier build");
        for text in ["", "   ", "\n\t"] {
            assert_eq!(Label::parse(text), Err(LabelRefusal::Empty), "{text:?}");
        }
    }

    #[test]
    fn label_refuses_a_control_or_format_character() {
        refuses_each(&[
            '\0', '\t', '\n', '\u{1b}', '\u{7f}', '\u{9b}', // controls
            '\u{ad}', '\u{200b}', '\u{200d}', '\u{202e}', '\u{2066}', '\u{feff}', // formats
            '\u{600}',  // a format character that is not default-ignorable
        ]);
    }

    #[test]
    fn label_refuses_a_separator_private_use_or_unassigned_character() {
        refuses_each(&[
            '\u{2028}',
            '\u{2029}', // line and paragraph separators
            '\u{a0}',
            '\u{3000}', // spaces other than the plain one
            '\u{e000}',
            '\u{10fffd}', // private use
            '\u{378}',
            '\u{ffff}', // unassigned
        ]);
    }

    #[test]
    fn label_refuses_an_invisible_letter() {
        refuses_each(&[
            '\u{115f}', '\u{1160}', '\u{3164}', '\u{ffa0}', // letters that show nothing
            '\u{34f}', '\u{fe0f}', // marks that show nothing
        ]);
        assert_eq!(
            Label::parse("\u{3164}"),
            Err(LabelRefusal::Unprintable('\u{3164}'))
        );
    }

    #[test]
    fn label_typed_in_nfd_is_the_nfc_label() {
        let typed = label("Cafe\u{301}");
        assert_eq!(typed.as_str(), "Caf\u{e9}");
        assert_eq!(typed, label("Caf\u{e9}"));
    }

    #[test]
    fn label_refuses_more_than_48_characters() {
        // Characters are counted, not bytes, and in NFC.
        label(&"é".repeat(48));
        label(&"e\u{301}".repeat(48));
        label(&format!("  {}  ", "a".repeat(48)));
        assert_eq!(
            Label::parse(&"é".repeat(49)),
            Err(LabelRefusal::TooLong(49))
        );
    }

    #[test]
    fn label_refuses_a_first_character_that_is_not_a_letter() {
        for text in ["0.6.6", "2nd", "-a", "\"Quoted\"", "€uro", "\u{301}a"] {
            assert_eq!(
                Label::parse(text),
                Err(LabelRefusal::NotALetterFirst),
                "{text:?}"
            );
        }
    }

    #[test]
    fn label_stored_by_a_later_zaf_reads_whatever_its_length_or_first_character() {
        for text in [
            "1st light",
            &"a".repeat(60),
            "\"Quoted\"",
            "Cafe\u{301}",
            &"b".repeat(256),
        ] {
            let stored = Label::stored(text).unwrap_or_else(|why| panic!("{text:?}: {why}"));
            assert_eq!(stored.as_str(), text.nfc().collect::<String>());
        }
        assert_eq!(
            Label::stored("  Steadier build\n").map(|label| label.as_str().to_owned()),
            Ok("Steadier build".to_owned())
        );
        assert_eq!(Label::stored(" \t"), Err(LabelRefusal::Empty));
        // Long enough to be read, never so long that a launch's command line fails.
        assert_eq!(
            Label::stored(&"b".repeat(257)),
            Err(LabelRefusal::TooLong(257))
        );
        for c in [
            '\u{1b}',
            '\u{7}',
            '\u{202e}',
            '\u{200b}',
            '\u{2028}',
            '\u{fe0f}',
            '\n',
            // Characters that show nothing: the Hangul fillers, the grapheme joiner and a
            // variation selector, all default-ignorable.
            '\u{3164}',
            '\u{115f}',
            '\u{ffa0}',
            '\u{34f}',
            '\u{e0100}',
            '\u{e01ef}',
            // Spaces other than the plain one.
            '\u{a0}',
            '\u{2003}',
            '\u{3000}',
            '\u{202f}',
        ] {
            assert_eq!(
                Label::stored(&format!("Steady{c}build")),
                Err(LabelRefusal::Unprintable(c)),
                "U+{:04X}",
                u32::from(c)
            );
        }
    }

    #[test]
    fn label_is_named_by_its_text_ignoring_case_though_d6_would_refuse_it() {
        let stored = Label::stored("1st light").expect("stored");
        for typed in ["1st light", " 1ST LIGHT\n", "1st Light"] {
            assert!(stored.is_named(typed), "{typed:?}");
        }
        for typed in ["", "  ", "1st", "first light"] {
            assert!(!stored.is_named(typed), "{typed:?}");
        }
        assert!(label("Straße").is_named("STRASSE"));
    }

    #[test]
    fn label_in_use_is_refused_ignoring_case() {
        for (held, typed) in [
            ("Steadier build", "STEADIER BUILD"),
            ("Straße", "STRASSE"),
            ("Straße", "STRAẞE"),
            ("οδός", "ΟΔΌΣ"),
        ] {
            let others = [label("Through the night"), label(held)];
            assert!(label(typed).same(&others[1]), "{held} and {typed}");
            assert_eq!(
                unique(&label(typed), &others),
                Err(LabelRefusal::InUse(held.to_owned()))
            );
        }
        let others = [label("Steadier build")];
        assert_eq!(unique(&label("Steadier builds"), &others), Ok(()));
        assert_eq!(unique(&label("Cafe"), &[label("Café")]), Ok(()));
    }
}
