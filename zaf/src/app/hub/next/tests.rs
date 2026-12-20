use std::path::PathBuf;

use super::*;
use crate::app::hub::LineState;
use crate::app::hub::state::{
    EpicState, MachineLine, Problem, ProblemKind, ProjectState, QuestionState, QueueTask,
    WatchState,
};
use crate::domain::{Budget, EpicStage, TicketState, Units};

fn project(name: &str) -> ProjectState {
    ProjectState {
        project: name.to_owned(),
        root: PathBuf::from(format!("/srv/{name}")),
        missing: false,
        gathered_at: "2026-11-13T10:00:00Z".to_owned(),
        reason: None,
        epics: Vec::new(),
        queue: Vec::new(),
        questions: Vec::new(),
        escalations_unread: false,
        bookkeeper_failed: false,
        problems: Vec::new(),
        instances: Vec::new(),
        orphaned: Vec::new(),
        releases_due: Vec::new(),
        watch: Some(watching(true)),
        start: None,
        last_tick: None,
        status: crate::app::hub::state::StatusState::default(),
    }
}

fn watching(running: bool) -> WatchState {
    WatchState {
        end: None,
        running,
        pid: None,
        since: None,
        zaf: None,
        version: None,
        last_tick: None,
    }
}

fn machine(projects: Vec<ProjectState>) -> MachineState {
    MachineState {
        machine: MachineLine {
            instances: 0,
            projects: projects.len(),
            in_use: Units::default(),
            budget: Budget::default(),
        },
        projects,
    }
}

fn epic(number: u64, stage: EpicStage, done: u32, total: u32) -> EpicState {
    EpicState {
        number,
        title: format!("Epic {number}"),
        stage,
        half_filed: false,
        release: None,
        url: Some(format!("https://board.invalid/issues/{number}")),
        done,
        total,
        dollars: 0.0,
        groups: Vec::new(),
        line_state: LineState::NotStarted,
        line_question: None,
        hold: None,
        tasks: Vec::new(),
    }
}

fn question(number: u64, raised_on: Option<u64>, text: &str, door: bool) -> QuestionState {
    QuestionState {
        number,
        raised_on,
        text: text.to_owned(),
        door,
        url: Some(format!("https://board.invalid/issues/{number}")),
        escalation: None,
    }
}

fn ready(number: u64) -> QueueTask {
    QueueTask {
        number,
        title: format!("Task {number}"),
        epic: 1,
        state: TicketState::Ready,
        group: None,
        instance: None,
        phase: None,
        issue_url: None,
        pull_request: None,
        pull_request_url: None,
    }
}

/// A getting-nowhere question as the scheduler raises it.
const NOWHERE: &str = "merge got nowhere three times at d962227 (exit codes 1, 1, 1); the last \
                       line of its log: \"conflict\". It is not started again until this is \
                       ruled. Last run: 1789000000000000000.";

/// The hub's state and the chair's inbox each show every held epic with its reason and way out,
/// both from the one reading (`HoldState`).
#[test]
fn hub_and_chair_show_held_epics() {
    let mut ways = project("ways");
    let mut held = epic(7, EpicStage::Challenged, 1, 4);
    held.hold = Some(HoldState {
        reason: "a question is open".to_owned(),
        way_out: "rule question #9".to_owned(),
    });
    let mut also = epic(8, EpicStage::Challenged, 0, 2);
    also.hold = Some(HoldState {
        reason: "two planning runs failed".to_owned(),
        way_out: "plan again on #8".to_owned(),
    });
    ways.epics = vec![held, also, epic(9, EpicStage::Challenged, 0, 1)];

    // The hub: its state carries each hold, and no hold for an epic that is not held.
    let json = serde_json::to_value(&ways).expect("serializes");
    let epics = json["epics"].as_array().expect("epics");
    assert_eq!(epics[0]["hold"]["reason"], "a question is open");
    assert_eq!(epics[0]["hold"]["way_out"], "rule question #9");
    assert_eq!(epics[1]["hold"]["way_out"], "plan again on #8");
    assert!(epics[2]["hold"].is_null());

    // The chair's inbox: one item for each held epic, with the same words.
    let list = next_for_you(&machine(vec![ways]));
    let items: Vec<_> = list
        .iter()
        .filter(|item| item.kind == NextKind::Held)
        .collect();
    assert_eq!(items.len(), 2, "{list:?}");
    assert_eq!(items[0].number, Some(7));
    assert!(items[0].title.contains("a question is open"));
    assert_eq!(items[0].how, "rule question #9");
    assert_eq!(items[1].number, Some(8));
    assert_eq!(items[1].how, "plan again on #8");
}

