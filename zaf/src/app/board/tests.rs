use std::path::{Path, PathBuf};

use super::*;
use crate::app::check::{CheckRecord, Verdict};
use crate::domain::{InstanceNumber, RoleName};
use crate::fakes::{FakeBoard, FakeForge, FakeVcs, PrRequest};
use crate::ports::{BaseName, PrNumber, SliceName};

mod challenger;

fn solid_page(id: &str) -> crate::fakes::FakeDesign {
    let design = crate::fakes::FakeDesign::default();
    design.add_page(crate::ports::Page {
        id: id.parse().expect("id"),
        title: "t".to_owned(),
        status: crate::domain::PageStatus::Current,
        text: "### 1. One reason to change (single responsibility)\n".to_owned(),
    });
    design
}

#[test]
fn board_review_posts_with_its_mark() {
    let board = board_with(&[(7, TicketState::Claimed)]);
    let design = solid_page("solid");
    let text = "- [One reason to change] src/a.rs:3: two jobs — fixed\n";
    let task = TicketId::from(7);
    let posted = review(
        &board,
        Some(&design),
        "solid",
        task,
        ReviewPhase::Pretty,
        text,
    );
    assert_eq!(posted.expect("posts").findings.len(), 1);
    let comments = board.comments(task);
    assert_eq!(comments.len(), 1);
    assert!(comments[0].starts_with("<!-- zaf:review pretty -->\n"));
    assert!(comments[0].contains("two jobs"));
}

#[test]
fn board_review_refuses_before_it_posts() {
    let board = board_with(&[(7, TicketState::Claimed)]);
    let design = solid_page("solid");
    let task = TicketId::from(7);
    let bad = "- [Invented] a.rs:1: x — fixed";
    let refused = review(
        &board,
        Some(&design),
        "solid",
        task,
        ReviewPhase::Pretty,
        bad,
    );
    assert!(matches!(refused, Err(BoardError::BadReview(_))));
    assert!(board.comments(task).is_empty());
    let none = review(
        &board,
        None,
        "solid",
        task,
        ReviewPhase::Pretty,
        "No finding.",
    );
    assert!(matches!(none, Err(BoardError::NoPrinciples { .. })));
}

#[test]
fn board_review_reads_a_fast_finding() {
    let board = board_with(&[(7, TicketState::Claimed)]);
    let task = TicketId::from(7);
    let text = "- [fast] a.rs:1: 10ms to 4ms — fixed";
    review(&board, None, "solid", task, ReviewPhase::Fast, text).expect("fast needs no page");
    assert!(board.comments(task)[0].starts_with("<!-- zaf:review fast -->\n"));
}

fn ticket(number: u64, label: TicketState) -> Ticket {
    Ticket {
        id: TicketId::from(number),
        epic: Some(TicketId::from(1)),
        title: format!("Task {number}").into(),
        body: "".into(),
        state: Some(label),
        url: "".into(),
        kind: None,
    }
}

fn instance(number: u32) -> Instance {
    Instance {
        role: RoleName::from("team"),
        epic: TicketId::from(1),
        number: InstanceNumber::from(number),
    }
}

fn board_with(tickets: &[(u64, TicketState)]) -> FakeBoard {
    let board = FakeBoard::default();
    for (number, label) in tickets {
        board.add_ticket(ticket(*number, *label));
    }
    board
}

fn claim_command(task: u64, by: u32, batch: u32) -> ClaimCommand {
    ClaimCommand {
        task: TicketId::from(task),
        instance: instance(by),
        batch,
    }
}

#[test]
fn ready_lists_only_ready_tasks_in_issue_order() {
    let board = board_with(&[
        (4, TicketState::Ready),
        (2, TicketState::Ready),
        (3, TicketState::Claimed),
        (5, TicketState::Done),
    ]);
    let numbers: Vec<TicketId> = ready(&board)
        .expect("ready")
        .into_iter()
        .map(|ticket| ticket.id)
        .collect();
    assert_eq!(numbers, [TicketId::from(2), TicketId::from(4)]);
}

/// A task body that follows the template, its security trigger, model and size lines given.
fn body(trigger: &str, model: &str, size: &str) -> String {
    format!(
        "Goal: do it\nOwned paths: src/\nInterfaces: none\nDesign pages: none\n\
         Acceptance:\n  - it works\nTests: it_works\nSecurity trigger: {trigger}\n\
         Model: {model}\nSize: {size}\nBlocked by: —\n"
    )
}

fn board_with_body(body: String) -> FakeBoard {
    let board = FakeBoard::default();
    board.add_ticket(Ticket {
        body: body.into(),
        ..ticket(7, TicketState::Ready)
    });
    board
}

