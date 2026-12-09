use super::*;
use crate::fakes::FakeBoard;

fn board() -> FakeBoard {
    let board = FakeBoard::default();
    board.add_epic(7.into(), "release");
    board
}

#[test]
fn plan_again_posts_its_mark_and_note_on_the_epic() {
    let board = board();
    plan_again(&board, 7.into(), Some(&RulingText::from("The scope grew."))).expect("posted");
    assert_eq!(
        board.comments(7.into()),
        ["<!-- zaf:plan-again -->\nThe scope grew."]
    );
}

#[test]
fn plan_again_with_no_note_posts_the_mark_alone() {
    let board = board();
    plan_again(&board, 7.into(), None).expect("posted");
    plan_again(&board, 7.into(), Some(&RulingText::from("  \n"))).expect("posted");
    assert_eq!(
        board.comments(7.into()),
        ["<!-- zaf:plan-again -->", "<!-- zaf:plan-again -->"]
    );
}
