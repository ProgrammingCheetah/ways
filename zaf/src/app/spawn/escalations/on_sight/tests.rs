use std::path::Path;

use super::*;
use crate::app::bookkeeper::bookkeeper_runs;
use crate::app::bookkeeper::runs::BATCH_FILE;
use crate::app::spawn::runs::LAUNCH_FILE;
use crate::domain::TicketState;
use crate::fakes::FakeBoard;

/// The open question `number`, raised on #2 with `text`.
fn question(number: u64, text: &str) -> Ticket {
    Ticket {
        id: TicketId::from(number),
        epic: None,
        title: format!("Question {number}").into(),
        body: format!("Raised on #2.\n\n{text}").into(),
        state: Some(TicketState::Question),
        url: "".into(),
        kind: None,
    }
}

/// A board with epic #2 and each of `questions` open on it, and those questions.
fn board_with(questions: &[(u64, &str)]) -> (FakeBoard, Vec<Ticket>) {
    let board = FakeBoard::default();
    board.add_challenged_epic(TicketId::from(2), "Issue 2");
    let tickets: Vec<Ticket> = questions
        .iter()
        .map(|&(number, text)| question(number, text))
        .collect();
    for ticket in &tickets {
        board.add_question(ticket.clone());
    }
    (board, tickets)
}

/// The Bookkeeper on, every other setting its default.
fn on() -> BookkeeperSection {
    BookkeeperSection {
        enabled: true,
        ..BookkeeperSection::default()
    }
}

/// The escalation the board records on `question`, if any.
fn escalation_of(board: &FakeBoard, question: u64) -> Option<Escalation> {
    board
        .escalations()
        .expect("escalations")
        .into_iter()
        .find(|entry| entry.question == TicketId::from(question))
        .map(|entry| entry.escalation)
}

/// A Bookkeeper run folder under `state` for instance `n`, its batch `batch`, with `files`.
fn run_folder(state: &Path, n: u32, batch: &str, files: &[(&str, &str)]) {
    let dir = state
        .join("runs")
        .join(format!("bookkeeper-instance-{n}-on-5"));
    std::fs::create_dir_all(&dir).expect("dir");
    let record = format!(
        r#"{{"instance":"bookkeeper instance {n} on #5","tasks":[],"reserved_at":"2026-11-29T00:00:00Z"}}"#
    );
    std::fs::write(dir.join(LAUNCH_FILE), record).expect("record");
    std::fs::write(dir.join(BATCH_FILE), batch).expect("batch");
    for (name, text) in files {
        std::fs::write(dir.join(name), text).expect("file");
    }
}

/// A run whose model started and that exited 1, saying `said` last on stderr.
fn empty_run(state: &Path, n: u32, batch: &str, said: &str) {
    run_folder(
        state,
        n,
        batch,
        &[("groups", "4242\n"), ("exit", "1\n"), ("errors.log", said)],
    );
}

#[test]
fn tick_escalates_a_gate_question_on_sight() {
    let state = tempfile::tempdir().expect("tempdir");
    let (board, questions) = board_with(&[
        (5, "The checks never came. No check: abc123."),
        (6, "The base is red. Red base: feature/0.6.2 at abc123."),
        (7, "The base is late. Base deadline: abc123."),
        (8, "Should the plan split this ticket?"),
    ]);
    let done = escalate_on_sight(&board, &on(), &questions, state.path(), &|_| false, &|| {
        board.rulings(None)
    });
    assert!(done.failed.is_empty(), "{:?}", done.failed);
    assert_eq!(done.escalated.len(), 3, "{:?}", done.escalated);
    for (question, reason, recommended) in [
        (5, NO_CHECK_REASON, NO_CHECK_RECOMMENDED),
        (6, RED_BASE_REASON, RED_BASE_RECOMMENDED),
        (7, BASE_DEADLINE_REASON, BASE_DEADLINE_RECOMMENDED),
    ] {
        let escalation = escalation_of(&board, question).expect("escalated");
        assert_eq!(escalation.by, Escalator::Zaf);
        assert_eq!(escalation.reason.as_str(), reason);
        assert_eq!(escalation.recommended.as_str(), recommended);
    }
    assert_eq!(escalation_of(&board, 8), None, "no marker, not a gate");
    assert_eq!(
        NO_CHECK_RECOMMENDED,
        "Look at the runner and the workflow's path filter first; rule it only if this change \
         truly needs no check."
    );

    // Escalating again writes nothing.
    let writes = board.calls("escalate");
    let again = escalate_on_sight(&board, &on(), &questions, state.path(), &|_| false, &|| {
        board.rulings(None)
    });
    assert!(again.escalated.is_empty() && again.failed.is_empty());
    assert_eq!(board.calls("escalate"), writes);
    assert_eq!(board.escalation_comments(TicketId::from(5)), 1);
}

