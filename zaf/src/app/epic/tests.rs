use std::time::UNIX_EPOCH;

use super::*;
use crate::app::spawn::tick::PlannedLaunch;
use crate::domain::{Instance, InstanceNumber, RoleName, Ticket, TicketState};
use crate::fakes::FakeBoard;

const EPIC: u64 = 10;
const AT: &str = "2026-11-09T08:00:00Z";

fn board() -> FakeBoard {
    let board = FakeBoard::default();
    board.add_epic(TicketId::from(EPIC), "tickets");
    board.set_body(TicketId::from(EPIC), "Goal: one ticket shape.");
    board
}

fn holder(pid: u32) -> Holder {
    Holder {
        pid,
        start: "1000".to_owned(),
    }
}

fn launch(number: u32) -> PlannedLaunch {
    PlannedLaunch {
        instance: Instance {
            role: RoleName::from("team"),
            epic: TicketId::from(EPIC),
            number: InstanceNumber::from(number),
        },
    }
}

fn all_alive(_: &Holder) -> bool {
    true
}

/// Signs as a process whose chain is `ancestors`, over the run folders in `dir`.
fn sign_as(board: &FakeBoard, dir: &Path, ancestors: &[Holder]) -> Result<SignOutcome, EpicError> {
    let guard = SignGuard {
        state_dir: dir,
        ancestors,
        alive: &all_alive,
    };
    sign(board, TicketId::from(EPIC), &guard, UNIX_EPOCH)
}

#[test]
fn the_engineer_signs_an_epic_once_per_body() {
    let dir = tempfile::tempdir().expect("temp dir");
    let board = board();
    let signed = sign_as(&board, dir.path(), &[holder(1)]).expect("signs");
    let SignOutcome::Signed(hash) = signed else {
        panic!("expected a signature, got {signed:?}");
    };
    let epic = board.epic(TicketId::from(EPIC)).expect("the epic");
    assert!(epic.signed());
    assert_eq!(epic.stage(), EpicStage::Signed);
    let again = sign_as(&board, dir.path(), &[holder(1)]).expect("signs again");
    assert_eq!(again, SignOutcome::AlreadySigned(hash.clone()));

    board.set_body(
        TicketId::from(EPIC),
        "Goal: one ticket shape, over Projects too.",
    );
    let lines = list(&board).expect("lists");
    assert_eq!(lines[0].stage, EpicStage::Unsigned);
    assert!(lines[0].signature_void);
    assert!(lines[0].render().contains("unsigned (edited since signed)"));
    let resigned = sign_as(&board, dir.path(), &[holder(1)]).expect("signs the edit");
    assert!(matches!(resigned, SignOutcome::Signed(new) if new != hash));
}

#[test]
fn an_instance_above_this_process_may_not_sign() {
    let dir = tempfile::tempdir().expect("temp dir");
    let board = board();
    runs::reserve(dir.path(), &launch(3), &holder(4242), AT).expect("reserves");
    let refused = sign_as(&board, dir.path(), &[holder(5000), holder(4242), holder(1)]);
    assert!(
        matches!(&refused, Err(EpicError::InsideInstance { instance }) if instance == "team instance 3 on #10"),
        "got {refused:?}"
    );
    assert!(
        board
            .epic(TicketId::from(EPIC))
            .expect("the epic")
            .signature
            .is_none()
    );
}

#[test]
fn a_launch_that_is_not_above_or_not_running_does_not_stop_a_sign() {
    let dir = tempfile::tempdir().expect("temp dir");
    let board = board();
    let ended = runs::reserve(dir.path(), &launch(3), &holder(4242), AT).expect("reserves");
    runs::reserve(dir.path(), &launch(4), &holder(7777), AT).expect("reserves");
    runs::finish(&ended, "0").expect("ends");
    let signed = sign_as(&board, dir.path(), &[holder(5000), holder(4242), holder(1)]);
    assert!(
        matches!(signed, Ok(SignOutcome::Signed(_))),
        "got {signed:?}"
    );
}

