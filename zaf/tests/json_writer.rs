//! The guard of the one JSON writer (0.6.3 D30): no CLI module prints JSON but through
//! `cli::json`, so what the writer does to its text reaches every verb's `--json`.
//!
//! It reads the CLI's sources, test code left out, and refuses the ways JSON gets to standard
//! output past the writer.

use std::path::{Path, PathBuf};

/// The writer itself, which may serialise and print.
const WRITER: &str = "cli/json.rs";

/// The serialisations that are not output: `(file, the line's code)`.
const NOT_PRINTED: [(&str, &str); 1] = [(
    // The check's record, written to its file under `.zaf/runs/`.
    "cli/check.rs",
    "let text = serde_json::to_string_pretty(record).map_err(std::io::Error::other)?;",
)];

/// The module whose `--json` is no JSON: `zaf setup` keeps its plain lines then.
const PLAIN_UNDER_JSON: &str = "cli/setup.rs";

/// What turns a value into JSON text.
const SERIALISERS: [&str; 5] = [
    "to_string_pretty",
    "serde_json::to_string",
    "serde_json::to_vec",
    "serde_json::to_writer",
    "serde_json::{to_",
];

/// The macros that print, or build text to print.
const TEXT_MACROS: [&str; 5] = ["print!", "println!", "write!", "writeln!", "format!"];

/// The macros that put text out; none belongs in a `--json` branch.
const PRINT_MACROS: [&str; 4] = ["print!", "println!", "write!", "writeln!"];

/// The openings of a branch taken for `--json` alone.
const JSON_BRANCHES: [&str; 3] = ["if cli.json {", "if self.cli.json {", "if json {"];

/// `source` without its comment lines and its inline test module.
fn code(source: &str) -> String {
    let end = source
        .find("#[cfg(test)]\nmod ")
        .map_or(source.len(), |at| {
            // A `mod tests;` names a file, which is left out by its name.
            let opens = source[at..]
                .lines()
                .nth(1)
                .is_some_and(|l| l.ends_with('{'));
            if opens { at } else { source.len() }
        });
    source[..end]
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text from the bracket at `open` to the one that closes it; brackets in strings do not
/// count.
fn bracketed(code: &str, open: usize) -> &str {
    let (mut depth, mut quoted, mut escaped) = (0_usize, false, false);
    for (at, c) in code[open..].char_indices() {
        if quoted {
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
            continue;
        }
        match c {
            '"' => quoted = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &code[open..open + at + 1];
                }
            }
            _ => {}
        }
    }
    &code[open..]
}

/// Where `name`, a macro's name with its `!`, is called: not as the end of a longer name.
fn calls<'a>(code: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    code.match_indices(name).filter_map(|(at, _)| {
        let before = code[..at].chars().next_back();
        let longer = before.is_some_and(|c| c.is_alphanumeric() || c == '_');
        (!longer).then_some(at + name.len())
    })
}

/// Whether a text macro's arguments hold JSON: a name with `json` in it, as an argument or
/// captured in the format string, or an object written by hand.
fn holds_json(arguments: &str) -> bool {
    let mut outside = String::new();
    let (mut quoted, mut escaped, mut captured) = (false, false, false);
    for c in arguments.chars() {
        if quoted {
            match c {
                '{' => captured = true,
                '}' | ':' => captured = false,
                _ if captured => outside.push(c),
                _ => {}
            }
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
        } else if c == '"' {
            quoted = true;
            captured = false;
            outside.push(' ');
        } else {
            outside.push(c);
        }
    }
    let named = outside.replace("cli.json", "").to_lowercase();
    // `{{\"` in a format string: the opening of an object and its first key.
    named.contains("json") || arguments.contains("{{\\\"")
}

