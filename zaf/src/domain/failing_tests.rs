//! The names of the tests a gate's output says failed (0.6.5 design D3): a pure reader of the
//! output of `cargo test` and `nextest`.

use crate::newtype::text_newtype;

text_newtype! {
    /// A test's name, as a task's `Tests:` field, `zaf test` and a gate's output give it.
    TestName
}

/// The tests `output` names as failed, each once, in the order first named; empty when it
/// names none this reader recognises.
///
/// It reads `cargo test`'s failure lines and its closing list of failures, and `nextest`'s
/// `FAIL` lines, whose binary id is left out of the name.
pub fn failing_tests(output: &str) -> Vec<TestName> {
    let lines: Vec<&str> = output.lines().collect();
    let mut names: Vec<TestName> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let found = if *line == "failures:" {
            summary(&lines[at + 1..])
        } else {
            cargo_line(line)
                .or_else(|| nextest_line(line))
                .into_iter()
                .collect()
        };
        for name in found.into_iter().map(TestName::from) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

/// `test <name> ... FAILED`, without the note libtest adds after some names.
fn cargo_line(line: &str) -> Option<&str> {
    let name = line.strip_prefix("test ")?.strip_suffix(" ... FAILED")?;
    let notes = [" - should panic", " - compile fail", " - compile"];
    Some(
        notes
            .iter()
            .find_map(|note| name.strip_suffix(note))
            .unwrap_or(name),
    )
}

/// The indented names after `failures:`, when `test result: FAILED` closes them: the same
/// heading also opens the failed tests' own output, which may hold anything.
fn summary<'a>(after: &[&'a str]) -> Vec<&'a str> {
    let names: Vec<&str> = after
        .iter()
        .map_while(|line| line.strip_prefix("    "))
        .collect();
    let closed = matches!(
        &after[names.len()..],
        ["", result, ..] if result.starts_with("test result: FAILED")
    );
    if closed { names } else { Vec::new() }
}

/// `FAIL [<time>] <binary> <name>`, after `TRY <n>` on a retried run and with a
/// `(<done>/<all>)` counter before the binary in newer versions.
fn nextest_line(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let line = match line.strip_prefix("TRY ") {
        Some(tried) => tried.split_once(' ')?.1,
        None => line,
    };
    let (_time, rest) = line.strip_prefix("FAIL [")?.split_once(']')?;
    let rest = rest.trim_start();
    let rest = match rest.strip_prefix('(') {
        Some(counter) => counter.split_once(')')?.1.trim_start(),
        None => rest,
    };
    let (_binary, name) = rest.split_once(' ')?;
    Some(name.trim())
}

#[cfg(test)]
mod tests;
