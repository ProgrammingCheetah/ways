//! Every earlier ruling, read fast, and the version's questions (design 0.6.2, M5, D2 and D14).
//!
//! The rulings are kept in zaf's cache, `<state>/cache/rulings.jsonl` (I8): a header line with
//! the version it was built for and `read_to`, the newest time the board gave, then one hashed
//! line per ruled question. The cache is never a source: a line whose hash fails, a file that
//! does not read, or a batch of another version rebuilds it whole from the board.
//!
//! The file's shape is zaf's own (I8), never a contract: the serde shapes below mirror the
//! domain's and live here alone, so the domain carries no cache format.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::app::chair::ReleaseVersion;
use crate::composition::Composition;
use crate::domain::{
    InstanceName, QuestionText, Replan, RuledQuestion, RulingBy, RulingRecord, RulingText,
    ScopeLine, TicketId, of_version,
};
use crate::ports::{Board, PortError};

/// The cache's file under the state folder.
const CACHE_FILE: &str = "cache/rulings.jsonl";

/// How far each read reaches back before `read_to`, so a clock that runs slow loses nothing.
const OVERLAP: Duration = Duration::from_secs(10 * 60);

/// How old a cache may grow before a read rebuilds it whole, so a deleted ruling drops out.
const MAX_AGE: Duration = Duration::from_secs(10 * 60);

/// The shape of the file; another one rebuilds it.
const SHAPE: u32 = 1;

/// Every ruled question of the project's board, read through the rulings cache for `version`:
/// what the board changed since the cache's `read_to`, less ten minutes, added to what the cache
/// holds, an edited ruling replacing its question's line. Every board lists a question's first
/// ruling comment alone (`Board::rulings`), never a later marked one, so a line is replaced only
/// by its own ruling again: a repeat of the overlap, or an edit. In question order.
///
/// Interface: `rulings.cached`, `pub fn rulings(composition: &Composition, version:
/// &ReleaseVersion) -> Result<Vec<RuledQuestion>, PortError>`.
pub fn rulings(
    composition: &Composition,
    version: &ReleaseVersion,
) -> Result<Vec<RuledQuestion>, PortError> {
    let board = composition
        .board()
        .map_err(|error| PortError::Unavailable(format!("the board is not set up: {error}")))?;
    read_cached(board.as_ref(), &composition.state_dir(), version)
}

/// [`rulings`] over `board`, the cache in the state folder `state_dir`: for a caller that holds
/// the board and the state folder, not the composition (the tick's steps, the chair's facts).
///
/// # Errors
///
/// A board that cannot list its rulings, or a cache that cannot be written.
pub fn read_cached(
    board: &dyn Board,
    state_dir: &Path,
    version: &ReleaseVersion,
) -> Result<Vec<RuledQuestion>, PortError> {
    read_through(
        board,
        &state_dir.join(CACHE_FILE),
        version,
        SystemTime::now(),
    )
}

/// [`rulings`] over `board` with the cache at `file`.
fn read_through(
    board: &dyn Board,
    file: &Path,
    version: &ReleaseVersion,
    now: SystemTime,
) -> Result<Vec<RuledQuestion>, PortError> {
    let cache = match load(file) {
        Some(cache) if cache.version == *version && is_fresh(&cache, now) => Some(cache),
        _ => None,
    };
    let since = cache
        .as_ref()
        .and_then(|cache| cache.read_to)
        .map(|read_to| {
            read_to
                .checked_sub(OVERLAP)
                .unwrap_or(SystemTime::UNIX_EPOCH)
        });
    let fetched = board.rulings(since)?;
    let (mut lines, read_to, built_at) = match (cache, since) {
        (Some(cache), Some(_)) => (cache.lines, cache.read_to, cache.built_at),
        // No cache, another version's, a stale one, or one the board never gave a time: the
        // read was whole, built now.
        _ => (Vec::new(), None, Some(now)),
    };
    let read_to = fetched
        .iter()
        .filter_map(|ruled| ruled.at)
        .chain(read_to)
        .max();
    for ruled in fetched {
        match lines
            .iter_mut()
            .find(|line| line.question == ruled.question)
        {
            Some(line) => *line = ruled,
            None => lines.push(ruled),
        }
    }
    lines.sort_by_key(|line| line.question);
    let cache = Cache {
        version: version.clone(),
        read_to,
        built_at,
        lines,
    };
    store(file, &cache).map_err(|error| {
        PortError::Unavailable(format!(
            "the rulings cache {} cannot be written: {error}",
            file.display()
        ))
    })?;
    Ok(cache.lines)
}

