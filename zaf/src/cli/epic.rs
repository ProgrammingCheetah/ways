//! `zaf epic list|show|sign|file|check|wait`: the open epics and where each stands, the Engineer's
//! signature, filing an epic of a version, and waiting on one.
//!
//! `wait <epic> [--minutes <n>]` (default 60, at least 1) blocks until a question on the epic or
//! its tasks waits on the Engineer, a problem shows (one naming the epic or its tasks, or a
//! project-wide one that appeared after the call began) or the epic is done; it prints what `show`
//! prints, each open question (`#<q> on #<t>: <text>`) and a line `returned: …` naming which,
//! and exits 0. With nothing by the minutes it prints `nothing yet` and exits 0; an epic that is
//! not open exits 1, a board that cannot be read on the first read exits 2.
//!
//! `list` prints one line per open epic, `#<n> <stage> <done> of <total>  <title>`, then for each
//! release whose objectives or design are due `release <v>: <phase> due` and the way on to the
//! chair ([`crate::app::release::WAY_ON`]), read as `zaf status` reads them; `show`
//! prints that line for one epic and then one indented line per task,
//! `#<t> <state> [<group>]  <title>`, and with `--more` a blank line and the epic's body. `sign`
//! prints `signed #<n> sha256:<hex>`, or `#<n> is already signed` when the signature holds the
//! body; it exits 1 inside an instance, inside Claude Code (`CLAUDECODE` set) or with no terminal
//! on stdin (`Sign in zaf's chair.`, before anything else is read), or for a ticket that is no
//! open epic. A new signature asks
//! the running scheduler for a tick; a request that cannot be written says so on stderr and
//! changes neither the signature nor the exit. `file` names the release by its number, ID or
//! label and writes its key; a name no release has exits 1. When that signature is the last one of its
//! version, at a terminal, outside an instance and without `--json`, it asks `Every epic of <v> is
//! signed. Start the build now? [Y/n]`: yes starts the build in a process of its own and exits as
//! `zaf spawn start` does (the epic still signed), no or closed input exits 0 as signing does.
//! When the release of that last signature has no number, `sign` asks nothing and, without
//! `--json`, ends with `all its epics are signed: give it its number in the chair, or
//! `zaf release number <key>``. `file --version <v> --title <t>` reads the body on
//! stdin and prints the new epic's id (the open epic's of that version and title, when there is
//! one); an empty title or body exits 1, as does a board that cannot file an epic.
//!
//! `check <epic>` prints the failures of the behaviours check and the `Done when:` check, one
//! line each (with `--json`, a list), and nothing on a pass. A pass exits 0; a failure, an epic
//! with no `Done when:` line and an epic not signed exit 1, each with its reason; a board that
//! fails exits 2.

use std::time::{Duration, Instant, SystemTime};

use serde_json::json;

use super::do_action::this_terminal;
use super::exit::{self, BACKEND, OK, REFUSED};
use super::json::{or_say, print_json};
use super::screen::{DefaultAnswer, Screen, ask_yes};
use super::seat::Seat;
use super::setup::as_instance;
use super::version_name;
use super::{Cli, EpicAction};
use crate::adapters::process;
use crate::app::actions::Terminal;
use crate::app::chair::gatherer::floor_of;
use crate::app::epic::check::{self, EpicCheckError as CheckError};
use crate::app::epic::wait::{self, Clock, ProjectGather, Waited};
use crate::app::epic::{self, EpicError, FileOutcome, SignGuard, SignOutcome};
use crate::app::releases::{Releases, ResolveError};
use crate::app::schedule::request;
use crate::app::versions::refuse_build;
use crate::composition::Composition;
use crate::domain::{Release, ReleaseVersion, Signature, TicketId};
use crate::ports::Board;

/// Whether a new signature may ask to start the build: the Engineer's own run (no instance),
/// at a terminal, with text output.
fn offers_build(json: bool, instance: bool, terminal: Terminal) -> bool {
    !json && !instance && terminal == Terminal::Present
}

/// Q5's question for `version`, as `zaf epic sign` and `zaf begin` ask it.
pub(super) fn build_question(version: &str) -> String {
    format!("Every epic of {version} is signed. Start the build now?")
}

/// Asks Q5 on the terminal and, on a yes, starts the build in a process of its own
/// ([`start_in_own_process`]). A no, or closed input, ends as signing does (0).
fn start_build(composition: &Composition, version: &str) -> u8 {
    let yes = ask_yes(
        &Screen::detect(),
        &build_question(version),
        DefaultAnswer::Yes,
        &mut std::io::stdin().lock(),
        &mut std::io::stdout().lock(),
    );
    if !yes {
        return OK;
    }
    start_in_own_process(composition, version)
}