/// What `source`, the CLI module `file`, does past the writer.
fn faults(file: &str, source: &str) -> Vec<String> {
    let code = code(source);
    let mut faults = Vec::new();
    for line in code.lines().map(str::trim) {
        let allowed = NOT_PRINTED.contains(&(file, line));
        if !allowed && SERIALISERS.iter().any(|s| line.contains(s)) {
            faults.push(format!("{file}: serialises JSON itself: {line}"));
        }
    }
    for name in TEXT_MACROS {
        for open in calls(&code, name) {
            let arguments = bracketed(&code, open);
            if holds_json(arguments) {
                faults.push(format!("{file}: {name} of JSON: {arguments}"));
            }
        }
    }
    for open in calls(&code, "json!") {
        let after = &code[open + bracketed(&code, open).len()..];
        if after.trim_start().starts_with(".to_string()") {
            faults.push(format!("{file}: turns a json! value into text itself"));
        }
    }
    for branch in JSON_BRANCHES.iter().filter(|_| file != PLAIN_UNDER_JSON) {
        for (at, _) in code.match_indices(branch) {
            let block = bracketed(&code, at + branch.len() - 1);
            for name in PRINT_MACROS {
                if calls(block, name).next().is_some() {
                    faults.push(format!("{file}: {name} in a --json branch: {block}"));
                }
            }
        }
    }
    faults
}

/// Every source file under `dir`, test files left out.
fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a source folder") {
        let path = entry.expect("an entry").path();
        if path.file_stem().is_some_and(|stem| stem == "tests") {
            continue;
        }
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn json_output_escapes_c1_and_bidi_characters() {
    // DEL, both ends of C1 with CSI, bidi controls, zero-width ones, and a tag character,
    // which takes a surrogate pair.
    let hostile =
        "\u{7f}\u{80}\u{9b}\u{9f}\u{61c}\u{200b}\u{200f}\u{202e}\u{2066}\u{feff}\u{e0041}";
    let value = serde_json::json!({ hostile: format!("a{hostile}b é\u{a0}\n") });

    let line = zaf::cli::json::json_line(&value).expect("a line");
    let pretty =
        zaf::cli::json::clean_json(&serde_json::to_string_pretty(&value).expect("pretty JSON"));

    // The UTF-16 units of `hostile`, spelled out; the last two are the surrogate pair.
    let escaped: String = [
        "007f", "0080", "009b", "009f", "061c", "200b", "200f", "202e", "2066", "feff", "db40",
        "dc41",
    ]
    .map(|unit| format!("\\u{unit}"))
    .concat();
    for text in [line, pretty] {
        assert!(
            !text.chars().any(|c| c != '\n' && hostile.contains(c)),
            "raw: {text:?}"
        );
        // Once in the key and once in the value.
        assert_eq!(text.matches(&escaped).count(), 2, "{text}");
        // Printable characters beyond the ranges stay as they are.
        assert!(text.contains("b é\u{a0}\\n"), "{text}");
        let read: serde_json::Value = serde_json::from_str(&text).expect("still JSON");
        assert_eq!(read, value);
    }
}

#[test]
fn every_json_verb_prints_through_the_one_writer() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![src.join("cli.rs")];
    sources(&src.join("cli"), &mut files);

    // The guard sees each way past the writer, so an empty answer below means something.
    for past in [
        r#"println!("{}", json!({ "a": 1 }));"#,
        r#"println!("{json}");"#,
        r#"println!("{}", view.to_json());"#,
        r#"println!("{{\"passed\":true}}");"#,
        r#"let text = serde_json::to_string(record)?;"#,
        r#"let text = json!({ "a": 1 }).to_string();"#,
        r#"if cli.json { println!("{report}"); }"#,
    ] {
        assert!(!faults("cli/past.rs", past).is_empty(), "missed: {past}");
    }

    let mut found = Vec::new();
    let mut through = 0;
    for path in files {
        let file = path
            .strip_prefix(&src)
            .expect("under src")
            .to_string_lossy()
            .replace('\\', "/");
        if file == WRITER {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("a source file");
        through += code(&source).matches("print_json").count();
        found.extend(faults(&file, &source));
    }

    assert!(found.is_empty(), "past cli::json:\n{}", found.join("\n"));
    assert!(through > 0, "no CLI module reaches the writer");
}