#[test]
fn lint_names_a_bad_security_trigger() {
    let board = board_with_body(body("no, it removes x", "sonnet", "S"));
    let problems = lint(&board, None, TicketId::from(7)).expect("lints");
    let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        lines,
        ["Security trigger: no, it removes x (accepts: no | yes <which>)"]
    );
    assert_eq!(problems[0].name(), "Security trigger");
    assert_eq!(problems[0].value(), Some("no, it removes x"));
    assert_eq!(problems[0].accepts().as_deref(), Some("no | yes <which>"));
}

#[test]
fn lint_names_every_bad_field() {
    let board = board_with_body(body("maybe", "sonnet", "XXL"));
    let problems = lint(&board, None, TicketId::from(7)).expect("lints");
    let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        lines,
        [
            "Security trigger: maybe (accepts: no | yes <which>)",
            "Size: XXL (accepts: XS | S | M | L | XL | E)",
        ]
    );
}

#[test]
fn lint_passes_a_good_body() {
    let board = board_with_body(body("yes the token path", "opus", "M"));
    assert!(
        lint(&board, None, TicketId::from(7))
            .expect("lints")
            .is_empty()
    );
}

/// A planned body of one behaviour, its `Needs` line and `Size` line given (`None` leaves one out).
fn planned(needs: &str, size: Option<&str>) -> String {
    let size = size
        .map(|size| format!("Size: {size}\n"))
        .unwrap_or_default();
    format!(
        "Node: A\n\nGoal: do it\nOwned paths: src/\nInterfaces: none\nDesign pages: none\n\
         Acceptance:\n  - it works\nTests: it_works\nSecurity trigger: no\nModel: sonnet\n\
         {size}Needs: {needs}\n"
    )
}

fn lint_lines(text: String) -> Vec<String> {
    let board = board_with_body(text);
    let problems = lint(&board, None, TicketId::from(7)).expect("lints");
    problems.iter().map(ToString::to_string).collect()
}

#[test]
fn lint_planned_names_a_bad_name() {
    let lines = lint_lines(planned("good, bad name", Some("S")));
    assert_eq!(
        lines,
        ["line 13: Needs: bad name (accepts: a name with no spaces and no comma)"]
    );
}

#[test]
fn lint_planned_names_a_missing_size() {
    assert_eq!(lint_lines(planned("good", None)), ["Size: missing"]);
}

#[test]
fn lint_planned_names_a_bad_node_id_and_a_missing_size_each() {
    let text = planned("good", None).replace("Node: A", "Node: #A");
    assert_eq!(
        lint_lines(text),
        [
            "line 1: Node: #A (accepts: an id of letters, digits and - _ . + @ : (no #, no spaces))",
            "Size: missing",
        ]
    );
}

#[test]
fn lint_planned_names_the_section_of_a_ticket_of_several() {
    let section = |key: &str, size: &str| {
        format!(
            "Behaviour: {key}\nGoal: do it\nOwned paths: src/\nInterfaces: none\nDesign pages: none\n\
             Acceptance:\n  - it works\nTests: it_works\nSecurity trigger: no\nModel: sonnet\n{size}"
        )
    };
    let text = format!(
        "Node: A+B\n\n{}\n{}",
        section("a", "Size: S\n"),
        section("b", "")
    );
    assert_eq!(lint_lines(text), ["Size: missing [Behaviour: b]"]);
}

#[test]
fn lint_planned_good_body_is_silent() {
    assert!(lint_lines(planned("good, other", Some("S"))).is_empty());
}

#[test]
fn lint_older_body_unchanged() {
    let lines = lint_lines(body("maybe", "sonnet", "XXL"));
    assert_eq!(
        lines,
        [
            "Security trigger: maybe (accepts: no | yes <which>)",
            "Size: XXL (accepts: XS | S | M | L | XL | E)",
        ]
    );
    assert!(lint_lines(body("no", "sonnet", "S")).is_empty());
}

#[test]
fn lint_of_an_issue_the_board_does_not_hold_is_an_error() {
    let board = board_with_body(body("no", "sonnet", "S"));
    assert!(lint(&board, None, TicketId::from(99)).is_err());
}

#[test]
fn board_lint_refuses_an_unknown_design_page() {
    use crate::fakes::FakeDesign;
    use crate::ports::Page;
    let design = FakeDesign::default();
    design.add_page(Page {
        id: "solid".parse().expect("id"),
        title: "SOLID".to_owned(),
        status: crate::domain::PageStatus::Current,
        text: "x".to_owned(),
    });
    let text = body("no", "sonnet", "S").replace(
        "Design pages: none",
        "Design pages: solid; nosuchpage (see E5), none",
    );
    let board = board_with_body(text);
    let problems = lint(&board, Some(&design), TicketId::from(7)).expect("lints");
    let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        lines,
        ["Design pages: nosuchpage (accepts: a page id in the design index)"]
    );
}

