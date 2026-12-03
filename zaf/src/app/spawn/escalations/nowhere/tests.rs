use super::*;
use crate::domain::{InstanceName, RulingBy, RulingRecord, TicketState};
use crate::fakes::FakeBoard;

const NOWHERE: &str = "Three runs got nowhere. Last run: abc123.";

/// The open question `number`, raised on `on` with `text`.
fn question(number: u64, on: u64, text: &str) -> Ticket {
    Ticket {
        id: TicketId::from(number),
        epic: None,
        title: format!("Question {number}").into(),
        body: format!("Raised on #{on}.\n\n{text}").into(),
        state: Some(TicketState::Question),
        url: "".into(),
        kind: None,
    }
}

/// The ruled question `number` on #`on`, ruled by `by`.
fn ruled(number: u64, on: u64, text: &str, by: RulingBy) -> RuledQuestion {
    RuledQuestion {
        question: TicketId::from(number),
        raised_on: Some(TicketId::from(on)),
        asked: QuestionText::from(text),
        ruling: RulingRecord {
            text: RulingText::from("Try again."),
            by,
            replan: None,
        },
        at: None,
    }
}

fn bookkeeper() -> RulingBy {
    RulingBy::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #9"))
}

/// A board holding `open` as open questions.
fn board_with(open: &[Ticket]) -> FakeBoard {
    let board = FakeBoard::default();
    board.add_challenged_epic(TicketId::from(2), "Issue 2");
    for ticket in open {
        board.add_question(ticket.clone());
    }
    board
}

fn escalated(board: &FakeBoard, number: u64) -> Option<Escalation> {
    board
        .escalations()
        .expect("escalations")
        .into_iter()
        .find(|entry| entry.question == TicketId::from(number))
        .map(|entry| entry.escalation)
}

#[test]
fn nowhere_again_after_a_bookkeeper_ruling_is_escalated() {
    let open = [question(8, 2, NOWHERE)];
    let board = board_with(&open);
    let rulings = vec![ruled(5, 2, NOWHERE, bookkeeper())];
    let done = escalate_nowhere_again(&board, &open, &|| Ok(rulings.clone()));
    assert!(done.failed.is_empty(), "{:?}", done.failed);
    assert_eq!(done.escalated.len(), 1, "{:?}", done.escalated);
    let escalation = escalated(&board, 8).expect("escalated");
    assert_eq!(escalation.by, Escalator::Zaf);
    assert_eq!(
        escalation.reason.as_str(),
        "the Bookkeeper ruled this once; it got nowhere again"
    );
    assert_eq!(escalation.rests_on, [TicketId::from(5)]);

    // Again, it writes nothing.
    let writes = board.calls("escalate");
    let again = escalate_nowhere_again(&board, &open, &|| Ok(rulings.clone()));
    assert!(again.escalated.is_empty() && again.failed.is_empty());
    assert_eq!(board.calls("escalate"), writes);
}

#[test]
fn nowhere_waits_for_the_bookkeeper_when_the_engineer_ruled_last() {
    let open = [question(8, 2, NOWHERE)];
    let board = board_with(&open);
    // The Bookkeeper ruled #3, then the Engineer ruled #5: the last one is the Engineer's.
    let rulings = vec![
        ruled(3, 2, NOWHERE, bookkeeper()),
        ruled(5, 2, NOWHERE, RulingBy::Engineer),
    ];
    let done = escalate_nowhere_again(&board, &open, &|| Ok(rulings.clone()));
    assert!(done.escalated.is_empty() && done.failed.is_empty());
    assert_eq!(escalated(&board, 8), None);
}

#[test]
fn nowhere_the_first_on_a_ticket_or_another_ticket_waits_for_the_bookkeeper() {
    let open = [question(8, 2, NOWHERE)];
    let board = board_with(&open);
    // A Bookkeeper ruling on another ticket, and a different cause on this one.
    let rulings = vec![
        ruled(5, 4, NOWHERE, bookkeeper()),
        ruled(
            6,
            2,
            "A wait failed. Failed wait: ci at abc, 1.",
            bookkeeper(),
        ),
    ];
    let done = escalate_nowhere_again(&board, &open, &|| Ok(rulings.clone()));
    assert!(done.escalated.is_empty() && done.failed.is_empty());
    let none = escalate_nowhere_again(&board, &open, &|| Ok(Vec::new()));
    assert!(none.escalated.is_empty() && none.failed.is_empty());
    assert_eq!(escalated(&board, 8), None);
}

#[test]
fn nowhere_reads_no_rulings_without_a_nowhere_question() {
    let open = [question(8, 2, "Should the plan split this ticket?")];
    let board = board_with(&open);
    let done = escalate_nowhere_again(&board, &open, &|| panic!("the rulings were read"));
    assert!(done.escalated.is_empty() && done.failed.is_empty());
}

#[test]
fn nowhere_unreadable_rulings_escalate_nothing_and_say_so() {
    let open = [question(8, 2, NOWHERE)];
    let board = board_with(&open);
    let done = escalate_nowhere_again(&board, &open, &|| {
        Err(PortError::Unavailable("no cache".to_owned()))
    });
    assert!(done.escalated.is_empty());
    assert_eq!(done.failed.len(), 1, "{:?}", done.failed);
    assert_eq!(escalated(&board, 8), None);
}