#[test]
fn a_ticket_that_is_no_open_epic_is_refused() {
    let dir = tempfile::tempdir().expect("temp dir");
    let board = board();
    board.add_ticket(Ticket {
        id: TicketId::from(11),
        epic: Some(TicketId::from(EPIC)),
        title: "a task".into(),
        body: "Goal: g".into(),
        state: Some(TicketState::Ready),
        url: "".into(),
        kind: None,
    });
    let guard = SignGuard {
        state_dir: dir.path(),
        ancestors: &[],
        alive: &all_alive,
    };
    let refused = sign(&board, TicketId::from(11), &guard, UNIX_EPOCH);
    assert!(matches!(refused, Err(EpicError::NotAnEpic(id)) if id == TicketId::from(11)));
}

#[test]
fn the_list_shows_each_open_epic_with_its_stage_and_tally() {
    let board = board();
    let lines = list(&board).expect("lists");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].render(), "#10 unsigned 0 of 0  tickets");
    let printed = serde_json::to_value(&lines[0]).expect("serializes");
    assert_eq!(printed["number"], 10);
    assert_eq!(printed["stage"], "unsigned");
}

/// A project root with the release folder of `0.6.0`: its objectives signed or not, and its
/// design written and signed when `design` is set.
fn release_root(
    objectives_signed: bool,
    design: bool,
) -> (tempfile::TempDir, crate::manifest::Manifest) {
    use crate::domain::DocumentSignature;
    let dir = tempfile::tempdir().expect("tempdir");
    let folder = dir.path().join(".teams/releases/0.6.0");
    std::fs::create_dir_all(&folder).expect("folder");
    let objectives = if objectives_signed {
        DocumentSignature::sign("The objectives.\n", UNIX_EPOCH)
    } else {
        "The objectives.\n".to_owned()
    };
    std::fs::write(folder.join("objectives.md"), objectives).expect("objectives");
    if design {
        let text = DocumentSignature::sign("The design.\n", UNIX_EPOCH);
        std::fs::write(folder.join("design.md"), text).expect("design");
    }
    let manifest =
        "[project]\nname = \"demo\"\n[board]\nkind = \"github-issues\"\nrepo = \"owner/demo\"\n";
    (dir, manifest.parse().expect("manifest"))
}

fn list_of(dir: &Path, manifest: &crate::manifest::Manifest) -> String {
    let list = list_with_due(&board(), |epics| {
        release::due_releases(dir, manifest, epics, &|_| false)
    })
    .expect("lists");
    crate::domain::screen::plain(&list.lines())
}

#[test]
fn epic_list_shows_due_release_way_on() {
    let (dir, manifest) = release_root(true, false);
    let text = list_of(dir.path(), &manifest);
    assert_eq!(
        text,
        format!(
            "#10 unsigned 0 of 0  tickets\nrelease 0.6.0: design due\n{}\n",
            release::WAY_ON
        )
    );
    assert!(!text.contains("zaf begin"), "{text}");
}

/// 0.6.6 D9: `zaf epic list` names a labelled due release as shown, never its key.
#[test]
fn epic_list_names_a_labelled_due_release() {
    const ID: &str = "01a3185c-5000-7bab-abab-abababababab";
    let due = release::DueRelease {
        version: ID.to_owned(),
        shown: "Steadier build".to_owned(),
        phase: release::Phase::Design,
        unclear: Vec::new(),
    };
    let list = list_with_due(&board(), |_| vec![due]).expect("lists");
    let text = crate::domain::screen::plain(&list.lines());
    assert!(
        text.contains("release Steadier build: design due"),
        "{text}"
    );
    assert!(!text.contains(ID), "{text}");
}

#[test]
fn epic_list_without_due_release_unchanged() {
    let (dir, manifest) = release_root(true, true);
    let text = list_of(dir.path(), &manifest);
    assert_eq!(text, "#10 unsigned 0 of 0  tickets\n");
    let plain_list = crate::domain::screen::plain(
        &list(&board())
            .expect("lists")
            .iter()
            .map(EpicLine::line)
            .collect::<Vec<_>>(),
    );
    assert_eq!(text, plain_list);
}

