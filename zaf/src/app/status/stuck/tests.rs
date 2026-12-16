use super::*;

fn idle() -> StuckFacts {
    StuckFacts {
        running: 0,
        ready: 0,
        waiting_on_outside: 0,
        open_epics: 1,
        version_built: false,
        open_questions: vec![],
        held_epics: vec![],
        waiting_tasks: vec![],
        login_failed: false,
        budget_stopped: false,
        papers: Some(PapersPlaced::Yes),
        scheduler_runs: true,
    }
}

fn whats(facts: &StuckFacts) -> String {
    let stuck = why_stuck(facts).expect("stuck");
    assert!(stuck.causes.iter().all(|c| !c.way_out.is_empty()));
    stuck
        .causes
        .iter()
        .map(|c| c.what.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn stuck_names_an_open_question() {
    let mut f = idle();
    f.open_questions = vec![TicketId::from(7)];
    assert!(whats(&f).contains("#7"));
}

#[test]
fn stuck_names_a_held_epic() {
    let mut f = idle();
    f.held_epics = vec![(TicketId::from(3), EpicHold::PlanningFailed { runs: 2 })];
    assert!(whats(&f).contains("epic #3 is held"));
    assert!(whats(&f).contains("2 planning runs failed"));
}

#[test]
fn stuck_names_the_tasks_that_wait_on_either() {
    let mut f = idle();
    f.waiting_tasks = vec![TicketId::from(11), TicketId::from(12)];
    let w = whats(&f);
    assert!(w.contains("#11") && w.contains("#12"));
}

#[test]
fn stuck_names_a_login_that_failed() {
    let mut f = idle();
    f.login_failed = true;
    assert!(whats(&f).contains("login"));
}

#[test]
fn stuck_names_the_budget() {
    let mut f = idle();
    f.budget_stopped = true;
    assert!(whats(&f).contains("budget"));
}

#[test]
fn stuck_names_papers_not_on_the_branch() {
    let mut f = idle();
    f.papers = Some(PapersPlaced::No {
        missing: vec!["design.md".into()],
        differ: vec![],
    });
    assert!(whats(&f).contains("design.md"));
}

#[test]
fn stuck_names_a_missing_scheduler() {
    let mut f = idle();
    f.scheduler_runs = false;
    assert!(whats(&f).contains("scheduler"));
}

#[test]
fn board_with_nothing_to_build_is_not_stuck() {
    let mut f = idle();
    f.open_epics = 0;
    f.scheduler_runs = false;
    f.budget_stopped = true;
    assert!(why_stuck(&f).is_none());
    let mut busy = idle();
    busy.ready = 1;
    busy.budget_stopped = true;
    assert!(why_stuck(&busy).is_none());
}
