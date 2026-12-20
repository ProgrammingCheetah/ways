//! Three failed ticks in a row (design 0.6.3, E1 D4): the scheduler raises one escalated question
//! on the lowest-numbered open epic of the version it builds, marked `Ticks failed: <n>.`.
//!
//! The count is worked out from the trace's records ([`last_ticks`]) and never stored; the marker
//! keeps one open question per cause: while a question ending with it is open on the epic, no
//! second is raised. A tick that runs ends the count. With no board, nothing is raised and the
//! screens alone show the failures.

use super::{one_line, raise};
use crate::app::releases::Releases;
use crate::domain::schedule::{TickRecord, last_ticks};
use crate::domain::{
    Epic, Escalation, EscalationReason, Escalator, RulingText, TicketId, of_version,
};
use crate::ports::{Board, NewQuestion, PortError};

/// How many failed ticks in a row raise the question: the same three as "got nowhere".
pub const FAILED_TICKS_LIMIT: u32 = 3;

/// The opening of the question's marker.
const MARKER: &str = "Ticks failed: ";

/// Why the question is escalated at once: no model can fix what stops a tick.
pub const FAILED_TICKS_REASON: &str =
    "The scheduler's ticks keep failing before they place anything, and no model can fix that.";

/// The recommended answer.
pub const FAILED_TICKS_RECOMMENDED: &str =
    "Fix what stops the tick, as the sentence says, then rule this question.";

/// The question's marker, its last sentence: `Ticks failed: <n>.`
pub fn failed_ticks_marker(failed: u32) -> String {
    format!("{MARKER}{failed}.")
}

/// The question for `failed` ticks in a row, the last one stopping with `sentence`.
pub fn failed_ticks_question(failed: u32, sentence: &str) -> String {
    format!(
        "The scheduler's last {failed} ticks failed: {}. Fix it, then rule this question. {}",
        one_line(sentence).trim_end_matches('.'),
        failed_ticks_marker(failed)
    )
}

/// Whether `text` is a failed-ticks question: it ends with `Ticks failed: <n>.`
pub fn is_failed_ticks(text: &str) -> bool {
    text.trim()
        .strip_suffix('.')
        .and_then(|rest| rest.rsplit_once(MARKER))
        .is_some_and(|(_, count)| !count.is_empty() && count.chars().all(|c| c.is_ascii_digit()))
}

/// The epic the question goes on: the lowest-numbered open epic of the release keyed `key`.
fn epic_of<'a>(epics: &'a [Epic], key: &'a str) -> Option<&'a Epic> {
    of_version(epics, key)
        .filter(|epic| !epic.finished_done())
        .min_by_key(|epic| epic.id)
}

