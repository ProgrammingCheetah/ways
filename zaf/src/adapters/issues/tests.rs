use super::*;

#[test]
fn ruling_on_a_closed_ticket_labels_nothing() {
    let states = [TicketState::Question];
    assert!(waits_on_ruling(false, true, &states));
    assert!(!waits_on_ruling(false, false, &states));
}