#[test]
fn show_lists_the_epics_tasks_closed_ones_too_in_id_order() {
    let board = board();
    for (id, title, state) in [
        (12, "second", TicketState::Blocked),
        (11, "first", TicketState::Ready),
    ] {
        board.add_ticket(Ticket {
            id: TicketId::from(id),
            epic: Some(TicketId::from(EPIC)),
            title: title.into(),
            body: "Goal: g".into(),
            state: Some(state),
            url: "".into(),
            kind: None,
        });
    }
    board.set_group(TicketId::from(11), "export");
    board.set_type(TicketId::from(11), "Task");
    board.close_not_planned(TicketId::from(12));
    let view = show(&board, TicketId::from(EPIC)).expect("shows");
    assert_eq!(
        view.render(),
        "#10 unsigned 0 of 1  tickets\n  #11 ready [export]  first\n  #12 closed not planned  second"
    );
    let printed = serde_json::to_value(&view).expect("serializes");
    assert_eq!(printed["number"], 10);
    assert_eq!(printed["tasks"][0]["group"], "export");
    assert_eq!(printed["tasks"][1]["closed"], "not_planned");
    assert_eq!(printed["tasks"][0]["type"], "Task");
    assert_eq!(printed["tasks"][1]["type"], serde_json::Value::Null);
}

#[test]
fn epic_count_leaves_out_dropped_tasks() {
    let board = board();
    for (id, state) in [
        (11, TicketState::Ready),
        (12, TicketState::Done),
        (13, TicketState::Ready),
    ] {
        board.add_ticket(Ticket {
            id: TicketId::from(id),
            epic: Some(TicketId::from(EPIC)),
            title: "a task".into(),
            body: "Goal: g".into(),
            state: Some(state),
            url: "".into(),
            kind: None,
        });
    }
    board.close(TicketId::from(12));
    board.close_not_planned(TicketId::from(13));

    let listed = list(&board).expect("lists");
    assert_eq!((listed[0].done, listed[0].total), (1, 2));
    let shown = show(&board, TicketId::from(EPIC)).expect("shows");
    assert_eq!((shown.epic.done, shown.epic.total), (1, 2));
    assert_eq!(shown.tasks.len(), 3, "the dropped task is still shown");
}

#[test]
fn show_more_adds_the_epics_body_and_the_json_does_not() {
    let board = board();
    board.set_body(
        TicketId::from(EPIC),
        "Goal: one ticket shape.\n\nDesign: zaf §3.\n",
    );
    let view = show(&board, TicketId::from(EPIC)).expect("shows");
    assert_eq!(view.render(), "#10 unsigned 0 of 0  tickets");
    assert_eq!(
        view.render_more(),
        "#10 unsigned 0 of 0  tickets\n\nGoal: one ticket shape.\n\nDesign: zaf §3."
    );
    let printed = serde_json::to_value(&view).expect("serializes");
    assert!(printed.get("body").is_none(), "{printed}");
}

fn read_epic(board: &FakeBoard, id: TicketId) -> Epic {
    board.epic(id).expect("an open epic")
}

#[test]
fn epic_file_prepends_the_release_line() {
    let board = board();
    let outcome = file(&board, "0.6.0", "release six", "Goal: six.\n").expect("filed");
    let FileOutcome::Filed(id) = outcome else {
        panic!("not filed: {outcome:?}");
    };
    let epic = read_epic(&board, id);
    assert_eq!(epic.body.as_str(), "Release: 0.6.0\n\nGoal: six.");
    assert_eq!(epic.release(), Some("0.6.0"));
    assert_eq!(epic.title.as_str(), "release six");
    assert_eq!(epic.stage(), EpicStage::Unsigned);
}