#[test]
fn sign_item_command() {
    let mut ways = project("ways");
    ways.epics.push(epic(7, EpicStage::Unsigned, 0, 4));
    ways.epics.push(epic(8, EpicStage::Challenged, 1, 3));

    let list = next_for_you(&machine(vec![ways]));

    assert_eq!(list.len(), 1);
    let item = &list[0];
    assert_eq!(item.kind, NextKind::Sign);
    assert_eq!(item.project, "ways");
    assert_eq!(item.title, "Sign epic #7: Epic 7");
    assert_eq!(item.blocks, 4);
    assert_eq!(
        item.command.as_deref(),
        Some("cd /srv/ways && zaf epic sign 7")
    );
    assert_eq!(item.link.as_deref(), Some("https://board.invalid/issues/7"));
}

#[test]
fn browser_page_still_lists_each_unsigned_epic() {
    let mut ways = project("ways");
    for number in [7, 8] {
        let mut unsigned = epic(number, EpicStage::Unsigned, 0, 2);
        unsigned.release = Some("0.6.6".to_owned());
        ways.epics.push(unsigned);
    }

    let list = next_for_you(&machine(vec![ways]));

    let titles: Vec<&str> = list.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, ["Sign epic #7: Epic 7", "Sign epic #8: Epic 8"]);
}

#[test]
fn sign_command_quotes_a_folder_with_a_space() {
    let mut ways = project("ways");
    ways.root = PathBuf::from("/srv/my ways");
    ways.epics.push(epic(7, EpicStage::Unsigned, 0, 1));

    let list = next_for_you(&machine(vec![ways]));

    assert_eq!(
        list[0].command.as_deref(),
        Some("cd '/srv/my ways' && zaf epic sign 7")
    );
}

#[test]
fn question_with_proposal_and_door() {
    let mut ways = project("ways");
    ways.epics.push(epic(1, EpicStage::Challenged, 2, 5));
    ways.questions.push(question(
        20,
        Some(1),
        "Keep the cache?\n**Claude's answer (2026-11-13; the Engineer adjusts):** Keep it, it is cheap.",
        false,
    ));
    ways.questions.push(question(
        21,
        Some(9),
        "Drop the v1 endpoint?\nProposed answer: Drop it after 0.5.0.",
        true,
    ));
    ways.questions
        .push(question(22, Some(9), "Which name?", false));

    let list = next_for_you(&machine(vec![ways]));

    let by_number = |number: u64| {
        list.iter()
            .find(|item| item.title.starts_with(&format!("Question #{number}:")))
            .expect("the question is listed")
    };
    let proposed = by_number(20);
    assert_eq!(proposed.kind, NextKind::Question);
    assert_eq!(proposed.title, "Question #20: Keep the cache?");
    assert_eq!(
        proposed.blocks, 3,
        "a question on an epic holds its open tasks"
    );
    assert!(
        proposed.how.contains("Keep it, it is cheap"),
        "{}",
        proposed.how
    );
    assert_eq!(
        proposed.command.as_deref(),
        Some("cd /srv/ways && zaf board ruling 20 'Keep it, it is cheap.'")
    );
    assert_eq!(
        proposed.link.as_deref(),
        Some("https://board.invalid/issues/20")
    );

    let door = by_number(21);
    assert_eq!(door.kind, NextKind::Door);
    assert_eq!(door.blocks, 1, "a question on a task holds that task");
    assert!(door.how.contains("one-way"), "{}", door.how);
    assert!(door.how.contains("Drop it after 0.5.0"), "{}", door.how);

    let bare = by_number(22);
    assert_eq!(bare.kind, NextKind::Question);
    assert!(bare.how.contains("no answer"), "{}", bare.how);
    assert_eq!(
        bare.command.as_deref(),
        Some("cd /srv/ways && zaf board ruling 22 '<ruling>'")
    );
}

