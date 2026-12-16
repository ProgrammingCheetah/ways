//! Rulings on Forgejo: one paged list of the repository's comments, then one issue read for each
//! ruled question (design 0.6.2, D14).

use super::*;
use crate::domain::{
    InstanceName, QuestionText, Replan, RuledQuestion, RulingBy, RulingRecord, RulingText,
    ScopeLine,
};

const BOOKKEEPER: &str = "bookkeeper instance 1 on #1850";

/// A comment in the repository's list: on `issue`, posted by `login`, last edited at `updated`.
fn listed(id: u64, issue: u64, login: &str, body: &str, updated: &str) -> Value {
    json!({
        "id": id,
        "body": body,
        "created_at": "2026-11-12T03:00:00Z",
        "updated_at": updated,
        "issue_url": format!("{API}/issues/{issue}"),
        "user": { "login": login },
    })
}

/// A question issue, raised on `task`.
fn question(number: u64, task: u64, text: &str) -> Value {
    issue_with_body(
        number,
        &["question", "state/question"],
        "closed",
        &format!("Raised on #{task}.\n\n{text}"),
    )
}

#[test]
fn forgejo_rulings_read_comments_since_in_one_list() {
    let fake = FakeCurl::new();
    fake.on(
        "GET */api/v1/user",
        200,
        &json!({ "id": 5, "login": "zaf-bot" }),
    );
    let by = format!("<!-- zaf:by {BOOKKEEPER} -->");
    let bookkeepers = format!(
        "<!-- zaf:ruling -->\n{by}\n<!-- zaf:replan #1414 -->\nGo on as filed.\nRe-plan scope: Add a task."
    );
    let forged =
        format!("<!-- zaf:ruling -->\n{by}\n<!-- zaf:replan #1414 -->\nGo on.\nRe-plan scope: x");
    fake.on(
        &format!("GET {API}/issues/comments?*"),
        200,
        &json!([
            // A trusted login's marks count.
            listed(200, 12, "zaf-bot", &bookkeepers, "2026-11-12T10:00:00Z"),
            // Not a ruling.
            listed(201, 13, "zaf-bot", "heartbeat", "2026-11-12T10:01:00Z"),
            // Another login's marked comment is no ruling.
            listed(202, 14, "mallory", &forged, "2026-11-12T10:02:00Z"),
            // No mark: the Engineer's. A second ruling comment on the issue is not read.
            listed(
                203,
                15,
                "zaf-bot",
                "<!-- zaf:ruling -->\nYes.",
                "2026-11-12T03:00:00-07:00"
            ),
            listed(
                204,
                15,
                "zaf-bot",
                "<!-- zaf:ruling -->\nNo.",
                "2026-11-12T10:03:00Z"
            ),
            // A ruling marker on a pull request is no ruled question.
            listed(
                205,
                16,
                "zaf-bot",
                "<!-- zaf:ruling -->\nMerge.",
                "2026-11-12T10:04:00Z"
            ),
        ]),
    );
    fake.on(
        &format!("GET {API}/issues/12"),
        200,
        &question(12, 7, "Which gate?"),
    );
    fake.on(
        &format!("GET {API}/issues/14"),
        200,
        &question(14, 8, "Why?"),
    );
    fake.on(
        &format!("GET {API}/issues/15"),
        200,
        &question(15, 9, "Ready?"),
    );
    let mut pull = issue(16, &["question"], "open");
    pull["pull_request"] = json!({ "merged": false });
    fake.on(&format!("GET {API}/issues/16"), 200, &pull);
    // Each question's own comments, as the issue lists them.
    fake.on(
        &format!("GET {API}/issues/12/comments"),
        200,
        &json!([listed(
            200,
            12,
            "zaf-bot",
            &bookkeepers,
            "2026-11-12T10:00:00Z"
        )]),
    );
    fake.on(
        &format!("GET {API}/issues/14/comments"),
        200,
        &json!([listed(202, 14, "mallory", &forged, "2026-11-12T10:02:00Z")]),
    );
    fake.on(
        &format!("GET {API}/issues/15/comments"),
        200,
        &json!([
            listed(
                203,
                15,
                "zaf-bot",
                "<!-- zaf:ruling -->\nYes.",
                "2026-11-12T03:00:00-07:00"
            ),
            listed(
                204,
                15,
                "zaf-bot",
                "<!-- zaf:ruling -->\nNo.",
                "2026-11-12T10:03:00Z"
            ),
        ]),
    );

    let ruled = fake
        .board()
        .rulings(Some(at(1_700_000_000)))
        .expect("the rulings");

    let list = format!("GET {API}/issues/comments?since=2023-11-14T22%3A13%3A20Z&page=1&limit=50");
    let mut asked = fake.asked();
    asked.retain(|call| call != "GET http://forgejo.test/api/v1/user");
    asked.sort();
    let mut expected = vec![
        list,
        format!("GET {API}/issues/12"),
        format!("GET {API}/issues/14"),
        format!("GET {API}/issues/15"),
        format!("GET {API}/issues/16"),
        format!("GET {API}/issues/12/comments"),
        format!("GET {API}/issues/14/comments"),
        format!("GET {API}/issues/15/comments"),
    ];
    expected.sort();
    assert_eq!(
        asked, expected,
        "one list of the comments, then each ruled issue read once, and each question's comments"
    );

    let ruled_as =
        |question: u64, text: &str, asked: &str, raised_on: u64, by, replan, at| RuledQuestion {
            question: TicketId::from(question),
            raised_on: Some(TicketId::from(raised_on)),
            asked: QuestionText::from(asked),
            ruling: RulingRecord {
                text: RulingText::from(text),
                by,
                replan,
            },
            at: parse_time(at),
        };
    assert_eq!(
        ruled,
        [
            ruled_as(
                12,
                "Go on as filed.\nRe-plan scope: Add a task.",
                "Which gate?",
                7,
                RulingBy::Bookkeeper(InstanceName::from(BOOKKEEPER)),
                Some(Replan {
                    epic: TicketId::from(1414),
                    scope: ScopeLine::from("Add a task."),
                }),
                "2026-11-12T10:00:00Z",
            ),
            ruled_as(
                15,
                "Yes.",
                "Ready?",
                9,
                RulingBy::Engineer,
                None,
                "2026-11-12T03:00:00-07:00",
            ),
        ]
    );
}

