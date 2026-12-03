use std::time::SystemTime;

use super::*;
use crate::domain::{InstanceName, TicketBody, TicketTitle};

/// The instance the checks name.
fn instance() -> Instance {
    "programmer instance 3 on #1".parse().expect("an instance")
}

/// A board on disk in a new folder, writing as `zuri`.
fn new_board() -> (tempfile::TempDir, LocalBoard) {
    let dir = tempfile::tempdir().expect("a folder");
    let board = LocalBoard::open(dir.path(), Login::from("zuri")).expect("the board opens");
    (dir, board)
}

/// Files an epic and a ready task under it.
fn epic_and_task(board: &LocalBoard) -> (TicketId, TicketId) {
    let epic = board
        .file_epic(&NewEpic {
            title: TicketTitle::from("an epic"),
            body: "Release: 0.6.1".into(),
        })
        .expect("the epic is filed");
    let task = board
        .file_task(&NewTask {
            epic,
            title: TicketTitle::from("a task"),
            body: "Goal: a task.".into(),
            state: TicketState::Ready,
            group: None,
            kind: TicketType::task(),
        })
        .expect("the task is filed");
    (epic, task)
}

/// Every write of `board` on the epic, the task and a question.
fn write_everything(board: &LocalBoard) {
    let (epic, task) = epic_and_task(board);
    let holder = instance();
    board.claim(task, &holder).expect("the claim");
    board.heartbeat(task, &holder).expect("the heartbeat");
    board.report(task, &holder, "Built.").expect("the report");
    board.comment(task, "A comment.").expect("the comment");
    board.release(task, &holder).expect("the release");
    board
        .set_state(task, TicketState::Question)
        .expect("the state");
    let question = board
        .open_question(&NewQuestion {
            on: task,
            text: "Which way?".to_owned(),
            door: true,
        })
        .expect("the question");
    board
        .record_ruling(question, "This way.")
        .expect("the ruling");
    board
        .sign(
            epic,
            &Signature::of(&"Release: 0.6.1".into(), SystemTime::now()),
        )
        .expect("the signature");
    board.drop_task(task).expect("the drop");
}

/// Every change on the board, each with its kind's name.
fn every_change(dir: &Path) -> Vec<(&'static str, Authored)> {
    let store = TicketStore::open(dir).expect("the store");
    store
        .tickets()
        .expect("the tickets")
        .into_iter()
        .flat_map(|number| store.replay(number).expect("the ticket replays"))
        .map(|change| (change.kind.name(), change.authored))
        .collect()
}

#[test]
fn local_board_writes_carry_the_login_and_the_instance() {
    // Through the broker: the login and the instance's name, on every change.
    let (dir, board) = new_board();
    let board = board.for_caller(Caller::Brokered(instance()));
    write_everything(&board);
    let changes = every_change(dir.path());
    let kinds: BTreeSet<&str> = changes.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(
        kinds,
        BTreeSet::from([
            "open",
            "claim",
            "heartbeat",
            "report",
            "comment",
            "release",
            "label",
            "ruling",
            "close",
            "sign",
        ]),
        "every kind a board writes is checked"
    );
    let brokered = Authored {
        login: Login::from("zuri"),
        instance: Some(InstanceName::from("programmer instance 3 on #1")),
    };
    for (kind, authored) in &changes {
        assert_eq!(*authored, brokered, "a `{kind}`");
    }

    // By hand, or by an instance that names itself: the login alone.
    for caller in [Caller::Engineer, Caller::Role("programmer".into())] {
        let (dir, board) = new_board();
        write_everything(&board.for_caller(caller.clone()));
        for (kind, authored) in every_change(dir.path()) {
            assert_eq!(
                authored,
                Authored {
                    login: Login::from("zuri"),
                    instance: None,
                },
                "a `{kind}` by {caller:?}"
            );
        }
    }
}

#[test]
fn local_board_trust_follows_the_port() {
    let (dir, board) = new_board();
    assert_eq!(
        board.trusted_logins().expect("the logins"),
        [Login::from("zuri")],
        "none listed: the board's own login"
    );
    let listed = LocalBoard::open(dir.path(), Login::from("zuri"))
        .expect("the board opens")
        .trusting(vec![Login::from("alice"), Login::from("bob")]);
    assert_eq!(
        listed.trusted_logins().expect("the logins"),
        [Login::from("alice"), Login::from("bob")],
        "some listed: those alone"
    );

    // A signature counts only when a trusted login wrote it: one by another login, written
    // straight into the folder, is not read.
    let (epic, _) = epic_and_task(&board);
    let body: TicketBody = "Release: 0.6.1".into();
    let forged = Change {
        authored: Authored {
            login: Login::from("mallory"),
            instance: None,
        },
        at: SystemTime::now(),
        kind: ChangeKind::Sign,
        body: marked(
            &signature_marker(&Signature::of(&body, SystemTime::now())),
            SIGNATURE_TEXT,
        ),
    };
    TicketStore::open(dir.path())
        .expect("the store")
        .add(number(epic), &forged)
        .expect("the forged signature is written");
    assert_eq!(board.epic(epic).expect("the epic").signature, None);
    assert!(
        listed.epic(epic).expect("the epic").signature.is_none(),
        "nor by a board that trusts others"
    );

    // The same signature by the board's own login holds, and stops holding for a board whose
    // listed logins leave it out.
    board
        .sign(epic, &Signature::of(&body, SystemTime::now()))
        .expect("the epic is signed");
    assert!(board.epic(epic).expect("the epic").signed());
    assert!(!listed.epic(epic).expect("the epic").signed());
}
