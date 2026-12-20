//! `zaf begin --version <name>`: the Engineer's start of a release, named by its number, ID or
//! label and passed on by its key; a name no release has is refused (exit 1), naming New Release,
//! and starts nothing.
//!
//! Exit 2 with one sentence inside an instance or where stdin or stdout is no terminal; with a
//! phase (objectives or design) due, the action of that name runs on the terminal with the phase
//! environment. When it ends with 0 the phase's output is checked (exit 1 naming what is missing)
//! and, when it passes and its document is not signed, the Engineer is asked `Sign it? ... [Y/n]`:
//! `y` signs and goes on to what is due next in the same run, anything else says the document is
//! not signed and exits 1. Before a session the screen draws the release's five stages (the
//! begin mock) and asks `Open it? [Y/n]`; `n` changes nothing and exits 0. `--json` draws none of
//! it. At the build stage (every open epic signed, one not done) it draws the stages with the
//! last marked and asks `Every epic of <v> is signed. Start the build now? [Y/n]`: yes becomes
//! `zaf spawn --watch --version <v>` in place, no or closed input prints that command and exits
//! 0. An action that ends with another code exits 1 printing it; one that
//! never ran (no such action) exits 2. With `--phase understanding|objectives|design` that
//! phase's shell opens even when it is not due (objectives are refused, exit 2, while neither
//! they nor the Understanding is signed; design, while the objectives are not signed), and
//! runs through the same run, check and sign steps. With nothing due, exit 0 printing each open epic of the
//! version with its stage and, for one not signed, `zaf epic sign <id>`; while one is not signed
//! (the epics stage) the screen draws the five stages, each epic with its read and sign commands
//! and the spawn line (the begin mock) instead; `--json` keeps its keys. At the built stage (every
//! open epic of the version done) it draws the five stages done, runs the action `release-open` for
//! the release pull request (in isolated mode, the delivery: the one `open_release`, 0.6.1 D7) and
//! prints it with New Release as the next step; a release that is refused or fails prints its
//! sentence and exits 1 or 2.
//!
//! `zaf begin ready` is what a phase's session runs once it judges its document done: it writes the
//! file `ZAF_READY` names (the chair watches for it and ends the session), exit 0 printing nothing;
//! exit 1 with one sentence when `ZAF_READY` is unset or names no `.ready` file, 2 when the file
//! cannot be written.

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::SystemTime;

use serde_json::json;

use super::Cli;
use super::build_release;
use super::do_action::{print_outcome, run_named_phase, run_named_window, this_terminal};
use super::epic::build_question;
use super::exit::{self, BACKEND, OK, REFUSED};
use super::json::{or_say, print_json};
use super::screen::{DefaultAnswer, Screen, ask_yes};
use super::spawn_start::{follow_real, start_said};
use super::version_name;
use crate::adapters::process::{self, Signal};
use crate::app::actions::{PhaseEnv, READY_VAR, SessionBox, Terminal};
use crate::app::begin::window::resume::{resume_ended, running_session};
use crate::app::begin::window::session::{WindowOutcome, WindowRequest, run_window};
use crate::app::begin::window::{WindowEnd, WindowRefusal, project_of};
use crate::app::begin::{
    self, BeginOutcome, BeginRequest, CompleteError, Completion, EndSteps, PhaseRun, ReadyError,
    SessionRun, phase_word,
};
use crate::app::build::{BuildError, ReleasePullRequest, Released, open_release};
use crate::app::epic::{EpicError, SignGuard};
use crate::app::release::{
    Design, EpicToSign, Phase, ReleaseFolder, Stage, missing_paths_refusal, stage,
};
use crate::app::releases::{NEW_RELEASE, ResolveError, Suggested, apply_suggested_label};
use crate::app::spawn::built;
use crate::app::spawn::scheduler::Processes;
use crate::composition::Composition;
use crate::domain::screen::{Meaning, clean};
use crate::domain::{DeliverableId, Release, ReleaseNumber, ReleaseVersion};
use crate::manifest::Manifest;
use crate::ports::Board;

mod bubblewrap;

/// The phases `--phase` may name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum BeginPhase {
    /// The release understanding.
    Understanding,
    /// The release objectives.
    Objectives,
    /// The release design.
    Design,
}

impl From<BeginPhase> for Phase {
    fn from(phase: BeginPhase) -> Self {
        match phase {
            BeginPhase::Understanding => Self::Understanding,
            BeginPhase::Objectives => Self::Objectives,
            BeginPhase::Design => Self::Design,
        }
    }
}

/// The key `zaf begin` goes on with for the release `name` names, and the release as its screens
/// show it (0.6.6 D9). With no terminal nothing is looked up: the begin refuses such a caller
/// whatever the name, and the name is both.
fn begun_version(
    name: &str,
    terminal: Terminal,
    find: impl FnOnce(&str) -> Result<Release, ResolveError>,
) -> Result<(String, String), ResolveError> {
    match terminal {
        Terminal::Absent => Ok((name.to_owned(), name.to_owned())),
        _ => find(name).map(|release| (release.key.to_string(), release.shown())),
    }
}

