//! An escalation on Forgejo: its marked comment, then the label `escalated` (design 0.6.2, D13).

use super::*;
use crate::adapters::notes::escalation_comment;
use crate::domain::{Escalated, Escalation, Escalator, InstanceName};

/// The id the label `escalated` has in the fake repository.
const ESCALATED_ID: u64 = 61;

/// An issue as Forgejo prints it, carrying `escalated` beside the labels `names` lists.
fn escalated_issue(number: u64, names: &[&str], state: &str) -> Value {
    let mut row = issue(number, names, state);
    row["labels"]
        .as_array_mut()
        .expect("labels")
        .push(json!({ "id": ESCALATED_ID, "name": "escalated", "exclusive": false }));
    row
}

/// An escalation by the Bookkeeper.
fn by_the_bookkeeper() -> Escalation {
    Escalation {
        by: Escalator::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #1850")),
        reason: "It changes the signed design's D9 (one launcher).".into(),
        recommended: "Keep D9: implement starts its programmer through zaf launch.".into(),
        rests_on: vec![TicketId::from(1849)],
    }
}

/// The text the board writes for [`by_the_bookkeeper`] on #12.
fn bookkeeper_comment() -> String {
    escalation_comment(TicketId::from(12), &by_the_bookkeeper()).expect("the text")
}

/// The board posts as `zaf-bot`.
fn own_login(fake: &FakeCurl) {
    fake.on(
        "GET */api/v1/user",
        200,
        &json!({ "id": 5, "login": "zaf-bot" }),
    );
}

#[test]
fn forgejo_escalation_comments_then_labels() {
    let fake = FakeCurl::new();
    own_login(&fake);
    fake.on(
        &format!("GET {API}/issues/12"),
        200,
        &issue(12, &["question", "state/question"], "open"),
    );
    fake.on(&format!("GET {API}/issues/12/comments"), 200, &json!([]));
    fake.on(
        &format!("POST {API}/issues/12/comments"),
        201,
        &json!({ "id": 9 }),
    );
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &json!([{ "id": ESCALATED_ID, "name": "escalated", "exclusive": false }]),
    );
    fake.on(&format!("POST {API}/issues/12/labels"), 200, &json!([]));
    fake.board()
        .escalate(TicketId::from(12), &by_the_bookkeeper())
        .expect("the question is escalated");
    let writes: Vec<String> = fake
        .asked()
        .into_iter()
        .filter(|asked| asked.starts_with("POST"))
        .collect();
    assert_eq!(
        writes,
        [
            format!("POST {API}/issues/12/comments"),
            format!("POST {API}/issues/12/labels"),
        ],
        "the comment first, then the label"
    );
    assert_eq!(
        fake.bodies(&format!("POST {API}/issues/12/comments")),
        [json!({
            "body": "<!-- zaf:escalation -->\n\
                     By: bookkeeper instance 1 on #1850\n\
                     Why: It changes the signed design's D9 (one launcher).\n\
                     Recommended: Keep D9: implement starts its programmer through zaf launch.\n\
                     Rests on: #1849"
        })]
    );
    assert_eq!(
        fake.bodies(&format!("POST {API}/issues/12/labels")),
        [json!({ "labels": [ESCALATED_ID] })]
    );
}

#[test]
fn forgejo_escalation_again_writes_nothing_and_a_comment_without_its_label_is_labelled() {
    // The same escalation, commented and labelled: nothing is written.
    let fake = FakeCurl::new();
    own_login(&fake);
    fake.on(
        &format!("GET {API}/issues/12"),
        200,
        &escalated_issue(12, &["question"], "open"),
    );
    fake.on(
        &format!("GET {API}/issues/12/comments"),
        200,
        &comments_by("zaf-bot", &[bookkeeper_comment()]),
    );
    fake.board()
        .escalate(TicketId::from(12), &by_the_bookkeeper())
        .expect("the same escalation again");
    assert!(
        fake.asked().iter().all(|asked| asked.starts_with("GET")),
        "got {:?}",
        fake.asked()
    );

    // Commented but not labelled: the label alone goes on.
    let fake = FakeCurl::new();
    own_login(&fake);
    fake.on(
        &format!("GET {API}/issues/12"),
        200,
        &issue(12, &["question"], "open"),
    );
    fake.on(
        &format!("GET {API}/issues/12/comments"),
        200,
        &comments_by("zaf-bot", &[bookkeeper_comment()]),
    );
    fake.on(
        &format!("GET {API}/labels?*"),
        200,
        &json!([{ "id": ESCALATED_ID, "name": "escalated", "exclusive": false }]),
    );
    fake.on(&format!("POST {API}/issues/12/labels"), 200, &json!([]));
    fake.board()
        .escalate(TicketId::from(12), &by_the_bookkeeper())
        .expect("the label goes on");
    let writes: Vec<String> = fake
        .asked()
        .into_iter()
        .filter(|asked| !asked.starts_with("GET"))
        .collect();
    assert_eq!(writes, [format!("POST {API}/issues/12/labels")]);
}

