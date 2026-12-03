//! The task kind: what is checkable about a task, line by line, with no model.
//!
//! The light gate runs; each test named on `Tests:` runs through the manifest's
//! `[gate] tests` template; each interface id on `Interfaces:` is searched as a
//! symbol in the whole tree (`Architecture:` is not read); every `Acceptance:` line is listed as manual
//! for the reviewer. Names are the backticked spans of a field, or, when it has
//! none, its comma- or semicolon-separated items that are one identifier each;
//! any other item is prose and listed as manual.

mod symbols;

use std::path::Path;

use super::{Shell, Verdict};
use crate::domain::TaskBody;
use crate::manifest::CommandLine;
use crate::ports::{Gate, GateLevel, GateVerdict, PortError};

/// The placeholder a `[gate] tests` template carries for the test's name.
pub const NAME_PLACEHOLDER: &str = "{name}";

/// What a line checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, strum::Display)]
#[strum(serialize_all = "snake_case")]
pub enum LineKind {
    /// The light gate.
    Gate,
    /// A test named on `Tests:`.
    Test,
    /// An interface id on `Interfaces:`.
    Interface,
    /// An `Acceptance:` line.
    Acceptance,
}

/// How a line came out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineStatus {
    /// Checked and holds.
    Pass,
    /// Checked and does not hold, and why.
    Fail(String),
    /// Prose: for the reviewer to judge.
    Manual,
    /// Not checkable here: the project declares nothing to check it with.
    Skipped(String),
}

/// One line of a task check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskLine {
    /// What it checks.
    pub kind: LineKind,
    /// The test name, interface id or acceptance text.
    pub subject: String,
    /// How it came out.
    pub status: LineStatus,
}

/// A finished task check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskCheck {
    /// Every line, gate first, then tests, interfaces and acceptance.
    pub lines: Vec<TaskLine>,
}

impl TaskCheck {
    /// Clean only when no line failed.
    pub fn verdict(&self) -> Verdict {
        let failed = self
            .lines
            .iter()
            .any(|line| matches!(line.status, LineStatus::Fail(_)));
        if failed {
            Verdict::MustFix
        } else {
            Verdict::Clean
        }
    }
}

/// What a task check runs with; `None` where the manifest declares nothing.
pub struct TaskInputs<'a> {
    /// The gate, when `[gate]` is declared.
    pub gate: Option<&'a dyn Gate>,
    /// The `[gate] tests` template, when declared.
    pub tests: Option<&'a CommandLine>,
    /// The shell that runs each named test.
    pub shell: &'a dyn Shell,
    /// The tree an interface symbol is searched in: the task's workspace.
    pub root: &'a Path,
}

/// Checks a task's body against the tree: the gate once, then every behaviour's tests,
/// interfaces and acceptance lines, in section order. An older body is one behaviour.
pub fn check_task(body: &TaskBody, inputs: &TaskInputs<'_>) -> TaskCheck {
    let mut lines = vec![gate_line(inputs.gate)];
    let behaviours = body.behaviours();

    for behaviour in &behaviours {
        let (tests, test_prose) = names(&behaviour.tests);
        for name in tests {
            let status = test_status(&name, inputs);
            lines.push(line(LineKind::Test, name, status));
        }
        lines.extend(manual(LineKind::Test, test_prose));
    }

    for behaviour in &behaviours {
        let (interfaces, interface_prose) = names(&behaviour.interfaces);
        for id in interfaces {
            let symbol = id.rsplit("::").next().unwrap_or(&id);
            let status = if symbols::defines(inputs.root, symbol) {
                LineStatus::Pass
            } else {
                LineStatus::Fail("not found in the tree".to_owned())
            };
            lines.push(line(LineKind::Interface, id.clone(), status));
        }
        lines.extend(manual(LineKind::Interface, interface_prose));
    }

    let acceptance = body.acceptance().into_iter().map(str::to_owned).collect();
    lines.extend(manual(LineKind::Acceptance, acceptance));
    TaskCheck { lines }
}

