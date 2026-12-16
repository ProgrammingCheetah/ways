//! Why the tick holds an epic, read for the screens (0.6.3 design D5): `zaf status`, the hub and
//! the chair show the hold behind the tick's own skip, so they cannot say otherwise.

use super::{EpicSkip, Snapshot, hold_facts, next_launch, replan_capped};
use crate::app::spawn::Questions;
use crate::domain::spawn::hold::{EpicFacts, EpicHold, epic_hold};
use crate::domain::{Epic, EpicStage, Instance, ReleaseVersion};

/// Why the tick holds `epic` now, `running` running: the hold behind [`next_launch`]'s skip, read
/// by [`epic_hold`] from the facts the tick read it from. None when the tick launches on it, or
/// skips it for what is no hold: unsigned, done, an instance on it, or its tasks built by their
/// phases. The tick needs only that a question is open on the epic; the hold names the question,
/// the lowest of those `questions` lists on the epic.
pub fn read_hold(
    epic: &Epic,
    snapshot: &Snapshot,
    questions: &Questions,
    running: &[Instance],
) -> Option<EpicHold> {
    let facts = |planned| hold_facts(epic, &snapshot.questioned, &snapshot.launched, planned);
    match next_launch(epic, snapshot, running).err()? {
        EpicSkip::Questioned => epic_hold(&EpicFacts {
            open_questions: questions
                .get(&epic.id)
                .into_iter()
                .flatten()
                .copied()
                .collect(),
            ..facts(false)
        }),
        EpicSkip::PlannedNothing | EpicSkip::PlanningFailed => {
            epic_hold(&facts(epic.stage() == EpicStage::Signed))
        }
        EpicSkip::VersionHeld => {
            let version = ReleaseVersion::from(epic.release()?);
            epic_hold(&EpicFacts {
                version_held_by: snapshot.version_holds.get(&version).copied(),
                ..facts(false)
            })
        }
        EpicSkip::ReplanCap => replan_capped(epic, &snapshot.launched, running)
            .map(|(_, runs)| EpicHold::ReplanCap { runs }),
        _ => None,
    }
}

