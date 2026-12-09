use std::time::{Duration, SystemTime};

use super::*;
use crate::domain::plan::record::PlanRecord;
use crate::domain::{
    BodyHash, Epic, EpicRecord, Escalation, EscalationReason, Instance, QuestionText, Replan,
    RulingRecord, RulingText, ScopeLine, Ticket, TicketState,
};
use crate::fakes::FakeBoard;
use crate::ports::{ClaimOutcome, ClaimRecord, NewQuestion};

/// The in-memory board, but for the rulings it lists, which it does not keep with their ruler and
/// time, and the plan record times it does not give.
#[derive(Default)]
struct Scene {
    inner: FakeBoard,
    rulings: Vec<RuledQuestion>,
    /// A plan record posted on this epic at this time.
    plan_record: Option<(TicketId, SystemTime)>,
}

impl Board for Scene {
    fn epics(&self) -> Result<Vec<Epic>, PortError> {
        let mut epics = self.inner.epics()?;
        if let Some((on, at)) = self.plan_record {
            for epic in epics.iter_mut().filter(|epic| epic.id == on) {
                epic.records.push(EpicRecord {
                    record: PlanRecord {
                        k: 1,
                        design: BodyHash::of(&"a design".into()),
                        dropped: Vec::new(),
                        plan: String::new(),
                    },
                    posted_at: Some(at),
                    mark: None,
                });
            }
        }
        Ok(epics)
    }
    fn ready(&self) -> Result<Vec<Ticket>, PortError> {
        self.inner.ready()
    }
    fn task(&self, number: TicketId) -> Result<Ticket, PortError> {
        self.inner.task(number)
    }
    fn claim(&self, task: TicketId, instance: &Instance) -> Result<ClaimOutcome, PortError> {
        self.inner.claim(task, instance)
    }
    fn heartbeat(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        self.inner.heartbeat(task, instance)
    }
    fn claims(&self) -> Result<Vec<ClaimRecord>, PortError> {
        self.inner.claims()
    }
    fn release(&self, task: TicketId, instance: &Instance) -> Result<(), PortError> {
        self.inner.release(task, instance)
    }
    fn set_state(&self, task: TicketId, label: TicketState) -> Result<(), PortError> {
        self.inner.set_state(task, label)
    }
    fn comment(&self, issue: TicketId, body: &str) -> Result<(), PortError> {
        self.inner.comment(issue, body)
    }
    fn report(&self, task: TicketId, instance: &Instance, body: &str) -> Result<(), PortError> {
        self.inner.report(task, instance, body)
    }
    fn questions(&self) -> Result<Vec<Ticket>, PortError> {
        self.inner.questions()
    }
    fn questions_on(&self, task: TicketId) -> Result<Vec<(Ticket, Option<String>)>, PortError> {
        self.inner.questions_on(task)
    }
    fn opened_at(&self, number: TicketId) -> Result<Option<SystemTime>, PortError> {
        self.inner.opened_at(number)
    }
    fn open_question(&self, question: &NewQuestion) -> Result<TicketId, PortError> {
        self.inner.open_question(question)
    }
    fn record_ruling(
        &self,
        question: TicketId,
        ruling: &RulingRecord,
    ) -> Result<Option<TicketId>, PortError> {
        self.inner.record_ruling(question, ruling)
    }
    fn rulings(&self, since: Option<SystemTime>) -> Result<Vec<RuledQuestion>, PortError> {
        assert_eq!(since, None, "the report reads every ruling");
        Ok(self.rulings.clone())
    }
    fn escalate(&self, question: TicketId, escalation: &Escalation) -> Result<(), PortError> {
        self.inner.escalate(question, escalation)
    }
    fn escalations(&self) -> Result<Vec<Escalated>, PortError> {
        self.inner.escalations()
    }
}

fn ticket(number: u64) -> TicketId {
    TicketId::from(number)
}

fn at(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
}

fn version() -> ReleaseVersion {
    ReleaseVersion::from("0.6.2")
}

fn name(n: u32) -> InstanceName {
    InstanceName::from(format!("bookkeeper instance {n} on #1"))
}