#[test]
fn a_claim_takes_a_ready_task_and_a_repeat_is_quiet() {
    let board = board_with(&[(2, TicketState::Ready)]);
    let command = claim_command(2, 1, 1);
    assert_eq!(claim(&board, &command), Ok(ClaimOutcome::Claimed));
    assert_eq!(claim(&board, &command), Ok(ClaimOutcome::AlreadyHeld));
    let task = board.task(TicketId::from(2)).expect("task");
    assert_eq!(task.state, Some(TicketState::Claimed));
}

#[test]
fn claims_stop_at_the_batch_size() {
    let board = board_with(&[
        (2, TicketState::Ready),
        (3, TicketState::Ready),
        (4, TicketState::Ready),
    ]);
    claim(&board, &claim_command(2, 1, 2)).expect("first");
    claim(&board, &claim_command(3, 1, 2)).expect("second");
    let refused = claim(&board, &claim_command(4, 1, 2));
    let Err(BoardError::BatchFull { batch, held, .. }) = refused else {
        panic!("expected a full batch, got {refused:?}");
    };
    assert_eq!(batch, 2);
    assert_eq!(held, [TicketId::from(2), TicketId::from(3)]);
    let untouched = board.task(TicketId::from(4)).expect("task");
    assert_eq!(untouched.state, Some(TicketState::Ready));
    // A repeat of a held claim never counts against the batch.
    assert_eq!(
        claim(&board, &claim_command(3, 1, 2)),
        Ok(ClaimOutcome::AlreadyHeld)
    );
    // Another instance's claims are not this one's batch.
    assert_eq!(
        claim(&board, &claim_command(4, 2, 1)),
        Ok(ClaimOutcome::Claimed)
    );
}

#[test]
fn a_claim_refuses_a_task_held_by_another_or_not_ready() {
    let board = board_with(&[(2, TicketState::Ready), (3, TicketState::Blocked)]);
    claim(&board, &claim_command(2, 1, 4)).expect("claim");
    assert!(matches!(
        claim(&board, &claim_command(2, 2, 4)),
        Err(BoardError::Port(PortError::Conflict(_)))
    ));
    assert!(matches!(
        claim(&board, &claim_command(3, 2, 4)),
        Err(BoardError::Port(PortError::Rejected(_)))
    ));
    assert!(matches!(
        claim(&board, &claim_command(9, 2, 4)),
        Err(BoardError::Port(PortError::NotFound(_)))
    ));
}

#[test]
fn a_report_replaces_the_last_and_touches_a_held_claim() {
    let board = board_with(&[(1, TicketState::Claimed), (2, TicketState::Ready)]);
    claim(&board, &claim_command(2, 1, 4)).expect("claim");
    let before = board.claims().expect("claims")[0].heartbeat;
    let command = ReportCommand {
        task: TicketId::from(2),
        instance: instance(1),
        body: "working".to_owned(),
    };
    let outcome = report(&board, &command).expect("report");
    assert_eq!(outcome, ReportOutcome { heartbeat: true });
    assert!(board.claims().expect("claims")[0].heartbeat >= before);
    let again = ReportCommand {
        body: "tests green".to_owned(),
        ..command
    };
    report(&board, &again).expect("a second report");
    report(&board, &again).expect("the same report again");
    let reports = board.reports(TicketId::from(2));
    assert_eq!(reports, [(instance(1), "tests green".to_owned())]);
}

#[test]
fn a_report_on_an_unclaimed_issue_writes_the_report_only() {
    let board = board_with(&[(1, TicketState::Ready)]);
    let command = ReportCommand {
        task: TicketId::from(1),
        instance: instance(1),
        body: "epic done".to_owned(),
    };
    let outcome = report(&board, &command).expect("report");
    assert_eq!(outcome, ReportOutcome { heartbeat: false });
    assert_eq!(board.reports(TicketId::from(1)).len(), 1);
    let missing = ReportCommand {
        task: TicketId::from(9),
        ..command
    };
    assert!(matches!(
        report(&board, &missing),
        Err(BoardError::Port(PortError::NotFound(_)))
    ));
}

#[test]
fn a_question_opens_a_ticket_and_the_issue_waits() {
    let board = board_with(&[(2, TicketState::Claimed)]);
    let command = NewQuestion {
        on: TicketId::from(2),
        text: "Which columns?".to_owned(),
        door: true,
    };
    let number = question(&board, &command).expect("question");
    assert_eq!(board.question(number), Some((true, None)));
    let waiting = board.task(TicketId::from(2)).expect("task");
    assert_eq!(waiting.state, Some(TicketState::Question));
    let nowhere = NewQuestion {
        on: TicketId::from(9),
        ..command
    };
    assert!(matches!(
        question(&board, &nowhere),
        Err(BoardError::Port(PortError::NotFound(_)))
    ));
}

