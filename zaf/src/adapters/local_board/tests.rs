use std::time::SystemTime;

use super::*;
use crate::adapters::notes::escalation_comment;
use crate::domain::{
    Escalator, InstanceName, ReleaseVersion, Replan, RulingBy, TicketBody, TicketTitle,
};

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
        .record_ruling(question, &RulingRecord::engineer("This way."))
        .expect("the ruling");
    board
        .sign(
            epic,
            &Signature::of(&"Release: 0.6.1".into(), SystemTime::now()),
        )
        .expect("the signature");
    board.drop_task(task).expect("the drop");
}

#[test]
fn local_board_lists_the_closed_epics_of_the_versions_asked() {
    let (_dir, board) = new_board();
    let file = |title: &str, body: &str| {
        board
            .file_epic(&NewEpic {
                title: TicketTitle::from(title),
                body: body.into(),
            })
            .expect("the epic is filed")
    };
    let first = file("first", "Release: 0.6.5\n\nGoal: a.");
    let second = file("second", "Release: 0.6.4\n\nGoal: b.");
    let third = file("third", "Goal: no release.");
    let open = file("open", "Release: 0.6.5\n\nGoal: d.");
    for epic in [first, second, third] {
        board.close_epic(epic).expect("closed");
    }
    let versions = [ReleaseVersion::from("0.6.5")];
    let listed = board.closed_epics(&versions).expect("listed");
    let seen: Vec<_> = listed
        .iter()
        .map(|epic| (epic.id, epic.title.as_str(), epic.version.as_str()))
        .collect();
    assert_eq!(seen, [(first, "first", "0.6.5")]);
    assert!(listed.iter().all(|epic| epic.id != open));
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

/// An escalation by the Bookkeeper, resting on `rests_on`.
fn escalation(rests_on: &[u64]) -> Escalation {
    Escalation {
        by: Escalator::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #1850")),
        reason: "It changes the signed design's D9 (one launcher).".into(),
        recommended: "Keep D9: implement starts its programmer through zaf launch.".into(),
        rests_on: rests_on.iter().copied().map(TicketId::from).collect(),
    }
}

/// Opens a question on a task, as `board question` would.
fn question_on_a_task(board: &LocalBoard) -> TicketId {
    let (_, task) = epic_and_task(board);
    board
        .open_question(&NewQuestion {
            on: task,
            text: "Which way?".to_owned(),
            door: false,
        })
        .expect("the question opens")
}

#[test]
fn local_board_escalation_is_a_marked_comment() {
    let (dir, board) = new_board();
    let question = question_on_a_task(&board);
    let escalated = escalation(&[1849]);
    board
        .escalate(question, &escalated)
        .expect("the question is escalated");

    // A `comment` change with the marked text, then a `label` change: no new kind (D13).
    let store = TicketStore::open(dir.path()).expect("the store");
    let changes = store
        .replay(number(question))
        .expect("the question replays");
    let written: Vec<(&str, &str)> = changes
        .iter()
        .skip(1)
        .map(|change| (change.kind.name(), change.body.as_str()))
        .collect();
    let marked_text = [
        "<!-- zaf:escalation -->",
        "By: bookkeeper instance 1 on #1850",
        "Why: It changes the signed design's D9 (one launcher).",
        "Recommended: Keep D9: implement starts its programmer through zaf launch.",
        "Rests on: #1849",
    ]
    .join("\n");
    assert_eq!(written, [("comment", marked_text.as_str()), ("label", "")]);
    assert_eq!(
        changes.last().map(|change| &change.kind),
        Some(&ChangeKind::Label {
            add: vec![Label::from("escalated")],
            remove: Vec::new(),
        })
    );
    assert_eq!(
        board.escalations().expect("the escalations"),
        [Escalated {
            question,
            escalation: escalated.clone(),
            open: true,
        }]
    );

    // Again: nothing more is written.
    board
        .escalate(question, &escalated)
        .expect("the same escalation again");
    let again = store
        .replay(number(question))
        .expect("the question replays");
    assert_eq!(
        again.len(),
        changes.len(),
        "the same escalation writes nothing"
    );

    // A comment left without its label (a write that died between the two) is labelled by the
    // next call, and not written twice.
    let half = question_on_a_task(&board);
    board
        .add(
            half,
            ChangeKind::Comment,
            escalation_comment(half, &escalated).expect("the text"),
        )
        .expect("the comment is written");
    assert!(
        board
            .escalations()
            .expect("the escalations")
            .iter()
            .all(|listed| listed.question != half),
        "a comment with no label is not yet an escalation"
    );
    board.escalate(half, &escalated).expect("the label goes on");
    let kinds: Vec<&str> = store
        .replay(number(half))
        .expect("the question replays")
        .iter()
        .map(|change| change.kind.name())
        .collect();
    assert_eq!(kinds, ["open", "comment", "label"]);
}

#[test]
fn plan_again_posts_its_mark_and_note_on_the_epic_of_a_local_board() {
    let (dir, board) = new_board();
    let (epic, _) = epic_and_task(&board);
    crate::app::plan::again::plan_again(
        &board,
        epic,
        Some(&crate::domain::RulingText::from("The scope grew.")),
    )
    .expect("posted");
    let store = TicketStore::open(dir.path()).expect("the store");
    let comments: Vec<String> = store
        .replay(number(epic))
        .expect("the epic replays")
        .into_iter()
        .filter(|change| change.kind.name() == "comment")
        .map(|change| change.body)
        .collect();
    assert_eq!(comments, ["<!-- zaf:plan-again -->\nThe scope grew."]);
}

#[test]
fn local_board_escalation_from_an_untrusted_login_is_not_read() {
    let (dir, board) = new_board();
    let question = question_on_a_task(&board);
    let forged = Change {
        authored: Authored {
            login: Login::from("mallory"),
            instance: None,
        },
        at: SystemTime::now(),
        kind: ChangeKind::Comment,
        body: escalation_comment(question, &escalation(&[])).expect("the text"),
    };
    let store = TicketStore::open(dir.path()).expect("the store");
    store
        .add(number(question), &forged)
        .expect("the forged escalation is written");
    let label = Change {
        kind: ChangeKind::Label {
            add: vec![Label::from("escalated")],
            remove: Vec::new(),
        },
        body: String::new(),
        ..forged
    };
    store
        .add(number(question), &label)
        .expect("the label is written");
    assert_eq!(
        board.escalations().expect("the escalations"),
        [Escalated {
            question,
            escalation: Escalation::not_recorded(),
            open: true,
        }],
        "escalated by its label, its reason not recorded"
    );
}

/// A question on a task, ruled by a change file written as `login`, naming `instance` in its
/// header and asking for a re-plan, as a Bookkeeper's ruling does.
fn question_ruled_by(
    board: &LocalBoard,
    dir: &tempfile::TempDir,
    login: &str,
) -> (TicketId, Vec<crate::domain::RuledQuestion>) {
    let (_, task) = epic_and_task(board);
    let question = board
        .open_question(&NewQuestion {
            on: task,
            text: "Which way?".to_owned(),
            door: false,
        })
        .expect("the question");
    let ruling = Change {
        authored: Authored {
            login: Login::from(login),
            instance: Some(InstanceName::from("bookkeeper instance 1 on #1850")),
        },
        at: SystemTime::now(),
        kind: ChangeKind::Ruling,
        body: "<!-- zaf:replan #1414 -->\nGo on.\nRe-plan scope: Add a task.".to_owned(),
    };
    TicketStore::open(dir.path())
        .expect("the store")
        .add(number(question), &ruling)
        .expect("the ruling is written");
    (question, board.rulings(None).expect("the rulings"))
}

#[test]
fn local_board_mark_from_an_untrusted_login_reads_as_a_plain_ruling() {
    let (dir, board) = new_board();
    let (question, ruled) = question_ruled_by(&board, &dir, "mallory");
    assert_eq!(ruled.len(), 1);
    assert_eq!(ruled[0].question, question);
    assert_eq!(ruled[0].ruling.by, RulingBy::Engineer);
    assert_eq!(ruled[0].ruling.replan, None);
    assert_eq!(
        ruled[0].ruling.text.as_str(),
        "Go on.\nRe-plan scope: Add a task."
    );
}

#[test]
fn local_board_mark_from_a_trusted_login_counts() {
    let (dir, board) = new_board();
    let (_, ruled) = question_ruled_by(&board, &dir, "zuri");
    assert_eq!(
        ruled[0].ruling.by,
        RulingBy::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #1850"))
    );
    assert_eq!(
        ruled[0].ruling.replan.as_ref().map(|replan| replan.epic),
        Some(TicketId::from(1414))
    );
    // The login `[board] trusted_logins` lists counts in place of the board's own.
    let (dir, board) = new_board();
    let board = board.trusting(vec![Login::from("zaf-bot")]);
    let (_, ruled) = question_ruled_by(&board, &dir, "zuri");
    assert_eq!(ruled[0].ruling.by, RulingBy::Engineer);
}

#[test]
fn local_board_engineers_ruling_through_the_broker_is_no_bookkeepers() {
    // The header names the brokered programmer, not a Bookkeeper: the Engineer's ruling.
    let (_dir, board) = new_board();
    let board = board.for_caller(Caller::Brokered(instance()));
    let (_, task) = epic_and_task(&board);
    let question = board
        .open_question(&NewQuestion {
            on: task,
            text: "Which way?".to_owned(),
            door: false,
        })
        .expect("the question");
    board
        .record_ruling(question, &RulingRecord::engineer("This way."))
        .expect("the ruling");
    let ruled = board.rulings(None).expect("the rulings");
    assert_eq!(ruled[0].ruling.by, RulingBy::Engineer);
}

#[test]
fn local_board_bookkeeper_ruling_names_its_instance() {
    // Brokered as another instance: the ruling still names the Bookkeeper that ruled.
    let (dir, board) = new_board();
    let board = board.for_caller(Caller::Brokered(instance()));
    let (_, task) = epic_and_task(&board);
    let question = board
        .open_question(&NewQuestion {
            on: task,
            text: "Which way?".to_owned(),
            door: false,
        })
        .expect("the question");
    let ruler = InstanceName::from("bookkeeper instance 1 on #1850");
    let record = RulingRecord {
        text: "Go on.\nRe-plan scope: Add a task.".into(),
        by: RulingBy::Bookkeeper(ruler.clone()),
        replan: Some(Replan {
            epic: TicketId::from(1414),
            scope: "Add a task.".into(),
        }),
    };
    board.record_ruling(question, &record).expect("the ruling");
    let changes = TicketStore::open(dir.path())
        .expect("the store")
        .replay(number(question))
        .expect("the question replays");
    let ruling = changes
        .iter()
        .find(|change| change.kind.name() == "ruling")
        .expect("a ruling change");
    assert_eq!(ruling.authored.instance, Some(ruler));
    assert_eq!(
        ruling.body,
        "<!-- zaf:replan #1414 -->\nGo on.\nRe-plan scope: Add a task."
    );
    // The same ruling again, with no re-plan, is the same ruling.
    board
        .record_ruling(
            question,
            &RulingRecord::engineer("Go on.\nRe-plan scope: Add a task."),
        )
        .expect("the same text, filed again");
    let asked = board.questions_on(task).expect("the questions");
    assert_eq!(
        asked[0].1.as_deref(),
        Some("Go on.\nRe-plan scope: Add a task.")
    );
}

#[test]
fn report_comment_read_only_from_a_trusted_login() {
    let (dir, board) = new_board();
    let (_, task) = epic_and_task(&board);
    let holder = instance();
    let forge = || {
        let forged = Change {
            authored: Authored {
                login: Login::from("mallory"),
                instance: None,
            },
            at: SystemTime::now(),
            kind: ChangeKind::Report {
                reporter: instance(),
            },
            body: "done".to_owned(),
        };
        TicketStore::open(dir.path())
            .expect("the store")
            .add(number(task), &forged)
            .expect("the report is written");
    };
    let own = [Login::from("zuri")];
    let read = |trusted: &[Login]| {
        let ticket = board.read(task).expect("the task");
        ticket.report_of(&holder, trusted).map(str::to_owned)
    };

    forge();
    assert_eq!(read(&own), None);
    board.report(task, &holder, "done").expect("the report");
    assert_eq!(
        read(&own).as_deref(),
        Some("done"),
        "the same text by another login is not the report: one is written"
    );
    forge();
    assert_eq!(
        read(&own).as_deref(),
        Some("done"),
        "another login's report replaces nothing"
    );
}

#[test]
fn board_replaces_an_epic_text_on_the_local_board() {
    let (_dir, board) = new_board();
    let (epic, task) = epic_and_task(&board);
    let new = NewEpic {
        title: TicketTitle::from("a new epic"),
        body: "Release: 0.6.2".into(),
    };

    board
        .replace_epic(epic, &new)
        .expect("the text is replaced");

    let listed = board.epics().expect("epics read");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].title, new.title);
    assert_eq!(listed[0].body, new.body);
    assert_eq!(listed[0].tasks.len(), 1, "the tasks stay");
    assert!(matches!(
        board.replace_epic(task, &new),
        Err(PortError::Rejected(_))
    ));
    board.close_epic(epic).expect("the close");
    assert!(matches!(
        board.replace_epic(epic, &new),
        Err(PortError::Rejected(_))
    ));
}