#[test]
fn tick_escalates_a_gate_question_an_instance_raised() {
    let state = tempfile::tempdir().expect("tempdir");
    // A programmer's own question, not the scheduler's, whose last sentence names a gate marker.
    let (board, questions) = board_with(&[(
        9,
        "I pushed the fix, but CI did not start on the head.\n**No check:** `def456`",
    )]);
    let done = escalate_on_sight(&board, &on(), &questions, state.path(), &|_| false, &|| {
        board.rulings(None)
    });
    assert_eq!(done.escalated, ["escalated #9: a gate question"]);
    let escalation = escalation_of(&board, 9).expect("escalated");
    assert_eq!(escalation.reason.as_str(), NO_CHECK_REASON);
}

#[test]
fn gate_questions_unchanged_while_the_bookkeeper_is_off() {
    let state = tempfile::tempdir().expect("tempdir");
    let (board, questions) = board_with(&[(5, "The checks never came. No check: abc123.")]);
    board.reset_calls();
    let done = escalate_on_sight(
        &board,
        &BookkeeperSection::default(),
        &questions,
        state.path(),
        &|_| false,
        &|| board.rulings(None),
    );
    assert_eq!(done, OnSight::default());
    assert_eq!(board.calls("escalate"), 0);
    assert_eq!(board.calls("escalations"), 0, "nothing read either");
    assert!(board.labels(TicketId::from(5)).is_empty());
}

#[test]
fn question_two_empty_runs_took_is_escalated() {
    let state = tempfile::tempdir().expect("tempdir");
    let (board, questions) =
        board_with(&[(5, "Which lock?"), (6, "Which file?"), (7, "Which port?")]);
    empty_run(state.path(), 1, "5\n6\n", "starting\nInvalid API key\n");
    empty_run(
        state.path(),
        2,
        "5\n7\n",
        "Invalid API key · Please run /login\n",
    );
    // A launch refused before a model started is not a run, though it took #6.
    run_folder(state.path(), 3, "6\n", &[("exit", "2\n")]);
    let done = escalate_on_sight(
        &board,
        &BookkeeperSection::default(),
        &questions,
        state.path(),
        &|_| false,
        &|| board.rulings(None),
    );
    assert!(done.failed.is_empty(), "{:?}", done.failed);
    assert_eq!(done.escalated, ["escalated #5: the Bookkeeper did not run"]);
    let escalation = escalation_of(&board, 5).expect("escalated");
    assert_eq!(escalation.by, Escalator::Zaf);
    assert_eq!(
        escalation.reason.as_str(),
        "the Bookkeeper did not run: runs bookkeeper instance 1 on #5 and bookkeeper instance 2 \
         on #5 took it and filed nothing (exit 1; \"Invalid API key · Please run /login\")"
    );
    assert_eq!(escalation.recommended.as_str(), DID_NOT_RUN_RECOMMENDED);
    assert_eq!(escalation_of(&board, 6), None, "one empty run took it");
    assert_eq!(escalation_of(&board, 7), None, "one empty run took it");

    // Counted afresh, and written once.
    let writes = board.calls("escalate");
    let again = escalate_on_sight(
        &board,
        &BookkeeperSection::default(),
        &questions,
        state.path(),
        &|_| false,
        &|| board.rulings(None),
    );
    assert!(again.escalated.is_empty() && again.failed.is_empty());
    assert_eq!(board.calls("escalate"), writes);
}