#[test]
fn proposal_is_read_from_the_lines_that_name_one() {
    assert_eq!(proposal_of("Which?"), None);
    assert_eq!(proposal_of("Which?\nProposal:"), None);
    assert_eq!(
        proposal_of("Which?\n- Proposal: ship it\nmore"),
        Some("ship it".to_owned())
    );
    assert_eq!(
        proposal_of("**Claude's answer (2026-11-13; ok):** Yes, because."),
        Some("Yes, because.".to_owned())
    );
    assert_eq!(
        proposal_of("A proposal for later: nothing"),
        None,
        "a line must open with the words"
    );
}

#[test]
fn ready_unticked() {
    let mut ways = project("ways");
    ways.watch = Some(watching(false));
    ways.queue.push(ready(12));
    ways.queue.push(ready(9));
    let mut ticking = project("zur");
    ticking.queue.push(ready(3));
    let mut unread = project("gone");
    unread.watch = None;
    unread.queue.push(ready(4));

    let list = next_for_you(&machine(vec![ways, ticking, unread]));

    assert_eq!(list.len(), 1, "only the project no watch ticks: {list:?}");
    let item = &list[0];
    assert_eq!(item.kind, NextKind::Unticked);
    assert_eq!(item.project, "ways");
    assert_eq!(item.blocks, 2);
    assert_eq!(item.title, "2 ready tasks in ways: no scheduler ticks");
    assert_eq!(
        item.command.as_deref(),
        Some("cd /srv/ways && zaf spawn --watch --version <version>")
    );
}

#[test]
fn blocked_work_is_not_ready_work() {
    let mut ways = project("ways");
    ways.queue.push(ready(9));
    ways.watch = Some(watching(false));
    ways.queue[0].state = TicketState::Blocked;

    assert_eq!(next_for_you(&machine(vec![ways])), []);
}

#[test]
fn failed_three_times() {
    let mut ways = project("ways");
    ways.epics.push(epic(1, EpicStage::Challenged, 0, 3));
    ways.questions.push(question(45, Some(8), NOWHERE, false));

    let list = next_for_you(&machine(vec![ways]));

    assert_eq!(list.len(), 1);
    let item = &list[0];
    assert_eq!(item.kind, NextKind::Failed);
    assert_eq!(
        item.title,
        "Question #45 on #8: merge got nowhere three times at d962227 (exit codes 1, 1, 1)"
    );
    assert_eq!(item.blocks, 1);
    assert!(item.how.contains("not started again"), "{}", item.how);
    assert_eq!(
        item.command.as_deref(),
        Some("cd /srv/ways && zaf board ruling 45 '<ruling>'")
    );
    assert_eq!(
        item.link.as_deref(),
        Some("https://board.invalid/issues/45")
    );
}

