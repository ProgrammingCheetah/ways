use std::time::UNIX_EPOCH;

use super::*;
use crate::fakes::FakeBoard;
use crate::ports::Holder;

fn all_alive(_: &Holder) -> bool {
    true
}

fn board_of(ids: &[u64]) -> FakeBoard {
    let board = FakeBoard::default();
    for id in ids {
        board.add_epic(TicketId::from(*id), "epic");
        board.set_body(TicketId::from(*id), &format!("Goal: epic {id}."));
    }
    board
}

fn shown(board: &FakeBoard, id: u64) -> ShownEpic {
    let read = board.epic(TicketId::from(id)).expect("the epic");
    ShownEpic {
        id: TicketId::from(id),
        body: Signature::of(&read.body, UNIX_EPOCH).hash,
    }
}

fn run(board: &FakeBoard, epics: &[ShownEpic]) -> VersionSigned {
    let dir = tempfile::tempdir().expect("temp dir");
    let ancestors = [Holder {
        pid: 1,
        start: "1".to_owned(),
    }];
    let guard = SignGuard {
        state_dir: dir.path(),
        ancestors: &ancestors,
        alive: &all_alive,
    };
    sign_version(board, epics, &guard, UNIX_EPOCH)
}

#[test]
fn signing_a_version_signs_each_unsigned_epic() {
    let board = board_of(&[1, 2, 3]);
    let epics: Vec<_> = [1, 2, 3].iter().map(|id| shown(&board, *id)).collect();
    let done = run(&board, &epics);
    assert_eq!(
        done.signed,
        vec![TicketId::from(1), TicketId::from(2), TicketId::from(3)]
    );
    assert!(done.changed.is_empty() && done.failed.is_empty());
    for id in [1, 2, 3] {
        assert!(board.epic(TicketId::from(id)).expect("epic").signed());
    }
}

#[test]
fn signing_a_version_stores_no_signature_of_its_own() {
    let board = board_of(&[1, 2]);
    let epics: Vec<_> = [1, 2].iter().map(|id| shown(&board, *id)).collect();
    run(&board, &epics);
    for id in [1, 2] {
        let read = board.epic(TicketId::from(id)).expect("epic");
        let expected = Signature::of(&read.body, UNIX_EPOCH);
        assert_eq!(read.signature, Some(expected), "epic {id}'s own signature");
    }
}

#[test]
fn epic_changed_since_it_was_shown_is_not_signed() {
    let board = board_of(&[1, 2]);
    let epics: Vec<_> = [1, 2].iter().map(|id| shown(&board, *id)).collect();
    board.set_body(TicketId::from(1), "Goal: edited meanwhile.");
    let done = run(&board, &epics);
    assert_eq!(done.changed, vec![TicketId::from(1)]);
    assert_eq!(done.signed, vec![TicketId::from(2)]);
    assert!(
        board
            .epic(TicketId::from(1))
            .expect("epic")
            .signature
            .is_none()
    );
}

#[test]
fn signing_goes_on_after_an_epic_that_could_not_be_signed() {
    let board = board_of(&[1, 3]);
    let mut epics = vec![shown(&board, 1)];
    epics.push(ShownEpic {
        id: TicketId::from(2),
        body: epics[0].body.clone(),
    });
    epics.push(shown(&board, 3));
    let done = run(&board, &epics);
    assert_eq!(done.signed, vec![TicketId::from(1), TicketId::from(3)]);
    assert_eq!(done.failed.len(), 1);
    assert_eq!(done.failed[0].0, TicketId::from(2));
}