/// Runs the verb.
pub fn run(cli: &Cli, version: &str, phase: Option<BeginPhase>, deliverable: Option<&str>) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let ancestors = process::ancestors();
    let state_dir = composition.state_dir();
    let guard = SignGuard {
        state_dir: &state_dir,
        ancestors: &ancestors,
        alive: &process::alive,
    };
    // The name is any of the release's (D8); what follows takes its key. One that finds no
    // release is refused only where an Engineer is: elsewhere the pass says why no one may begin.
    let named = begun_version(version, this_terminal(), version_name::finder(&composition));
    let (version, shown) = match named {
        Ok(named) => named,
        Err(error) => match begin::no_engineer(this_terminal(), &guard) {
            Ok(Some(_)) => (version.to_owned(), version.to_owned()),
            Ok(None) => match error {
                ResolveError::NoSuchRelease(name) => {
                    let why = format!("no release is called {name}: make one with {NEW_RELEASE}");
                    if cli.json {
                        or_say(print_json(&json!({ "refused": why })));
                    }
                    crate::eprintln_zaf!("zaf {path}: {why}");
                    return REFUSED;
                }
                unreadable @ ResolveError::Unreadable(_) => {
                    return version_name::fail(&path, &unreadable);
                }
            },
            Err(error) => {
                crate::eprintln_zaf!("zaf {path}: {error}");
                return BACKEND;
            }
        },
    };
    let version = version.as_str();
    if let Some(why) = super::spawn_start::archived_refusal(&composition, version) {
        crate::eprintln_zaf!("zaf {path}: {why}");
        return REFUSED;
    }
    if let Some((record, running)) =
        running_session(&composition.state_dir(), version, &process::alive)
    {
        crate::eprintln_zaf!(
            "zaf {path}: a {} session of {version} is still running (record {}); end it, then begin again",
            phase_word(running.phase),
            record.display()
        );
        return REFUSED;
    }
    let board = match composition.board() {
        Ok(board) => board,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let folder = ReleaseFolder::of(composition.root(), composition.manifest(), version);
    let mut request = BeginRequest {
        version,
        folder: &folder,
        terminal: this_terminal(),
        guard: &guard,
        phase: phase.map(Phase::from),
        deliverable: deliverable.map(DeliverableId::from),
    };
    if matches!(request.terminal, Terminal::Present) {
        resume_ended_windows(cli, board.as_ref(), &folder, &composition, version);
    }
    // A signed phase leads on to the next in the same run: each pass works out what is due again.
    let mut last: Option<Phase> = None;
    loop {
        let place = Place {
            root: composition.root(),
            manifest: composition.manifest(),
            composition: &composition,
            shown: &shown,
        };
        match pass(cli, board.as_ref(), &request, last, &place) {
            Pass::Over(code) => return code,
            Pass::Signed(phase) => {
                // The named phase was asked for once: what follows is what is due.
                request.phase = None;
                request.deliverable = None;
                last = Some(phase);
            }
        }
    }
}

/// Before anything else: each window session of `version` that ended, its document unsigned, is
/// asked about (`Sign <path>? [Y/n]`), and its record removed once answered (D21).
fn resume_ended_windows(
    cli: &Cli,
    board: &dyn Board,
    folder: &ReleaseFolder,
    composition: &Composition,
    version: &str,
) {
    let path = cli.verb.path();
    let screen = Screen::detect();
    let steps = EndSteps {
        refusal: &|| design_refusal(composition, version),
        label: &|| suggest_label(composition, version),
    };
    let resumed = resume_ended(
        board,
        folder,
        &composition.state_dir(),
        version,
        SystemTime::now(),
        &steps,
        &ask_on_terminal,
    );
    for one in resumed {
        match one.completion {
            Ok(Completion::Signed(file, label)) => {
                let shown = file.strip_prefix(composition.root()).unwrap_or(&file);
                println!("{}", signed_text(&screen, &shown.display().to_string()));
                say_label(&path, label.as_ref());
            }
            Ok(Completion::NotSigned(file)) => {
                crate::eprintln_zaf!("zaf {path}: {} is not signed", file.display());
            }
            Ok(Completion::Changed(file)) => {
                crate::eprintln_zaf!("zaf {path}: {} changed while it asked", file.display());
            }
            Ok(Completion::Missing(missing)) => {
                for line in &missing {
                    crate::eprintln_zaf!("zaf {path}: {line}");
                }
            }
            Err(error) => crate::eprintln_zaf!("zaf {path}: {error}"),
        }
    }
}

