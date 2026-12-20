use super::*;
use crate::app::actions::RunRelease;
use crate::domain::TicketState;
use crate::fakes::FakeBoard;

const SLICE: &str = "feature/v1-1-2";
const BASE: &str = "feature/v1";

fn ticket(label: TicketState) -> Ticket {
    Ticket {
        id: TicketId::from(2),
        epic: Some(TicketId::from(1)),
        title: "Export the list".into(),
        body: "".into(),
        state: Some(label),
        url: "".into(),
        kind: None,
    }
}

fn query() -> SliceQuery {
    SliceQuery {
        task: TicketId::from(2),
        version: Some("v1".to_owned()),
    }
}

/// A board holding task 2 of epic 1.
fn board(label: TicketState) -> FakeBoard {
    let board = FakeBoard::default();
    board.add_ticket(ticket(label));
    board
}

#[test]
fn the_slice_name_and_base_come_from_the_manifest_patterns() {
    let board = board(TicketState::Claimed);
    let target = resolve(&board, &BranchesSection::default(), &query()).expect("resolve");
    assert_eq!(target.slice, SliceName::from(SLICE));
    assert_eq!(target.base, BaseName::from(BASE));
    let branches = BranchesSection {
        integration: BranchPattern::from("main"),
        task: BranchPattern::from("task-{task}"),
    };
    let unversioned = SliceQuery {
        version: None,
        ..query()
    };
    let target = resolve(&board, &branches, &unversioned).expect("resolve");
    assert_eq!(target.slice, SliceName::from("task-2"));
    assert_eq!(target.base, BaseName::from("main"));
}

#[test]
fn task_branch_of_a_labelled_release_is_made_from_its_number() {
    let folder = tempfile::tempdir().expect("folder");
    std::fs::write(
        folder.path().join("release.toml"),
        "label = \"Steadier build\"\nnumber = \"0.6.7\"\n",
    )
    .expect("release.toml");
    let release = RunRelease::read(folder.path(), "019b0000-0000-7000-8000-000000000001");
    let numbered = SliceQuery {
        version: release.number().map(str::to_owned),
        ..query()
    };
    let target = resolve(
        &board(TicketState::Claimed),
        &BranchesSection::default(),
        &numbered,
    )
    .expect("resolve");
    assert_eq!(target.slice, SliceName::from("feature/0.6.7-1-2"));
    assert_eq!(target.base, BaseName::from("feature/0.6.7"));
}

#[test]
fn a_pattern_without_its_values_is_refused() {
    let board = board(TicketState::Claimed);
    let unversioned = SliceQuery {
        version: None,
        ..query()
    };
    assert_eq!(
        resolve(&board, &BranchesSection::default(), &unversioned),
        Err(SliceError::NoVersion)
    );
    let orphan = Ticket {
        epic: None,
        ..ticket(TicketState::Claimed)
    };
    board.add_ticket(orphan);
    assert_eq!(
        resolve(&board, &BranchesSection::default(), &query()),
        Err(SliceError::NoEpic {
            task: TicketId::from(2)
        })
    );
    let missing = SliceQuery {
        task: TicketId::from(9),
        ..query()
    };
    let error = resolve(&board, &BranchesSection::default(), &missing).unwrap_err();
    assert_eq!(error.step(), Some(Step::Ticket));
}