#[test]
fn epic_file_does_not_file_a_title_twice() {
    let board = board();
    let first = file(&board, "0.6.0", "release six", "Goal: six.").expect("filed");
    let again = file(&board, "0.6.0", "release six", "Goal: another.").expect("handed back");
    assert!(matches!(first, FileOutcome::Filed(_)));
    assert_eq!(again, FileOutcome::AlreadyFiled(first.epic()));
    let sixes = list(&board)
        .expect("list")
        .into_iter()
        .filter(|line| line.title.as_str() == "release six")
        .count();
    assert_eq!(sixes, 1);

    // The same title of another version is another epic.
    let other = file(&board, "0.7.0", "release six", "Goal: six.").expect("filed");
    assert!(matches!(other, FileOutcome::Filed(id) if id != first.epic()));
}

#[test]
fn epic_file_refuses_an_empty_title() {
    let board = board();
    let before = list(&board).expect("list").len();
    for title in ["", "  \n"] {
        let refused = file(&board, "0.6.0", title, "Goal: six.");
        assert!(matches!(refused, Err(EpicError::EmptyTitle)), "{refused:?}");
    }
    assert_eq!(list(&board).expect("list").len(), before);
}

#[test]
fn epic_file_refuses_an_empty_body() {
    let board = board();
    let before = list(&board).expect("list").len();
    for body in ["", " \n\n"] {
        let refused = file(&board, "0.6.0", "release six", body);
        assert!(matches!(refused, Err(EpicError::EmptyBody)), "{refused:?}");
    }
    assert_eq!(list(&board).expect("list").len(), before);
}

#[test]
fn epic_file_refuses_a_version_a_line_cannot_hold() {
    let board = board();
    for version in ["", "0.6 .0", "0.6.0\nSigned: yes"] {
        let refused = file(&board, version, "release six", "Goal: six.");
        assert!(
            matches!(refused, Err(EpicError::BadVersion(_))),
            "{refused:?}"
        );
    }
}

#[test]
fn epic_file_replace_gives_an_unsigned_epic_its_new_text() {
    let board = board();
    let id = TicketId::from(EPIC);
    replace(&board, id, "0.6.5", "new title", "Goal: new.\n").expect("replaced");
    let epic = read_epic(&board, id);
    assert_eq!(epic.title.as_str(), "new title");
    assert_eq!(epic.body.as_str(), "Release: 0.6.5\n\nGoal: new.");
    assert_eq!(epic.release(), Some("0.6.5"));
}

#[test]
fn epic_file_replace_refuses_a_signed_epic() {
    let dir = tempfile::tempdir().expect("temp dir");
    let board = board();
    sign_as(&board, dir.path(), &[holder(1)]).expect("signs");
    let id = TicketId::from(EPIC);
    let refused = replace(&board, id, "0.6.5", "new title", "Goal: new.");
    assert!(
        matches!(
            refused,
            Err(EpicError::NotReplaceable {
                refusal: ReplaceRefusal::Signed,
                ..
            })
        ),
        "{refused:?}"
    );
    let epic = read_epic(&board, id);
    assert_eq!(epic.title.as_str(), "tickets");
    assert_eq!(epic.body.as_str(), "Goal: one ticket shape.");
}

#[test]
fn epic_file_replace_refuses_a_closed_epic() {
    let board = board();
    let id = TicketId::from(EPIC);
    board.close(id);
    let refused = replace(&board, id, "0.6.5", "new title", "Goal: new.");
    assert!(
        matches!(
            refused,
            Err(EpicError::NotReplaceable {
                refusal: ReplaceRefusal::Closed,
                ..
            })
        ),
        "{refused:?}"
    );
    assert_eq!(board.closed_as(id), Some(true));
}

#[test]
fn show_refuses_a_ticket_that_is_no_open_epic() {
    let board = board();
    let refused = show(&board, TicketId::from(99));
    assert!(matches!(refused, Err(EpicError::NotAnEpic(id)) if id == TicketId::from(99)));
}