/// `zaf begin ready`: writes the file `ZAF_READY` names.
pub fn ready(cli: &Cli) -> u8 {
    let path = cli.verb.path();
    let named = std::env::var_os(READY_VAR).map(std::path::PathBuf::from);
    match begin::mark_ready(named.as_deref(), SystemTime::now()) {
        Ok(file) => {
            if cli.json {
                or_say(print_json(&json!({ "ready": file })));
            }
            OK
        }
        Err(error @ (ReadyError::Unset | ReadyError::NotReadyFile(_))) => {
            if cli.json {
                or_say(print_json(&json!({ "refused": error.to_string() })));
            }
            crate::eprintln_zaf!("zaf {path}: {error}");
            REFUSED
        }
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
    }
}

/// How long the ready file stands before the window hangs its session up.
const WINDOW_GRACE: std::time::Duration = std::time::Duration::from_secs(2);
/// How often the window looks at the ready file and at its own closing.
const WINDOW_POLL: std::time::Duration = std::time::Duration::from_millis(200);

/// `zaf begin window <record>`: runs the phase session the chair handed over on this terminal.
/// Signs nothing; the chair asks for the signature. Exits with the action's code.
pub fn window(cli: &Cli, record: &Path) -> u8 {
    let path = cli.verb.path();
    // The project is the record's, not the folder this is typed in (D20).
    let loaded = match project_of(record) {
        Ok(root) => Composition::load(&root).map_err(crate::composition::CompositionError::from),
        Err(_) => Composition::discover_here(),
    };
    let composition = match loaded {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let state_dir = composition.state_dir();
    let ancestors = process::ancestors();
    let guard = SignGuard {
        state_dir: &state_dir,
        ancestors: &ancestors,
        alive: &process::alive,
    };
    let request = WindowRequest {
        record,
        terminal: this_terminal(),
        guard: &guard,
        holder_of: &process::holder_of,
        grace: WINDOW_GRACE,
        poll: WINDOW_POLL,
    };
    if let Err(error) = process::catch_closing() {
        crate::eprintln_zaf!("zaf {path}: {error}");
        return BACKEND;
    }
    let terminal = this_terminal();
    // The session's process, which leads the group the box and all it started are in.
    let session = std::sync::atomic::AtomicU32::new(0);
    let run = |name: &str, root: &Path, env: PhaseEnv, started: &dyn Fn(u32)| {
        let note = |pid: u32| {
            session.store(pid, std::sync::atomic::Ordering::SeqCst);
            started(pid);
        };
        run_named_window(root, name, terminal, env, &note)
    };
    let hang_up = |pid: u32| {
        if let Some(holder) = process::holder_of(pid) {
            let group = process::group_of(&holder);
            process::signal(&holder, group, Signal::Hangup);
        }
    };
    let ran = run_window(&request, &run, &hang_up, &process::closing);
    if matches!(
        ran,
        Ok(WindowOutcome::Ended {
            end: WindowEnd::HungUp,
            ..
        })
    ) {
        // The window was closed: whatever the box still holds goes with it (D38).
        end_box(session.load(std::sync::atomic::Ordering::SeqCst));
    }
    match ran {
        Ok(WindowOutcome::Refused(refusal)) => {
            crate::eprintln_zaf!("zaf {path}: {refusal}");
            BACKEND
        }
        Ok(WindowOutcome::NotClaimed(WindowRefusal::Withdrawn)) => {
            crate::eprintln_zaf!("zaf {path}: zaf's chair took this session back");
            REFUSED
        }
        Ok(WindowOutcome::NotClaimed(WindowRefusal::Taken)) => {
            crate::eprintln_zaf!("zaf {path}: another window took this session");
            REFUSED
        }
        Ok(WindowOutcome::NotClaimed(WindowRefusal::Io(error))) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
        Ok(WindowOutcome::Ended {
            outcome, written, ..
        }) => {
            if let Some(error) = written {
                crate::eprintln_zaf!("zaf {path}: cannot write the end: {error}");
            }
            print_outcome(cli, &outcome);
            println!("Ended: zaf's chair asks for the signature");
            outcome.exit
        }
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
    }
}

/// Ends every process of the session `pid` led: the group its command made. Nothing when no
/// session started (`pid` 0).
fn end_box(pid: u32) {
    if pid != 0 {
        process::signal_group(pid, Signal::Kill);
    }
}

/// How one pass of the verb ended.
enum Pass {
    /// The verb is over, with this exit code.
    Over(u8),
    /// The phase ran, passed its check and its document is signed: work out what is due next.
    Signed(Phase),
}

/// The end step's label step for the release `version` keys (0.6.6 D34): its releases read as the
/// Understanding is signed, and a New Release given the label the Understanding suggests.
pub fn suggest_label(composition: &Composition, version: &str) -> Suggested {
    apply_suggested_label(
        composition.root(),
        composition.manifest(),
        &super::release::releases(composition),
        &ReleaseVersion::from(version),
    )
}

/// What became of the label a signed Understanding suggests, on stderr: the label given, or why
/// the release stays New Release. Nothing when none was asked.
fn say_label(path: &str, label: Option<&Suggested>) {
    if let Some(said) = label.and_then(Suggested::said) {
        crate::eprintln_zaf!("zaf {path}: {said}");
    }
}

/// The refusal that stops the signing of `version`'s design: the `existing` paths of its
/// vocabulary that the integration branch (the forge's default branch before it exists) does not
/// hold. `None` when all are there, or the project has no version control to ask.
pub fn design_refusal(composition: &Composition, version: &str) -> Option<String> {
    let vcs = composition.vcs().ok()?;
    let default = composition
        .forge()
        .ok()
        .and_then(|forge| forge.default_branch().ok());
    missing_paths_refusal(
        composition.root(),
        composition.manifest(),
        vcs.as_ref(),
        version,
        Design::ToSign,
        default.as_ref().map(AsRef::as_ref),
    )
}

/// Reads one line from the terminal after printing `prompt`.
fn ask_on_terminal(prompt: &str) -> io::Result<String> {
    let mut out = io::stdout().lock();
    process::flush_typed();
    write!(out, "{prompt}")?;
    out.flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line)
}