#[test]
fn project_cannot_run() {
    let mut token = project("zur");
    token.epics.push(epic(2, EpicStage::Challenged, 1, 6));
    token.reason = Some("the board cannot be reached: the variable `FORGEJO_TOKEN`".to_owned());
    token.problems.push(Problem {
        kind: ProblemKind::Token,
        detail: "the variable `FORGEJO_TOKEN` that holds its token is not set".to_owned(),
        fix: Some("export FORGEJO_TOKEN=<token>".to_owned()),
        verb: None,
    });
    let mut stale = project("ways");
    stale.problems.push(Problem {
        kind: ProblemKind::Profile,
        detail: "profile lean is of another profile generation (written by zaf 0.3.0)".to_owned(),
        fix: Some("cd /srv/ways && zaf profile init".to_owned()),
        verb: None,
    });
    let mut gone = project("old");
    gone.missing = true;
    gone.watch = None;
    gone.problems.push(Problem {
        kind: ProblemKind::Missing,
        detail: "its folder is gone".to_owned(),
        fix: None,
        verb: None,
    });

    let list = next_for_you(&machine(vec![token, stale, gone]));

    assert_eq!(list.len(), 3);
    let first = &list[0];
    assert_eq!(first.kind, NextKind::Broken);
    assert_eq!(first.project, "zur");
    assert_eq!(
        first.blocks, 5,
        "the tasks of its open epics still to finish"
    );
    assert_eq!(
        first.command.as_deref(),
        Some("export FORGEJO_TOKEN=<token>")
    );
    assert!(
        first.how.contains("export FORGEJO_TOKEN=<token>"),
        "{}",
        first.how
    );
    assert_eq!(list[1].project, "ways");
    assert_eq!(
        list[1].command.as_deref(),
        Some("cd /srv/ways && zaf profile init")
    );
    assert_eq!(list[2].project, "old");
    assert_eq!(list[2].command, None);
    assert!(list[2].how.contains("Restore it"), "{}", list[2].how);
}

#[test]
fn next_for_you_has_one_item_for_stale_profiles() {
    let mut stale = project("ways");
    stale.problems.push(Problem {
        kind: ProblemKind::Profile,
        detail: "profiles build and lean are of another profile generation (written by zaf 0.3.0)"
            .to_owned(),
        fix: Some("cd /srv/ways && zaf profile init".to_owned()),
        verb: None,
    });

    let list = next_for_you(&machine(vec![stale]));

    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].kind, NextKind::Broken);
    assert_eq!(list[0].project, "ways");
    assert!(
        list[0]
            .title
            .contains("profiles build and lean are of another profile generation"),
        "{}",
        list[0].title
    );
    assert_eq!(
        list[0].command.as_deref(),
        Some("cd /srv/ways && zaf profile init")
    );
}

#[test]
fn ordered_by_blocking() {
    let mut ways = project("ways");
    ways.epics.push(epic(1, EpicStage::Unsigned, 0, 2));
    ways.epics.push(epic(2, EpicStage::Challenged, 0, 6));
    ways.questions.push(question(30, Some(2), "Which?", false));
    ways.questions.push(question(31, Some(5), "Else?", false));
    let mut zur = project("zur");
    zur.watch = Some(watching(false));
    zur.queue.push(ready(4));
    zur.queue.push(ready(5));

    let list = next_for_you(&machine(vec![ways, zur]));

    let order: Vec<(NextKind, u32)> = list.iter().map(|item| (item.kind, item.blocks)).collect();
    assert_eq!(
        order,
        [
            (NextKind::Question, 6),
            // Equal at two: the sign item's epic (#1) is older than the ready task (#4), and the
            // question on task #5 is #31.
            (NextKind::Sign, 2),
            (NextKind::Unticked, 2),
            (NextKind::Question, 1),
        ],
        "{list:#?}"
    );
}

#[test]
fn ties_break_by_the_older_issue() {
    let mut ways = project("ways");
    ways.questions.push(question(40, Some(3), "Later?", false));
    ways.questions
        .push(question(12, Some(3), "Earlier?", false));

    let list = next_for_you(&machine(vec![ways]));

    assert_eq!(list[0].title, "Question #12: Earlier?");
    assert_eq!(list[1].title, "Question #40: Later?");
}

#[test]
fn one_of_each_in_one_project() {
    let mut ways = project("ways");
    ways.watch = Some(watching(false));
    ways.epics.push(epic(1, EpicStage::Unsigned, 0, 3));
    ways.questions.push(question(20, Some(9), "Which?", false));
    ways.queue.push(ready(9));

    let list = next_for_you(&machine(vec![ways]));

    let kinds: Vec<NextKind> = list.iter().map(|item| item.kind).collect();
    // Equal at one: the ready task (#9) is older than the question (#20).
    assert_eq!(
        kinds,
        [NextKind::Sign, NextKind::Unticked, NextKind::Question]
    );
    assert_eq!(list[0].blocks, 3, "the item blocking more tasks first");
}

