use std::num::NonZeroU32;
use std::time::{Duration, SystemTime};

use super::*;
use crate::domain::{InstanceName, TicketId};

/// The ruling's time, in seconds after the epoch.
const RULED: u64 = 100;

/// A time `secs` seconds after the epoch.
fn at(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
}

#[test]
fn replan_due_with_no_planning_launch_after_the_ruling() {
    assert_eq!(
        replan_state(Some(at(RULED)), &[], false, &[]),
        ReplanState::Due
    );
    // A launch or a record at or before the ruling is not newer than it.
    assert_eq!(
        replan_state(
            Some(at(RULED)),
            &[at(50), at(RULED)],
            true,
            &[at(60), at(RULED)]
        ),
        ReplanState::Due
    );
}

#[test]
fn replan_launched_while_planning_runs() {
    assert_eq!(
        replan_state(Some(at(RULED)), &[at(50), at(150)], false, &[at(60)]),
        ReplanState::Launched
    );
}

#[test]
fn replan_filed_once_a_plan_record_is_newer() {
    assert_eq!(
        replan_state(Some(at(RULED)), &[at(150)], true, &[at(60), at(160)]),
        ReplanState::Filed
    );
}

#[test]
fn replan_filed_wins_while_a_run_has_not_ended() {
    assert_eq!(
        replan_state(Some(at(RULED)), &[at(150)], false, &[at(160)]),
        ReplanState::Filed
    );
}

#[test]
fn replan_not_filed_when_planning_ended_without_one() {
    assert_eq!(
        replan_state(Some(at(RULED)), &[at(150)], true, &[at(60)]),
        ReplanState::NotFiled
    );
}

#[test]
fn replan_with_no_time_fails_closed() {
    assert_eq!(replan_state(None, &[], false, &[]), ReplanState::NoTime);
    assert_eq!(
        replan_state(None, &[at(150)], true, &[at(160)]),
        ReplanState::NoTime
    );
}

/// The default rule (D22): 10 questions after 120 seconds' quiet, or 20 minutes' longest wait.
fn rule() -> BatchRule {
    BatchRule {
        start_at: StartAt::from(NonZeroU32::new(10).expect("ten is not zero")),
        quiet: Duration::from_secs(120),
        longest_wait: Duration::from_secs(20 * 60),
    }
}

/// `count` questions, one a second, the first opened at `first`.
fn opened(first: u64, count: u64) -> Vec<SystemTime> {
    (0..count).map(|n| at(first + n)).collect()
}

#[test]
fn batch_due_when_full_and_quiet() {
    let waiting = opened(1_000, 10);
    // The newest opened at 1009; its quiet ends at 1129.
    assert_eq!(due(&waiting, false, &rule(), at(1_129)), BatchDue::Now);
    assert_eq!(due(&waiting, false, &rule(), at(1_500)), BatchDue::Now);
    assert_eq!(
        due(&waiting, false, &rule(), at(1_128)),
        BatchDue::At(at(1_129))
    );
}

#[test]
fn batch_due_at_the_longest_wait_with_fewer() {
    let waiting = opened(1_000, 3);
    // Three is short of ten: the quiet does not count, only the oldest's longest wait at 2200.
    assert_eq!(
        due(&waiting, false, &rule(), at(1_500)),
        BatchDue::At(at(2_200))
    );
    assert_eq!(due(&waiting, false, &rule(), at(2_200)), BatchDue::Now);
    // Listing order does not matter: the oldest is the earliest time.
    let shuffled = [at(1_002), at(1_000), at(1_001)];
    assert_eq!(due(&shuffled, false, &rule(), at(2_200)), BatchDue::Now);
}

#[test]
fn batch_not_due_while_one_runs() {
    let waiting = opened(1_000, 20);
    assert_eq!(due(&waiting, true, &rule(), at(9_000)), BatchDue::Nothing);
    assert_eq!(due(&[], false, &rule(), at(9_000)), BatchDue::Nothing);
}

#[test]
fn batch_names_its_next_deadline() {
    // Full: the newest's quiet (1129) comes before the oldest's longest wait (2200).
    let full = opened(1_000, 10);
    assert_eq!(
        due(&full, false, &rule(), at(1_010)),
        BatchDue::At(at(1_129))
    );
    // Full, but the newest arrived late: the longest wait (2200) comes before its quiet (2210).
    let mut late = opened(1_000, 9);
    late.push(at(2_090));
    assert_eq!(
        due(&late, false, &rule(), at(2_100)),
        BatchDue::At(at(2_200))
    );
}