/// Starts the build of `version` in a process of its own (`zaf spawn start`'s start, detached,
/// its record followed to its end) and not in this one (0.6.5 design E4, D17). The epic stays
/// signed whatever the start does; its exit is the start's.
fn start_in_own_process(composition: &Composition, version: &str) -> u8 {
    super::spawn_start::start_and_follow(composition, version, false, "epic sign")
}

#[cfg(test)]
mod start_tests {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use super::super::spawn_start::start_and_follow_with;
    use crate::app::schedule::lock::Holding;
    use crate::app::spawn::scheduler::{Launch, Processes};
    use crate::ports::Holder;

    #[derive(Default)]
    struct Fake {
        launched: Mutex<Vec<Launch>>,
    }

    impl Processes for Fake {
        fn program(&self) -> Result<PathBuf, String> {
            Ok(PathBuf::from("/usr/local/bin/zaf"))
        }
        fn scheduler(&self, _: &Path) -> Option<Holding> {
            None
        }
        fn terminate(&self, _: &Holder) {}
        fn detach(&self, launch: &Launch) -> Result<u32, String> {
            self.launched
                .lock()
                .expect("not poisoned")
                .push(launch.clone());
            Ok(5150)
        }
        fn ask_tick(&self, _: &Path) -> Result<Option<Holding>, String> {
            Ok(None)
        }
    }

    #[test]
    fn epic_sign_starts_the_build_in_its_own_process() {
        let fake = Fake::default();
        let mut followed = None;

        let code = start_and_follow_with(
            Path::new("/srv/ways"),
            "0.5.5",
            false,
            "epic sign",
            &fake,
            |pid| {
                followed = Some(pid);
                0
            },
        );

        assert_eq!(code, 0);
        let launched = fake.launched.lock().expect("not poisoned");
        assert_eq!(launched.len(), 1);
        assert_eq!(launched[0].args, ["spawn", "--watch", "--version", "0.5.5"]);
        assert_eq!(followed, Some(5150));
    }
}

/// What `zaf epic sign` ends with when every epic of the release `key`, which has no number, is
/// signed (D21).
fn number_way_on(key: &str) -> String {
    format!(
        "all its epics are signed: give it its number in the chair, or `zaf release number {key}`"
    )
}

/// The project's releases, as `zaf epic sign` reads them.
fn read_releases(composition: &Composition) -> Releases {
    let vcs = composition.vcs().ok();
    let forge = composition.forge().ok();
    Releases::read(
        composition.root(),
        composition.manifest(),
        &composition.state_dir(),
        vcs.as_deref(),
        forge.as_deref(),
    )
}

/// `zaf epic sign`'s reading of the [`Seat`]: a signature is the Engineer's word, so it is
/// refused where that word is.
trait Signing {
    /// Whether signing is refused here: inside Claude Code, or with no terminal on stdin. Only
    /// the Engineer's own terminal signs, and the chair signs too.
    fn refuses_signing(self) -> bool;
}

impl Signing for Seat {
    fn refuses_signing(self) -> bool {
        self.refuses_the_engineers_word()
    }
}

/// The least time between two reads of the board while `zaf epic wait` waits.
const WAIT_EVERY: Duration = Duration::from_secs(15);

/// The wall clock `zaf epic wait` waits by.
struct WallClock(Instant);

impl Clock for WallClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }

    fn sleep(&self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// `zaf epic wait <epic> [--minutes <n>]`: what ended the wait, printed as `epic show` and the
/// open questions and a line naming the reason (exit 0), or `nothing yet` (exit 0); an epic that
/// is not open exits 1, a board that cannot be read on the first read exits 2.
fn wait_verb(
    cli: &Cli,
    composition: &Composition,
    board: &dyn crate::ports::Board,
    epic: crate::domain::TicketId,
    minutes: u32,
) -> u8 {
    let path = cli.verb.path();
    let gather = ProjectGather {
        root: composition.root().to_owned(),
    };
    let every = WAIT_EVERY.max(floor_of(composition.manifest().board.kind));
    let limit = Duration::from_secs(u64::from(minutes) * 60);
    let bookkeeper_on = composition.bookkeeper_on();
    let clock = WallClock(Instant::now());
    let waited = match wait::wait(&gather, &clock, epic, limit, every, bookkeeper_on) {
        Ok(waited) => waited,
        Err(error @ wait::WaitError::NotAnEpic(_)) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return REFUSED;
        }
        Err(error @ wait::WaitError::Board(_)) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return BACKEND;
        }
    };
    let Waited::Returned {
        reason, questions, ..
    } = waited
    else {
        if cli.json {
            or_say(print_json(&json!({ "returned": "nothing_yet" })));
        } else {
            println!("nothing yet");
        }
        return OK;
    };
    // An epic closed since the first read is no open epic to show.
    let view = epic::show(board, epic).ok();
    if cli.json {
        or_say(print_json(
            &json!({ "returned": reason, "epic": view, "questions": questions }),
        ));
        return OK;
    }
    match &view {
        Some(view) => print!("{}", Screen::detect().draw(&view.lines())),
        None => println!("{epic} is closed"),
    }
    for question in &questions {
        println!("{}", crate::domain::printable(&question.render()));
    }
    println!("{}", reason.line());
    OK
}