/// Raises and escalates the failed-ticks question when `records` (the trace's last ticks, oldest
/// first) end in [`FAILED_TICKS_LIMIT`] failed ticks or more, and gives its number. None when
/// fewer failed, when there is no `board`, when the release `version` names among `releases` has no
/// open epic, and when a failed-ticks question is open on that epic already. A board that fails is
/// the error.
pub fn escalate_failed_ticks(
    board: Option<&dyn Board>,
    releases: &Releases,
    version: &str,
    records: &[TickRecord],
) -> Result<Option<TicketId>, PortError> {
    let Some(board) = board else {
        return Ok(None);
    };
    let last = last_ticks(records);
    let Some(sentence) = last
        .last
        .as_ref()
        .and_then(|tick| tick.failure.as_ref())
        .filter(|_| last.failed_in_a_row >= FAILED_TICKS_LIMIT)
    else {
        return Ok(None);
    };
    let epics = board.epics()?;
    let key = releases.key_of(version);
    let Some(epic) = epic_of(&epics, key.as_str()) else {
        return Ok(None);
    };
    let open = board
        .questions_on(epic.id)?
        .iter()
        .any(|(question, ruling)| {
            ruling.is_none() && is_failed_ticks(NewQuestion::text_of(question))
        });
    if open {
        return Ok(None);
    }
    let escalation = Escalation {
        by: Escalator::Zaf,
        reason: EscalationReason::from(FAILED_TICKS_REASON),
        recommended: RulingText::from(FAILED_TICKS_RECOMMENDED),
        rests_on: Vec::new(),
    };
    let text = failed_ticks_question(last.failed_in_a_row, sentence.as_str());
    raise(board, epic.id, text, &escalation).map(Some)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::app::release::ReleaseFolder;
    use crate::composition::Composition;
    use crate::domain::schedule::TickFailure;
    use crate::domain::with_release;
    use crate::fakes::FakeBoard;

    const VERSION: &str = "0.6.3";

    fn tick(at: u64, failure: Option<&str>) -> TickRecord {
        TickRecord {
            at: UNIX_EPOCH + Duration::from_secs(at),
            failure: failure.map(TickFailure::from),
        }
    }

    fn failed(count: u64) -> Vec<TickRecord> {
        (1..=count)
            .map(|at| tick(at, Some("the runner is refused")))
            .collect()
    }

    /// A board with open epics #5 and #3 of the version, and #2 of another.
    fn board() -> FakeBoard {
        let board = FakeBoard::default();
        for (number, version) in [(5, VERSION), (3, VERSION), (2, "0.7.0")] {
            let id = TicketId::from(number);
            board.add_epic(id, "Epic");
            board.set_body(id, &with_release(version, "Goal."));
        }
        board
    }

    fn raised(board: &FakeBoard) -> Vec<String> {
        board
            .questions()
            .expect("questions")
            .iter()
            .map(|question| NewQuestion::text_of(question).to_owned())
            .collect()
    }

    #[test]
    fn third_failed_tick_raises_one_escalated_question() {
        let board = board();
        assert_eq!(
            escalate_failed_ticks(Some(&board), &Releases::default(), VERSION, &failed(2)),
            Ok(None)
        );
        assert!(raised(&board).is_empty());
        let question =
            escalate_failed_ticks(Some(&board), &Releases::default(), VERSION, &failed(3))
                .expect("raised")
                .expect("a question");
        let texts = raised(&board);
        assert_eq!(texts.len(), 1);
        assert!(texts[0].contains("The scheduler's last 3 ticks failed: the runner is refused."));
        assert!(texts[0].ends_with("Ticks failed: 3."));
        let on = board.questions_on(TicketId::from(3)).expect("on #3");
        assert_eq!(on.len(), 1, "on the lowest open epic of the version");
        let escalated = board.escalations().expect("escalations");
        assert!(
            escalated
                .iter()
                .any(|entry| entry.question == question && entry.open)
        );
    }

    #[test]
    fn failed_tick_question_is_not_raised_twice() {
        let board = board();
        let none = Releases::default();
        let first = escalate_failed_ticks(Some(&board), &none, VERSION, &failed(3)).expect("first");
        assert!(first.is_some());
        assert_eq!(
            escalate_failed_ticks(Some(&board), &none, VERSION, &failed(4)),
            Ok(None)
        );
        assert_eq!(raised(&board).len(), 1);
    }

    #[test]
    fn a_tick_that_runs_ends_the_count() {
        let board = board();
        let none = Releases::default();
        let mut records = failed(3);
        records.push(tick(4, None));
        assert_eq!(
            escalate_failed_ticks(Some(&board), &none, VERSION, &records),
            Ok(None)
        );
        records.push(tick(5, Some("again")));
        records.push(tick(6, Some("again")));
        assert_eq!(
            escalate_failed_ticks(Some(&board), &none, VERSION, &records),
            Ok(None)
        );
        assert!(raised(&board).is_empty());
    }

    #[test]
    fn failed_ticks_without_a_board_show_on_screens_only() {
        assert_eq!(
            escalate_failed_ticks(None, &Releases::default(), VERSION, &failed(5)),
            Ok(None)
        );
    }

    #[test]
    fn escalation_finds_the_epic_of_a_labelled_release_by_its_number() {
        const ID: &str = "01a3185c-5000-7bab-abab-abababababab";
        let dir = tempfile::tempdir().expect("a folder");
        std::fs::write(
            dir.path().join(".zaf.toml"),
            "[project]\nname = \"bookshelf\"\n\n\
             [board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n",
        )
        .expect("a manifest");
        let composition = Composition::load_with_home(dir.path(), None).expect("the project");
        let folder = ReleaseFolder::of(dir.path(), composition.manifest(), ID);
        folder.ensure().expect("a release folder");
        std::fs::write(
            folder.path().join("release.toml"),
            "label = \"Steadier build\"\nnumber = \"0.6.7\"\n",
        )
        .expect("the release file");
        let releases = Releases::read(
            dir.path(),
            composition.manifest(),
            &composition.state_dir(),
            None,
            None,
        );
        let board = FakeBoard::default();
        board.add_epic(TicketId::from(4), "Epic");
        board.set_body(TicketId::from(4), &with_release(ID, "Goal."));

        let question =
            escalate_failed_ticks(Some(&board), &releases, "0.6.7", &failed(3)).expect("raised");

        assert!(question.is_some());
        let on = board.questions_on(TicketId::from(4)).expect("on #4");
        assert_eq!(on.len(), 1);
    }
}
