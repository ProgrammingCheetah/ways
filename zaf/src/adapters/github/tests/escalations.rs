//! An escalation on GitHub: its marked comment, then the label `escalated` (design 0.6.2, D13).

use serde_json::{Value, json};

use super::*;
use crate::adapters::notes::escalation_comment;
use crate::domain::{Escalated, Escalation, Escalator, InstanceName};

/// An escalation by the Bookkeeper.
fn by_the_bookkeeper() -> Escalation {
    Escalation {
        by: Escalator::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #1850")),
        reason: "It changes the signed design's D9 (one launcher).".into(),
        recommended: "Keep D9: implement starts its programmer through zaf launch.".into(),
        rests_on: vec![TicketId::from(1849)],
    }
}

/// The text the board writes for [`by_the_bookkeeper`].
fn bookkeeper_comment() -> String {
    escalation_comment(TicketId::from(7), &by_the_bookkeeper()).expect("the text")
}

/// An issue as `gh issue list --json number,labels,state,comments` prints it, each comment by
/// its login.
fn listed(number: u64, labels: &[&str], state: &str, comments: &[(&str, &str)]) -> Value {
    let labels: Vec<Value> = labels.iter().map(|name| json!({ "name": name })).collect();
    let comments: Vec<Value> = comments
        .iter()
        .map(|(login, body)| json!({ "body": body, "author": { "login": login } }))
        .collect();
    json!({ "number": number, "labels": labels, "state": state, "comments": comments })
}

#[test]
fn github_escalation_comments_then_labels() {
    let fake = FakeGh::new();
    fake.on("issue view 7 *", &question_issue(7, &[], "OPEN", 2))
        .on("api user", r#"{"login":"zaf-bot","id":5}"#)
        .on("issue comment *", "")
        .on("label create *", "")
        .on("issue edit *", "");
    fake.board()
        .escalate(TicketId::from(7), &by_the_bookkeeper())
        .expect("the question is escalated");
    let writes: Vec<Vec<String>> = fake
        .calls()
        .into_iter()
        .filter(|call| call[0] == "issue" && matches!(call[1].as_str(), "comment" | "edit"))
        .collect();
    assert_eq!(
        writes,
        [
            argv(&[
                "issue",
                "comment",
                "7",
                "--body",
                &bookkeeper_comment(),
                "--repo",
                REPO
            ]),
            argv(&[
                "issue",
                "edit",
                "7",
                "--add-label",
                "escalated",
                "--repo",
                REPO
            ]),
        ],
        "the comment first, then the label"
    );
}

#[test]
fn github_escalation_again_writes_nothing() {
    let fake = FakeGh::new();
    let row = issue_with_body(7, &["question", "escalated"], &[], "OPEN", "Raised on #2.");
    let mut row: Value = serde_json::from_str(&row).expect("the row");
    row["comments"] = json!([{ "body": bookkeeper_comment(), "author": { "login": "zaf-bot" } }]);
    fake.on("issue view 7 *", &row.to_string())
        .on("api user", r#"{"login":"zaf-bot","id":5}"#);
    fake.board()
        .escalate(TicketId::from(7), &by_the_bookkeeper())
        .expect("the same escalation again");
    assert!(
        fake.calls()
            .iter()
            .all(|call| !matches!(call[1].as_str(), "comment" | "edit" | "create")),
        "got {:?}",
        fake.calls()
    );
}

#[test]
fn github_escalations_read_the_label_and_a_trusted_comment_alone() {
    let rows = json!([
        listed(
            9,
            &["question", "escalated"],
            "OPEN",
            &[("mallory", &bookkeeper_comment())]
        ),
        listed(8, &["question", "escalated"], "OPEN", &[]),
        listed(
            7,
            &["question", "escalated"],
            "CLOSED",
            &[("zaf-bot", &bookkeeper_comment())]
        ),
    ]);
    let fake = FakeGh::new();
    fake.on("issue list --label escalated *", &rows.to_string())
        .on("api user", r#"{"login":"zaf-bot","id":5}"#);
    assert_eq!(
        fake.board().escalations().expect("the escalations"),
        [
            Escalated {
                question: TicketId::from(7),
                escalation: by_the_bookkeeper(),
                open: false,
            },
            Escalated {
                question: TicketId::from(8),
                escalation: Escalation::not_recorded(),
                open: true,
            },
            Escalated {
                question: TicketId::from(9),
                escalation: Escalation::not_recorded(),
                open: true,
            },
        ]
    );
}