#[test]
fn empty_when_nothing_waits() {
    let mut ways = project("ways");
    ways.epics.push(epic(1, EpicStage::Challenged, 1, 3));
    let mut idle = project("zur");
    idle.watch = Some(watching(false));

    assert_eq!(next_for_you(&machine(vec![ways, idle])), []);
    assert_eq!(next_for_you(&machine(Vec::new())), []);
}

#[test]
fn nowhere_is_told_from_any_other_question() {
    assert!(is_nowhere(NOWHERE));
    assert!(!is_nowhere("Which got nowhere? Last run: 1."));
    assert!(!is_nowhere("merge got nowhere three times at d962227"));
}

/// The number a title names after `prefix`: `Sign epic #7: …` is 7.
fn numbered(title: &str, prefix: &str) -> u64 {
    title
        .trim_start_matches(prefix)
        .split(':')
        .next()
        .and_then(|number| number.parse().ok())
        .expect("a number")
}

/// What `zaf status` and `zaf epic list` show waiting on the Engineer is what the list holds: the
/// unsigned epics and the open questions, the door marked, read from one board.
#[test]
fn matches_what_status_and_epic_list_show() {
    use crate::app::actions::SliceRecords;
    use crate::app::epic;
    use crate::app::hub::state::{StateInputs, gather_state};
    use crate::app::report::PriceTable;
    use crate::domain::{Ticket, TicketId};
    use crate::fakes::{FakeBoard, FakeForge, FakeVcs};
    use crate::ports::{Board, NewQuestion};

    let dir = tempfile::tempdir().expect("tempdir");
    let board = FakeBoard::default();
    board.add_epic(TicketId::from(100), "The hub");
    for number in 1..=3 {
        board.add_ticket(Ticket {
            id: TicketId::from(number),
            epic: Some(TicketId::from(100)),
            title: format!("Task {number}").into(),
            body: "".into(),
            state: Some(TicketState::Blocked),
            url: "".into(),
            kind: None,
        });
    }
    let door = board
        .open_question(&NewQuestion {
            on: TicketId::from(2),
            text: "Drop the old page?".to_owned(),
            door: true,
        })
        .expect("question");
    board
        .open_question(&NewQuestion {
            on: TicketId::from(3),
            text: "Which colour?".to_owned(),
            door: false,
        })
        .expect("question");
    let (forge, vcs, records, prices) = (
        FakeForge::default(),
        FakeVcs::default(),
        SliceRecords::in_state_dir(dir.path()),
        PriceTable::default(),
    );
    let state = gather_state(&StateInputs {
        lists: None,
        project: "ways",
        root: dir.path(),
        state_dir: dir.path(),
        board: Ok(&board),
        forge: Some(&forge),
        vcs: Some(&vcs),
        records: &records,
        ledger: &[],
        prices: &prices,
        pull_base: None,
        alive: &|_| true,
        now: std::time::SystemTime::UNIX_EPOCH,
        places: None,
        gathered: None,
        releases: None,
    });

    let list = next_for_you(&machine(vec![state]));

    // What the two verbs show waiting.
    let unsigned: Vec<u64> = epic::list(&board)
        .expect("epic list")
        .iter()
        .filter(|line| line.stage == EpicStage::Unsigned)
        .map(|line| line.number.get())
        .collect();
    let asked: Vec<(u64, bool)> = board
        .questions()
        .expect("questions")
        .iter()
        .map(|ticket| (ticket.id.get(), ticket.id == door))
        .collect();
    // What the list holds.
    let signs: Vec<u64> = list
        .iter()
        .filter(|item| item.kind == NextKind::Sign)
        .map(|item| numbered(&item.title, "Sign epic #"))
        .collect();
    let mut questions: Vec<(u64, bool)> = list
        .iter()
        .filter(|item| matches!(item.kind, NextKind::Question | NextKind::Door))
        .map(|item| {
            (
                numbered(&item.title, "Question #"),
                item.kind == NextKind::Door,
            )
        })
        .collect();
    questions.sort_unstable();
    assert_eq!(unsigned, [100]);
    assert_eq!(signs, unsigned);
    assert_eq!(questions, asked);
    assert!(questions.contains(&(door.get(), true)));
    assert_eq!(list.len(), 3, "{list:#?}");
}

