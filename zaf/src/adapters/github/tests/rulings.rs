//! Rulings on GitHub: one list of the question issues, then each one's comments in turn
//! (design 0.6.2, D14).

use serde_json::{Value, json};

use super::*;
use crate::domain::{QuestionText, RuledQuestion, ScopeLine};

const BOOKKEEPER: &str = "bookkeeper instance 1 on #1850";

/// A question issue as the list prints it, raised on `task`.
fn question(number: u64, task: u64, text: &str) -> Value {
    json!({
        "number": number,
        "title": format!("question {number}"),
        "body": format!("Raised on #{task}.\n\n{text}"),
        "labels": [{ "name": "question" }],
    })
}

/// A comment as the REST API prints it, posted by `login` and last edited at `updated`.
fn comment(login: &str, body: &str, updated: &str) -> Value {
    json!({
        "body": body,
        "created_at": "2026-11-12T03:00:00Z",
        "updated_at": updated,
        "user": { "login": login },
    })
}

/// The comments of `issue`, as `gh api --paginate --slurp` prints them: one page.
fn comments_of(fake: &FakeGh, issue: u64, comments: &[Value]) {
    fake.on(
        &format!("api repos/{REPO}/issues/{issue}/comments --paginate --slurp"),
        &json!([comments]).to_string(),
    );
}

fn ruled_by(ruled: &[RuledQuestion]) -> Vec<(u64, RulingBy, Option<TicketId>)> {
    ruled
        .iter()
        .map(|ruled| {
            (
                ruled.question.get(),
                ruled.ruling.by.clone(),
                ruled.ruling.replan.as_ref().map(|replan| replan.epic),
            )
        })
        .collect()
}

#[test]
fn github_rulings_read_each_questions_comments_in_turn() {
    let fake = FakeGh::new();
    let marked = format!(
        "<!-- zaf:ruling -->\n<!-- zaf:by {BOOKKEEPER} -->\n<!-- zaf:replan #1414 -->\nGo on.\nRe-plan scope: Add a task."
    );
    fake.on("api user", r#"{"login":"zaf-bot","id":5}"#).on(
        "issue list --label question *",
        &json!([
            question(12, 7, "Which gate?"),
            question(13, 7, "Open?"),
            question(14, 8, "Why?"),
            // A task that waits on a question is no question.
            json!({
                "number": 15,
                "title": "a task",
                "body": "",
                "labels": [{ "name": "question" }, { "name": "task" }],
            }),
        ])
        .to_string(),
    );
    comments_of(
        &fake,
        12,
        &[
            comment("zaf-bot", "heartbeat", "2026-11-12T09:00:00Z"),
            comment("zaf-bot", &marked, "2026-11-12T10:00:00Z"),
            // A second ruling comment is not read.
            comment(
                "zaf-bot",
                "<!-- zaf:ruling -->\nNo.",
                "2026-11-12T11:00:00Z",
            ),
        ],
    );
    comments_of(
        &fake,
        13,
        &[comment("zuri", "Thinking.", "2026-11-12T10:00:00Z")],
    );
    comments_of(
        &fake,
        14,
        &[comment("mallory", &marked, "2026-11-12T10:02:00Z")],
    );

    let ruled = fake.board().rulings(None).expect("the rulings");

    assert_eq!(
        ruled_by(&ruled),
        [
            (
                12,
                RulingBy::Bookkeeper(InstanceName::from(BOOKKEEPER)),
                Some(TicketId::from(1414))
            ),
            // Another login's marks read as a plain ruling by the Engineer.
            (14, RulingBy::Engineer, None),
        ]
    );
    assert_eq!(
        ruled[0],
        RuledQuestion {
            question: TicketId::from(12),
            raised_on: Some(TicketId::from(7)),
            asked: QuestionText::from("Which gate?"),
            ruling: RulingRecord {
                text: "Go on.\nRe-plan scope: Add a task.".into(),
                by: RulingBy::Bookkeeper(InstanceName::from(BOOKKEEPER)),
                replan: Some(Replan {
                    epic: TicketId::from(1414),
                    scope: ScopeLine::from("Add a task."),
                }),
            },
            at: humantime::parse_rfc3339("2026-11-12T10:00:00Z").ok(),
        },
        "its time is the ruling comment's `updated_at`"
    );
    assert_eq!(
        ruled[1].ruling.text.as_str(),
        "Go on.\nRe-plan scope: Add a task."
    );
}

#[test]
fn github_rulings_since_keep_only_the_newer() {
    let fake = FakeGh::new();
    fake.on("api user", r#"{"login":"zaf-bot","id":5}"#).on(
        "issue list --label question *",
        &json!([question(12, 7, "Which gate?"), question(13, 7, "Why?")]).to_string(),
    );
    comments_of(
        &fake,
        12,
        &[comment(
            "zaf-bot",
            "<!-- zaf:ruling -->\nOlder.",
            "2026-11-12T10:00:00Z",
        )],
    );
    comments_of(
        &fake,
        13,
        &[comment(
            "zaf-bot",
            "<!-- zaf:ruling -->\nNewer.",
            "2026-11-12T10:00:01Z",
        )],
    );
    let since = humantime::parse_rfc3339("2026-11-12T10:00:00Z").expect("a time");

    let ruled = fake.board().rulings(Some(since)).expect("the rulings");

    let listed: Vec<u64> = ruled.iter().map(|ruled| ruled.question.get()).collect();
    assert_eq!(listed, [13], "the one changed at `since` is not newer");
}