/// Whether `cache` was built within [`MAX_AGE`] of `now`; one with no `built_at`, or built in
/// the future, is stale and rebuilt whole.
fn is_fresh(cache: &Cache, now: SystemTime) -> bool {
    cache
        .built_at
        .and_then(|built_at| now.duration_since(built_at).ok())
        .is_some_and(|age| age <= MAX_AGE)
}

/// The cache as it reads.
struct Cache {
    version: ReleaseVersion,
    read_to: Option<SystemTime>,
    built_at: Option<SystemTime>,
    lines: Vec<RuledQuestion>,
}

/// The file's first line.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    shape: u32,
    version: ReleaseVersion,
    read_to: Option<SystemTime>,
    /// When the cache was last built whole; a header without it reads as stale.
    #[serde(default)]
    built_at: Option<SystemTime>,
}

/// One ruled question's line: the hash of its content, then the content.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    hash: String,
    ruled: Ruled,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ruled {
    question: TicketId,
    raised_on: Option<TicketId>,
    asked: QuestionText,
    text: RulingText,
    by: Option<InstanceName>,
    replan: Option<(TicketId, ScopeLine)>,
    at: Option<SystemTime>,
}

impl From<&RuledQuestion> for Ruled {
    fn from(ruled: &RuledQuestion) -> Self {
        Self {
            question: ruled.question,
            raised_on: ruled.raised_on,
            asked: ruled.asked.clone(),
            text: ruled.ruling.text.clone(),
            by: match &ruled.ruling.by {
                RulingBy::Engineer => None,
                RulingBy::Bookkeeper(name) => Some(name.clone()),
            },
            replan: ruled
                .ruling
                .replan
                .as_ref()
                .map(|replan| (replan.epic, replan.scope.clone())),
            at: ruled.at,
        }
    }
}

impl From<Ruled> for RuledQuestion {
    fn from(ruled: Ruled) -> Self {
        Self {
            question: ruled.question,
            raised_on: ruled.raised_on,
            asked: ruled.asked,
            ruling: RulingRecord {
                text: ruled.text,
                by: ruled.by.map_or(RulingBy::Engineer, RulingBy::Bookkeeper),
                replan: ruled.replan.map(|(epic, scope)| Replan { epic, scope }),
            },
            at: ruled.at,
        }
    }
}