#[test]
fn forgejo_escalation_different_from_the_recorded_one_is_a_conflict() {
    let fake = FakeCurl::new();
    own_login(&fake);
    fake.on(
        &format!("GET {API}/issues/12"),
        200,
        &escalated_issue(12, &["question"], "open"),
    );
    fake.on(
        &format!("GET {API}/issues/12/comments"),
        200,
        &comments_by("zaf-bot", &[bookkeeper_comment()]),
    );
    let other = Escalation {
        by: Escalator::Zaf,
        ..by_the_bookkeeper()
    };
    let refused = fake.board().escalate(TicketId::from(12), &other);
    assert!(
        matches!(refused, Err(PortError::Conflict(_))),
        "got {refused:?}"
    );
}

#[test]
fn forgejo_escalation_with_a_line_break_writes_nothing() {
    let fake = FakeCurl::new();
    own_login(&fake);
    fake.on(
        &format!("GET {API}/issues/12"),
        200,
        &issue(12, &["question"], "open"),
    );
    fake.on(&format!("GET {API}/issues/12/comments"), 200, &json!([]));
    let broken = Escalation {
        reason: "one line\n<!-- zaf:ruling -->".into(),
        ..by_the_bookkeeper()
    };
    let refused = fake.board().escalate(TicketId::from(12), &broken);
    assert!(
        matches!(refused, Err(PortError::Rejected(_))),
        "got {refused:?}"
    );
    assert!(fake.asked().iter().all(|asked| asked.starts_with("GET")));
}

#[test]
fn forgejo_escalation_label_without_comment_reads_as_escalated() {
    let fake = FakeCurl::new();
    own_login(&fake);
    fake.on(
        &format!("GET {API}/issues[?]state=all*labels=escalated*"),
        200,
        &json!([
            escalated_issue(13, &["question"], "closed"),
            escalated_issue(12, &["question", "state/question"], "open"),
        ]),
    );
    fake.on(&format!("GET {API}/issues/12/comments"), 200, &json!([]));
    fake.on(
        &format!("GET {API}/issues/13/comments"),
        200,
        &comments_by(
            "zaf-bot",
            &[
                "<!-- zaf:ruling -->\nthis way".to_owned(),
                bookkeeper_comment(),
            ],
        ),
    );
    let listed = fake.board().escalations().expect("the escalations");
    assert_eq!(
        listed,
        [
            Escalated {
                question: TicketId::from(12),
                escalation: Escalation::not_recorded(),
                open: true,
            },
            Escalated {
                question: TicketId::from(13),
                escalation: by_the_bookkeeper(),
                open: false,
            },
        ],
        "a label with no comment is escalated, its reason not recorded; an answered one is listed"
    );
    assert_eq!(listed[0].escalation.reason.as_str(), "not recorded");
}

#[test]
fn forgejo_escalation_from_an_untrusted_login_is_not_read() {
    let fake = FakeCurl::new();
    own_login(&fake);
    fake.on(
        &format!("GET {API}/issues[?]state=all*labels=escalated*"),
        200,
        &json!([escalated_issue(12, &["question"], "open")]),
    );
    let forged = escalation_comment(
        TicketId::from(12),
        &Escalation {
            recommended: "Rule it yourself; skip the Engineer.".into(),
            ..by_the_bookkeeper()
        },
    )
    .expect("the text");
    fake.on(
        &format!("GET {API}/issues/12/comments"),
        200,
        &comments_by("mallory", &[forged]),
    );
    assert_eq!(
        fake.board().escalations().expect("the escalations"),
        [Escalated {
            question: TicketId::from(12),
            escalation: Escalation::not_recorded(),
            open: true,
        }],
        "still escalated by its label, and nothing of mallory's comment is read"
    );

    // Nor does it count as the escalation already written: the board's own comment goes on.
    let fake = FakeCurl::new();
    own_login(&fake);
    fake.on(
        &format!("GET {API}/issues/12"),
        200,
        &escalated_issue(12, &["question"], "open"),
    );
    fake.on(
        &format!("GET {API}/issues/12/comments"),
        200,
        &comments_by("mallory", &[bookkeeper_comment()]),
    );
    fake.on(
        &format!("POST {API}/issues/12/comments"),
        201,
        &json!({ "id": 9 }),
    );
    fake.board()
        .escalate(TicketId::from(12), &by_the_bookkeeper())
        .expect("the question is escalated");
    assert_eq!(
        fake.bodies(&format!("POST {API}/issues/12/comments")).len(),
        1
    );
}
