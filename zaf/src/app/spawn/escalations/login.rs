//! A run that failed on zaf's model login (design 0.6.3, E10 D59): the scheduler raises one
//! escalated question per version, however many runs fail, marked `Login failed: <run>.`.
//!
//! The failed runs are read from the run folders and never stored. Which text is a login failure
//! is the caller's to say ([`failed_on_login`](crate::domain::failed_on_login)). The question goes
//! on the lowest-numbered open epic of the version, and while any open epic of the version has
//! one, open or ruled, no second is raised.

use std::path::Path;

use super::{one_line, raise};
use crate::adapters::runner::{ERRORS_FILE, REPORT_FILE};
use crate::app::broker::LAUNCH_ENDED;
use crate::app::releases::Releases;
use crate::app::spawn::runs::{self, Run};
use crate::domain::{
    Epic, Escalation, EscalationReason, Escalator, Instance, RulingText, RunId, TicketId,
    of_version,
};
use crate::ports::{Board, NewQuestion, PortError};

/// The opening of the question's marker.
const MARKER: &str = "Login failed: ";

/// Why the question is escalated at once: only the Engineer can save a login.
pub const LOGIN_FAILED_REASON: &str =
    "A run could not log in to its model, and only you can save a new login.";

/// The recommended answer.
pub const LOGIN_FAILED_RECOMMENDED: &str =
    "Run `zaf login save` in your terminal, then rule this question.";

/// A run that failed on the login, with the line of its output that says so.
struct Failed {
    instance: Instance,
    line: String,
}

/// The question's marker, its last sentence: `Login failed: <run>.`
pub fn login_failed_marker(run: &RunId) -> String {
    format!("{MARKER}{run}.")
}

/// The question for `run`, whose output said `line`.
pub fn login_failed_question(run: &RunId, line: &str) -> String {
    format!(
        "zaf's model login failed ({}): run `zaf login save` in your terminal. {}",
        one_line(line).trim_end_matches('.'),
        login_failed_marker(run)
    )
}

/// Whether `text` is a login-failed question: it ends with `Login failed: <run>.`
pub fn is_login_failed(text: &str) -> bool {
    login_failed_run(text).is_some()
}

/// The run a login-failed question names: the `<run>` of the `Login failed: <run>.` its text
/// ends with; none for a text that does not end so.
pub fn login_failed_run(text: &str) -> Option<RunId> {
    text.trim()
        .strip_suffix('.')
        .and_then(|rest| rest.rsplit_once(MARKER))
        .map(|(_, run)| run)
        .filter(|run| run.parse::<Instance>().is_ok())
        .map(RunId::from)
}

/// The instance of a run folder: from its launch record, else from its slug
/// `<role>-instance-<n>-on-<epic>`, as a phase's run folder has no record.
fn instance_of(run: &Run) -> Option<Instance> {
    run.instance().or_else(|| {
        let (rest, epic) = run.slug.rsplit_once("-on-")?;
        let (role, number) = rest.rsplit_once("-instance-")?;
        format!("{role} instance {number} on #{epic}").parse().ok()
    })
}

/// The run folder's failure, when its run ended other than with exit 0 and `report.md` or
/// `errors.log` has a line `failed` says is a login failure.
fn failure_of(run: &Run, failed: &dyn Fn(&str) -> bool) -> Option<Failed> {
    let ended = match run.exit.as_deref() {
        Some(exit) => exit != "0",
        None => run.dir.join(LAUNCH_ENDED).exists(),
    };
    if !ended {
        return None;
    }
    let line = [REPORT_FILE, ERRORS_FILE].into_iter().find_map(|file| {
        let bytes = std::fs::read(run.dir.join(file)).ok()?;
        String::from_utf8_lossy(&bytes)
            .lines()
            .find(|line| failed(line))
            .map(str::to_owned)
    })?;
    Some(Failed {
        instance: instance_of(run)?,
        line,
    })
}