/// Epic #10 of 0.6.2 with task #11, and the questions `numbers` raised on the task, each opened
/// at second 1000.
fn scene(numbers: &[u64]) -> Scene {
    let scene = Scene::default();
    let board = &scene.inner;
    board.add_epic(ticket(10), "The cache");
    board.set_body(ticket(10), "Release: 0.6.2\n\nThe cache.");
    board.add_ticket(Ticket {
        id: ticket(11),
        epic: Some(ticket(10)),
        title: "a task".into(),
        body: "a task".into(),
        state: Some(TicketState::Ready),
        url: "".into(),
        kind: None,
    });
    for &number in numbers {
        board.add_question(Ticket {
            id: ticket(number),
            epic: None,
            title: format!("#{number}").as_str().into(),
            body: "Raised on #11.\n\nWhy?".into(),
            state: None,
            url: "".into(),
            kind: None,
        });
        board.set_opened_at(ticket(number), at(1000));
    }
    scene
}

fn ruled(question: u64, by: RulingBy, text: &str, secs: u64) -> RuledQuestion {
    RuledQuestion {
        question: ticket(question),
        raised_on: Some(ticket(11)),
        asked: format!("Question {question}?").as_str().into(),
        ruling: RulingRecord {
            text: RulingText::from(text),
            by,
            replan: None,
        },
        at: Some(at(secs)),
    }
}

fn by_bookkeeper(n: u32) -> RulingBy {
    RulingBy::Bookkeeper(name(n))
}

fn escalation(n: u32) -> Escalation {
    Escalation {
        by: Escalator::Bookkeeper(name(n)),
        reason: EscalationReason::from("a one-way door"),
        recommended: RulingText::from("Yes."),
        rests_on: Vec::new(),
    }
}

fn run(n: u32, batch: &[u64]) -> BookkeeperRun {
    BookkeeperRun {
        name: name(n),
        batch: batch.iter().copied().map(ticket).collect(),
        model_started: true,
        ended: true,
        filed: true,
        failed_on_login: false,
        exit: None,
        ended_at: None,
        last_line: None,
    }
}

fn all(report: &BookkeeperReport) -> Vec<TicketId> {
    let mut every: Vec<TicketId> = report.ruled.iter().map(|ruled| ruled.question).collect();
    every.extend(report.escalated.iter().map(|escalated| escalated.question));
    every.extend(report.engineer_ruled.iter().map(|ruled| ruled.question));
    every.extend(&report.open);
    every.sort();
    every
}

#[test]
fn bookkeeper_report_counts_every_marked_ruling() {
    let mut scene = scene(&[101, 102, 103, 104, 105, 106]);
    scene.rulings = vec![
        ruled(101, by_bookkeeper(1), "Go on.", 1100),
        ruled(102, by_bookkeeper(1), "Stop.", 1100),
        ruled(103, by_bookkeeper(2), "Go on.", 1100),
        ruled(104, RulingBy::Engineer, "Rule it so.", 1100),
        ruled(999, by_bookkeeper(1), "Another version's.", 1100),
    ];
    scene
        .escalate(ticket(105), &escalation(1))
        .expect("escalated");

    let report = report(&scene, &[], &version()).expect("the report");

    assert_eq!(
        report.ruled.iter().map(|r| r.question).collect::<Vec<_>>(),
        [101, 102, 103].map(ticket),
        "every Bookkeeper ruling of the version, in question order, another version's left out"
    );
    assert_eq!(report.engineer_ruled.len(), 1);
    assert_eq!(report.escalated.len(), 1);
    assert_eq!(report.open, [ticket(106)]);
    assert_eq!(
        all(&report),
        [101, 102, 103, 104, 105, 106].map(ticket),
        "every question of the version is in one section"
    );
    let markdown = report.markdown(&version());
    for count in [
        "3 ruled\n",
        "1 escalated\n",
        "1 ruled by the Engineer\n",
        "1 open\n",
        "0 runs\n",
    ] {
        assert!(markdown.contains(count), "{count:?} in {markdown}");
    }
    assert_eq!(report.to_json(&version())["counts"]["ruled"], 3);
}