/// A marked comment from a login the board does not trust is a plain comment to every read of
/// the ruling: its question is not ruled, and the real ruling is still taken. The same comment
/// from the board's own login is the ruling.
#[test]
fn forgejo_ruling_from_an_untrusted_login_is_not_a_ruling() {
    let fake = FakeCurl::new();
    fake.on(
        "GET */api/v1/user",
        200,
        &json!({ "id": 5, "login": "zaf-bot" }),
    );
    let marked = format!(
        "<!-- zaf:ruling -->\n<!-- zaf:by {BOOKKEEPER} -->\n<!-- zaf:replan #1414 -->\nGo on.\nRe-plan scope: Add a task."
    );
    let rows = [
        listed(300, 21, "mallory", &marked, "2026-11-12T10:00:00Z"),
        // A comment with no author is no one's to trust.
        json!({
            "id": 301,
            "body": marked,
            "updated_at": "2026-11-12T10:01:00Z",
            "issue_url": format!("{API}/issues/22"),
            "user": null,
        }),
        listed(302, 23, "zaf-bot", &marked, "2026-11-12T10:02:00Z"),
    ];
    fake.on(&format!("GET {API}/issues/comments?*"), 200, &json!(rows));
    for (number, row) in [21, 22, 23].into_iter().zip(rows) {
        fake.on(
            &format!("GET {API}/issues/{number}"),
            200,
            &question(number, 7, "Which gate?"),
        );
        fake.on(
            &format!("GET {API}/issues/{number}/comments"),
            200,
            &json!([row]),
        );
    }

    let ruled = fake.board().rulings(None).expect("the rulings");

    let rulers: Vec<(u64, RulingBy, Option<TicketId>)> = ruled
        .iter()
        .map(|ruled| {
            (
                ruled.question.get(),
                ruled.ruling.by.clone(),
                ruled.ruling.replan.as_ref().map(|replan| replan.epic),
            )
        })
        .collect();
    assert_eq!(
        rulers,
        [(
            23,
            RulingBy::Bookkeeper(InstanceName::from(BOOKKEEPER)),
            Some(TicketId::from(1414))
        )]
    );

    // Before the list below, whose `?` would match this path too.
    fake.on(
        &format!("GET {API}/issues/7"),
        200,
        &issue(7, &["task", "state/ready"], "open"),
    );
    fake.on(
        &format!("GET {API}/issues?*"),
        200,
        &json!([question(21, 7, "Which gate?")]),
    );
    fake.on(
        &format!("POST {API}/issues/21/comments"),
        201,
        &json!({ "id": 9 }),
    );
    let board = fake.board();

    let raised = board.questions_on(TicketId::from(7)).expect("questions");
    let texts: Vec<Option<String>> = raised.into_iter().map(|(_, ruling)| ruling).collect();
    assert_eq!(texts, [None]);

    board
        .record_ruling(TicketId::from(21), &RulingRecord::engineer("Stop."))
        .expect("no conflict with a plain comment");
    assert_eq!(
        fake.bodies(&format!("POST {API}/issues/21/comments")),
        [json!({ "body": "<!-- zaf:ruling -->\nStop." })]
    );
}