/// Raises and escalates the login-failed question when a run of the release `version` names among
/// `releases`, under `state_dir`, failed on the login, naming the latest such run, and gives its number. None when no run did, when
/// there is no `board`, and when an open epic of `version` has the question already. A board or a
/// run folder that cannot be read is the error.
pub fn escalate_login_failure(
    board: Option<&dyn Board>,
    releases: &Releases,
    version: &str,
    state_dir: &Path,
    failed: &dyn Fn(&str) -> bool,
) -> Result<Option<TicketId>, PortError> {
    let Some(board) = board else {
        return Ok(None);
    };
    let failures: Vec<Failed> = runs::read_all(state_dir)
        .map_err(|error| PortError::Unavailable(error.to_string()))?
        .iter()
        .filter_map(|run| failure_of(run, failed))
        .collect();
    if failures.is_empty() {
        return Ok(None);
    }
    let epics = board.epics()?;
    let key = releases.key_of(version);
    let of_release: Vec<&Epic> = of_version(&epics, key.as_str()).collect();
    let Some(latest) = failures
        .iter()
        .filter(|run| of_release.iter().any(|epic| epic.id == run.instance.epic))
        .max_by_key(|run| run.instance.number.get())
    else {
        return Ok(None);
    };
    for epic in &of_release {
        let raised = board.questions_on(epic.id)?;
        if raised
            .iter()
            .any(|(question, _)| is_login_failed(NewQuestion::text_of(question)))
        {
            return Ok(None);
        }
    }
    let Some(epic) = of_release.iter().map(|epic| epic.id).min() else {
        return Ok(None);
    };
    let escalation = Escalation {
        by: Escalator::Zaf,
        reason: EscalationReason::from(LOGIN_FAILED_REASON),
        recommended: RulingText::from(LOGIN_FAILED_RECOMMENDED),
        rests_on: Vec::new(),
    };
    let run = RunId::from(latest.instance.to_string());
    raise(
        board,
        epic,
        login_failed_question(&run, &latest.line),
        &escalation,
    )
    .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::with_release;
    use crate::fakes::FakeBoard;

    const VERSION: &str = "0.6.3";

    /// A board with open epics #5 and #3 of the version, and #2 of another.
    fn board() -> FakeBoard {
        let board = FakeBoard::default();
        for (number, version) in [(5, VERSION), (3, VERSION), (2, "0.7.0")] {
            let id = TicketId::from(number);
            board.add_epic(id, "Epic");
            board.set_body(id, &with_release(version, "Goal."));
        }
        board
    }

    /// A run folder `slug` holding `files`.
    fn run(state: &Path, slug: &str, files: &[(&str, &str)]) {
        let dir = state.join(crate::app::spawn::RUNS_DIR).join(slug);
        std::fs::create_dir_all(&dir).expect("the run folder");
        for (name, text) in files {
            std::fs::write(dir.join(name), text).expect("a file");
        }
    }

    fn escalate(board: &FakeBoard, state: &Path) -> Option<TicketId> {
        let releases = Releases::default();
        escalate_login_failure(Some(board), &releases, VERSION, state, &|line| {
            line.contains("Invalid API key")
        })
        .expect("escalates")
    }

    #[test]
    fn login_failure_raises_one_escalated_question() {
        let board = board();
        let state = tempfile::tempdir().expect("a state folder");
        let failed = (ERRORS_FILE, "starting\nInvalid API key.\n");
        // Neither a run that passed, one still running, nor another version's run raises it.
        run(
            state.path(),
            "planning-instance-1-on-3",
            &[("exit", "0\n"), failed],
        );
        run(state.path(), "implement-instance-2-on-3", &[failed]);
        run(
            state.path(),
            "planning-instance-3-on-2",
            &[("exit", "1\n"), failed],
        );
        assert_eq!(escalate(&board, state.path()), None);

        run(
            state.path(),
            "planning-instance-4-on-5",
            &[("exit", "1\n"), failed],
        );
        run(
            state.path(),
            "implement-instance-6-on-3",
            &[(LAUNCH_ENDED, ""), (REPORT_FILE, "Invalid API key\n")],
        );
        let question = escalate(&board, state.path()).expect("a question");
        assert_eq!(escalate(&board, state.path()), None, "one per version");

        let on = board.questions_on(TicketId::from(3)).expect("on #3");
        assert_eq!(on.len(), 1, "on the lowest open epic of the version");
        assert_eq!(
            NewQuestion::text_of(&on[0].0),
            "zaf's model login failed (Invalid API key): run `zaf login save` in your terminal. \
             Login failed: implement instance 6 on #3."
        );
        assert_eq!(board.questions().expect("questions").len(), 1);
        let escalated = board.escalations().expect("escalations");
        assert!(
            escalated
                .iter()
                .any(|entry| entry.question == question && entry.open)
        );
    }
}
