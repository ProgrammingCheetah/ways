//! `zaf test <name>` (D11 of 0.6.1): one named test, the `[gate] tests` line with `{name}`
//! filled, in the current workspace. An instance runs a test through it, since its profile
//! derives no `Bash` rule from the gate's words.
//!
//! The test runs in `[environment.gate]`'s environment with every `token_env` name removed,
//! since it runs code the instance wrote (QA C3): the shell is the composition's tests shell,
//! whose environment `environment_for` makes with the gate as consumer.
//!
//! [`test`] is the plan's `zaf-test.working`, the working verb the word rules and the keyless
//! refusal wait for.

use crate::app::actions::VERSION_VAR;
use crate::app::check::task::named_test_line;
use crate::composition::Composition;
use crate::manifest::CommandLine;
use crate::newtype::text_newtype;
use crate::ports::{GateRun, PortError, Shell};

text_newtype! {
    /// A test's name, as a task's `Tests:` field and `zaf test` give it.
    TestName
}

/// Runs the test `name` names through `[gate] tests`, in the current directory (the caller's
/// workspace; the broker runs a verb there), with the manifest's `[env]` set and the gate's
/// environment over it. Its exit and output are the [`GateRun`].
///
/// A name that is empty or holds a line break, and a project with no `[gate] tests` line, are
/// [`PortError::Rejected`] saying why, and nothing runs.
pub fn test(composition: &Composition, name: &TestName) -> Result<GateRun, PortError> {
    let template = tests_line(composition)?;
    let dir = std::env::current_dir().map_err(|error| {
        PortError::Backend(format!("the current directory cannot be read: {error}"))
    })?;
    // A value of `[env]` that needs a version the caller has not set runs nothing, as in
    // `zaf check`.
    let version = std::env::var(VERSION_VAR)
        .ok()
        .filter(|version| !version.is_empty());
    let env = composition
        .project_env(version.as_deref())
        .map_err(|error| PortError::Unavailable(format!("{error}; set {VERSION_VAR}")))?;
    let shell = composition.tests_shell_in_with_env(&dir, &env);
    run_test(template, shell.as_ref(), name)
}

/// Runs the test `name` names through `template`, the `[gate] tests` line, on `shell`: `{name}`
/// is filled as one shell word, as `zaf check` fills it. A name that is empty or holds a line
/// break is refused before anything runs.
fn run_test(
    template: &CommandLine,
    shell: &dyn Shell,
    name: &TestName,
) -> Result<GateRun, PortError> {
    refuse_name(name)?;
    shell.run(&named_test_line(template, name.as_str()))
}

/// The project's `[gate] tests` line, or the refusal of a project that has none.
fn tests_line(composition: &Composition) -> Result<&CommandLine, PortError> {
    composition
        .manifest()
        .gate
        .as_ref()
        .and_then(|gate| gate.tests.as_ref())
        .ok_or_else(|| {
            PortError::Rejected(
                "the project declares no `[gate] tests` line, so no test can be run by name; \
                 run the whole gate with `zaf check <task>`"
                    .to_owned(),
            )
        })
}

/// Refuses a name no test could have: empty, or holding a line break, which would end the
/// shell's line.
fn refuse_name(name: &TestName) -> Result<(), PortError> {
    let text = name.as_str();
    if text.trim().is_empty() {
        return Err(PortError::Rejected(
            "a test's name is empty: name the test to run".to_owned(),
        ));
    }
    if text.contains(['\n', '\r']) {
        return Err(PortError::Rejected(
            "a test's name holds a line break: name one test, on one line".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