/// One pass: what is due, run, checked and, on the Engineer's `y`, signed.
fn pass(
    cli: &Cli,
    board: &dyn Board,
    request: &BeginRequest,
    last: Option<Phase>,
    place: &Place,
) -> Pass {
    let path = cli.verb.path();
    let version = request.version;
    let folder = request.folder;
    let code = match begin::begin(board, request) {
        Ok(BeginOutcome::Refused(refusal)) => {
            if cli.json {
                or_say(print_json(&json!({ "refused": refusal.to_string() })));
            }
            crate::eprintln_zaf!("zaf {path}: {refusal}");
            BACKEND
        }
        Ok(BeginOutcome::Due { phase, malformed }) => {
            if last == Some(phase) {
                crate::eprintln_zaf!(
                    "zaf {path}: {} is signed and still due; stopping",
                    phase_word(phase)
                );
                return Pass::Over(REFUSED);
            }
            let word = phase_word(phase);
            for block in &malformed {
                crate::eprintln_zaf!(
                    "zaf {path}: {}:{}: {}",
                    block.path.display(),
                    block.line,
                    block.reason
                );
            }
            let screen = Screen::detect();
            if !cli.json {
                let here = stage_index(
                    request.phase.is_none(),
                    stage(place.root, place.manifest, board, version).ok(),
                    phase,
                );
                let opened = before_session(
                    &screen,
                    version,
                    place.shown,
                    here,
                    phase,
                    &mut io::stdin().lock(),
                    &mut io::stdout().lock(),
                );
                if !opened.unwrap_or(false) {
                    return Pass::Over(OK);
                }
            }
            let terminal = this_terminal();
            // The session runs in the box, the project fetched first (0.6.5 D37, D40).
            let opening = begin::SessionOpening {
                lock: SessionBox(std::sync::Arc::new(bubblewrap::Bubblewrap::from_path())),
                fetch: &|| bubblewrap::fetch_project(place.root),
                commit: &|| bubblewrap::head_commit(place.root),
            };
            let run = |name: &str, env| run_named_phase(name, terminal, env);
            let ran = begin::run_phase_in_box(
                folder,
                version,
                phase,
                request.deliverable.as_ref(),
                &opening,
                &run,
            );
            let ran = match ran {
                Ok(SessionRun::Refused(refusal)) => {
                    crate::eprintln_zaf!("zaf {path}: {refusal}");
                    return Pass::Over(REFUSED);
                }
                Ok(SessionRun::Ran(ran)) => Ok(ran),
                Err(error) => Err(error),
            };
            match ran {
                Ok(PhaseRun::Done) => {
                    let file = document_shown(folder, place.root, phase);
                    let ask_sign = |prompt: &str| -> io::Result<String> {
                        if cli.json {
                            return ask_on_terminal(prompt);
                        }
                        let mut out = io::stdout().lock();
                        let yes = sign_it(&screen, &file, &mut io::stdin().lock(), &mut out)?;
                        Ok(if yes { "y\n" } else { "n\n" }.to_owned())
                    };
                    let steps = EndSteps {
                        refusal: &|| design_refusal(place.composition, version),
                        label: &|| suggest_label(place.composition, version),
                    };
                    let completion = begin::complete_phase_checked(
                        board,
                        folder,
                        version,
                        phase,
                        SystemTime::now(),
                        &steps,
                        &ask_sign,
                    );
                    match completion {
                        Ok(Completion::Signed(_, label)) => {
                            if !cli.json {
                                println!("{}", signed_text(&screen, &file));
                            }
                            say_label(&path, label.as_ref());
                            return Pass::Signed(phase);
                        }
                        Ok(Completion::NotSigned(document)) => {
                            if cli.json {
                                or_say(print_json(
                                    &json!({ "version": version, "phase": word, "result": "not signed" }),
                                ));
                                crate::eprintln_zaf!(
                                    "zaf {path}: {} is not signed",
                                    document.display()
                                );
                            } else {
                                print!("{}", not_signed_text(&screen, version));
                            }
                            REFUSED
                        }
                        Ok(Completion::Changed(document)) => {
                            if cli.json {
                                or_say(print_json(
                                    &json!({ "version": version, "phase": word, "result": "changed" }),
                                ));
                            }
                            crate::eprintln_zaf!(
                                "zaf {path}: {} changed while it asked; running zaf begin again asks again",
                                document.display()
                            );
                            REFUSED
                        }
                        Ok(Completion::Missing(missing)) => {
                            if cli.json {
                                or_say(print_json(
                                    &json!({ "version": version, "phase": word, "result": "missing", "missing": missing }),
                                ));
                            }
                            for line in &missing {
                                crate::eprintln_zaf!("zaf {path}: {line}");
                            }
                            REFUSED
                        }
                        Err(CompleteError::Board(error)) => exit::fail(&path, &error),
                        Err(error) => {
                            crate::eprintln_zaf!("zaf {path}: {error}");
                            BACKEND
                        }
                    }
                }
                Ok(PhaseRun::Undone { outcome }) => {
                    print_outcome(cli, &outcome);
                    crate::eprintln_zaf!(
                        "zaf {path}: {word} ended with code {}: the phase is not done",
                        outcome.exit
                    );
                    REFUSED
                }
                Ok(PhaseRun::NotRun { outcome }) => {
                    print_outcome(cli, &outcome);
                    BACKEND
                }
                Err(error) => {
                    crate::eprintln_zaf!(
                        "zaf {path}: cannot make {}: {error}",
                        folder.path().display()
                    );
                    BACKEND
                }
            }
        }
        Ok(BeginOutcome::NothingDue(epics)) => {
            if !cli.json
                && matches!(
                    stage(place.root, place.manifest, board, version),
                    Ok(Stage::Build)
                )
            {
                return Pass::Over(build_stage(
                    &Screen::detect(),
                    place.root,
                    version,
                    place.shown,
                ));
            }
            if cli.json {
                or_say(print_json(&nothing_due_json(version, &epics)));
            } else if epics.iter().any(|epic| epic.unsigned) {
                let screen = Screen::detect();
                let here = stage_index(
                    true,
                    stage(place.root, place.manifest, board, version).ok(),
                    Phase::Nothing,
                );
                print!(
                    "{}",
                    epics_stage_text(&screen, version, place.shown, here, &epics)
                );
            } else if matches!(
                stage(place.root, place.manifest, board, version),
                Ok(Stage::Built)
            ) {
                return Pass::Over(built_stage(
                    &Screen::detect(),
                    place.shown,
                    || open_built(place.composition, version),
                    &mut io::stdout().lock(),
                    &mut io::stderr().lock(),
                ));
            } else {
                for epic in &epics {
                    println!("{}", epic_line(epic));
                }
            }
            OK
        }
        Err(EpicError::Board(error)) => exit::fail(&path, &error),
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
    };
    Pass::Over(code)
}

