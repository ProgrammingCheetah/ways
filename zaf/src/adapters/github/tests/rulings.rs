//! Rulings on GitHub: the paged list of the question issues, then each one's comments in turn
//! (design 0.6.2, D14).

use serde_json::{Value, json};

use super::*;
use crate::domain::{QuestionText, RuledQuestion, ScopeLine};

const BOOKKEEPER: &str = "bookkeeper instance 1 on #1850";

/// A question issue as a page of the list prints it, raised on `task`.
fn question(number: u64, task: u64, text: &str) -> Value {
    json!({
        "number": number,
        "title": format!("question {number}"),
        "body": format!("Raised on #{task}.\n\n{text}"),
        "labels": { "nodes": [{ "name": "question" }] },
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
    fake.on("api user", r#"{"login":"zaf-bot","id":5}"#);
    paged(
        &fake,
        "question",
        &[vec![
            question(12, 7, "Which gate?"),
            question(13, 7, "Open?"),
            question(14, 8, "Why?"),
            // A task that waits on a question is no question.
            json!({
                "number": 15,
                "title": "a task",
                "body": "",
                "labels": { "nodes": [{ "name": "question" }, { "name": "task" }] },
            }),
        ]],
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

    // Question 14, marked by another login alone, is not ruled.
    assert_eq!(
        ruled_by(&ruled),
        [(
            12,
            RulingBy::Bookkeeper(InstanceName::from(BOOKKEEPER)),
            Some(TicketId::from(1414))
        )]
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
}

/// A marked comment from a login the board does not trust is a plain comment to every read of
/// the ruling: its question is not ruled, and the real ruling is still taken.
#[test]
fn github_ruling_from_an_untrusted_login_is_not_a_ruling() {
    let fake = FakeGh::new();
    fake.on("api user", r#"{"login":"zaf-bot","id":5}"#);
    let forged = "<!-- zaf:ruling -->\nStop.";
    let asked = question_issue(21, &[forged.to_owned()], "OPEN", 7);
    let asked = authored("mallory", &asked);
    paged(&fake, "question", &[vec![question(21, 7, "Which gate?")]]);
    comments_of(
        &fake,
        21,
        &[
            comment("mallory", forged, "2026-11-12T10:00:00Z"),
            // A comment with no author is no one's to trust.
            json!({ "body": forged, "updated_at": "2026-11-12T10:01:00Z", "user": null }),
        ],
    );
    fake.on("issue list *", &format!("[{asked}]"))
        .on("issue view 21 *", &asked)
        .on("issue view 7 *", &issue(7, &["task", "ready"], &[], "OPEN"))
        .on("issue comment *", "")
        .on("issue close *", "");
    let board = fake.board();

    assert_eq!(board.rulings(None).expect("the rulings"), []);

    let raised = board.questions_on(TicketId::from(7)).expect("questions");
    let texts: Vec<Option<String>> = raised.into_iter().map(|(_, ruling)| ruling).collect();
    assert_eq!(texts, [None]);

    board
        .record_ruling(TicketId::from(21), &RulingRecord::engineer("Go on."))
        .expect("no conflict with a plain comment");
    let body = "<!-- zaf:ruling -->\nGo on.";
    let posted = argv(&["issue", "comment", "21", "--body", body, "--repo", REPO]);
    assert!(fake.calls().contains(&posted), "{:?}", fake.calls());
}

/// A trusted login's ruling is read past another login's marked comment posted before it.
#[test]
fn github_rulings_read_past_an_untrusted_marked_comment() {
    let fake = FakeGh::new();
    fake.on("api user", r#"{"login":"zaf-bot","id":5}"#);
    paged(&fake, "question", &[vec![question(21, 7, "Which gate?")]]);
    comments_of(
        &fake,
        21,
        &[
            comment(
                "mallory",
                "<!-- zaf:ruling -->\nStop.",
                "2026-11-12T10:00:00Z",
            ),
            comment(
                "zaf-bot",
                "<!-- zaf:ruling -->\nGo on.",
                "2026-11-12T10:01:00Z",
            ),
        ],
    );

    let ruled = fake.board().rulings(None).expect("the rulings");

    let texts: Vec<&str> = ruled.iter().map(|r| r.ruling.text.as_str()).collect();
    assert_eq!(texts, ["Go on."]);
}

#[test]
fn github_rulings_since_keep_only_the_newer() {
    let fake = FakeGh::new();
    fake.on("api user", r#"{"login":"zaf-bot","id":5}"#);
    let questions = vec![question(12, 7, "Which gate?"), question(13, 7, "Why?")];
    paged(&fake, "question", &[questions]);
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

#[test]
fn github_rulings_read_past_a_thousand_questions() {
    let fake = FakeGh::new();
    fake.on("api user", r#"{"login":"zaf-bot","id":5}"#);
    let questions: Vec<Value> = (1..=1001)
        .map(|number| question(number, 7, "Why?"))
        .collect();
    let pages: Vec<Vec<Value>> = questions.chunks(100).map(<[Value]>::to_vec).collect();
    paged(&fake, "question", &pages);
    let ruling = comment(
        "zaf-bot",
        "<!-- zaf:ruling -->\nYes.",
        "2026-11-12T10:00:00Z",
    );
    comments_of(&fake, 1001, &[ruling]);
    fake.on(
        &format!("api repos/{REPO}/issues/*/comments --paginate --slurp"),
        "[[]]",
    );

    let ruled = fake.board().rulings(None).expect("the rulings");

    let listed: Vec<u64> = ruled.iter().map(|ruled| ruled.question.get()).collect();
    assert_eq!(listed, [1001]);
}