/// A port shell serving the `Done when:` tests.
struct RootShell(Box<dyn crate::ports::Shell>);

impl crate::app::check::Shell for RootShell {
    fn run(
        &self,
        line: &crate::manifest::CommandLine,
    ) -> Result<crate::ports::GateRun, crate::ports::PortError> {
        self.0.run(line)
    }
}

/// `zaf epic check <epic>`: the failures of both checks, one line each (a list with `--json`),
/// nothing on a pass; exit 1 for a failure or a refusal, 2 for a board or a manifest that cannot
/// serve the check.
fn check_verb(
    cli: &Cli,
    composition: &Composition,
    board: &dyn crate::ports::Board,
    epic: crate::domain::TicketId,
) -> u8 {
    let path = cli.verb.path();
    let env = composition.project_env(None);
    let shell = RootShell(composition.tests_shell_in_with_env(composition.root(), &env));
    let tests = composition
        .manifest()
        .gate
        .as_ref()
        .and_then(|section| section.tests.as_ref());
    match check::check(board, epic, tests, &shell) {
        Ok(failures) => {
            if cli.json {
                or_say(print_json(&json!(failures)));
            } else {
                for line in &failures {
                    println!("{}", crate::domain::printable(line));
                }
            }
            if failures.is_empty() { OK } else { REFUSED }
        }
        Err(CheckError::Board(error)) => exit::fail(&path, &error),
        Err(error @ CheckError::NoTestsTemplate) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            REFUSED
        }
    }
}

/// Why `zaf epic file` filed nothing.
#[derive(Debug)]
enum FileError {
    /// The name given finds no release.
    Name(ResolveError),
    /// The filing was refused or failed.
    Epic(EpicError),
}

/// Files an epic of the release `name` names, or with `replace` gives that epic the text, the
/// release's key on its first line. Gives the outcome (`None` for a replacement) and the key.
fn file_named(
    board: &dyn Board,
    find: impl FnOnce(&str) -> Result<Release, ResolveError>,
    name: &str,
    replace: Option<TicketId>,
    title: &str,
    body: &str,
) -> Result<(Option<FileOutcome>, ReleaseVersion), FileError> {
    let key = version_name::key_of(name, find).map_err(FileError::Name)?;
    let outcome = match replace {
        Some(target) => epic::replace(board, target, key.as_ref(), title, body).map(|()| None),
        None => epic::file(board, key.as_ref(), title, body).map(Some),
    }
    .map_err(FileError::Epic)?;
    Ok((outcome, key))
}