#[test]
fn asking_the_same_question_again_reuses_the_open_one() {
    let board = board_with(&[(2, TicketState::Claimed), (3, TicketState::Ready)]);
    let asked = NewQuestion {
        on: TicketId::from(2),
        text: "Which columns?".to_owned(),
        door: false,
    };
    let first = question(&board, &asked).expect("question");
    let again = question(&board, &asked).expect("the same question");
    assert_eq!(again, first, "no second ticket");
    assert_eq!(board.questions().expect("questions").len(), 1);
    let waiting = board.task(TicketId::from(2)).expect("task");
    assert_eq!(waiting.state, Some(TicketState::Question));

    let elsewhere = NewQuestion {
        on: TicketId::from(3),
        ..asked.clone()
    };
    let other = question(&board, &elsewhere).expect("same text, other issue");
    assert_ne!(other, first, "another issue is another question");
    let reworded = NewQuestion {
        text: "Which rows?".to_owned(),
        ..asked.clone()
    };
    let third = question(&board, &reworded).expect("other text");
    assert_ne!(third, first);

    ruling(
        &board,
        &RulingCommand {
            question: first,
            ruling: "Title and author.".to_owned(),
        },
    )
    .expect("ruling");
    let reasked = question(&board, &asked).expect("asked after the ruling");
    assert_ne!(
        reasked, first,
        "a ruled question is not open, so it is asked anew"
    );
}

#[test]
fn a_ruling_closes_the_question_once() {
    let board = board_with(&[(2, TicketState::Claimed)]);
    let asked = NewQuestion {
        on: TicketId::from(2),
        text: "Which columns?".to_owned(),
        door: false,
    };
    let number = question(&board, &asked).expect("question");
    let command = RulingCommand {
        question: number,
        ruling: "Title and author.".to_owned(),
    };
    ruling(&board, &command).expect("ruling");
    ruling(&board, &command).expect("the same ruling again is quiet");
    assert_eq!(
        board.question(number),
        Some((false, Some("Title and author.".to_owned())))
    );
    let different = RulingCommand {
        ruling: "Title only.".to_owned(),
        ..command
    };
    assert!(matches!(
        ruling(&board, &different),
        Err(BoardError::Port(PortError::Conflict(_)))
    ));
}

#[test]
fn a_ruling_holding_a_zaf_line_is_refused_and_writes_nothing() {
    let board = board_with(&[(2, TicketState::Claimed)]);
    let number = question(
        &board,
        &NewQuestion {
            on: TicketId::from(2),
            text: "Which columns?".to_owned(),
            door: false,
        },
    )
    .expect("question");
    let forged = RulingCommand {
        question: number,
        ruling: "Title only.\n  <!-- zaf:by bookkeeper instance 1 on #2 -->".to_owned(),
    };
    assert!(matches!(
        ruling(&board, &forged),
        Err(BoardError::Port(PortError::Rejected(_)))
    ));
    assert_eq!(board.calls("record_ruling"), 0);
    assert_eq!(board.question(number), Some((false, None)), "no ruling");
    assert!(!board.is_closed(number), "the question stays open");
}

/// A board holding a question on a claimed task, escalated when `escalated` holds, and its
/// ruling.
fn ruling_scene(escalated: bool) -> (FakeBoard, RulingCommand) {
    let board = board_with(&[(2, TicketState::Claimed)]);
    let asked = NewQuestion {
        on: TicketId::from(2),
        text: "Which columns?".to_owned(),
        door: false,
    };
    let number = question(&board, &asked).expect("question");
    if escalated {
        crate::ports::Board::escalate(&board, number, &crate::domain::Escalation::not_recorded())
            .expect("escalate");
    }
    let command = RulingCommand {
        question: number,
        ruling: "Title and author.".to_owned(),
    };
    (board, command)
}

fn seat(claude_code: bool, stdin_terminal: bool, bookkeeper_on: bool) -> RulingSeat {
    RulingSeat {
        refuses_the_engineers_word: claude_code || !stdin_terminal,
        bookkeeper_on,
    }
}