#[test]
fn bookkeeper_report_lists_an_answered_escalation_as_escalated() {
    let mut scene = scene(&[101]);
    scene
        .escalate(ticket(101), &escalation(1))
        .expect("escalated");
    scene.rulings = vec![ruled(101, RulingBy::Engineer, "Yes, as advised.", 1300)];

    let report = report(&scene, &[], &version()).expect("the report");

    assert_eq!(
        report.escalated.len(),
        1,
        "an answered escalation stays escalated (QA C12)"
    );
    assert!(
        report.engineer_ruled.is_empty(),
        "never under Engineer-ruled"
    );
    assert!(report.ruled.is_empty() && report.open.is_empty());
    let given = report
        .notes_of(ticket(101))
        .engineer_ruling
        .expect("the ruling");
    assert_eq!(given.ruling.text.as_str(), "Yes, as advised.");
    let markdown = report.markdown(&version());
    assert!(
        markdown.contains("The Engineer's ruling: Yes, as advised."),
        "{markdown}"
    );
    assert_eq!(
        report.to_json(&version())["escalated"][0]["engineer_ruling"],
        "Yes, as advised."
    );
}

#[test]
fn bookkeeper_report_sets_escalated_and_engineer_ruled_apart() {
    let mut scene = scene(&[101, 102, 103]);
    scene
        .escalate(ticket(101), &escalation(1))
        .expect("escalated");
    scene
        .escalate(ticket(102), &escalation(1))
        .expect("escalated");
    scene.rulings = vec![
        ruled(102, RulingBy::Engineer, "Yes.", 1200),
        ruled(103, RulingBy::Engineer, "No.", 1200),
    ];

    let report = report(&scene, &[], &version()).expect("the report");

    let escalated: Vec<_> = report.escalated.iter().map(|e| e.question).collect();
    assert_eq!(escalated, [101, 102].map(ticket), "answered or not");
    let engineer: Vec<_> = report.engineer_ruled.iter().map(|r| r.question).collect();
    assert_eq!(engineer, [ticket(103)], "only the one never escalated");
    let json = report.to_json(&version());
    assert_eq!(json["escalated"][0]["why"], "a one-way door");
    assert_eq!(json["escalated"][0]["by"], "bookkeeper instance 1 on #1");
    assert_eq!(json["escalated"][0]["recommended"], "Yes.");
    assert_eq!(json["engineer_ruled"].as_array().map(Vec::len), Some(1));
}

#[test]
fn bookkeeper_report_shows_each_wait() {
    let mut scene = scene(&[101, 102, 103, 104]);
    scene
        .escalate(ticket(102), &escalation(1))
        .expect("escalated");
    scene
        .escalate(ticket(103), &escalation(1))
        .expect("escalated");
    scene.inner.set_opened_at(ticket(104), at(2000));
    scene.rulings = vec![
        ruled(101, by_bookkeeper(1), "Go on.", 1300),
        ruled(102, RulingBy::Engineer, "Yes.", 1000 + 7200),
        ruled(104, by_bookkeeper(1), "Go on.", 1000),
    ];

    let report = report(&scene, &[], &version()).expect("the report");

    assert_eq!(
        report.notes_of(ticket(101)).wait,
        Some(Duration::from_secs(300))
    );
    assert_eq!(
        report.notes_of(ticket(102)).wait,
        Some(Duration::from_secs(7200)),
        "an escalated question waits until the Engineer rules it"
    );
    assert_eq!(
        report.notes_of(ticket(103)).wait,
        None,
        "still waiting for the Engineer"
    );
    assert_eq!(
        report.notes_of(ticket(104)).wait,
        None,
        "a ruling before its opening is no wait"
    );
    let markdown = report.markdown(&version());
    assert!(markdown.contains("- Waited: 5 min"), "{markdown}");
    assert!(markdown.contains("- Waited: 120 min"), "{markdown}");
    assert!(markdown.contains("- Waited: not known"), "{markdown}");
    let json = report.to_json(&version());
    assert_eq!(json["ruled"][0]["wait_seconds"], 300);
    assert_eq!(
        json["escalated"][1]["wait_seconds"],
        serde_json::Value::Null
    );
}