#[test]
fn proposal_is_read_from_the_house_forms() {
    // `(Recommended: …)`, as zaf's own questions put it, to the bracket that closes it.
    assert_eq!(
        proposal_of(
            "Should zaf update change nothing? (Recommended: change nothing; #281 builds that \
             (for now) until you rule.)"
        ),
        Some("change nothing; #281 builds that (for now) until you rule.".to_owned())
    );
    // `(a) Recommended: …; (b) …`: the option, to the next one.
    assert_eq!(
        proposal_of(
            "What does zaf update do: (a) Recommended: ask nothing, update only the binary; \
             (b) take every default; (c) refuse."
        ),
        Some("ask nothing, update only the binary".to_owned())
    );
    // `(a) **(Recommended)** …`, on a line of its own.
    assert_eq!(
        proposal_of("Which base?\n(a) **(Recommended)** From main, or\n(b) from the last tag."),
        Some("From main".to_owned())
    );
    assert_eq!(
        proposal_of("Pick one: (a) from main (b) **(Recommended)** from the tag"),
        Some("from the tag".to_owned())
    );
    // A line that opens with an answer comes first.
    assert_eq!(
        proposal_of("Which? (Recommended: this)\nClaude's answer: that"),
        Some("that".to_owned())
    );
    // The word in prose proposes nothing.
    assert_eq!(proposal_of("The recommended way is unclear: which?"), None);
    assert_eq!(proposal_of("Which? (Recommended: )"), None);
    assert_eq!(proposal_of("Which? (Recommended: unclosed"), None);
}

#[test]
fn a_question_blocks_the_tickets_that_wait_on_it() {
    use crate::app::hub::state::{LineTask, WaitKind, WaitState};
    let waiting_on = |question: u64| {
        Some(vec![WaitState {
            on: WaitKind::Question,
            number: Some(question),
            commit: None,
        }])
    };
    let task = |number: u64, waits: Option<Vec<WaitState>>| LineTask {
        number,
        title: format!("Task {number}"),
        size: None,
        state: LineState::NotStarted,
        phase: None,
        phases_done: 0,
        phases_total: 0,
        blocked_by: Vec::new(),
        question: None,
        issue_url: None,
        waits,
        cost: None,
    };
    let mut ways = project("ways");
    let mut epic = epic(2, EpicStage::Challenged, 0, 6);
    epic.tasks = vec![
        task(3, waiting_on(30)),
        task(4, waiting_on(30)),
        task(5, waiting_on(31)),
        task(6, Some(Vec::new())),
    ];
    ways.epics.push(epic);
    // #30 holds two tickets and #31 one; #32, on the epic, names none, so the epic's open tasks
    // count for it as they did before the placement was read.
    ways.questions.push(question(31, Some(5), "Else?", false));
    ways.questions.push(question(30, Some(3), "Which?", false));
    ways.questions.push(question(32, Some(2), "Epic?", false));

    let list = next_for_project(&ways);

    let order: Vec<(Option<u64>, u32)> =
        list.iter().map(|item| (item.number, item.blocks)).collect();
    assert_eq!(order, [(Some(32), 6), (Some(30), 2), (Some(31), 1)]);
}

