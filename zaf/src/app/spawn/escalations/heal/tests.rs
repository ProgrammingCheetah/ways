use super::*;
use crate::domain::{
    Escalation, EscalationReason, Escalator, RulingText, Ticket, TicketId, TicketState,
};
use crate::fakes::FakeBoard;

fn question(number: u64) -> Ticket {
    Ticket {
        id: TicketId::from(number),
        epic: None,
        title: format!("Question {number}").into(),
        body: "Raised on #2.\n\nWhich lock?".into(),
        state: Some(TicketState::Question),
        url: "".into(),
        kind: None,
    }
}

fn escalation() -> Escalation {
    Escalation {
        by: Escalator::Zaf,
        reason: EscalationReason::from("a write died"),
        recommended: RulingText::from("none"),
        rests_on: Vec::new(),
    }
}

fn labelled(board: &FakeBoard, number: u64) -> bool {
    board
        .escalations()
        .expect("escalations")
        .iter()
        .any(|entry| entry.question == TicketId::from(number))
}

#[test]
fn escalation_comment_without_label_is_labelled_at_the_next_gather() {
    let board = FakeBoard::default();
    board.add_question(question(8));
    board.set_trusted_logins(&["lead"]);
    board.escalation_as(TicketId::from(8), "lead", &escalation());
    assert!(!labelled(&board, 8));

    let done = heal_unlabelled_escalations(&board);
    assert!(done.failed.is_empty(), "{:?}", done.failed);
    assert_eq!(done.escalated.len(), 1, "{:?}", done.escalated);
    assert!(labelled(&board, 8));
    // No second comment: only the label was put on.
    assert_eq!(board.escalation_comments(TicketId::from(8)), 1);

    // The next gather finds it labelled and writes nothing.
    let writes = board.calls("escalate");
    let again = heal_unlabelled_escalations(&board);
    assert!(again.escalated.is_empty() && again.failed.is_empty());
    assert_eq!(board.calls("escalate"), writes);
}

#[test]
fn heal_passes_over_a_comment_from_a_login_nobody_trusts() {
    let board = FakeBoard::default();
    board.add_question(question(8));
    board.escalation_as(TicketId::from(8), "stranger", &escalation());
    let done = heal_unlabelled_escalations(&board);
    assert!(done.escalated.is_empty() && done.failed.is_empty());
    assert!(!labelled(&board, 8));
    assert_eq!(board.calls("escalate"), 0);
}

#[test]
fn heal_passes_over_a_question_already_labelled() {
    let board = FakeBoard::default();
    board.add_question(question(8));
    board
        .escalate(TicketId::from(8), &escalation())
        .expect("escalate");
    let writes = board.calls("escalate");
    let done = heal_unlabelled_escalations(&board);
    assert!(done.escalated.is_empty() && done.failed.is_empty());
    assert_eq!(board.calls("escalate"), writes);
}

#[test]
fn heal_passes_over_a_question_with_no_escalation_comment() {
    let board = FakeBoard::default();
    board.add_question(question(8));
    let done = heal_unlabelled_escalations(&board);
    assert!(done.escalated.is_empty() && done.failed.is_empty());
    assert_eq!(board.calls("escalate"), 0);
}
