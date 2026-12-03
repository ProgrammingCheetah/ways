use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::adapters::local_board::author::Authored;

/// 2026-11-26T10:00:00Z, and `seconds` after.
fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_795_687_200 + seconds)
}

fn instance(n: u32) -> Instance {
    format!("programmer instance {n} on #1")
        .parse()
        .expect("an instance")
}

fn change(seconds: u64, kind: ChangeKind) -> Change {
    Change {
        authored: Authored {
            login: Login::from("zuri"),
            instance: None,
        },
        at: at(seconds),
        kind,
        body: String::new(),
    }
}

fn replayed(changes: Vec<ChangeKind>) -> Replayed {
    let opened = ChangeKind::Open {
        kind: None,
        title: TicketTitle::from("a task"),
        epic: None,
        labels: vec![Label::from("task"), state_label(TicketState::Ready)],
    };
    let changes = std::iter::once(opened)
        .chain(changes)
        .enumerate()
        .map(|(n, kind)| change(n as u64, kind))
        .collect();
    Replayed::of(TicketNumber::from(1), changes)
        .expect("it replays")
        .expect("it opened")
}

#[test]
fn of_two_claims_the_first_holds() {
    let ticket = replayed(vec![
        ChangeKind::Claim {
            holder: instance(1),
        },
        ChangeKind::Claim {
            holder: instance(2),
        },
        ChangeKind::Heartbeat {
            holder: instance(2),
        },
        ChangeKind::Heartbeat {
            holder: instance(1),
        },
    ]);
    let claim = ticket.claim().expect("a claim");
    assert_eq!(claim.instance, instance(1));
    assert_eq!(
        claim.heartbeat,
        at(4),
        "the holder's heartbeat alone touches it"
    );
    assert_eq!(ticket.state(), Some(TicketState::Claimed));
}

#[test]
fn a_release_by_another_changes_nothing_and_by_the_holder_readies_it() {
    let held = vec![ChangeKind::Claim {
        holder: instance(1),
    }];
    let by_other = replayed(
        held.iter()
            .cloned()
            .chain([ChangeKind::Release {
                holder: instance(2),
            }])
            .collect(),
    );
    assert_eq!(by_other.state(), Some(TicketState::Claimed));
    let by_holder = replayed(
        held.into_iter()
            .chain([ChangeKind::Release {
                holder: instance(1),
            }])
            .collect(),
    );
    assert_eq!(by_holder.state(), Some(TicketState::Ready));
    assert_eq!(by_holder.claim(), None);
}

#[test]
fn a_state_that_takes_claimed_away_ends_the_claim() {
    let ticket = replayed(vec![
        ChangeKind::Claim {
            holder: instance(1),
        },
        ChangeKind::Label {
            add: vec![state_label(TicketState::Question)],
            remove: vec![state_label(TicketState::Claimed)],
        },
        ChangeKind::Label {
            add: vec![state_label(TicketState::Claimed)],
            remove: vec![state_label(TicketState::Question)],
        },
    ]);
    assert_eq!(ticket.state(), Some(TicketState::Claimed));
    assert_eq!(ticket.claim(), None, "a claim ended is not taken up again");
}

#[test]
fn a_type_label_retypes_and_the_first_close_stands() {
    let ticket = replayed(vec![
        ChangeKind::Label {
            add: vec![Label::from("type:Bug")],
            remove: Vec::new(),
        },
        ChangeKind::Close {
            reason: CloseReason::NotPlanned,
        },
        ChangeKind::Close {
            reason: CloseReason::Done,
        },
    ]);
    assert_eq!(ticket.kind(), Some(TicketType::from("Bug")));
    assert_eq!(ticket.standing(), Standing::ClosedNotPlanned);
    assert_eq!(ticket.closed_at(), Some(at(2)));
}
