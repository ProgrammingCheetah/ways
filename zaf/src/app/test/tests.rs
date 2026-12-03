use std::cell::RefCell;

use super::*;
use crate::ports::GateVerdict;

/// A shell that records each line and passes it.
#[derive(Default)]
struct Recording(RefCell<Vec<String>>);

impl Shell for Recording {
    fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
        self.0.borrow_mut().push(line.as_ref().to_owned());
        Ok(GateRun {
            verdict: GateVerdict::Passed,
            output: String::new(),
        })
    }
}

fn template() -> CommandLine {
    CommandLine::from("cargo test {name} -- --exact")
}

#[test]
fn run_test_fills_the_name_as_one_shell_word() {
    let shell = Recording::default();
    run_test(&template(), &shell, &TestName::from("zaf_test_runs")).expect("runs");
    run_test(&template(), &shell, &TestName::from("a b; touch pwned")).expect("runs");
    assert_eq!(
        *shell.0.borrow(),
        [
            "cargo test zaf_test_runs -- --exact",
            "cargo test 'a b; touch pwned' -- --exact",
        ]
    );
}

#[test]
fn run_test_refuses_an_empty_name_or_a_line_break_and_runs_nothing() {
    let shell = Recording::default();
    for name in ["", "  ", "one\ntwo", "one\rtwo", "one\n"] {
        let refused = run_test(&template(), &shell, &TestName::from(name));
        assert!(
            matches!(refused, Err(PortError::Rejected(_))),
            "{name:?}: {refused:?}"
        );
    }
    assert!(shell.0.borrow().is_empty(), "{:?}", shell.0.borrow());
}