/// The hex SHA-256 of a line's content, as the content serializes.
fn hash_of(ruled: &Ruled) -> Option<String> {
    let text = serde_json::to_string(ruled).ok()?;
    let digest = Sha256::digest(text.as_bytes());
    Some(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The cache at `file`; none when it is missing, does not read, is of another shape, or any line
/// fails its hash.
fn load(file: &Path) -> Option<Cache> {
    let text = fs::read_to_string(file).ok()?;
    let mut rows = text.lines();
    let header: Header = serde_json::from_str(rows.next()?).ok()?;
    if header.shape != SHAPE {
        return None;
    }
    let lines = rows
        .map(|row| {
            let line: Line = serde_json::from_str(row).ok()?;
            (hash_of(&line.ruled)? == line.hash).then(|| RuledQuestion::from(line.ruled))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Cache {
        version: header.version,
        read_to: header.read_to,
        built_at: header.built_at,
        lines,
    })
}

/// Writes `cache` to `file` whole, through a temporary file renamed over it.
fn store(file: &Path, cache: &Cache) -> io::Result<()> {
    let invalid = |error: serde_json::Error| io::Error::new(io::ErrorKind::InvalidData, error);
    let mut text = serde_json::to_string(&Header {
        shape: SHAPE,
        version: cache.version.clone(),
        read_to: cache.read_to,
        built_at: cache.built_at,
    })
    .map_err(invalid)?;
    text.push('\n');
    for ruled in &cache.lines {
        let ruled = Ruled::from(ruled);
        let hash = hash_of(&ruled)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "a line does not hash"))?;
        text.push_str(&serde_json::to_string(&Line { hash, ruled }).map_err(invalid)?);
        text.push('\n');
    }
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let temp = temp_of(file);
    fs::File::create(&temp).and_then(|mut out| out.write_all(text.as_bytes()))?;
    fs::rename(&temp, file).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}

/// The temporary file `file` is written through, one per process.
fn temp_of(file: &Path) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    file.with_file_name(name)
}