#[test]
fn a_run_that_filed_an_escalation_is_not_empty() {
    let state = tempfile::tempdir().expect("tempdir");
    let (board, questions) = board_with(&[(5, "Which lock?"), (6, "Which file?")]);
    empty_run(state.path(), 1, "5\n6\n", "ok\n");
    empty_run(state.path(), 2, "5\n6\n", "ok\n");
    // Run 2 escalated #6 before it ended: it filed something, so it is not empty.
    board
        .escalate(
            TicketId::from(6),
            &Escalation {
                by: Escalator::Bookkeeper(InstanceName::from("bookkeeper instance 2 on #5")),
                reason: EscalationReason::from("It changes a signed decision."),
                recommended: RulingText::from("Keep it."),
                rests_on: Vec::new(),
            },
        )
        .expect("escalate");
    let done = escalate_on_sight(
        &board,
        &BookkeeperSection::default(),
        &questions,
        state.path(),
        &|_| false,
        &|| board.rulings(None),
    );
    assert!(done.escalated.is_empty(), "{:?}", done.escalated);
    assert!(done.failed.is_empty(), "{:?}", done.failed);
}

/// Whether a run filed a ruling is read from the rulings the caller passes, its cache: the gather
/// never lists every ruling on the board.
#[test]
fn a_run_that_filed_a_ruling_is_read_from_the_cache_not_the_board() {
    use crate::domain::{RulingBy, RulingRecord};
    let state = tempfile::tempdir().expect("tempdir");
    let (board, questions) = board_with(&[(6, "Which file?")]);
    empty_run(state.path(), 1, "5\n6\n", "ok\n");
    empty_run(state.path(), 2, "5\n6\n", "ok\n");
    // The cache shows run 2's ruling on #5, which the board itself does not hold.
    let cached = || {
        Ok(vec![RuledQuestion {
            question: TicketId::from(5),
            raised_on: Some(TicketId::from(2)),
            asked: QuestionText::from("Which lock?"),
            ruling: RulingRecord {
                text: RulingText::from("The file lock."),
                by: RulingBy::Bookkeeper(InstanceName::from("bookkeeper instance 2 on #5")),
                replan: None,
            },
            at: None,
        }])
    };
    board.reset_calls();
    let done = escalate_on_sight(&board, &on(), &questions, state.path(), &|_| false, &cached);
    assert_eq!(
        board.calls("rulings"),
        0,
        "the board's rulings are not listed"
    );
    assert!(done.escalated.is_empty(), "{:?}", done.escalated);
    assert!(done.failed.is_empty(), "{:?}", done.failed);
}

#[test]
fn did_not_run_reason_names_every_run_and_quotes_the_last() {
    let state = tempfile::tempdir().expect("tempdir");
    let (board, _) = board_with(&[]);
    run_folder(
        state.path(),
        1,
        "5\n",
        &[("groups", "1\n"), ("exit", "timeout\n")],
    );
    let runs = bookkeeper_runs(state.path(), &board, &|_| false).expect("runs");
    let names = [
        InstanceName::from("a"),
        InstanceName::from("b"),
        InstanceName::from("bookkeeper instance 1 on #5"),
    ];
    assert_eq!(
        did_not_run_reason(&names, &runs),
        "the Bookkeeper did not run: runs a, b and bookkeeper instance 1 on #5 took it and filed \
         nothing (timeout; \"no output\")"
    );
}
