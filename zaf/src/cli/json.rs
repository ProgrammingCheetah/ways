//! JSON on standard output, with no terminal escape in it (0.6.3 design D30).
//!
//! The one writer: every verb's `--json` goes out through it, and the
//! `every_json_verb_prints_through_the_one_writer` test holds the CLI modules to it.

use std::fmt::Write as _;

use serde::Serialize;

use crate::domain::is_hidden_format;

/// Print `value` as JSON on standard output, its text cleaned by [`clean_json`].
pub fn print_json<T: Serialize>(value: &T) -> std::io::Result<()> {
    println!("{}", json_line(value)?);
    Ok(())
}

/// [`print_json`] over several indented lines, for the reports a person also reads.
pub fn print_json_pretty<T: Serialize>(value: &T) -> std::io::Result<()> {
    println!("{}", clean_json(&serde_json::to_string_pretty(value)?));
    Ok(())
}

/// The line [`print_json`] prints, for a verb that hands its output back before it is printed.
pub fn json_line<T: Serialize>(value: &T) -> std::io::Result<String> {
    Ok(clean_json(&serde_json::to_string(value)?))
}

/// Say on standard error why a value was not printed, for a verb whose exit code stands anyway.
pub fn or_say(printed: std::io::Result<()>) {
    if let Err(error) = printed {
        crate::eprintln_zaf!("zaf: cannot print the result as JSON: {error}");
    }
}

/// The JSON `text` with U+007F to U+009F and every hidden format character (the bidi and
/// zero-width ones among them, [`is_hidden_format`]) written as `\uXXXX`, so none reaches a
/// terminal raw and every value still reads back as it was.
///
/// `text` is serialised JSON: such a character can only stand inside one of its strings, and the
/// serialiser has already escaped the C0 controls there.
pub fn clean_json(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '\u{007F}'..='\u{009F}') || is_hidden_format(character) {
            // JSON's `\u` names a UTF-16 unit, so a character past U+FFFF takes two.
            for unit in character.encode_utf16(&mut [0; 2]) {
                // Writing to a `String` cannot fail.
                let _ = write!(clean, "\\u{unit:04x}");
            }
        } else {
            clean.push(character);
        }
    }
    clean
}