fn line(kind: LineKind, subject: String, status: LineStatus) -> TaskLine {
    TaskLine {
        kind,
        subject,
        status,
    }
}

fn manual(kind: LineKind, subjects: Vec<String>) -> impl Iterator<Item = TaskLine> {
    subjects
        .into_iter()
        .map(move |subject| line(kind, subject, LineStatus::Manual))
}

fn gate_line(gate: Option<&dyn Gate>) -> TaskLine {
    let status = match gate.map(|gate| gate.run(GateLevel::Light)) {
        None => LineStatus::Skipped("no [gate] declared".to_owned()),
        Some(Ok(gate_run)) if gate_run.verdict == GateVerdict::Passed => LineStatus::Pass,
        Some(Ok(gate_run)) => LineStatus::Fail(last_line(&gate_run.output)),
        Some(Err(PortError::Unavailable(reason))) => LineStatus::Skipped(reason),
        Some(Err(error)) => LineStatus::Fail(error.to_string()),
    };
    line(LineKind::Gate, GateLevel::Light.to_string(), status)
}

fn test_status(name: &str, inputs: &TaskInputs<'_>) -> LineStatus {
    let Some(template) = inputs.tests else {
        return LineStatus::Skipped("no [gate] tests template declared".to_owned());
    };
    run_named_test(template, inputs.shell, name)
}

/// Runs one named test: `name` fills the `{name}` of the `[gate] tests` template as one shell
/// word ([`shell_word`]), and the shell runs the line. The one runner of a named test, for a
/// task's `Tests:` and for an epic's `Done when:` lines alike. Only [`LineStatus::Pass`] and
/// [`LineStatus::Fail`] come back.
pub fn run_named_test(template: &CommandLine, shell: &dyn Shell, name: &str) -> LineStatus {
    match shell.run(&named_test_line(template, name)) {
        Ok(gate_run) if gate_run.verdict == GateVerdict::Passed => LineStatus::Pass,
        Ok(gate_run) => LineStatus::Fail(last_line(&gate_run.output)),
        Err(error) => LineStatus::Fail(error.to_string()),
    }
}

/// The line that runs the test `name` names: the `[gate] tests` template with `name` as one shell
/// word ([`shell_word`]) in its `{name}`. The one place a named test's line is made, for
/// `zaf check` and `zaf test` alike.
pub fn named_test_line(template: &CommandLine, name: &str) -> CommandLine {
    CommandLine::from(
        template
            .as_ref()
            .replace(NAME_PLACEHOLDER, &shell_word(name)),
    )
}

/// `name` as one word of a shell line. A plain name (letters, digits and `_ : . - /`) stands as it
/// is; any other is single-quoted, so a name of several words is one argument and nothing in a
/// ticket's name is run by the shell.
fn shell_word(name: &str) -> String {
    let plain = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.' | '-' | '/'));
    if plain {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "'\\''"))
    }
}

fn last_line(output: &str) -> String {
    output
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("failed")
        .to_owned()
}

/// The names in a field, and its prose items.
fn names(field: &str) -> (Vec<String>, Vec<String>) {
    let field = field.trim();
    if matches!(field, "" | "—" | "-" | "none") {
        return (Vec::new(), Vec::new());
    }
    if field.contains('`') {
        let quoted = field
            .split('`')
            .skip(1)
            .step_by(2)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
        return (quoted, Vec::new());
    }
    let mut found = Vec::new();
    let mut prose = Vec::new();
    for item in field
        .split([',', ';'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
    {
        if is_identifier(item) {
            found.push(item.to_owned());
        } else {
            prose.push(item.to_owned());
        }
    }
    (found, prose)
}

fn is_identifier(text: &str) -> bool {
    text.chars()
        .all(|character| character.is_alphanumeric() || matches!(character, '_' | ':'))
}

#[cfg(test)]
mod tests;