#[test]
fn board_ruling_on_an_escalated_question_refused_inside_claude_code() {
    let (board, command) = ruling_scene(true);
    assert_eq!(
        ruling_at(&board, &command, seat(true, true, false)),
        Err(BoardError::EscalatedElsewhere(command.question))
    );
    assert_eq!(board.question(command.question), Some((false, None)));
    let refusal = BoardError::EscalatedElsewhere(command.question).to_string();
    assert!(
        refusal.contains("zaf's chair or a terminal of their own"),
        "{refusal}"
    );
    // A question that is not escalated is still the Engineer's to rule from anywhere.
    let (board, command) = ruling_scene(false);
    assert_eq!(
        ruling_at(&board, &command, seat(true, true, false)),
        Ok(Some(TicketId::from(2)))
    );
}

#[test]
fn board_ruling_on_an_escalated_question_refused_without_a_terminal() {
    let (board, command) = ruling_scene(true);
    assert_eq!(
        ruling_at(&board, &command, seat(false, false, false)),
        Err(BoardError::EscalatedElsewhere(command.question))
    );
    assert_eq!(board.question(command.question), Some((false, None)));
    // An answered escalation is refused too: the seat, not the question's state, decides.
    ruling(&board, &command).expect("the chair rules it");
    assert_eq!(
        ruling_at(&board, &command, seat(false, false, false)),
        Err(BoardError::EscalatedElsewhere(command.question))
    );
    // The Engineer's own terminal rules it.
    let (board, command) = ruling_scene(true);
    assert_eq!(
        ruling_at(&board, &command, seat(false, true, false)),
        Ok(Some(TicketId::from(2)))
    );
}

#[test]
fn board_ruling_refused_inside_claude_code_while_the_bookkeeper_is_on() {
    let (board, command) = ruling_scene(false);
    assert_eq!(
        ruling_at(&board, &command, seat(true, true, true)),
        Err(BoardError::BookkeeperOn)
    );
    assert_eq!(board.question(command.question), Some((false, None)));
    assert_eq!(
        board.calls("escalations"),
        0,
        "the Bookkeeper's refusal reads nothing"
    );
    let refusal = BoardError::BookkeeperOn.to_string();
    assert!(
        refusal.contains("zaf's chair or a terminal of your own"),
        "{refusal}"
    );
    // With no terminal, the seat refuses the Engineer's word whatever `CLAUDECODE` says.
    assert_eq!(
        ruling_at(&board, &command, seat(false, false, true)),
        Err(BoardError::BookkeeperOn)
    );
    assert_eq!(board.question(command.question), Some((false, None)));
    // The Engineer's own terminal rules it.
    assert_eq!(
        ruling_at(&board, &command, seat(false, true, true)),
        Ok(Some(TicketId::from(2)))
    );
}

#[test]
fn a_ruling_returns_the_task_to_ready_so_it_can_be_claimed_again() {
    let board = board_with(&[(2, TicketState::Claimed)]);
    let asked = NewQuestion {
        on: TicketId::from(2),
        text: "Which columns?".to_owned(),
        door: false,
    };
    let number = question(&board, &asked).expect("question");
    assert!(matches!(
        claim(&board, &claim_command(2, 2, 1)),
        Err(BoardError::Port(PortError::Rejected(_)))
    ));
    let command = RulingCommand {
        question: number,
        ruling: "Title and author.".to_owned(),
    };
    assert_eq!(ruling(&board, &command), Ok(Some(TicketId::from(2))));
    assert_eq!(ruling(&board, &command), Ok(None));
    assert_eq!(
        claim(&board, &claim_command(2, 2, 1)),
        Ok(ClaimOutcome::Claimed)
    );
}

/// A project on disk and the fakes behind it, holding one claimed task.
struct Scene {
    _dir: tempfile::TempDir,
    root: PathBuf,
    workspace: PathBuf,
    board: FakeBoard,
    forge: FakeForge,
    vcs: FakeVcs,
}

const TASK: u64 = 319;
const SLICE: &str = "feature/0.2.0-103-319";
const BASE: &str = "feature/0.2.0";

fn put(file: &Path, text: &str) {
    std::fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
    std::fs::write(file, text).expect("write");
}