/// Where `pass` stands: the project root and its manifest, to read the stage and show paths, and
/// the release as the screens show it (0.6.6 D9).
struct Place<'a> {
    root: &'a Path,
    manifest: &'a Manifest,
    composition: &'a Composition,
    shown: &'a str,
}

/// The built stage's release step for the release `version` names: the ship order first (D24),
/// then the release opened by its two names (0.6.6 D25), resolved here: the number for the build,
/// the key for the papers. A release with no number, or a name no release has, is refused, and
/// releases that cannot be read are a backend's failure.
fn open_built(composition: &Composition, version: &str) -> Result<Released, BuildError> {
    built::ship_order(composition, version)?;
    let release = build_release::build(composition, version).map_err(|error| {
        if error.is_unreadable() {
            BuildError::Backend(error.sentence())
        } else {
            BuildError::Refused(error.sentence())
        }
    })?;
    let number = ReleaseNumber::parse(&release.number).ok_or_else(|| {
        BuildError::Refused(format!("`{}` is not a release number", release.number))
    })?;
    open_release(composition, &release.key, &number)
}

/// The built stage: all five stages drawn done for the release as `shown`, then the release pull
/// request `open` names and the New Release as the next step. Exit 0; when `open` fails its
/// sentence goes to `err` and the exit is its class (1 refused, 2 a backend).
fn built_stage<W: Write, E: Write>(
    screen: &Screen,
    shown: &str,
    open: impl FnOnce() -> Result<Released, BuildError>,
    out: &mut W,
    err: &mut E,
) -> u8 {
    // A closed stream has no one to tell, so a failed write is let go.
    let _ = write!(out, "{}", stages_text(screen, shown, STAGES));
    let _ = out.flush();
    let released = match open() {
        Ok(released) => released,
        Err(error) => {
            let _ = writeln!(err, "zaf begin: {error}");
            return match error {
                BuildError::Refused(_) | BuildError::Unsigned { .. } | BuildError::NoRemote => {
                    REFUSED
                }
                BuildError::Backend(_) => BACKEND,
            };
        }
    };
    let (what, named) = match &released {
        Released::PullRequest(ReleasePullRequest {
            number,
            link: Some(link),
        }) => ("Release pull request", format!("{number} {link}")),
        Released::PullRequest(ReleasePullRequest { number, link: None }) => {
            ("Release pull request", number.to_string())
        }
        Released::Delivered(delivered) => (
            "Delivered",
            format!("{} at {}", delivered.branch, delivered.head),
        ),
    };
    let _ = writeln!(
        out,
        "\n  {what} {}\n  Next release: {}",
        screen.paint(Meaning::Noun, &named),
        new_release_step(screen),
    );
    OK
}