#[test]
fn a_release_phase_that_is_due() {
    use crate::app::hub::state::ReleaseDueState;
    let mut ways = project("ways");
    let mut built = epic(7, EpicStage::Challenged, 1, 4);
    built.release = Some("0.5.3".to_owned());
    ways.epics.push(built);
    ways.releases_due.push(ReleaseDueState {
        version: "0.5.3".to_owned(),
        shown: "0.5.3".to_owned(),
        phase: "design".to_owned(),
        command: "zaf begin --version 0.5.3".to_owned(),
        unclear: Vec::new(),
    });
    ways.releases_due.push(ReleaseDueState {
        version: "0.6.0".to_owned(),
        shown: "0.6.0".to_owned(),
        phase: "objectives".to_owned(),
        command: "zaf begin --version 0.6.0".to_owned(),
        unclear: Vec::new(),
    });

    let list = next_for_project(&ways);

    let phases: Vec<(&str, u32, Option<&str>)> = list
        .iter()
        .map(|item| (item.title.as_str(), item.blocks, item.command.as_deref()))
        .collect();
    assert_eq!(
        phases,
        [
            (
                "Release 0.5.3: its design is due",
                3,
                Some("cd /srv/ways && zaf begin --version 0.5.3")
            ),
            (
                "Release 0.6.0: its objectives are due",
                0,
                Some("cd /srv/ways && zaf begin --version 0.6.0")
            ),
        ]
    );
    assert!(list.iter().all(|item| item.kind == NextKind::Phase));
    let mut gone = ways.clone();
    gone.missing = true;
    assert!(
        next_for_project(&gone).is_empty(),
        "a missing project shows its problem only"
    );
}

#[test]
fn hub_next_lists_an_unclear_deliverable() {
    use crate::app::hub::state::ReleaseDueState;
    use crate::app::release::UnclearFlag;
    let mut ways = project("ways");
    ways.releases_due.push(ReleaseDueState {
        version: "0.6.4".to_owned(),
        shown: "0.6.4".to_owned(),
        phase: "objectives".to_owned(),
        command: "zaf begin --version 0.6.4".to_owned(),
        unclear: vec![UnclearFlag {
            document: "design".to_owned(),
            id: "DL2".to_owned(),
            why: "no way to tell done".to_owned(),
        }],
    });

    let list = next_for_project(&ways);

    let titles: Vec<&str> = list.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Release 0.6.4: its objectives are due",
            "Release 0.6.4: the design flags DL2 as unclear"
        ]
    );
    assert!(list[1].how.contains("Reopen Understanding on DL2"));
    assert!(
        list[1]
            .command
            .as_deref()
            .is_some_and(|c| c.ends_with("--phase understanding --deliverable DL2"))
    );
}

#[test]
fn hub_next_says_its_understanding_is_due() {
    use crate::app::hub::state::ReleaseDueState;
    let mut ways = project("ways");
    ways.releases_due.push(ReleaseDueState {
        version: "0.6.4".to_owned(),
        shown: "0.6.4".to_owned(),
        phase: "understanding".to_owned(),
        command: "zaf begin --version 0.6.4".to_owned(),
        unclear: Vec::new(),
    });
    let list = next_for_project(&ways);
    assert_eq!(list[0].title, "Release 0.6.4: its Understanding is due");
}

/// 0.6.6 D9: a labelled release's lines name it as shown, never its UUID key, which the command
/// and the item's own `release` still carry.
#[test]
fn hub_next_names_a_labelled_release_as_shown() {
    use crate::app::hub::state::ReleaseDueState;
    use crate::app::release::UnclearFlag;
    const ID: &str = "01a3185c-5000-7bab-abab-abababababab";
    let mut ways = project("ways");
    ways.releases_due.push(ReleaseDueState {
        version: ID.to_owned(),
        shown: "Steadier build".to_owned(),
        phase: "design".to_owned(),
        command: format!("zaf begin --version {ID}"),
        unclear: vec![UnclearFlag {
            document: "objectives".to_owned(),
            id: "DL3".to_owned(),
            why: "no way to tell done".to_owned(),
        }],
    });

    let list = next_for_project(&ways);

    let titles: Vec<&str> = list.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Release Steadier build: its design is due",
            "Release Steadier build: the objectives flags DL3 as unclear"
        ]
    );
    assert!(
        list[0]
            .how
            .starts_with("Nothing of Steadier build is built")
    );
    for item in &list {
        assert!(!item.title.contains(ID), "{}", item.title);
        assert_eq!(item.release.as_deref(), Some(ID));
        let command = item.command.as_deref().unwrap_or_default();
        assert!(command.contains(&format!("--version {ID}")), "{command}");
    }
}