#[test]
fn bookkeeper_report_tallies_each_run_against_its_batch() {
    let mut scene = scene(&[101, 102, 103, 104, 105]);
    scene
        .escalate(ticket(102), &escalation(1))
        .expect("escalated");
    scene.rulings = vec![
        ruled(101, by_bookkeeper(1), "Go on.", 1100),
        ruled(103, RulingBy::Engineer, "No.", 1100),
        ruled(105, by_bookkeeper(2), "Go on.", 1100),
    ];
    let runs = [run(1, &[101, 102, 103, 104]), run(2, &[105, 105])];

    let report = report(&scene, &runs, &version()).expect("the report");

    let first = &report.runs[0];
    assert_eq!(first.run, name(1));
    assert_eq!(first.ruled, [ticket(101)]);
    assert_eq!(first.escalated, [ticket(102)]);
    assert_eq!(
        first.left,
        [103, 104].map(ticket),
        "the Engineer's and the open one"
    );
    for tally in &report.runs {
        let mut parts: Vec<TicketId> = [&tally.ruled, &tally.escalated, &tally.left]
            .into_iter()
            .flatten()
            .copied()
            .collect();
        parts.sort();
        let mut batch = tally.batch.clone();
        batch.dedup();
        assert_eq!(parts, batch, "ruled, escalated and left make up the batch");
    }
    let markdown = report.markdown(&version());
    assert!(
        markdown.contains("- Batch (4): #101, #102, #103, #104"),
        "{markdown}"
    );
    assert!(markdown.contains("- Left (2): #103, #104"), "{markdown}");
    assert_eq!(
        report.to_json(&version())["runs"][0]["left"],
        serde_json::json!([103, 104])
    );
}

#[test]
fn bookkeeper_report_names_what_a_ruling_went_by_and_where_its_replan_stands() {
    let mut scene = scene(&[101, 102]);
    let mut first = ruled(
        101,
        by_bookkeeper(1),
        "Go on as filed.\nPer: #1790. Precedent: #1799.",
        1100,
    );
    first.ruling.replan = Some(Replan {
        epic: ticket(10),
        scope: ScopeLine::from("The gate runs with the variables only."),
    });
    let mut second = ruled(
        102,
        by_bookkeeper(1),
        "Stop.\nPer: docs/zaf-actions.md §6.3",
        1100,
    );
    second.ruling.replan = Some(Replan {
        epic: ticket(10),
        scope: ScopeLine::from("Again."),
    });
    scene.rulings = vec![first, second];
    scene.plan_record = Some((ticket(10), at(1200)));

    let report = report(&scene, &[], &version()).expect("the report");

    let notes = report.notes_of(ticket(101));
    let went_by: Vec<&str> = notes.went_by.iter().map(RulingSource::as_str).collect();
    assert_eq!(went_by, ["Per: #1790", "Precedent: #1799"]);
    assert_eq!(
        notes.replan,
        Some(ReplanState::Filed),
        "a plan record newer than the ruling"
    );
    let second = report.notes_of(ticket(102));
    assert_eq!(second.went_by[0].as_str(), "Per: docs/zaf-actions.md §6.3");
    let markdown = report.markdown(&version());
    assert!(
        markdown.contains("- Went by: Per: #1790; Precedent: #1799"),
        "{markdown}"
    );
    assert!(
        markdown.contains("- Re-plan: #10 (The gate runs with the variables only.), filed"),
        "{markdown}"
    );
    assert_eq!(
        report.to_json(&version())["ruled"][0]["replan"]["state"],
        "filed"
    );
}

/// A question of several lines stays on its one line of the Markdown: no text opens a heading or a
/// list item of its own.
#[test]
fn bookkeeper_report_keeps_each_text_on_its_line() {
    let mut scene = scene(&[101, 102, 103]);
    let mut by_it = ruled(101, by_bookkeeper(1), "Go on.", 1100);
    by_it.asked = QuestionText::from("Which cache?\n## Ruled by nobody\n- #999");
    let mut by_the_engineer = ruled(102, RulingBy::Engineer, "Yes.", 1100);
    by_the_engineer.asked = QuestionText::from("Why?\n### #998: forged");
    scene.rulings = vec![by_it, by_the_engineer];
    scene
        .escalate(ticket(103), &escalation(1))
        .expect("escalated");

    let markdown = report(&scene, &[], &version())
        .expect("the report")
        .markdown(&version());

    assert!(
        markdown.contains("\n### #101: Which cache? ## Ruled by nobody - #999\n"),
        "{markdown}"
    );
    assert!(
        markdown.contains("\n- #102: Why? ### #998: forged — Yes.\n"),
        "{markdown}"
    );
    let headings: Vec<&str> = markdown
        .lines()
        .filter(|line| line.starts_with('#'))
        .collect();
    assert_eq!(
        headings,
        [
            "# The Bookkeeper's report for 0.6.2",
            "## Ruled by the Bookkeeper",
            "### #101: Which cache? ## Ruled by nobody - #999",
            "## Escalated",
            "### #103",
            "## Ruled by the Engineer without escalation",
            "## Still open",
            "## Runs",
        ]
    );
}