impl Scene {
    /// A claimed task with a slice, a pull request at the slice's head and a clean review of it.
    fn landable() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let base = std::fs::canonicalize(dir.path()).expect("real path");
        let (root, workspace) = (base.join("project"), base.join("workspace"));
        std::fs::create_dir_all(&workspace).expect("mkdir");
        let scene = Self {
            _dir: dir,
            root,
            workspace,
            board: board_with(&[(TASK, TicketState::Ready)]),
            forge: FakeForge::default(),
            vcs: FakeVcs::default(),
        };
        scene
            .board
            .claim(scene.task(), &instance(1))
            .expect("claim");
        let workspace = scene.workspace.display().to_string();
        put(&scene.root.join(".zaf/slices/319"), &workspace);
        let slice = SliceName::from(SLICE);
        scene.vcs.open(&slice, &BaseName::from(BASE));
        scene.vcs.place(&slice, &scene.workspace).expect("place");
        let head = scene.commit();
        let pr = scene.open_pr(&head);
        let record = CheckRecord {
            target: format!("pr:{}:#{TASK}", pr.get()),
            verdict: Verdict::Clean,
            lines: Vec::new(),
            head: Some(head),
            at: Some("2001-01-01T00:00:00Z".to_owned()),
        };
        let file = format!(".zaf/runs/check-pr-{}.json", pr.get());
        let json = serde_json::to_string(&record).expect("json");
        put(&scene.root.join(file), &json);
        scene
    }

    fn task(&self) -> TicketId {
        TicketId::from(TASK)
    }

    fn commit(&self) -> String {
        let slice = SliceName::from(SLICE);
        self.vcs.edit(&slice, "a.rs", 1, 0, "+a").expect("edit");
        self.vcs.commit(&slice, "Work").expect("commit").to_string()
    }

    fn open_pr(&self, head: &str) -> PrNumber {
        let request = PrRequest {
            slice: SliceName::from(SLICE),
            base: BaseName::from(BASE),
            title: "Task".to_owned(),
            body: String::new(),
        };
        let pr = self.forge.open_pr(&request).expect("open pr");
        self.forge.set_head(pr, Some(head)).expect("head");
        put(&self.root.join(".zaf/slices/319.pr"), &pr.get().to_string());
        pr
    }

    fn records(&self) -> SliceRecords {
        SliceRecords::new(&self.root)
    }

    fn phase(&self) -> Phase {
        let (board, forge, vcs) = (&self.board, &self.forge, &self.vcs);
        let facts = gather_phase_facts(board, forge, vcs, &self.records(), self.task());
        derive_phase(&facts.expect("facts"))
    }

    fn done(&self) -> Result<DoneOutcome, BoardError> {
        let (board, forge, vcs) = (&self.board, &self.forge, &self.vcs);
        done(board, forge, vcs, &self.records(), self.task())
    }

    fn label(&self) -> Option<TicketState> {
        self.board.task(self.task()).expect("task").state
    }

    fn comments(&self) -> Vec<String> {
        self.board.comments(self.task())
    }
}

#[test]
fn board_done_in_land_marks_the_task() {
    let scene = Scene::landable();
    assert_eq!(scene.phase(), Phase::Land);
    assert_eq!(scene.label(), Some(TicketState::Claimed));
    assert_eq!(scene.done(), Ok(DoneOutcome::Marked));
    assert_eq!(scene.label(), Some(TicketState::Done));
    assert_eq!(scene.phase(), Phase::Done);
}

#[test]
fn board_done_after_the_recorded_pr_merged() {
    let scene = Scene::landable();
    // The head moved after the check, so the task has left `land`; its pull request merged all
    // the same.
    scene.commit();
    let pr = scene
        .records()
        .pr(scene.task())
        .expect("reads")
        .expect("a pull request");
    scene.forge.merge(pr).expect("merge");
    assert_eq!(scene.phase(), Phase::Build);
    assert_eq!(scene.done(), Ok(DoneOutcome::Marked));
    assert_eq!(scene.label(), Some(TicketState::Done));
}

#[test]
fn board_done_twice_is_quiet() {
    let scene = Scene::landable();
    assert_eq!(scene.done(), Ok(DoneOutcome::Marked));
    let comments = scene.comments();
    assert_eq!(scene.done(), Ok(DoneOutcome::AlreadyDone));
    assert_eq!(scene.label(), Some(TicketState::Done));
    assert_eq!(scene.comments(), comments);
}

#[test]
fn board_done_outside_land_refuses() {
    // Work past the reviewed head is `build`, and no pull request has merged.
    let scene = Scene::landable();
    scene.commit();
    let refusal = scene.done().expect_err("a refusal");
    assert_eq!(
        refusal,
        BoardError::NotInLand {
            task: scene.task(),
            phase: Phase::Build,
        }
    );
    assert_eq!(refusal.to_string(), "#319 is in build, not land");
    assert_eq!(scene.label(), Some(TicketState::Claimed));

    // A task with no recorded pull request at all.
    let bare = Scene::landable();
    std::fs::remove_file(bare.root.join(".zaf/slices/319.pr")).expect("remove");
    let refusal = bare.done().expect_err("a refusal");
    assert!(matches!(refusal, BoardError::NotInLand { .. }), "{refusal}");
    assert_eq!(bare.label(), Some(TicketState::Claimed));

    // A task with no slice at all.
    let unclaimed = Scene::landable();
    std::fs::remove_file(unclaimed.root.join(".zaf/slices/319.pr")).expect("remove");
    std::fs::remove_file(unclaimed.root.join(".zaf/slices/319")).expect("remove");
    let refusal = unclaimed.done().expect_err("a refusal");
    assert_eq!(
        refusal.to_string(),
        "#319 is in claim, not land",
        "claimed, nothing built"
    );
    assert_eq!(unclaimed.label(), Some(TicketState::Claimed));
}