/// The questions of `version`, open or ruled, in issue order and each once: every question
/// ticket raised on one of the version's open epics, by its body's `Release:` line, or on a task
/// of one, closed tasks included (D2). Any other question stays the Engineer's. Which of them
/// wait for a batch is the batch rule's to say, not this list's.
///
/// Interface: `version.questions`, `pub fn version_questions(board: &dyn Board, version:
/// &ReleaseVersion) -> Result<Vec<TicketId>, PortError>`.
pub fn version_questions(
    board: &dyn Board,
    version: &ReleaseVersion,
) -> Result<Vec<TicketId>, PortError> {
    let epics = board.epics()?;
    let mut questions = Vec::new();
    for epic in of_version(&epics, version.as_str()) {
        let raised_on = std::iter::once(epic.id).chain(epic.tasks.iter().map(|task| task.number));
        for ticket in raised_on {
            questions.extend(
                board
                    .questions_on(ticket)?
                    .into_iter()
                    .map(|(question, _)| question.id),
            );
        }
    }
    questions.sort();
    questions.dedup();
    Ok(questions)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::domain::{Instance, Ticket, TicketState};
    use crate::fakes::FakeBoard;
    use crate::ports::{ClaimOutcome, ClaimRecord, NewQuestion};

    /// A board that answers `rulings(since)` from the rulings it holds, each as of its time, and
    /// keeps every `since` it was asked; every other call is refused.
    #[derive(Default)]
    struct Rulings {
        held: RefCell<Vec<RuledQuestion>>,
        asked: RefCell<Vec<Option<SystemTime>>>,
    }

    impl Rulings {
        fn rule(&self, question: u64, text: &str, at: u64) {
            let mut held = self.held.borrow_mut();
            held.retain(|ruled| ruled.question != ticket(question));
            held.push(ruled(question, text, at));
        }

        fn delete(&self, question: u64) {
            self.held
                .borrow_mut()
                .retain(|ruled| ruled.question != ticket(question));
        }

        fn last_since(&self) -> Option<SystemTime> {
            *self.asked.borrow().last().expect("the board was read")
        }
    }

    fn refused<T>() -> Result<T, PortError> {
        Err(PortError::Unavailable("not this double's".into()))
    }

    impl Board for Rulings {
        fn ready(&self) -> Result<Vec<Ticket>, PortError> {
            refused()
        }
        fn task(&self, _: TicketId) -> Result<Ticket, PortError> {
            refused()
        }
        fn claim(&self, _: TicketId, _: &Instance) -> Result<ClaimOutcome, PortError> {
            refused()
        }
        fn heartbeat(&self, _: TicketId, _: &Instance) -> Result<(), PortError> {
            refused()
        }
        fn claims(&self) -> Result<Vec<ClaimRecord>, PortError> {
            refused()
        }
        fn release(&self, _: TicketId, _: &Instance) -> Result<(), PortError> {
            refused()
        }
        fn set_state(&self, _: TicketId, _: TicketState) -> Result<(), PortError> {
            refused()
        }
        fn comment(&self, _: TicketId, _: &str) -> Result<(), PortError> {
            refused()
        }
        fn report(&self, _: TicketId, _: &Instance, _: &str) -> Result<(), PortError> {
            refused()
        }
        fn questions(&self) -> Result<Vec<Ticket>, PortError> {
            refused()
        }
        fn open_question(&self, _: &NewQuestion) -> Result<TicketId, PortError> {
            refused()
        }
        fn record_ruling(
            &self,
            _: TicketId,
            _: &RulingRecord,
        ) -> Result<Option<TicketId>, PortError> {
            refused()
        }
        fn rulings(&self, since: Option<SystemTime>) -> Result<Vec<RuledQuestion>, PortError> {
            self.asked.borrow_mut().push(since);
            Ok(self
                .held
                .borrow()
                .iter()
                .filter(|ruled| since.is_none_or(|since| ruled.at.is_some_and(|at| at >= since)))
                .cloned()
                .collect())
        }
    }

    fn ticket(number: u64) -> TicketId {
        number.to_string().parse().expect("a ticket number")
    }

    fn time(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn ruled(question: u64, text: &str, at: u64) -> RuledQuestion {
        RuledQuestion {
            question: ticket(question),
            raised_on: Some(ticket(question + 1000)),
            asked: QuestionText::from(format!("question {question}?").as_str()),
            ruling: RulingRecord {
                text: RulingText::from(text),
                by: RulingBy::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #1835")),
                replan: Some(Replan {
                    epic: ticket(1835),
                    scope: ScopeLine::from("the cache"),
                }),
            },
            at: Some(time(at)),
        }
    }

    fn texts(rulings: &[RuledQuestion]) -> Vec<(u64, &str)> {
        rulings
            .iter()
            .map(|ruled| (ruled.question.get(), ruled.ruling.text.as_str()))
            .collect()
    }

    fn version(text: &str) -> ReleaseVersion {
        ReleaseVersion::from(text)
    }

    struct Scene {
        _dir: tempfile::TempDir,
        file: PathBuf,
        board: Rulings,
        now: std::cell::Cell<SystemTime>,
    }

    fn scene() -> Scene {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join(CACHE_FILE);
        Scene {
            _dir: dir,
            file,
            board: Rulings::default(),
            now: std::cell::Cell::new(time(1_000_000)),
        }
    }

    impl Scene {
        fn read(&self, at: &str) -> Vec<RuledQuestion> {
            read_through(&self.board, &self.file, &version(at), self.now.get())
                .expect("the rulings read")
        }

        fn pass(&self, secs: u64) {
            self.now.set(self.now.get() + Duration::from_secs(secs));
        }
    }

    #[test]
    fn rulings_cache_reads_only_what_changed_since_with_an_overlap() {
        let scene = scene();
        scene.board.rule(7, "seven", 10_000);
        scene.board.rule(3, "three", 20_000);

        let first = scene.read("0.6.2");
        assert_eq!(scene.board.last_since(), None, "an empty cache reads whole");
        assert_eq!(texts(&first), [(3, "three"), (7, "seven")]);

        // A ruling within the overlap: the next read gives the newest again, and it is one line.
        scene.board.rule(9, "nine", 20_100);
        let second = scene.read("0.6.2");
        assert_eq!(scene.board.last_since(), Some(time(20_000 - 600)));
        assert_eq!(texts(&second), [(3, "three"), (7, "seven"), (9, "nine")]);

        let third = scene.read("0.6.2");
        assert_eq!(scene.board.last_since(), Some(time(20_100 - 600)));
        assert_eq!(third, second, "the overlap's repeats are dropped");
        let text = fs::read_to_string(&scene.file).expect("the cache is written");
        assert_eq!(text.lines().count(), 4, "a header and three lines:\n{text}");
    }

    #[test]
    fn rulings_cache_rebuilds_on_a_bad_line() {
        let scene = scene();
        scene.board.rule(3, "three", 20_000);
        scene.board.rule(7, "seven", 10_000);
        scene.read("0.6.2");

        let text = fs::read_to_string(&scene.file).expect("the cache is written");
        fs::write(&scene.file, text.replacen("\"seven\"", "\"forged\"", 1)).expect("tampered");
        let rulings = scene.read("0.6.2");
        assert_eq!(
            scene.board.last_since(),
            None,
            "a line whose hash fails rebuilds"
        );
        assert_eq!(texts(&rulings), [(3, "three"), (7, "seven")]);

        fs::write(&scene.file, "not json\n").expect("broken");
        let rulings = scene.read("0.6.2");
        assert_eq!(
            scene.board.last_since(),
            None,
            "a file that does not read rebuilds"
        );
        assert_eq!(texts(&rulings), [(3, "three"), (7, "seven")]);

        scene.read("0.6.2");
        assert_eq!(
            scene.board.last_since(),
            Some(time(20_000 - 600)),
            "the rebuilt file reads again"
        );
    }

    #[test]
    fn rulings_cache_rebuilds_for_a_new_version() {
        let scene = scene();
        scene.board.rule(3, "three", 20_000);
        scene.read("0.6.2");
        scene.read("0.6.2");
        assert_eq!(scene.board.last_since(), Some(time(20_000 - 600)));

        let rulings = scene.read("0.6.3");
        assert_eq!(
            scene.board.last_since(),
            None,
            "another version reads whole"
        );
        assert_eq!(texts(&rulings), [(3, "three")]);
        let header = fs::read_to_string(&scene.file).expect("the cache is written");
        assert!(
            header.starts_with(r#"{"shape":1,"version":"0.6.3","#),
            "the header names the new version: {header}"
        );
    }

    #[test]
    fn rulings_cache_drops_a_deleted_ruling_on_rebuild() {
        let scene = scene();
        scene.board.rule(3, "three", 20_000);
        scene.board.rule(7, "seven", 10_000);
        scene.read("0.6.2");

        scene.board.delete(7);
        assert_eq!(
            texts(&scene.read("0.6.2")),
            [(3, "three"), (7, "seven")],
            "a read since cannot see a deletion"
        );
        let rulings = scene.read("0.6.3");
        assert_eq!(texts(&rulings), [(3, "three")], "a rebuild drops it");
    }

    #[test]
    fn rulings_cache_read_to_is_the_newest_comment() {
        let scene = scene();
        scene.board.rule(3, "three", 20_000);
        scene.board.rule(7, "seven", 30_000);
        scene.board.rule(9, "nine", 10_000);
        scene.read("0.6.2");
        scene.read("0.6.2");
        assert_eq!(scene.board.last_since(), Some(time(30_000 - 600)));
        scene.board.rule(5, "five", 25_000);
        scene.read("0.6.2");
        scene.read("0.6.2");
        assert_eq!(
            scene.board.last_since(),
            Some(time(30_000 - 600)),
            "an older comment does not pull read_to back"
        );
    }

    #[test]
    fn rulings_cache_rebuilds_after_ten_minutes_dropping_a_deleted_ruling() {
        let scene = scene();
        scene.board.rule(3, "three", 20_000);
        scene.board.rule(7, "seven", 10_000);
        scene.read("0.6.2");
        scene.board.delete(7);
        scene.pass(600);
        assert_eq!(
            texts(&scene.read("0.6.2")).len(),
            2,
            "ten minutes is not over"
        );
        scene.pass(1);
        let rulings = scene.read("0.6.2");
        assert_eq!(
            scene.board.last_since(),
            None,
            "over ten minutes reads whole"
        );
        assert_eq!(texts(&rulings), [(3, "three")]);
        scene.read("0.6.2");
        assert_eq!(scene.board.last_since(), Some(time(20_000 - 600)));
    }

    #[test]
    fn rulings_cache_without_built_at_rebuilds() {
        let scene = scene();
        scene.board.rule(3, "three", 20_000);
        scene.read("0.6.2");
        let text = fs::read_to_string(&scene.file).expect("the cache is written");
        let (header, rest) = text.split_once('\n').expect("a header");
        let (cut, _) = header.split_once(",\"built_at\"").expect("a built_at");
        fs::write(&scene.file, format!("{cut}}}\n{rest}")).expect("an old cache");
        scene.board.rule(8, "eight", 100);
        let rulings = scene.read("0.6.2");
        assert_eq!(scene.board.last_since(), None, "no built_at reads whole");
        assert_eq!(texts(&rulings), [(3, "three"), (8, "eight")]);
    }

    #[test]
    fn rulings_cache_sees_an_edited_ruling() {
        let scene = scene();
        scene.board.rule(3, "three", 20_000);
        scene.board.rule(7, "seven", 10_000);
        scene.read("0.6.2");

        scene.board.rule(7, "seven, edited", 30_000);
        let rulings = scene.read("0.6.2");
        assert_eq!(scene.board.last_since(), Some(time(20_000 - 600)));
        assert_eq!(texts(&rulings), [(3, "three"), (7, "seven, edited")]);
        assert_eq!(
            rulings[1],
            scene.board.held.borrow()[1],
            "the edit replaces the question's line whole"
        );
        let again = scene.read("0.6.2");
        assert_eq!(again, rulings, "and the cache keeps it");
    }

    /// A ticket for the in-memory board: `epic` names the epic a task is filed under.
    fn issue(number: u64, epic: Option<u64>, body: &str) -> Ticket {
        Ticket {
            id: ticket(number),
            epic: epic.map(ticket),
            title: format!("#{number}").as_str().into(),
            body: body.into(),
            state: None,
            url: "".into(),
            kind: None,
        }
    }

    #[test]
    fn version_questions_are_those_raised_on_its_epics_and_tasks() {
        let board = FakeBoard::default();
        for (epic, body) in [
            (10, "Release: 0.6.2\n\nThe cache."),
            (20, "Release: 0.6.3"),
            (30, "No release."),
        ] {
            board.add_epic(ticket(epic), "an epic");
            board.set_body(ticket(epic), body);
        }
        board.add_ticket(issue(11, Some(10), "a task"));
        board.add_ticket(issue(12, Some(10), "a closed task"));
        board.close(ticket(12));
        board.add_ticket(issue(21, Some(20), "another version's task"));
        board.add_ticket(issue(40, None, "a task under no epic"));
        for (question, on) in [
            (105, 11),
            (100, 10),
            (101, 11),
            (102, 12),
            (103, 21),
            (104, 30),
            (106, 40),
        ] {
            let body = format!("Raised on #{on}.\n\nWhy?");
            board.add_question(issue(question, None, &body));
        }
        board
            .record_ruling(ticket(101), &RulingRecord::engineer("So."))
            .expect("the ruling is recorded");

        let questions = version_questions(&board, &version("0.6.2")).expect("the questions read");
        assert_eq!(
            questions,
            [100, 101, 102, 105].map(ticket),
            "on the epic and its tasks, open or ruled, a closed task's too, in issue order"
        );
        let other = version_questions(&board, &version("0.6.3")).expect("the questions read");
        assert_eq!(other, [ticket(103)], "another version's are its own");
        let none = version_questions(&board, &version("0.7.0")).expect("the questions read");
        assert!(none.is_empty(), "a version with no epic has no questions");
    }
}