/// Runs the verb.
pub fn run(cli: &Cli, action: &EpicAction) -> u8 {
    let path = cli.verb.path();
    if matches!(action, EpicAction::Sign { .. }) && Seat::here().refuses_signing() {
        crate::eprintln_zaf!("zaf {path}: Sign in zaf's chair.");
        return REFUSED;
    }
    if matches!(action, EpicAction::File { .. })
        && let Some(code) = exit::refuse_challenger_filing(&path)
    {
        return code;
    }
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let board = match composition.board() {
        Ok(board) => board,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    if let EpicAction::Wait { epic, minutes } = action {
        return wait_verb(cli, &composition, board.as_ref(), *epic, *minutes);
    }
    if let EpicAction::Check { epic } = action {
        return check_verb(cli, &composition, board.as_ref(), *epic);
    }
    let mut build: Option<String> = None;
    let done = match action {
        EpicAction::Wait { .. } => unreachable!("`wait` is run before this match"),
        EpicAction::Check { .. } => unreachable!("`check` is run before this match"),
        EpicAction::List => epic::list_with_due(board.as_ref(), |epics| {
            super::status::due_releases(&composition, epics)
        })
        .map(|list| {
            if cli.json {
                or_say(print_json(&json!(list.epics)));
            } else {
                print!("{}", Screen::detect().draw(&list.lines()));
            }
        }),
        EpicAction::Show { epic } => epic::show(board.as_ref(), *epic).map(|view| {
            if cli.json {
                or_say(print_json(&json!(view)));
            } else {
                let drawn = Screen::detect().draw(&view.lines());
                if cli.more {
                    println!("{drawn}\n{}", view.body.as_str().trim_end());
                } else {
                    print!("{drawn}");
                }
            }
        }),
        EpicAction::File {
            version,
            title,
            replace,
        } => {
            let body = match std::io::read_to_string(std::io::stdin()) {
                Ok(body) => body,
                Err(error) => {
                    crate::eprintln_zaf!("zaf {path}: reading the body on stdin: {error}");
                    return BACKEND;
                }
            };
            let filed = file_named(
                board.as_ref(),
                version_name::finder(&composition),
                version,
                *replace,
                title,
                &body,
            );
            match filed {
                Err(FileError::Name(error)) => return version_name::fail(&path, &error),
                Err(FileError::Epic(error)) => Err(error),
                Ok((outcome, key)) => {
                    // A replacement files nothing: the epic it names is the one printed.
                    let said = match (outcome, replace) {
                        (Some(outcome @ FileOutcome::Filed(_)), _) => {
                            Some((outcome.epic(), "filed"))
                        }
                        (Some(outcome), _) => Some((outcome.epic(), "already_filed")),
                        (None, target) => target.map(|target| (target, "replaced")),
                    };
                    if let Some((number, word)) = said {
                        if cli.json {
                            or_say(print_json(&json!({
                                "epic": number.get(),
                                "version": key.to_string(),
                                "outcome": word,
                            })));
                        } else {
                            println!("{number}");
                        }
                    }
                    Ok(())
                }
            }
        }
        EpicAction::Sign { epic } => {
            let ancestors = process::ancestors();
            let state_dir = composition.state_dir();
            let guard = SignGuard {
                state_dir: &state_dir,
                ancestors: &ancestors,
                alive: &process::alive,
            };
            epic::sign(board.as_ref(), *epic, &guard, SystemTime::now()).map(|outcome| {
                let (signed, hash, terse) = match &outcome {
                    SignOutcome::Signed(hash) => {
                        (true, hash, format!("signed {epic} sha256:{hash}"))
                    }
                    SignOutcome::AlreadySigned(hash) => {
                        (false, hash, format!("{epic} is already signed"))
                    }
                };
                if cli.json {
                    or_say(print_json(
                        &json!({ "epic": epic, "signed": signed, "sha256": hash.as_str() }),
                    ));
                } else {
                    println!("{terse}");
                }
                // A signed epic is planned at the next tick: the scheduler that runs is asked for
                // it now. With none, nothing is asked. A request that cannot be written is one
                // line on stderr; the epic stays signed and the exit is the signature's.
                if signed {
                    let who = format!("sign {epic}");
                    if let Err(not_asked) =
                        request::ask(&state_dir, &who, SystemTime::now(), &process::alive)
                    {
                        crate::eprintln_zaf!("zaf {path}: {}", not_asked.left_to_the_timer(&who));
                    }
                    // The last epic of its version signed: a release with no number is told how
                    // to get one; for any other the build is what the Engineer wants next, asked
                    // only where someone can answer. A board that cannot say changes nothing:
                    // the epic stays signed.
                    if !cli.json {
                        let signature = Signature {
                            hash: hash.clone(),
                            at: SystemTime::now(),
                        };
                        let selected = epic::build_ready(board.as_ref(), *epic, signature)
                            .ok()
                            .flatten();
                        if let Some(version) = selected {
                            let releases = read_releases(&composition);
                            if let Some(key) = epic::awaiting_number(&releases, &version) {
                                println!("{}", number_way_on(key.as_str()));
                            } else if let Some(why) = refuse_build(&composition, &version) {
                                // A release the start check refuses is not offered a build.
                                println!("{why}");
                            } else if offers_build(cli.json, as_instance(), this_terminal()) {
                                build = Some(version);
                            }
                        }
                    }
                }
            })
        }
    };
    match done {
        Ok(()) => match build {
            Some(version) => start_build(&composition, &version),
            None => OK,
        },
        Err(EpicError::Board(error)) => exit::fail(&path, &error),
        Err(
            error @ (EpicError::NotAnEpic(_)
            | EpicError::InsideInstance { .. }
            | EpicError::EmptyTitle
            | EpicError::EmptyBody
            | EpicError::BadVersion(_)
            | EpicError::NotReplaceable { .. }),
        ) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            REFUSED
        }
        Err(error @ EpicError::Runs(_)) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signing_is_refused_inside_claude_code_or_without_a_terminal() {
        let seat = |claude_code, stdin_terminal| Seat {
            claude_code,
            stdin_terminal,
        };
        assert!(seat(true, true).refuses_signing());
        assert!(seat(false, false).refuses_signing());
        assert!(seat(true, false).refuses_signing());
        assert!(!seat(false, true).refuses_signing());
    }
    use crate::app::epic::{EpicLine, EpicView};
    use crate::cli::screen::{code, strip_escapes};
    use crate::domain::screen::Meaning;
    use crate::domain::{EpicStage, TicketId};

    fn epic_line(number: u64, stage: EpicStage, void: bool, title: &str) -> EpicLine {
        EpicLine {
            number: TicketId::from(number),
            title: title.into(),
            stage,
            done: 1,
            total: 3,
            signature_void: void,
        }
    }

    fn lines() -> Vec<EpicLine> {
        vec![
            epic_line(1, EpicStage::Unsigned, false, "unsigned one"),
            epic_line(2, EpicStage::Done, false, "done one"),
            epic_line(3, EpicStage::Unsigned, true, "edited one"),
        ]
    }

    fn screen(colour: bool) -> Screen {
        Screen {
            colour,
            live: colour,
            rows: 24,
            columns: 80,
        }
    }

    fn painted(meaning: Meaning, word: &str) -> String {
        format!("\x1b[{}m{word}\x1b[0m", code(meaning))
    }

    #[test]
    fn the_coloured_list_stripped_is_the_plain_list() {
        let drawn: Vec<_> = lines().iter().map(EpicLine::line).collect();
        let on = screen(true).draw(&drawn);
        let off = screen(false).draw(&drawn);
        assert!(on.contains('\x1b'));
        assert!(!off.contains('\x1b'));
        assert_eq!(strip_escapes(&on), off);
        let today: String = lines()
            .iter()
            .map(|l| format!("{}\n", l.render()))
            .collect();
        assert_eq!(off, today);
    }

    #[test]
    fn the_stage_word_takes_its_meaning() {
        let drawn: Vec<_> = lines().iter().map(EpicLine::line).collect();
        let on = screen(true).draw(&drawn);
        let rows: Vec<&str> = on.lines().collect();
        assert!(rows[0].contains(&painted(Meaning::Waiting, "unsigned")));
        assert!(rows[1].contains(&painted(Meaning::Done, "done")));
        assert!(rows[2].contains(&painted(Meaning::Failed, "(edited since signed)")));
        assert!(rows[0].starts_with(&painted(Meaning::Noun, "#1")));
    }

    #[test]
    fn epic_file_by_label_writes_the_key_line() {
        let board = crate::fakes::FakeBoard::default();
        let key = "019b2f00-0000-7000-8000-000000000001";
        let find = |name: &str| match name {
            "Steadier build" => Ok(Release {
                key: ReleaseVersion::from(key),
                id: None,
                label: None,
                number: None,
                made: None,
                released_at: None,
                state: crate::domain::VersionState::Active,
            }),
            other => Err(ResolveError::NoSuchRelease(other.to_owned())),
        };
        let filing = |name| file_named(&board, find, name, None, "a title", "Goal: six.");

        let (outcome, written) = filing("Steadier build").expect("filed");

        let number = outcome.expect("a filing").epic();
        assert_eq!(written.to_string(), key);
        let body = epic::show(&board, number).expect("the epic").body;
        assert_eq!(
            body.as_str().trim_end(),
            format!("Release: {key}\n\nGoal: six.")
        );
        assert!(matches!(
            filing("Nightly"),
            Err(FileError::Name(ResolveError::NoSuchRelease(name))) if name == "Nightly"
        ));
    }

    #[test]
    fn a_title_cannot_move_the_terminal() {
        let hostile = epic_line(4, EpicStage::Signed, false, "a\x1b[2Jb\u{9b}c\r");
        let on = screen(true).draw(&[hostile.line()]);
        assert_eq!(on.matches('\x1b').count(), on.matches("\x1b[").count());
        assert!(!on.contains("\x1b[2J") && !on.contains('\u{9b}') && !on.contains('\r'));
        let view = EpicView {
            epic: hostile,
            tasks: Vec::new(),
            body: "".into(),
        };
        assert_eq!(
            strip_escapes(&screen(true).draw(&view.lines())),
            strip_escapes(&on)
        );
    }
}