#[test]
fn board_done_open_pr_refuses() {
    let scene = Scene::landable();
    scene.commit();
    let pr = scene
        .records()
        .pr(scene.task())
        .expect("reads")
        .expect("a pull request");
    assert_eq!(scene.forge.merged(pr), Ok(false));
    assert!(matches!(
        scene.done(),
        Err(BoardError::NotInLand {
            phase: Phase::Build,
            ..
        })
    ));
    assert_eq!(scene.label(), Some(TicketState::Claimed));
}

#[test]
fn a_forge_that_cannot_answer_changes_nothing() {
    // The merged read fails, outside land: the label stays.
    let scene = Scene::landable();
    scene.commit();
    scene.forge.fail_merged_reads();
    assert!(matches!(scene.done(), Err(BoardError::Port(_))));
    assert_eq!(scene.label(), Some(TicketState::Claimed));

    // A pull request the forge does not know: the phase cannot be read.
    let unknown = Scene::landable();
    put(&unknown.root.join(".zaf/slices/319.pr"), "404");
    assert!(matches!(unknown.done(), Err(BoardError::Unreadable(_))));
    assert_eq!(unknown.label(), Some(TicketState::Claimed));
}

/// A task body in the template, as a planning instance files it.
const TASK_BODY: &str = "\
Goal: Members can export their reading list as a CSV file.
Owned paths: src/export/**
Interfaces: ExportSink (defined here)
Design pages: 1001
Architecture: export, ExportSink
Acceptance:
  - an empty list exports a header row only
Tests: export_empty_list_writes_header
Security trigger: no
Model: sonnet
Size: S
Blocked by: none
";

fn new_task(title: &str, body: &str, state: TicketState) -> NewTask {
    NewTask {
        epic: TicketId::from(1),
        title: title.into(),
        body: body.into(),
        state,
        group: Some("export".into()),
        kind: TicketType::task(),
    }
}

fn kind_of(board: &FakeBoard, id: TicketId) -> Option<TicketType> {
    let epic = board.epic(TicketId::from(1)).expect("the epic");
    epic.tasks
        .iter()
        .find(|t| t.number == id)
        .expect("listed")
        .kind
        .clone()
}

fn board_with_epic() -> FakeBoard {
    let board = FakeBoard::default();
    board.add_epic(TicketId::from(1), "exports");
    board
}

#[test]
fn a_filed_task_opens_under_its_epic_and_a_second_filing_is_quiet() {
    let board = board_with_epic();
    let task = new_task("export as CSV", TASK_BODY, TicketState::Ready);
    let filed = file(&board, &task).expect("files");
    let FileOutcome::Filed(id) = filed else {
        panic!("expected a new task, got {filed:?}");
    };
    let epic = board.epic(TicketId::from(1)).expect("the epic");
    let listed = epic.tasks.iter().find(|t| t.number == id).expect("listed");
    assert_eq!(listed.state, Some(TicketState::Ready));
    assert_eq!(listed.group.as_ref().map(|g| g.as_str()), Some("export"));
    assert_eq!(file(&board, &task), Ok(FileOutcome::AlreadyFiled(id)));
    assert_eq!(
        board.epic(TicketId::from(1)).expect("the epic").tasks.len(),
        1
    );
}

#[test]
fn a_body_outside_the_template_or_a_state_a_task_cannot_open_in_files_nothing() {
    let board = board_with_epic();
    let loose = new_task("export", "Just do the export.", TicketState::Ready);
    assert!(matches!(file(&board, &loose), Err(BoardError::NotATask(_))));
    let claimed = new_task("export", TASK_BODY, TicketState::Claimed);
    assert_eq!(
        file(&board, &claimed),
        Err(BoardError::NotAnOpeningState(TicketState::Claimed))
    );
    assert!(
        board
            .epic(TicketId::from(1))
            .expect("the epic")
            .tasks
            .is_empty()
    );
}

#[test]
fn board_file_refused_under_graph_epic() {
    use crate::domain::plan::record::PlanRecord;
    use crate::domain::{BodyHash, TicketBody};

    let board = board_with_epic();
    let record = PlanRecord {
        k: 1,
        design: BodyHash::of(&TicketBody::from("a design")),
        dropped: Vec::new(),
        plan: "plan 1\n".to_owned(),
    };
    board
        .comment(TicketId::from(1), &record.to_string())
        .expect("comment");
    let task = new_task("export as CSV", TASK_BODY, TicketState::Ready);
    let refused = file(&board, &task).expect_err("refused");
    assert_eq!(refused, BoardError::PlannedAsGraph);
    assert_eq!(
        refused.to_string(),
        "this epic is planned as a graph; re-plan with `plan file`"
    );
    assert!(
        board
            .epic(TicketId::from(1))
            .expect("the epic")
            .tasks
            .is_empty()
    );
}

#[test]
fn board_file_files_under_older_epic() {
    let board = board_with_epic();
    let task = new_task("export as CSV", TASK_BODY, TicketState::Ready);
    assert!(matches!(file(&board, &task), Ok(FileOutcome::Filed(_))));
}

#[test]
fn a_filed_task_is_a_task_by_default() {
    let board = board_with_epic();
    let task = new_task("export as CSV", TASK_BODY, TicketState::Ready);
    assert_eq!(task.kind, TicketType::task());
    let id = file(&board, &task).expect("files").task();
    assert_eq!(kind_of(&board, id), Some(TicketType::from("Task")));
}

#[test]
fn a_filed_task_takes_the_named_type() {
    let board = board_with_epic();
    let mut task = new_task("export as CSV", TASK_BODY, TicketState::Ready);
    task.kind = "Bug".into();
    let id = file(&board, &task).expect("files").task();
    assert_eq!(kind_of(&board, id), Some(TicketType::from("Bug")));
}

#[test]
fn an_unknown_type_is_refused_before_filing() {
    let board = board_with_epic();
    let mut task = new_task("export as CSV", TASK_BODY, TicketState::Ready);
    task.kind = "Nope".into();
    let refused = file(&board, &task).expect_err("refused");
    assert_eq!(
        refused.to_string(),
        "board.invalid/repo has no issue type Nope; it has Task, Bug, Feature"
    );
    assert!(
        board
            .epic(TicketId::from(1))
            .expect("the epic")
            .tasks
            .is_empty()
    );
}

#[test]
fn a_repository_with_no_issue_types_says_so() {
    let board = board_with_epic();
    board.set_issue_types(&[]);
    let refused = file(
        &board,
        &new_task("export as CSV", TASK_BODY, TicketState::Ready),
    )
    .expect_err("refused");
    assert_eq!(
        refused.to_string(),
        "board.invalid/repo has no issue type Task; it has none"
    );
}

#[test]
fn board_handoff_twice_leaves_the_second_text_on_the_recorded_pr() {
    let scene = Scene::landable();
    let pr = scene
        .records()
        .pr(scene.task())
        .expect("reads")
        .expect("a pull request");
    let write = |text: &str| handoff(&scene.forge, &scene.records(), scene.task(), text);
    assert_eq!(write("first"), Ok(pr));
    assert_eq!(write("second"), Ok(pr));
    assert_eq!(scene.forge.handoff(pr), Ok(Some("second".to_owned())));
}

#[test]
fn no_pr_no_handoff() {
    let scene = Scene::landable();
    let pr = scene
        .records()
        .pr(scene.task())
        .expect("reads")
        .expect("a pull request");
    std::fs::remove_file(scene.root.join(".zaf/slices/319.pr")).expect("remove");
    let refusal = handoff(&scene.forge, &scene.records(), scene.task(), "text");
    assert_eq!(refusal, Err(BoardError::NoPullRequest(scene.task())));
    assert_eq!(scene.forge.handoff(pr), Ok(None), "nothing was written");
}

#[test]
fn a_forge_that_fails_is_a_port_error() {
    let scene = Scene::landable();
    scene.forge.fail_handoffs();
    let failure = handoff(&scene.forge, &scene.records(), scene.task(), "text");
    assert!(matches!(
        failure,
        Err(BoardError::Port(PortError::Backend(_)))
    ));
}

#[test]
fn a_task_filed_under_no_open_epic_is_refused() {
    let board = FakeBoard::default();
    let task = new_task("export", TASK_BODY, TicketState::Blocked);
    assert!(matches!(file(&board, &task), Err(BoardError::Port(_))));
}

#[test]
fn board_drop_closes_a_task_as_not_planned() {
    let board = FakeBoard::default();
    board.add_ticket(ticket(2, TicketState::Ready));
    drop_task(&board, TicketId::from(2), "superseded by #9").expect("drop");
    assert_eq!(board.closed_as(TicketId::from(2)), Some(false));
    assert_eq!(
        board.comments(TicketId::from(2)),
        ["Dropped: superseded by #9"]
    );
}