#[test]
fn items_name_their_issue_and_proposal() {
    let mut ways = project("ways");
    ways.epics.push(epic(1, EpicStage::Unsigned, 0, 2));
    ways.questions.push(question(
        20,
        Some(1),
        "Which? (Recommended: the first)",
        false,
    ));

    let list = next_for_project(&ways);

    let named: Vec<(NextKind, Option<u64>, Option<&str>)> = list
        .iter()
        .map(|item| (item.kind, item.number, item.proposal.as_deref()))
        .collect();
    assert_eq!(
        named,
        // Equal at two: the epic (#1) is older than the question (#20).
        [
            (NextKind::Sign, Some(1), None),
            (NextKind::Question, Some(20), Some("the first")),
        ]
    );
}

/// A task body that follows the template.
const TASK_BODY: &str = concat!(
    "Goal: do it\n",
    "Owned paths: src/\n",
    "Interfaces: none\n",
    "Design pages: none\n",
    "Acceptance:\n  - it works\n",
    "Tests: it_works\n",
    "Security trigger: no\n",
    "Model: sonnet\n",
    "Size: S\n",
    "Blocked by: —\n",
);

#[test]
fn the_same_board_gives_the_chair_and_status_the_same_items() {
    use crate::app::actions::SliceRecords;
    use crate::app::hub::state::{StateInputs, gather_state};
    use crate::app::release::{DueRelease, Phase};
    use crate::app::status::status_listing as status;
    use crate::domain::{Epic, Ticket, TicketId};
    use crate::fakes::FakeBoard;
    use crate::ports::{Board, Holder, NewQuestion};

    let dir = tempfile::tempdir().expect("tempdir");
    let board = FakeBoard::default();
    // An unsigned epic with three tasks, a question on the epic and a door on a task.
    board.add_epic(TicketId::from(7), "Unsigned epic");
    for number in [8, 9, 10] {
        board.add_ticket(Ticket {
            id: TicketId::from(number),
            epic: Some(TicketId::from(7)),
            title: format!("Task {number}").into(),
            body: TASK_BODY.into(),
            state: Some(TicketState::Ready),
            url: format!("https://board.invalid/tickets/{number}").into(),
            kind: None,
        });
    }
    let ask = |on: u64, text: &str, door: bool| {
        board
            .open_question(&NewQuestion {
                on: TicketId::from(on),
                text: text.to_owned(),
                door,
            })
            .expect("opens");
    };
    ask(7, "Which name?\nProposal: the short one.", false);
    ask(9, "Drop the v1 endpoint?", true);
    let due = |_: &[Epic]| {
        vec![DueRelease {
            version: "0.6.0".to_owned(),
            shown: "0.6.0".to_owned(),
            phase: Phase::Objectives,
            unclear: Vec::new(),
        }]
    };
    let alive = |_: &Holder| true;

    let chair = gather_state(&StateInputs {
        lists: None,
        project: "example",
        root: dir.path(),
        state_dir: dir.path(),
        board: Ok(&board),
        forge: None,
        vcs: None,
        records: &SliceRecords::in_state_dir(dir.path()),
        ledger: &[],
        prices: &crate::app::report::PriceTable::default(),
        pull_base: None,
        alive: &alive,
        now: std::time::SystemTime::UNIX_EPOCH,
        places: None,
        gathered: None,
        releases: Some(&due),
    });
    let screen = status(&board, dir.path(), 1, &alive)
        .expect("status")
        .with_project("example", dir.path())
        .with_releases(&due(&[]));

    let from_chair = next_for_project(&chair);
    let from_status = screen.needs_you();

    let kinds: Vec<NextKind> = from_chair.iter().map(|item| item.kind).collect();
    for kind in [
        NextKind::Sign,
        NextKind::Question,
        NextKind::Door,
        NextKind::Phase,
    ] {
        assert!(kinds.contains(&kind), "{kinds:?} lacks {kind:?}");
    }
    assert_eq!(from_status, from_chair);
}
