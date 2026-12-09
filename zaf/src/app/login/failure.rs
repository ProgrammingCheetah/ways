//! The runs that failed on the model login (release 0.6.3, D59): whether one run folder's did
//! ([`run_failed_on_login`]), and the latest one, as the board's question marked
//! `Login failed: <run>.` names it ([`latest_login_failure`]).

use std::path::Path;
use std::time::SystemTime;

use crate::adapters::runner::{ERRORS_FILE, REPORT_FILE};
use crate::app::schedule::last_message::OUTPUT_FILE;
use crate::app::spawn::escalations::{LOGIN_FAILED_REASON, login_failed_run};
use crate::app::spawn::runs::EXIT_FILE;
use crate::composition::Composition;
use crate::domain::{RunId, failed_on_login};
use crate::ports::{Board, NewQuestion, PortError};

/// Whether the run of the run folder `dir` failed on the model login, so it is not counted as a
/// run: it recorded an end other than exit 0, and a line of its `report.md` (the CLI's stdout,
/// where `claude -p` prints the failure), `errors.log` or `output` opens with a login failure
/// ([`failed_on_login`]). `output` is where a phase run, whose `zaf launch` hands the CLI its own
/// stdout and stderr, keeps the end of its log. A run still going, or one that passed, only quotes
/// such a text, and so does a line that does not open with it. Derived on each read, never
/// stored.
#[must_use]
pub fn run_failed_on_login(dir: &Path) -> bool {
    let read = |file: &str| std::fs::read(dir.join(file)).ok();
    read(EXIT_FILE).is_some_and(|exit| exit.trim_ascii() != b"0")
        && [REPORT_FILE, ERRORS_FILE, OUTPUT_FILE]
            .iter()
            .filter_map(|file| read(file))
            .any(|text| failed_on_login(&String::from_utf8_lossy(&text)))
}

/// The run the latest `Login failed: <run>.` question on the project's board names, and when that
/// question was raised; none when there is no such question ([`latest_login_failure_on`]).
///
/// # Errors
///
/// [`PortError::Unavailable`] when the board cannot be built, and the board's own error when it
/// cannot be read.
pub fn latest_login_failure(
    composition: &Composition,
) -> Result<Option<(RunId, SystemTime)>, PortError> {
    let board = composition
        .board()
        .map_err(|error| PortError::Unavailable(error.to_string()))?;
    latest_login_failure_on(board.as_ref())
}