/// A run named `name` that took `batch`.
fn run(name: &str, batch: &[u64], model_started: bool, ended: bool, filed: bool) -> BookkeeperRun {
    BookkeeperRun {
        name: InstanceName::from(name),
        batch: batch.iter().copied().map(TicketId::from).collect(),
        model_started,
        ended,
        filed,
        failed_on_login: false,
        exit: None,
        ended_at: None,
        last_line: None,
    }
}

fn at_secs(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs)
}

#[test]
fn bookkeeper_failed_after_one_empty_run() {
    let mut empty = run("bookkeeper 2", &[7], true, true, false);
    empty.last_line = Some("no token".to_owned());
    let runs = [run("bookkeeper 1", &[7], true, true, true), empty];
    let failure = failed(&runs, None).expect("failed");
    assert_eq!(failure.run, InstanceName::from("bookkeeper 2"));
    assert_eq!(failure.last_line.as_deref(), Some("no token"));
    // A launch refused before a model started counts the same.
    let refused = [run("bookkeeper 3", &[7], false, true, false)];
    assert!(failed(&refused, None).is_some());
    // A run that has not ended, or a newest run that filed, is no failure.
    assert_eq!(
        failed(&[run("bookkeeper 4", &[7], true, false, false)], None),
        None
    );
    let filed = [
        run("bookkeeper 1", &[7], true, true, false),
        run("bookkeeper 2", &[7], true, true, true),
    ];
    assert_eq!(failed(&filed, None), None);
}

#[test]
fn bookkeeper_not_failed_after_a_newer_resume() {
    let mut empty = run("bookkeeper 1", &[7], true, true, false);
    empty.ended_at = Some(at_secs(100));
    let runs = [empty];
    assert!(failed(&runs, Some(at_secs(50))).is_some());
    assert_eq!(failed(&runs, Some(at_secs(100))), None);
    assert_eq!(failed(&runs, Some(at_secs(200))), None);
}

#[test]
fn bookkeeper_left_twice_names_the_question() {
    let open = [TicketId::from(7), TicketId::from(8)];
    let runs = [
        run("bookkeeper 1", &[7, 8], true, true, true),
        run("bookkeeper 2", &[7], true, true, true),
        run("bookkeeper 3", &[8], true, true, false),
    ];
    assert_eq!(left_twice(&runs, &open), vec![TicketId::from(7)]);
    assert_eq!(left_twice(&runs, &[]), Vec::new());
}

#[test]
fn run_that_filed_something_is_not_empty() {
    let open = [TicketId::from(7), TicketId::from(8)];
    let runs = [
        run("bookkeeper 1", &[7, 8], true, true, false),
        run("bookkeeper 2", &[7, 8], true, true, true),
    ];
    assert!(!runs[1].empty());
    assert_eq!(did_not_run(&runs, &open), Vec::new());
    let runs = [
        run("bookkeeper 1", &[7, 8], true, true, false),
        run("bookkeeper 2", &[7, 8], true, true, true),
        run("bookkeeper 3", &[7], true, true, false),
    ];
    assert_eq!(
        did_not_run(&runs, &open),
        vec![(
            TicketId::from(7),
            vec![
                InstanceName::from("bookkeeper 1"),
                InstanceName::from("bookkeeper 3")
            ]
        )]
    );
}

#[test]
fn launch_refused_before_a_model_started_is_not_a_run() {
    let open = [TicketId::from(7)];
    let refused = [
        run("bookkeeper 1", &[7], false, true, false),
        run("bookkeeper 2", &[7], true, true, false),
    ];
    assert!(!refused[0].empty());
    assert_eq!(did_not_run(&refused, &open), Vec::new());
    // A run that has not ended is not empty yet.
    let going = [
        run("bookkeeper 1", &[7], true, true, false),
        run("bookkeeper 2", &[7], true, false, false),
    ];
    assert_eq!(did_not_run(&going, &open), Vec::new());
    // A question no longer open is not named.
    let both = [
        run("bookkeeper 1", &[7], true, true, false),
        run("bookkeeper 2", &[7], true, true, false),
    ];
    assert_eq!(did_not_run(&both, &[]), Vec::new());
    assert_eq!(did_not_run(&both, &open).len(), 1);
}