/// How many stages the release goes through.
const STAGES: usize = 5;

const ORDINALS: [&str; STAGES] = ["first", "second", "third", "fourth", "fifth"];

/// The stages: name and what each is for, from the begin mock, the release as `shown` (0.6.6 D9).
fn stage_lines(shown: &str) -> [(&'static str, String); STAGES] {
    [
        (
            "Understanding",
            "you say what you want; Claude asks until it knows, and writes down the Deliverables; you sign"
                .to_owned(),
        ),
        (
            "Objectives",
            format!("you say what {shown} is for; Claude asks, writes it down, you sign"),
        ),
        (
            "Design",
            "Claude drafts how to build it; you answer its questions, you sign".to_owned(),
        ),
        (
            "Epics",
            "the design becomes epics of tickets; you sign each epic".to_owned(),
        ),
        (
            "Build",
            "zaf builds the signed tickets; you watch, and answer when asked".to_owned(),
        ),
    ]
}

/// The index (from 0) of the stage the release is at, `STAGES` once it is built. A phase named
/// with `--phase` is the stage that opens, whatever the board says.
fn stage_index(follow_stage: bool, found: Option<Stage>, phase: Phase) -> usize {
    match (follow_stage, found) {
        (true, Some(Stage::Objectives)) => usize::from(phase != Phase::Understanding),
        (true, Some(Stage::Design)) => 2,
        (true, Some(Stage::Epics(_))) => 3,
        (true, Some(Stage::Build)) => 4,
        (true, Some(Stage::Built)) => STAGES,
        _ => match phase {
            Phase::Understanding => 0,
            Phase::Design => 2,
            _ => 1,
        },
    }
}

/// `text` in the colour of `meaning`, `zaf` in it keeping its own colour and the meaning resumed
/// after it.
fn styled(screen: &Screen, meaning: Meaning, text: &str) -> String {
    if !screen.colour {
        return text.to_owned();
    }
    let open = screen.paint(meaning, "\0");
    let open = open.split('\0').next().unwrap_or_default();
    let inner = screen
        .program(text)
        .replace("\x1b[0m", &format!("\x1b[0m{open}"));
    format!("{open}{inner}\x1b[0m")
}

/// The header and the five stage lines of the release as `shown` (0.6.6 D9): each stage before
/// `here` is done (`✓`), the one at it is marked `▸`, the rest are later. A blank line leads and
/// follows the header.
fn stages_text(screen: &Screen, shown: &str, here: usize) -> String {
    let mut out = format!(
        "\nRelease {} goes through {}.",
        screen.paint(Meaning::Noun, shown),
        screen.paint(Meaning::Bold, &format!("{STAGES} stages")),
    );
    if let Some(ordinal) = ORDINALS.get(here) {
        out.push_str(&format!(" You are at the {ordinal}:"));
    }
    out.push_str("\n\n");
    for (at, (name, what)) in stage_lines(shown).iter().enumerate() {
        let mark = if at < here {
            screen.paint(Meaning::Done, "✓")
        } else if at == here {
            screen.paint(Meaning::Verb, "▸")
        } else {
            " ".to_owned()
        };
        let name = format!("{name:<13}");
        let name = if at == here {
            screen.paint(Meaning::Bold, &name)
        } else {
            name
        };
        out.push_str(&format!(
            "  {mark} {}. {name} {}\n",
            screen.paint(Meaning::Dim, &(at + 1).to_string()),
            styled(screen, Meaning::Dim, what),
        ));
    }
    out
}

/// The JSON of a version with nothing due: its open epics.
fn nothing_due_json(version: &str, epics: &[EpicToSign]) -> serde_json::Value {
    json!({ "version": version, "due": "nothing", "epics": epics })
}

/// `1 ticket`, `6 tickets`.
fn ticket_count(total: usize) -> String {
    match total {
        1 => "1 ticket".to_owned(),
        _ => format!("{total} tickets"),
    }
}

/// One epic at the epics stage: its number, title and ticket count (or, unsigned, that zaf plans
/// its tickets once it is signed), over the command that reads it and the one that signs it.
/// `epic` as the fallback list prints it, its title cleaned of control characters as the epics
/// screen does: the number and the `zaf epic sign <n>` line are as they were.
fn epic_line(epic: &EpicToSign) -> String {
    let mut cleaned = epic.clone();
    cleaned.epic.title = clean(epic.epic.title.as_str()).into();
    cleaned.render()
}

fn epic_text(screen: &Screen, epic: &EpicToSign) -> String {
    let number = epic.epic.number.get();
    let note = if epic.unsigned {
        "zaf plans its tickets once you sign it".to_owned()
    } else {
        ticket_count(epic.epic.total)
    };
    let sign = if epic.unsigned {
        format!(
            "{} {}",
            screen.paint(Meaning::Dim, "sign"),
            styled(screen, Meaning::Verb, &format!("zaf epic sign {number}"))
        )
    } else {
        screen.paint(Meaning::Done, "signed")
    };
    format!(
        "  {} {:<36} {}\n       {} {}   {sign}\n",
        screen.paint(Meaning::Noun, &format!("{number:<4}")),
        clean(epic.epic.title.as_str()),
        styled(screen, Meaning::Dim, &note),
        screen.paint(Meaning::Dim, "read"),
        styled(screen, Meaning::Verb, &format!("zaf epic show {number}")),
    )
}

/// What the epics stage draws: the stages of the release as `shown` with `here` marked, each open
/// epic with the commands that read and sign it, and the command that starts the build once they
/// are signed, which names `version`.
fn epics_stage_text(
    screen: &Screen,
    version: &str,
    shown: &str,
    here: usize,
    epics: &[EpicToSign],
) -> String {
    let count = epics.len();
    let mut out = stages_text(screen, shown, here);
    out.push_str(&format!(
        "\nThe design became {}. Read each, then sign it to let {} build it:\n\n",
        screen.paint(
            Meaning::Bold,
            &format!("{count} {}", if count == 1 { "epic" } else { "epics" })
        ),
        screen.program("zaf"),
    ));
    for epic in epics {
        out.push_str(&epic_text(screen, epic));
    }
    out.push_str("\nOnce they are signed, start the build:\n\n");
    out.push_str(&format!(
        "  {}   {}\n\n",
        styled(
            screen,
            Meaning::Verb,
            &format!("zaf spawn --watch --version {version}")
        ),
        styled(
            screen,
            Meaning::Dim,
            "leave it running; zaf hub shows it live"
        ),
    ));
    out
}

/// What zaf says before it opens Claude Code, up to the question.
pub(super) fn preface_text(screen: &Screen, phase: Phase) -> String {
    format!(
        "\n{}\n{}\n\n",
        screen.program(&format!(
            "zaf now opens {} for the {}.",
            screen.paint(Meaning::Bold, "Claude Code"),
            phase.words()
        )),
        screen.paint(
            Meaning::Dim,
            &format!(
                "Answer in your own words. Leave Claude ({}) when the file says what you mean.",
                screen.paint(Meaning::Verb, "/exit")
            )
        ),
    )
}

/// The command that opens the version again.
fn begin_again(screen: &Screen, version: &str) -> String {
    styled(
        screen,
        Meaning::Verb,
        &format!("zaf begin --version {version}"),
    )
}

/// New Release as an end screen names it, its key and command in the colour of what is typed.
pub(super) fn new_release_step(screen: &Screen) -> String {
    format!(
        "New Release ({} in the chair, or {})",
        screen.paint(Meaning::Verb, "N"),
        styled(screen, Meaning::Verb, "zaf release new"),
    )
}

/// What the screen shows before a session: the stages of the release as `shown`, the preface and
/// the `Open it?` question; true to go on.
fn before_session<R: BufRead, W: Write>(
    screen: &Screen,
    version: &str,
    shown: &str,
    here: usize,
    phase: Phase,
    input: &mut R,
    out: &mut W,
) -> io::Result<bool> {
    write!(out, "{}", stages_text(screen, shown, here))?;
    write!(out, "{}", preface_text(screen, phase))?;
    open_it(screen, version, input, out)
}

/// Asks `Open it? [Y/n]`: true to go on; on `n` (or closed input) says nothing changed.
fn open_it<R: BufRead, W: Write>(
    screen: &Screen,
    version: &str,
    input: &mut R,
    out: &mut W,
) -> io::Result<bool> {
    let prompt = screen.paint(Meaning::Bold, "Open it?");
    if ask_yes(screen, &prompt, DefaultAnswer::Yes, input, out) {
        writeln!(out)?;
        return Ok(true);
    }
    writeln!(
        out,
        "\nNothing changed. Run {} when you are ready.",
        begin_again(screen, version)
    )?;
    Ok(false)
}

/// The build stage: the stages of the release as `shown` with the last marked, then Q5's
/// question. Yes starts the build of `version` in a process of its own ([`start_detached_build`],
/// 0.6.5 design E4) and follows its record; no, or closed input, prints the spawn line and exits 0.
fn build_stage(screen: &Screen, root: &Path, version: &str, shown: &str) -> u8 {
    let yes = {
        let mut out = io::stdout().lock();
        start_build_question(screen, version, shown, &mut io::stdin().lock(), &mut out)
    };
    match yes {
        Ok(false) => OK,
        Err(_) => BACKEND,
        Ok(true) => {
            let machine = super::chair::build::machine::Real;
            let state_dir = crate::composition::state_dir_of(root);
            start_detached_build(root, version, &machine, &mut |pid| {
                follow_real(&state_dir, version, pid)
            })
        }
    }
}

/// Starts the build of `version` through the detached start ([`start_said`], which records the
/// start) and, when a new process was launched, hands its pid to `follow`; this process never
/// becomes the scheduler. Exits with what the start or its follow gives.
fn start_detached_build(
    root: &Path,
    version: &str,
    processes: &dyn Processes,
    follow: &mut dyn FnMut(u32) -> u8,
) -> u8 {
    let said = start_said(root, version, processes, false);
    if let Some(out) = &said.out {
        println!("{out}");
    }
    if let Some(err) = &said.err {
        crate::eprintln_zaf!("zaf begin: {err}");
    }
    match (said.launched, said.code) {
        (Some(pid), OK) => follow(pid),
        _ => said.code,
    }
}

/// Draws the stages of the release as `shown` with the last marked and asks Q5's question; true
/// on a yes. On a no (or closed input) it prints the spawn line, which names `version`.
fn start_build_question<R: BufRead, W: Write>(
    screen: &Screen,
    version: &str,
    shown: &str,
    input: &mut R,
    out: &mut W,
) -> io::Result<bool> {
    write!(out, "{}", stages_text(screen, shown, STAGES - 1))?;
    writeln!(out)?;
    let prompt = screen.paint(Meaning::Bold, &build_question(shown));
    if ask_yes(screen, &prompt, DefaultAnswer::Yes, input, out) {
        writeln!(out)?;
        return Ok(true);
    }
    write!(out, "{}", spawn_line(screen, version))?;
    Ok(false)
}

/// What the Engineer runs to start the build later: the command and what it does.
fn spawn_line(screen: &Screen, version: &str) -> String {
    format!(
        "\nTo start the build later, run:\n\n  {}   {}\n",
        styled(
            screen,
            Meaning::Verb,
            &format!("zaf spawn --watch --version {version}")
        ),
        screen.paint(Meaning::Dim, "leave it running; zaf hub shows it live"),
    )
}

/// The document as the Engineer reads it: under the project root when it is.
fn document_shown(folder: &ReleaseFolder, root: &Path, phase: Phase) -> String {
    let path = match phase {
        Phase::Design => Some(folder.design_document()),
        _ => folder.objectives_document(),
    }
    .unwrap_or_else(|| folder.path().to_owned());
    path.strip_prefix(root)
        .unwrap_or(&path)
        .display()
        .to_string()
}

/// After the session: `✓ <file> written`, then `Sign it? ... [Y/n]`; true on Enter, `y` or `yes`.
fn sign_it<R: BufRead, W: Write>(
    screen: &Screen,
    file: &str,
    input: &mut R,
    out: &mut W,
) -> io::Result<bool> {
    writeln!(
        out,
        "\n  {} {} written",
        screen.paint(Meaning::Done, "✓"),
        screen.paint(Meaning::Noun, file)
    )?;
    let prompt = format!(
        "{} It says what you mean, and an edit later unsigns it.",
        screen.paint(Meaning::Bold, "Sign it?")
    );
    Ok(ask_yes(screen, &prompt, DefaultAnswer::Yes, input, out))
}

/// `✓ <file> signed`.
fn signed_text(screen: &Screen, file: &str) -> String {
    format!(
        "  {} {} signed",
        screen.paint(Meaning::Done, "✓"),
        screen.paint(Meaning::Noun, file)
    )
}

/// What an unsigned document leaves the Engineer with.
fn not_signed_text(screen: &Screen, version: &str) -> String {
    format!(
        "\nNot signed. Run {} to open it again.\n",
        begin_again(screen, version)
    )
}

#[cfg(test)]
mod tests;