/// The run the latest login-failed question on `board` names, and when it was raised, open or
/// ruled: a ruling saves no login, so only a login saved after it ends the hold (D59). A question
/// counts when zaf escalated it for a failed login, a mark read from a trusted login alone
/// ([`Board::escalations`]), a trusted login opened it ([`Board::opened_by`],
/// [`Board::trusted_logins`]), as `app::board::marker_of` reads a `Pretty:` marker, its text ends
/// with the marker, and the board says when it was opened. Any other question is not one.
///
/// # Errors
///
/// The board's error when it cannot be read.
pub fn latest_login_failure_on(
    board: &dyn Board,
) -> Result<Option<(RunId, SystemTime)>, PortError> {
    let escalated: Vec<_> = board
        .escalations()?
        .into_iter()
        .filter(|escalated| escalated.escalation.reason.as_str() == LOGIN_FAILED_REASON)
        .map(|escalated| escalated.question)
        .collect();
    if escalated.is_empty() {
        return Ok(None);
    }
    let trusted = board.trusted_logins()?;
    let mut latest: Option<(RunId, SystemTime)> = None;
    for question in escalated {
        let opened_by_trusted = board
            .opened_by(question)?
            .is_some_and(|login| trusted.contains(&login));
        if !opened_by_trusted {
            continue;
        }
        let Some(run) = login_failed_run(NewQuestion::text_of(&board.task(question)?)) else {
            continue;
        };
        let Some(raised) = board.opened_at(question)? else {
            continue;
        };
        if latest.as_ref().is_none_or(|(_, at)| raised >= *at) {
            latest = Some((run, raised));
        }
    }
    Ok(latest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::bookkeeper::runs::bookkeeper_runs;
    use crate::app::schedule::record::read_runs;
    use crate::app::spawn::{runs, snapshot};
    use crate::domain::TicketId;
    use crate::fakes::FakeBoard;

    fn folder(dir: &Path, files: &[(&str, &str)]) {
        std::fs::create_dir_all(dir).expect("dir");
        for (name, text) in files {
            std::fs::write(dir.join(name), text).expect("file");
        }
    }

    /// A launch run folder of `role` that started a model and ended `exit`, saying `said`.
    fn launch(state: &Path, role: &str, n: u32, exit: &str, said: (&str, &str)) {
        let record = format!(
            r#"{{"instance":"{role} instance {n} on #1","tasks":[],"reserved_at":"2026-12-01T00:00:00Z"}}"#
        );
        folder(
            &state.join("runs").join(format!("{role}-instance-{n}-on-1")),
            &[
                (runs::LAUNCH_FILE, &record),
                ("groups", "4242\n"),
                ("batch", "5\n"),
                (EXIT_FILE, exit),
                said,
            ],
        );
    }

    #[test]
    fn run_failed_on_login_is_not_counted_as_a_run() {
        let state = tempfile::tempdir().expect("tempdir");
        let state = state.path();
        let board = FakeBoard::default();
        let expired = "Failed to authenticate: OAuth session expired and could not be refreshed\n";

        // A phase run: no got-nowhere. A run that passed, or still goes, only quotes the text.
        let phases = state.join("phases");
        for (name, exit, said) in [
            (
                "failed",
                Some("2\n"),
                "Invalid API key · Please run /login\n",
            ),
            ("quoted", Some("0\n"), "I added `Invalid API key`.\n"),
            ("going", None, "I added `Invalid API key`.\n"),
            ("other", Some("2\n"), "the build failed\n"),
        ] {
            let dir = phases.join(name);
            folder(
                &dir,
                &[("task", "7\n"), ("action", name), (OUTPUT_FILE, said)],
            );
            if let Some(exit) = exit {
                folder(&dir, &[(EXIT_FILE, exit)]);
            }
        }
        let counted = read_runs(&phases, TicketId::from(7), &|_| true).expect("runs");
        let mut counted: Vec<&str> = counted.iter().map(|run| run.action.as_str()).collect();
        counted.sort_unstable();
        assert_eq!(counted, ["going", "other", "quoted"]);

        // A planning launch: no PlannedNothing, since the tick reads no launch of it.
        launch(state, "planning", 1, "1\n", (REPORT_FILE, expired));
        launch(
            state,
            "planning",
            2,
            "1\n",
            (ERRORS_FILE, "Invalid API key\n"),
        );
        launch(state, "planning", 3, "1\n", (ERRORS_FILE, "out of turns\n"));
        let found = runs::read_all(state).expect("runs");
        let launched = snapshot(&board, &found).expect("snapshot").launched;
        let numbers: Vec<u32> = launched
            .iter()
            .map(|past| past.instance.number.get())
            .collect();
        assert_eq!(numbers, [3]);

        // A Bookkeeper run: not empty.
        launch(state, "bookkeeper", 4, "1\n", (REPORT_FILE, expired));
        launch(
            state,
            "bookkeeper",
            5,
            "1\n",
            (ERRORS_FILE, "out of turns\n"),
        );
        let read = bookkeeper_runs(state, &board, &|_| false).expect("read");
        let empty: Vec<bool> = read.iter().map(|read| read.run.empty()).collect();
        assert_eq!(empty, [false, true]);
    }

    #[test]
    fn a_run_that_only_quotes_a_login_failure_failed_on_something_else() {
        let state = tempfile::tempdir().expect("tempdir");
        let dir = |name: &str| state.path().join(name);
        // As `claude -p` printed it in a run whose login had gone stale (#1301).
        let printed = "Failed to authenticate: OAuth session expired and could not be refreshed\n";
        folder(&dir("stale"), &[(EXIT_FILE, "1\n"), (REPORT_FILE, printed)]);
        assert!(run_failed_on_login(&dir("stale")));

        // A task about auth code whose test prints the text, and a model that quotes it.
        let test = "test auth::rejects_a_bad_key ... FAILED\n\
                    thread 'auth::rejects_a_bad_key' panicked: expected Invalid API key\n";
        folder(&dir("test"), &[(EXIT_FILE, "101\n"), (OUTPUT_FILE, test)]);
        let model = "The key check now says `Invalid API key` and stops.\n";
        folder(&dir("model"), &[(EXIT_FILE, "1\n"), (REPORT_FILE, model)]);
        let indented = "    Failed to authenticate\n";
        folder(
            &dir("indented"),
            &[(EXIT_FILE, "1\n"), (ERRORS_FILE, indented)],
        );
        for name in ["test", "model", "indented"] {
            assert!(!run_failed_on_login(&dir(name)), "{name}");
        }
    }

    #[test]
    fn latest_login_failure_is_the_latest_question_a_trusted_login_raised() {
        use std::time::Duration;

        use crate::app::schedule::tick::login_hold;
        use crate::app::spawn::escalations::{LOGIN_FAILED_RECOMMENDED, login_failed_question};
        use crate::domain::{Escalation, EscalationReason, Escalator, RulingText};

        let board = FakeBoard::default();
        let epic = TicketId::from(1);
        board.add_epic(epic, "Epic");
        assert_eq!(latest_login_failure_on(&board).expect("reads"), None);

        let at = |secs: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(secs);
        let ask = |text: String| {
            let question = NewQuestion {
                on: epic,
                text,
                door: false,
            };
            board.open_question(&question).expect("opens")
        };
        let raise = |run: &str, reason: &str, secs: u64| {
            let question = ask(login_failed_question(&RunId::from(run), "Invalid API key"));
            let escalation = Escalation {
                by: Escalator::Zaf,
                reason: EscalationReason::from(reason),
                recommended: RulingText::from(LOGIN_FAILED_RECOMMENDED),
                rests_on: Vec::new(),
            };
            board.escalate(question, &escalation).expect("escalates");
            board.set_opened_at(question, at(secs));
            question
        };
        let latest = || latest_login_failure_on(&board).expect("reads");

        let first = raise("planning instance 2 on #1", LOGIN_FAILED_REASON, 100);
        let named = (RunId::from("planning instance 2 on #1"), at(100));
        assert_eq!(latest(), Some(named.clone()));
        // The hold trips on it: no login saved after it.
        assert!(login_hold(Ok(latest()), &|| Ok(None)).0);

        // A ruled question still holds: a ruling saves no login.
        board.close_at(first, at(150));
        assert_eq!(latest(), Some(named));

        // A later one is the latest; none of the rest counts.
        raise("implement instance 5 on #1", LOGIN_FAILED_REASON, 200);
        let untrusted = raise("implement instance 6 on #1", LOGIN_FAILED_REASON, 300);
        board.set_opened_by(untrusted, "mallory");
        raise("implement instance 7 on #1", "Some other reason.", 400);
        let plain = ask(login_failed_question(
            &RunId::from("implement instance 8 on #1"),
            "Invalid API key",
        ));
        board.set_opened_at(plain, at(500));
        let unmarked = raise("implement instance 9 on #1", LOGIN_FAILED_REASON, 600);
        board.set_body(unmarked, "Raised on #1.\n\nAnother question.");
        assert_eq!(
            latest(),
            Some((RunId::from("implement instance 5 on #1"), at(200)))
        );
    }
}
