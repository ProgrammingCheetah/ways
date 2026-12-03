use super::*;
use crate::domain::{
    Escalation, EscalationReason, Escalator, Instance, RulingRecord, RulingText, Ticket,
    TicketState,
};
use crate::fakes::FakeBoard;
use crate::ports::{ClaimOutcome, ClaimRecord};

fn ticket(number: u64) -> TicketId {
    TicketId::from(number)
}

fn task(number: u64, title: &str) -> Ticket {
    Ticket {
        id: ticket(number),
        epic: Some(ticket(10)),
        title: title.into(),
        body: "a task".into(),
        state: Some(TicketState::Ready),
        url: "".into(),
        kind: None,
    }
}

fn escalation(why: &str, recommended: &str, rests_on: &[TicketId]) -> Escalation {
    Escalation {
        by: Escalator::Zaf,
        reason: EscalationReason::from(why),
        recommended: RulingText::from(recommended),
        rests_on: rests_on.to_vec(),
    }
}

/// Task #11 holds the first question and task #13 the second; nothing is escalated yet.
fn board() -> (FakeBoard, [TicketId; 2]) {
    let board = FakeBoard::default();
    board.add_epic(ticket(10), "The cache");
    board.add_ticket(task(11, "Read the cache"));
    board.add_ticket(task(13, "Write the cache"));
    let raised = [(11, "Which lock?"), (13, "Where is it kept?")].map(|(on, text)| {
        board
            .open_question(&NewQuestion {
                on: ticket(on),
                text: text.to_owned(),
                door: false,
            })
            .expect("raised")
    });
    (board, raised)
}

fn questions(document: &EscalationDocument) -> Vec<TicketId> {
    document
        .entries
        .iter()
        .map(|entry| entry.question)
        .collect()
}

#[test]
fn escalation_document_lists_each_open_escalation_with_its_recommendation() {
    let (board, [first, second]) = board();
    board
        .escalate(second, &escalation("It changes D9.", "Keep it local.", &[]))
        .expect("escalated");
    board
        .escalate(first, &escalation("No page says.", "Use one lock.", &[]))
        .expect("escalated");

    let document = escalation_document(&board).expect("the document");

    assert_eq!(questions(&document), [first, second]);
    let one = &document.entries[0].escalation;
    assert_eq!(one.reason.as_str(), "No page says.");
    assert_eq!(one.recommended.as_str(), "Use one lock.");
    let asked = &document.asked[&first];
    assert_eq!(asked.text.as_str(), "Which lock?");
    assert_eq!(asked.held, Some((ticket(11), "Read the cache".to_owned())));
    assert_eq!(
        document.asked[&second].held,
        Some((ticket(13), "Write the cache".to_owned()))
    );
}

#[test]
fn escalation_document_leaves_out_answered_escalations() {
    let (board, [first, second]) = board();
    for question in [first, second] {
        board
            .escalate(question, &escalation("Why.", "Yes.", &[]))
            .expect("escalated");
    }
    board
        .record_ruling(first, &RulingRecord::engineer("Yes."))
        .expect("ruled");

    let document = escalation_document(&board).expect("the document");

    assert_eq!(questions(&document), [second]);
    assert!(!document.asked.contains_key(&first));
}

#[test]
fn escalation_document_names_what_rests_on_each() {
    let (board, [first, second]) = board();
    board
        .escalate(first, &escalation("It changes D9.", "Keep it.", &[]))
        .expect("escalated");
    board
        .escalate(
            second,
            &escalation("It rests on the first.", "Follow it.", &[first]),
        )
        .expect("escalated");

    let document = escalation_document(&board).expect("the document");

    assert_eq!(document.resting_on(first), [second]);
    assert_eq!(document.resting_on(second), Vec::<TicketId>::new());
}

/// The in-memory board with the port's own default for `escalations`: it cannot list them.
struct Unable(FakeBoard);

impl Board for Unable {
    fn ready(&self) -> Result<Vec<Ticket>, PortError> {
        self.0.ready()
    }
    fn task(&self, number: TicketId) -> Result<Ticket, PortError> {
        self.0.task(number)
    }
    fn claim(&self, task: TicketId, instance: &Instance) -> Result<ClaimOutcome, PortError> {
        self.0.claim(task, instance)
    }
    fn heartbeat(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        self.0.heartbeat(task, instance)
    }
    fn claims(&self) -> Result<Vec<ClaimRecord>, PortError> {
        self.0.claims()
    }
    fn release(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        self.0.release(task, instance)
    }
    fn set_state(&self, task: TicketId, label: TicketState) -> Result<(), PortError> {
        self.0.set_state(task, label)
    }
    fn comment(&self, issue: TicketId, body: &str) -> Result<(), PortError> {
        self.0.comment(issue, body)
    }
    fn report(&self, task: TicketId, instance: &Instance, body: &str) -> Result<(), PortError> {
        self.0.report(task, instance, body)
    }
    fn questions(&self) -> Result<Vec<Ticket>, PortError> {
        self.0.questions()
    }
    fn open_question(&self, question: &NewQuestion) -> Result<TicketId, PortError> {
        self.0.open_question(question)
    }
    fn record_ruling(
        &self,
        question: TicketId,
        ruling: &RulingRecord,
    ) -> Result<Option<TicketId>, PortError> {
        self.0.record_ruling(question, ruling)
    }
}

#[test]
fn escalation_document_is_never_an_empty_one_for_a_board_that_cannot_list() {
    let (board, _) = board();
    assert!(escalation_document(&Unable(board)).is_err());
}