/// A board, and run folders under `state_dir`, on which each hold holds one epic: #2 is
/// questioned (#9); on #3 planning ran once and filed nothing; on #4 planning failed twice; on #5
/// planning from rulings filed nothing three times; #6, of release 0.9.0, is questioned (#12),
/// raised after its planner's vocabulary refusal; #7, of the same release, is held by it.
#[cfg(test)]
pub(crate) fn every_hold(state_dir: &std::path::Path) -> crate::fakes::FakeBoard {
    use std::time::{Duration, SystemTime};

    use super::{PLANNING_ROLE, PlannedLaunch};
    use crate::app::plan::vocabulary_refused::{VocabularyRefused, write_vocabulary_refused};
    use crate::app::spawn::runs;
    use crate::domain::{InstanceNumber, RoleName, Signature, Ticket, TicketId, TicketState};
    use crate::fakes::FakeBoard;
    use crate::ports::{Board, Holder};

    let board = FakeBoard::default();
    let question = |number: u64, on: u64| {
        board.add_question(Ticket {
            id: TicketId::from(number),
            epic: None,
            title: "Which?".into(),
            body: format!("Raised on #{on}.\nWhich?").into(),
            state: Some(TicketState::Question),
            url: "".into(),
            kind: None,
        });
    };
    // A planning run on `epic` that ended with `exit`, reserved `number` minutes past the hour.
    let planned = |epic: u64, number: u32, exit: &str, from_ruling: bool| {
        let instance = Instance {
            role: RoleName::from(PLANNING_ROLE),
            epic: TicketId::from(epic),
            number: InstanceNumber::from(number),
        };
        let holder = Holder {
            pid: 4242,
            start: "1000".to_owned(),
        };
        let at = format!("2026-12-01T01:{number:02}:00Z");
        let dir =
            runs::reserve(state_dir, &PlannedLaunch { instance }, &holder, &at).expect("reserves");
        if from_ruling {
            runs::mark_from_ruling(&dir).expect("marks");
        }
        runs::finish(&dir, exit).expect("finishes");
        dir
    };
    for number in 2..=5 {
        board.add_signed_epic(TicketId::from(number), &format!("Epic {number}"));
    }
    question(9, 2);
    planned(3, 1, "0", false);
    planned(4, 2, "1", false);
    planned(4, 3, "1", false);
    for number in 4..=6 {
        planned(5, number, "0", true);
    }
    for number in [6, 7] {
        let id = TicketId::from(number);
        let body = crate::domain::with_release("0.9.0", "The epic.");
        board.add_epic(id, &format!("Epic {number}"));
        board.set_body(id, &body);
        let signature = Signature::of(&body.as_str().into(), SystemTime::UNIX_EPOCH);
        board.sign(id, &signature).expect("signs");
    }
    let refused_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let refusing = planned(6, 7, "0", false);
    let record = VocabularyRefused {
        version: "0.9.0".into(),
        at: refused_at,
        refusal: "unknown name".to_owned(),
    };
    write_vocabulary_refused(&refusing, &record).expect("the refusal");
    question(12, 6);
    board.set_opened_at(TicketId::from(12), refused_at);
    board
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::TicketId;

    /// Each epic of [`every_hold`] is held as the tick reads it, and nothing else.
    #[test]
    fn every_hold_is_read_as_the_tick_reads_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let board = every_hold(dir.path());
        let runs = crate::app::spawn::runs::read_all(dir.path()).expect("runs");
        let epics = crate::ports::Board::epics(&board).expect("epics");
        let questions = crate::ports::Board::questions(&board).expect("questions");

        let holds = crate::app::spawn::epic_holds(&board, &runs, &epics, &questions, &|_| false)
            .expect("holds");

        let id = TicketId::from;
        assert_eq!(
            holds.into_iter().collect::<Vec<_>>(),
            [
                (id(2), EpicHold::Questioned(id(9))),
                (
                    id(3),
                    EpicHold::PlannedNothing {
                        runs: 1,
                        said: None,
                    }
                ),
                (id(4), EpicHold::PlanningFailed { runs: 2 }),
                (id(5), EpicHold::ReplanCap { runs: 3 }),
                (id(6), EpicHold::Questioned(id(12))),
                (
                    id(7),
                    EpicHold::VersionHeld {
                        by: id(6),
                        question: id(12),
                    }
                ),
            ]
        );
    }

    /// The hold carries the last message of the newest planning run, not of an earlier one.
    #[test]
    fn planned_nothing_carries_the_planners_last_message() {
        let dir = tempfile::tempdir().expect("tempdir");
        let board = every_hold(dir.path());
        let epic = TicketId::from(3);
        let report = |run: &std::path::Path, text: &str| {
            std::fs::write(run.join(crate::app::spawn::REPORT_FILE), text).expect("report");
        };
        let earlier = crate::app::spawn::runs::read_all(dir.path())
            .expect("runs")
            .into_iter()
            .find(|run| run.instance().is_some_and(|i| i.epic == epic))
            .expect("the planner's run");
        report(&earlier.dir, "An earlier message.\n");
        let instance = Instance {
            role: crate::domain::RoleName::from(super::super::PLANNING_ROLE),
            epic,
            number: crate::domain::InstanceNumber::from(8),
        };
        let holder = crate::ports::Holder {
            pid: 4243,
            start: "1000".to_owned(),
        };
        let later = crate::app::spawn::runs::reserve(
            dir.path(),
            &super::super::PlannedLaunch { instance },
            &holder,
            "2026-12-01T01:08:00Z",
        )
        .expect("reserves");
        crate::app::spawn::runs::finish(&later, "0").expect("finishes");
        report(&later, "I read the design.\nThere is nothing to plan.\n\n");

        let runs = crate::app::spawn::runs::read_all(dir.path()).expect("runs");
        let epics = crate::ports::Board::epics(&board).expect("epics");
        let questions = crate::ports::Board::questions(&board).expect("questions");
        let holds = crate::app::spawn::epic_holds(&board, &runs, &epics, &questions, &|_| false)
            .expect("holds");

        assert_eq!(
            holds.get(&epic),
            Some(&EpicHold::PlannedNothing {
                runs: 2,
                said: Some("There is nothing to plan.".to_owned()),
            })
        );
    }

    /// A planning run that still runs is no hold: the tick waits for it.
    #[test]
    fn a_running_planner_is_no_hold() {
        let dir = tempfile::tempdir().expect("tempdir");
        let board = every_hold(dir.path());
        let holder = crate::ports::Holder {
            pid: 4243,
            start: "1000".to_owned(),
        };
        let instance = Instance {
            role: crate::domain::RoleName::from(super::super::PLANNING_ROLE),
            epic: TicketId::from(3),
            number: crate::domain::InstanceNumber::from(8),
        };
        let launch = super::super::PlannedLaunch { instance };
        crate::app::spawn::runs::reserve(dir.path(), &launch, &holder, "2026-12-01T01:08:00Z")
            .expect("reserves");
        let runs = crate::app::spawn::runs::read_all(dir.path()).expect("runs");
        let epics = crate::ports::Board::epics(&board).expect("epics");
        let questions = crate::ports::Board::questions(&board).expect("questions");

        let holds = crate::app::spawn::epic_holds(&board, &runs, &epics, &questions, &|_| true)
            .expect("holds");

        assert_eq!(holds.get(&TicketId::from(3)), None, "{holds:?}");
    }
}