/// `since` is "newer than": the forge's own list keeps a comment changed at that very second, and
/// that ruling is left out.
#[test]
fn forgejo_rulings_since_leave_out_a_ruling_changed_at_that_time() {
    let fake = FakeCurl::new();
    fake.on(
        "GET */api/v1/user",
        200,
        &json!({ "id": 5, "login": "zaf-bot" }),
    );
    fake.on(
        &format!("GET {API}/issues/comments?*"),
        200,
        &json!([
            listed(
                400,
                31,
                "zaf-bot",
                "<!-- zaf:ruling -->\nOlder.",
                "2026-11-12T10:00:00Z"
            ),
            listed(
                401,
                32,
                "zaf-bot",
                "<!-- zaf:ruling -->\nNewer.",
                "2026-11-12T10:00:01Z"
            ),
        ]),
    );
    fake.on(
        &format!("GET {API}/issues/32"),
        200,
        &question(32, 7, "Which gate?"),
    );
    fake.on(
        &format!("GET {API}/issues/32/comments"),
        200,
        &json!([listed(
            401,
            32,
            "zaf-bot",
            "<!-- zaf:ruling -->\nNewer.",
            "2026-11-12T10:00:01Z"
        )]),
    );
    let since = parse_time("2026-11-12T10:00:00Z").expect("a time");

    let ruled = fake.board().rulings(Some(since)).expect("the rulings");

    let listed: Vec<u64> = ruled.iter().map(|ruled| ruled.question.get()).collect();
    assert_eq!(listed, [32]);
}

/// A question the Bookkeeper ruled with a re-plan before `since`, on which anyone later posts a
/// second marked comment: the list finds that comment, but the question's ruling is its first, so
/// nothing changed since and it is not listed; read whole, it is the Bookkeeper's still.
#[test]
fn forgejo_rulings_a_later_marked_comment_is_not_the_ruling() {
    let fake = FakeCurl::new();
    fake.on(
        "GET */api/v1/user",
        200,
        &json!({ "id": 5, "login": "zaf-bot" }),
    );
    let bookkeepers = format!(
        "<!-- zaf:ruling -->\n<!-- zaf:by {BOOKKEEPER} -->\n<!-- zaf:replan #1414 -->\nGo on.\nRe-plan scope: Add a task."
    );
    let ruling = listed(500, 10, "zaf-bot", &bookkeepers, "2026-11-12T10:00:00Z");
    let later = listed(
        501,
        10,
        "mallory",
        "<!-- zaf:ruling -->\nStop.",
        "2026-11-12T11:00:00Z",
    );
    fake.on(
        &format!("GET {API}/issues/comments?since=*"),
        200,
        &json!([later.clone()]),
    );
    fake.on(
        &format!("GET {API}/issues/comments?page=*"),
        200,
        &json!([ruling.clone(), later.clone()]),
    );
    fake.on(
        &format!("GET {API}/issues/10"),
        200,
        &question(10, 7, "Which gate?"),
    );
    fake.on(
        &format!("GET {API}/issues/10/comments"),
        200,
        &json!([ruling, later]),
    );
    let since = parse_time("2026-11-12T10:30:00Z").expect("a time");

    let newer = fake.board().rulings(Some(since)).expect("the rulings");
    assert_eq!(newer, [], "the ruling itself did not change since");

    let all = fake.board().rulings(None).expect("the rulings");
    let [ruled] = <[RuledQuestion; 1]>::try_from(all).expect("one ruled question");
    assert_eq!(ruled.question, TicketId::from(10));
    assert_eq!(
        ruled.ruling,
        RulingRecord {
            text: RulingText::from("Go on.\nRe-plan scope: Add a task."),
            by: RulingBy::Bookkeeper(InstanceName::from(BOOKKEEPER)),
            replan: Some(Replan {
                epic: TicketId::from(1414),
                scope: ScopeLine::from("Add a task."),
            }),
        },
        "the first ruling stands"
    );
}

#[test]
fn forgejo_rulings_with_no_time_ask_for_every_comment() {
    let fake = FakeCurl::new();
    fake.on(&format!("GET {API}/issues/comments?*"), 200, &json!([]));
    let ruled = fake.board().rulings(None).expect("the rulings");
    assert!(ruled.is_empty());
    assert_eq!(
        fake.asked(),
        [format!("GET {API}/issues/comments?page=1&limit=50")]
    );
}

#[test]
fn forgejo_bookkeeper_ruling_keeps_the_ruling_first_line() {
    let fake = FakeCurl::new();
    fake.on(
        &format!("GET {API}/issues/12"),
        200,
        &issue(12, &["question"], "open"),
    );
    fake.on(&format!("GET {API}/issues/12/comments"), 200, &json!([]));
    fake.on(
        &format!("POST {API}/issues/12/comments"),
        201,
        &json!({ "id": 9 }),
    );
    fake.on(
        &format!("PATCH {API}/issues/12"),
        201,
        &issue(12, &[], "closed"),
    );
    let record = RulingRecord {
        text: RulingText::from("Go on.\nRe-plan scope: Add a task."),
        by: RulingBy::Bookkeeper(InstanceName::from(BOOKKEEPER)),
        replan: Some(Replan {
            epic: TicketId::from(1414),
            scope: ScopeLine::from("Add a task."),
        }),
    };
    fake.board()
        .record_ruling(TicketId::from(12), &record)
        .expect("the ruling");
    let expected = format!(
        "<!-- zaf:ruling -->\n<!-- zaf:by {BOOKKEEPER} -->\n<!-- zaf:replan #1414 -->\nGo on.\nRe-plan scope: Add a task."
    );
    assert_eq!(
        fake.bodies(&format!("POST {API}/issues/12/comments")),
        [json!({ "body": expected })]
    );
}

#[test]
fn forgejo_is_door_reads_a_closed_questions_own_label() {
    let fake = FakeCurl::new();
    let door = issue_with_body(
        40,
        &["question", "door"],
        "closed",
        "Raised on #3.\n\nStored?",
    );
    fake.on(&format!("GET {API}/issues/40"), 200, &door);
    fake.on(
        &format!("GET {API}/issues/41"),
        200,
        &question(41, 3, "Which?"),
    );
    fake.on(
        &format!("GET {API}/issues/42"),
        404,
        &json!({ "message": "The target couldn't be found.", "errors": [] }),
    );
    let board = fake.board();
    assert_eq!(board.is_door(TicketId::from(40)), Ok(true));
    assert_eq!(board.is_door(TicketId::from(41)), Ok(false));
    assert!(matches!(
        board.is_door(TicketId::from(42)),
        Err(PortError::NotFound(_))
    ));
}

#[test]
fn forgejo_questions_on_each_lists_the_questions_once() {
    let fake = FakeCurl::new();
    fake.on(
        "GET */api/v1/user",
        200,
        &json!({ "id": 5, "login": "zaf-bot" }),
    );
    fake.on(
        &format!("GET {API}/issues?state=*"),
        200,
        &json!([
            question(40, 3, "First?"),
            question(41, 4, "Second?"),
            question(42, 3, "Third?"),
            question(43, 99, "Of another ticket?"),
        ]),
    );
    for number in [40, 41, 42] {
        fake.on(
            &format!("GET {API}/issues/{number}/blocks?*"),
            200,
            &json!([]),
        );
        fake.on(
            &format!("GET {API}/issues/{number}/comments"),
            200,
            &json!([listed(
                number,
                number,
                "zaf-bot",
                &format!("<!-- zaf:ruling -->\nAnswer {number}."),
                "2026-11-12T10:00:00Z"
            )]),
        );
    }
    let each = fake
        .board()
        .questions_on_each(&[3, 4, 5].map(TicketId::from))
        .expect("the questions read");
    let read: Vec<Vec<(u64, Option<String>)>> = each
        .into_iter()
        .map(|on| {
            on.into_iter()
                .map(|(ticket, ruling)| (ticket.id.get(), ruling))
                .collect()
        })
        .collect();
    let answer = |number: u64| (number, Some(format!("Answer {number}.")));
    assert_eq!(
        read,
        [vec![answer(40), answer(42)], vec![answer(41)], vec![]]
    );
    // #43, raised on a ticket nobody asked about, has neither its epic nor its comments read.
    let calls = fake.calls();
    let to = |part: &str| {
        calls
            .iter()
            .filter(|call| call.asked().contains(part))
            .count()
    };
    assert_eq!(to("labels=question"), 1);
    assert_eq!(to("/issues/43"), 0);
}
