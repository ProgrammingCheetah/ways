//! `zaf begin --version <version>`: the Engineer's start of a release.
//!
//! The verb is the Engineer's alone, so it refuses where no Engineer is: inside an instance (by
//! process ancestry, the check `zaf epic sign` makes through [`SignGuard`]) and where stdin or
//! stdout is no terminal. Past that it works out the phase due ([`phase_due`]) from the release
//! folder and the board's open epics each time and stores nothing. Where no phase is due it hands
//! back each open epic of the version to sign; where one is due, [`run_phase`] runs the action
//! named for that phase on the terminal and waits for it. A phase named in the request opens in
//! place of the one due: the understanding at any time, the objectives once the
//! Understanding or the objectives are signed, the design once the objectives are signed. zaf reads nothing of the session but the
//! action's exit code: a code other than 0 leaves the phase undone.
//!
//! Run from the chair's phase pane, the action is also told `ZAF_READY` ([`ready_file`]): the
//! session writes that file with `zaf begin ready` ([`mark_ready`]) once it judges its document
//! done, and the chair ends the session. The file, or the action's own exit 0, then leads to the
//! signature ([`leads_to_sign`]), whatever the code the ended session left.

use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::actions::{PhaseEnv, RunOutcome, RunRelease, RunResult, SessionBox, Terminal};
use super::epic::{EpicError, EpicLine, SignGuard, instance_above};
use super::release::{EpicToSign, MalformedBlock, Phase, ReleaseFolder, phase_due, stale};
use super::releases::Suggested;
use super::spawn::runs;
use crate::domain::{
    DeliverableId, DocumentSignature, Epic, RowKind, SignatureState, deliverables, of_version,
    shape_faults, trace_faults, unclear_lines,
};
use crate::ports::{Board, LockPlan, NoLock, PortError};

/// What `zaf begin` is asked.
pub struct BeginRequest<'a> {
    /// The version to begin.
    pub version: &'a str,
    /// Where the version's release documents are.
    pub folder: &'a ReleaseFolder,
    /// Whether this process has a terminal.
    pub terminal: Terminal,
    /// Who runs above this process.
    pub guard: &'a SignGuard<'a>,
    /// A phase to open though it is not due (`understanding`, `objectives` or `design`), to change a signed
    /// document; none for the phase due.
    pub phase: Option<Phase>,
    /// The one Deliverable to reopen the Understanding on; only with the `understanding` phase.
    pub deliverable: Option<DeliverableId>,
}

/// Why `zaf begin` refused: no Engineer is here to begin.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BeginRefusal {
    /// This process runs inside an instance.
    #[error("only the Engineer begins a release: {instance} runs above this process")]
    InsideInstance {
        /// The instance found above.
        instance: String,
    },
    /// Stdin or stdout is not a terminal.
    #[error("only the Engineer begins a release: this needs a terminal, and there is none")]
    NoTerminal,
    /// The design was asked for while the objectives are not signed.
    #[error("the design cannot be opened while the objectives are not signed")]
    ObjectivesNotSigned,
    /// The objectives were asked for while neither they nor the Understanding is signed.
    #[error("Understanding comes first: run `zaf begin --version {version}`")]
    UnderstandingFirst {
        /// The version being begun.
        version: String,
    },
    /// A Deliverable was named for a phase other than the Understanding.
    #[error("a Deliverable can be named only when the understanding is opened")]
    DeliverableNeedsUnderstanding,
    /// The Understanding holds no Deliverable of that id.
    #[error("the understanding holds no Deliverable {id}")]
    UnknownDeliverable {
        /// The id asked for.
        id: DeliverableId,
    },
}

/// What `zaf begin` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BeginOutcome {
    /// No one may begin here.
    Refused(BeginRefusal),
    /// A phase is due: the phase (never [`Phase::Nothing`]) and the malformed block that holds
    /// its document back, if any.
    Due {
        /// The phase due.
        phase: Phase,
        /// The malformed block of the document the phase is due for.
        malformed: Vec<MalformedBlock>,
    },
    /// Nothing is due: the open epics of the version.
    NothingDue(Vec<EpicToSign>),
}

/// The word a phase goes by.
pub fn phase_word(phase: Phase) -> &'static str {
    match phase {
        Phase::Understanding => "understanding",
        Phase::Objectives => "objectives",
        Phase::Design => "design",
        Phase::Nothing => "nothing",
    }
}

/// Begins `request.version`: refuses where no Engineer is, else reports the phase due or, with
/// none due, the version's open epics.
pub fn begin(board: &dyn Board, request: &BeginRequest) -> Result<BeginOutcome, EpicError> {
    if let Some(refusal) = no_engineer(request.terminal, request.guard)? {
        return Ok(BeginOutcome::Refused(refusal));
    }
    if let Some(refusal) = deliverable_refusal(request) {
        return Ok(BeginOutcome::Refused(refusal));
    }
    let epics = board
        .epics()
        .map_err(|error: PortError| EpicError::Board(error))?;
    let due = phase_due(request.folder, &epics, request.version);
    if let Some(phase) = request.phase {
        if phase == Phase::Design && matches!(due.phase, Phase::Understanding | Phase::Objectives) {
            return Ok(BeginOutcome::Refused(BeginRefusal::ObjectivesNotSigned));
        }
        if phase == Phase::Objectives && due.phase == Phase::Understanding {
            return Ok(BeginOutcome::Refused(BeginRefusal::UnderstandingFirst {
                version: request.version.to_owned(),
            }));
        }
        let malformed = if due.phase == phase {
            due.malformed
        } else {
            Vec::new()
        };
        return Ok(BeginOutcome::Due { phase, malformed });
    }
    if due.phase != Phase::Nothing {
        return Ok(BeginOutcome::Due {
            phase: due.phase,
            malformed: due.malformed,
        });
    }
    let open: Vec<EpicToSign> = of_version(&epics, request.version)
        .map(|epic: &Epic| EpicToSign {
            epic: EpicLine::from(epic),
            unsigned: !epic.signed(),
        })
        .collect();
    Ok(BeginOutcome::NothingDue(open))
}

/// Why no Engineer is here to begin: inside an instance, or with no terminal; none when one is.
pub fn no_engineer(
    terminal: Terminal,
    guard: &SignGuard,
) -> Result<Option<BeginRefusal>, EpicError> {
    let runs = runs::read_all(guard.state_dir)?;
    if let Some(instance) = instance_above(guard.ancestors, &runs, guard.alive) {
        return Ok(Some(BeginRefusal::InsideInstance { instance }));
    }
    Ok(matches!(terminal, Terminal::Absent).then_some(BeginRefusal::NoTerminal))
}

/// Why the Deliverable the request names cannot be reopened on; none when it names none or
/// the Understanding holds it.
fn deliverable_refusal(request: &BeginRequest) -> Option<BeginRefusal> {
    let id = request.deliverable.as_ref()?;
    if request.phase != Some(Phase::Understanding) {
        return Some(BeginRefusal::DeliverableNeedsUnderstanding);
    }
    let text = std::fs::read_to_string(request.folder.understanding_document()).unwrap_or_default();
    (!deliverables(&text).iter().any(|held| held.id == *id))
        .then(|| BeginRefusal::UnknownDeliverable { id: id.clone() })
}

/// What running the due phase's action came to.
#[derive(Debug, Clone, PartialEq)]
pub enum PhaseRun {
    /// The action ended with code 0.
    Done,
    /// The action ran and did not end with 0 (a timeout included): the phase stays undone.
    Undone {
        /// The action's outcome, with its code.
        outcome: RunOutcome,
    },
    /// The action never ran: there is none of that name, or a mode refused it.
    NotRun {
        /// The outcome, `NOT_RUN` with its reason.
        outcome: RunOutcome,
    },
}

/// The environment `phase` runs with: its name, the version, the release folder and its input:
/// for objectives, the folder's `understanding.md` when it holds one (an older folder has none);
/// for design, the signed objectives (or scope) document.
pub fn phase_env(folder: &ReleaseFolder, version: &str, phase: Phase) -> PhaseEnv {
    let input: Option<PathBuf> = match phase {
        Phase::Objectives => Some(folder.understanding_document()).filter(|path| path.is_file()),
        Phase::Design => folder.objectives_document(),
        Phase::Understanding | Phase::Nothing => None,
    };
    PhaseEnv {
        release: RunRelease::read(folder.path(), version),
        phase: phase_word(phase).to_owned(),
        input,
        ready: None,
        deliverable: None,
        lock: None,
        header: None,
    }
}

/// The folder under the state folder that holds the ready files.
pub const READY_DIR: &str = "begin";

/// The file a session run from the chair writes when it judges `phase`'s document of `version`
/// done: `<state>/begin/<version>/<phase>.<token>.ready` under the state folder `state_dir`, the
/// chair's `ZAF_READY`. `token` is the session's own ([`session_token`]), so no file or link left
/// there beforehand can stand in for it.
pub fn ready_file(state_dir: &Path, version: &str, phase: Phase, token: &str) -> PathBuf {
    state_dir
        .join(READY_DIR)
        .join(version)
        .join(format!("{}.{token}.ready", phase_word(phase)))
}

/// A token no one can guess, for a session's ready file: 16 hex digits from the system's random
/// source, else from a randomly keyed hash of the time and the pid.
pub fn session_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    use std::io::Read;
    let mut bytes = [0_u8; 8];
    let random = std::fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut bytes))
        .is_ok();
    let number = if random {
        u64::from_le_bytes(bytes)
    } else {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u128(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos()),
        );
        hasher.write_u32(std::process::id());
        hasher.finish()
    };
    format!("{number:016x}")
}

/// Whether the session wrote its ready file at `path`: a regular file there, never a link.
pub fn is_ready(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_file())
}

/// Whether a phase run that ended as `run` goes on to the signature: the action's own exit 0, or
/// the ready file the session wrote (`ready`) whatever the code, since the chair ends a ready
/// session itself and a hang-up leaves a code of its own. A run that never started never does.
pub fn leads_to_sign(ready: bool, run: &PhaseRun) -> bool {
    match run {
        PhaseRun::Done => true,
        PhaseRun::Undone { .. } => ready,
        PhaseRun::NotRun { .. } => false,
    }
}

/// Why `zaf begin ready` wrote nothing.
#[derive(Debug, thiserror::Error)]
pub enum ReadyError {
    /// No one watches for the file: the session was not opened by the chair.
    #[error(
        "ZAF_READY is unset: no one watches this session for its ready file; end it with /exit and \
         zaf asks for the signature"
    )]
    Unset,
    /// `ZAF_READY` names something that is no ready file.
    #[error("ZAF_READY names {}, which is no .ready file", .0.display())]
    NotReadyFile(PathBuf),
    /// The file could not be written.
    #[error("cannot write {}: {source}", path.display())]
    Io {
        /// The ready file.
        path: PathBuf,
        /// What failed.
        source: io::Error,
    },
}

/// `zaf begin ready`: writes the ready file `ready` names (`ZAF_READY`), its folder made when
/// missing, holding the time `at`. Refused when no file is named, or when the name is no `.ready`
/// file, so the variable cannot point the write at any other file. The file is made new, never
/// through a link (`O_EXCL`, `O_NOFOLLOW`); one already there as a regular file is the session
/// saying it twice.
pub fn mark_ready(ready: Option<&Path>, at: SystemTime) -> Result<PathBuf, ReadyError> {
    let path = ready
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or(ReadyError::Unset)?;
    if path
        .extension()
        .is_none_or(|extension| extension != "ready")
    {
        return Err(ReadyError::NotReadyFile(path.to_owned()));
    }
    let io_error = |source| ReadyError::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(io_error)?;
    }
    let stamp = humantime::format_rfc3339_seconds(at).to_string();
    let made = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path);
    match made {
        Ok(mut file) => file
            .write_all(format!("{stamp}\n").as_bytes())
            .map_err(io_error)?,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && is_ready(path) => {}
        Err(error) => return Err(io_error(error)),
    }
    Ok(path.to_owned())
}

/// Writes `contents` to `path` whole or not at all: into a new file beside it, then renamed over
/// it, so a chair that closes or a process killed midway leaves the document as it was. A path
/// that is a link is followed first: the real file is replaced, in its own folder, and the link
/// stays a link to it.
fn replace_whole(path: &Path, contents: &str) -> io::Result<()> {
    let path = &path.canonicalize()?;
    let folder = path
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let temp = folder.join(format!(".{name}.{}.signing", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        if let Ok(meta) = std::fs::metadata(path) {
            file.set_permissions(meta.permissions())?;
        }
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// Runs the action named for `phase` (`objectives` or `design`) once. The release folder is made
/// first when it is missing. `run` runs a named action with the phase's environment on the
/// terminal and waits for it to end. A `deliverable` goes into its environment.
pub fn run_phase(
    folder: &ReleaseFolder,
    version: &str,
    phase: Phase,
    deliverable: Option<&DeliverableId>,
    run: &dyn Fn(&str, PhaseEnv) -> RunOutcome,
) -> std::io::Result<PhaseRun> {
    folder.ensure()?;
    let mut env = phase_env(folder, version, phase);
    if let Some(id) = deliverable {
        env = env.with_deliverable(id.clone());
    }
    let outcome = run(phase_word(phase), env);
    Ok(match outcome.result {
        RunResult::Ok => PhaseRun::Done,
        RunResult::NotRun => PhaseRun::NotRun { outcome },
        RunResult::Fail => PhaseRun::Undone { outcome },
    })
}

/// What opens a phase session in a terminal (0.6.5 D37, D40): the box, and the fetch before it.
pub struct SessionOpening<'a> {
    /// The port that puts the session's action in its box; the action runner builds what the box
    /// leaves open (D38).
    pub lock: SessionBox,
    /// Fetches the project's remote; `Ok` too where the project has none to fetch from.
    pub fetch: &'a dyn Fn() -> Result<(), String>,
    /// The commit the session opens on, read after the fetch.
    pub commit: &'a dyn Fn() -> Result<String, String>,
}

/// The header of a boxed phase session's opening prompt (0.6.5 D40): the commit it opened on,
/// what the lock refuses and how to read history without writing.
pub fn phase_header(commit: &str) -> String {
    format!(
        "This session opened on commit {commit}; read the project as it stands there.\n\
         The project is locked: it is read-only, so every write to it is refused, as are pushes, \
         the board's and the forge's keys, zaf's state, and any verb zaf does not allow a \
         planning session. Only this version's release folder is writable.\n\
         To read history without writing, use `jj --ignore-working-copy log` (plain `jj log` \
         wants to write and fails here), `jj --ignore-working-copy show <commit>`, or \
         `git log` and `git show`.\n"
    )
}

/// Why a phase session was not opened.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SessionRefusal {
    /// The project could not be fetched, and the session reads what is fetched.
    #[error("the project could not be fetched before the session: {0}")]
    NotFetched(String),
    /// There is no box to run the session in.
    #[error("the session is not opened, for there is no box to run it in: {0}")]
    NoBox(NoLock),
}

/// What opening a phase session in the box came to.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionRun {
    /// The session was refused before anything ran; no action started.
    Refused(SessionRefusal),
    /// The action ran in the box.
    Ran(PhaseRun),
}

/// [`run_phase`] for a session the Engineer opens in a terminal: the project is fetched first
/// (D40), then the action runs in the box `session.lock` puts it in (D37). A session that cannot
/// be boxed is refused with no action run: it never runs unlocked.
pub fn run_phase_in_box(
    folder: &ReleaseFolder,
    version: &str,
    phase: Phase,
    deliverable: Option<&DeliverableId>,
    session: &SessionOpening,
    run: &dyn Fn(&str, PhaseEnv) -> RunOutcome,
) -> io::Result<SessionRun> {
    if let Err(words) = (session.fetch)() {
        return Ok(SessionRun::Refused(SessionRefusal::NotFetched(words)));
    }
    let commit = match (session.commit)() {
        Ok(commit) => commit,
        Err(words) => return Ok(SessionRun::Refused(SessionRefusal::NotFetched(words))),
    };
    let probe = LockPlan {
        root: folder.path().to_owned(),
        writable: Vec::new(),
        read_only: Vec::new(),
        hidden: Vec::new(),
        unset: Vec::new(),
    };
    if let Err(no_box) = session
        .lock
        .0
        .wrap(std::process::Command::new("true"), &probe)
    {
        return Ok(SessionRun::Refused(SessionRefusal::NoBox(no_box)));
    }
    let boxed = |name: &str, env: PhaseEnv| {
        run(
            name,
            env.with_lock(session.lock.clone())
                .with_header(phase_header(&commit)),
        )
    };
    run_phase(folder, version, phase, deliverable, &boxed).map(SessionRun::Ran)
}

/// What checking and signing a finished phase came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Completion {
    /// The phase's output is not all there: one line for each thing missing.
    Missing(Vec<String>),
    /// The output is there and the Engineer did not sign the document.
    NotSigned(PathBuf),
    /// The Engineer said yes, but the document changed while the prompt waited: nothing was written.
    Changed(PathBuf),
    /// The document carries a valid block: just written on the Engineer's `y`, or there already.
    /// With it, what became of the label a just-signed Understanding suggests (0.6.6 D34); none
    /// for another phase, or a document signed already.
    Signed(PathBuf, Option<Suggested>),
}

/// What the end step runs on the project around the release's folder, each at its one moment and
/// only for its phase: neither reads anything before then.
pub struct EndSteps<'a> {
    /// Run on the design before it is asked about: a line it gives (the missing `existing` paths
    /// of the vocabulary, `release::missing_paths_refusal`) is [`Completion::Missing`], and the
    /// document is not signed.
    pub refusal: &'a dyn Fn() -> Option<String>,
    /// Run once the Understanding's signature is taken, never before and never on a declined one:
    /// a release still New Release takes the label it suggests (`apply_suggested_label`, D34).
    pub label: &'a dyn Fn() -> Suggested,
}

impl EndSteps<'static> {
    /// No refusal, and no label given.
    pub fn none() -> Self {
        Self {
            refusal: &|| None,
            label: &|| Suggested::NotAsked,
        }
    }
}

/// Why checking or signing a finished phase failed.
#[derive(Debug, thiserror::Error)]
pub enum CompleteError {
    /// The board failed.
    #[error(transparent)]
    Board(PortError),
    /// A document could not be read or written, or the answer not read.
    #[error("{}: {source}", path.display())]
    Io {
        /// The document.
        path: PathBuf,
        /// What failed.
        source: io::Error,
    },
}

/// The body of the document at `path` (what follows its block); none when it cannot be read.
fn document_body(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(DocumentSignature::body(&text).to_owned())
}

/// What one line typed at `Sign <path>? [Y/n]` comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// Enter (a line holding only its newline), `y` or `yes`.
    Yes,
    /// An answer starting with `n`, or a closed input (no line at all, so an empty string).
    No,
    /// Anything else: ask again.
    Again,
}

/// Reads the Engineer's line the way `ask_yes` does, with yes as the default.
fn read_answer(answer: &str) -> Answer {
    if answer.is_empty() {
        return Answer::No;
    }
    match answer.trim().to_ascii_lowercase().as_str() {
        "" | "y" | "yes" => Answer::Yes,
        other if other.starts_with('n') => Answer::No,
        _ => Answer::Again,
    }
}

/// Whether an epic's body holds anything past its `Release:` line.
fn has_body_past_release(epic: &Epic) -> bool {
    let rest = epic
        .body
        .as_str()
        .split_once('\n')
        .map_or("", |(_, rest)| rest);
    !rest.trim().is_empty()
}

/// The lines naming what `phase` left missing; none when its output is all there. It reads only
/// what the phase must leave: the document with a non-empty body and, after design, an open epic
/// of the version with more than its `Release:` line.
pub fn missing_after(
    board: &dyn Board,
    folder: &ReleaseFolder,
    version: &str,
    phase: Phase,
) -> Result<Vec<String>, CompleteError> {
    let mut missing = Vec::new();
    match phase {
        Phase::Objectives => {
            let written = folder
                .objectives_document()
                .and_then(|path| document_body(&path))
                .is_some_and(|body| !body.trim().is_empty());
            if !written {
                missing.push("the objectives were not written".to_owned());
            }
            if let Some(path) = folder.objectives_document() {
                missing.extend(unclear_refusals(&path));
                missing.extend(trace_refusals(folder, &path));
            }
        }
        Phase::Design => {
            let design = folder.design_document();
            if !document_body(&design).is_some_and(|body| !body.trim().is_empty()) {
                missing.push(format!("{} was not written", design.display()));
            }
            missing.extend(unclear_refusals(&design));
            let epics = board.epics().map_err(CompleteError::Board)?;
            if !of_version(&epics, version).any(has_body_past_release) {
                missing.push(format!(
                    "no open epic of {version} holds more than its Release line"
                ));
            }
        }
        Phase::Understanding => {
            let understanding = folder.understanding_document();
            match document_body(&understanding).filter(|body| !body.trim().is_empty()) {
                None => missing.push(format!("{} was not written", understanding.display())),
                Some(body) => missing.extend(shape_faults(&body)),
            }
        }
        Phase::Nothing => {}
    }
    Ok(missing)
}

/// One refusal per fault in the trace from the rows of the objectives document at `path` to the
/// Deliverables of the folder's `understanding.md` (D11); none when the folder has no
/// `understanding.md`.
fn trace_refusals(folder: &ReleaseFolder, path: &Path) -> Vec<String> {
    let Some(understanding) = document_body(&folder.understanding_document()) else {
        return Vec::new();
    };
    let Some(body) = document_body(path) else {
        return Vec::new();
    };
    let rows = if path.file_name().is_some_and(|name| name == "scope.md") {
        RowKind::Scope
    } else {
        RowKind::Objective
    };
    trace_faults(&deliverables(&understanding), &body, rows)
        .into_iter()
        .map(|fault| format!("{}: {fault}", path.display()))
        .collect()
}

/// One refusal per `Unclear: DL<n>: <why>` line of the document at `path`, naming the line: a
/// document holding one is not signed (D13).
fn unclear_refusals(path: &Path) -> Vec<String> {
    let Some(body) = document_body(path) else {
        return Vec::new();
    };
    unclear_lines(&body)
        .into_iter()
        .map(|(id, why)| {
            format!(
                "{} holds `Unclear: {}: {why}`: settle it and remove the line",
                path.display(),
                id.as_str()
            )
        })
        .collect()
}

/// Checks what `phase` left and, when it is all there and its document is not signed, asks the
/// Engineer `Sign <path>? [Y/n]` through `ask` (given the prompt, it returns the one line
/// answered, newline included; dropping what was typed ahead is the asker's job). On Enter, `y` or
/// `yes` it writes the block at `at`, replacing one already there, provided the document is as it
/// was read before the prompt; one changed meanwhile is left as it is. An answer starting with `n`,
/// and a closed input, leave the document as it is; any other answer asks again. A document
/// already signed is not asked about, unless it is stale (signed before the document it rests on,
/// D14): that one is asked about and signed again on yes.
pub fn complete_phase(
    board: &dyn Board,
    folder: &ReleaseFolder,
    version: &str,
    phase: Phase,
    at: SystemTime,
    ask: &dyn Fn(&str) -> io::Result<String>,
) -> Result<Completion, CompleteError> {
    complete_phase_checked(board, folder, version, phase, at, &EndSteps::none(), ask)
}

/// [`complete_phase`] with the end's `steps`: the refusal run on the design before it is asked
/// about, and the label a just-signed Understanding gives a New Release.
pub fn complete_phase_checked(
    board: &dyn Board,
    folder: &ReleaseFolder,
    version: &str,
    phase: Phase,
    at: SystemTime,
    steps: &EndSteps<'_>,
    ask: &dyn Fn(&str) -> io::Result<String>,
) -> Result<Completion, CompleteError> {
    let mut missing = missing_after(board, folder, version, phase)?;
    if missing.is_empty() && phase == Phase::Design {
        missing.extend((steps.refusal)());
    }
    if !missing.is_empty() {
        return Ok(Completion::Missing(missing));
    }
    let path = match phase {
        Phase::Understanding => Some(folder.understanding_document()),
        Phase::Objectives => folder.objectives_document(),
        Phase::Design => Some(folder.design_document()),
        Phase::Nothing => None,
    };
    let Some(path) = path else {
        return Ok(Completion::Missing(Vec::new()));
    };
    let io_error = |source: io::Error| CompleteError::Io {
        path: path.clone(),
        source,
    };
    let text = std::fs::read_to_string(&path).map_err(io_error)?;
    if matches!(
        DocumentSignature::read(&text),
        SignatureState::Signed { .. }
    ) && !stale(folder, phase)
    {
        return Ok(Completion::Signed(path, None));
    }
    let prompt = format!("Sign {}? [Y/n] ", path.display());
    loop {
        match read_answer(&ask(&prompt).map_err(io_error)?) {
            Answer::Yes => break,
            Answer::No => return Ok(Completion::NotSigned(path)),
            Answer::Again => {}
        }
    }
    // Sign what is on disk now, never the reading from before the prompt.
    if std::fs::read_to_string(&path).map_err(io_error)? != text {
        return Ok(Completion::Changed(path));
    }
    replace_whole(&path, &DocumentSignature::sign(&text, at)).map_err(io_error)?;
    // The signature is taken: only now may the label inside the signed text be given.
    let label = (phase == Phase::Understanding).then(|| (steps.label)());
    Ok(Completion::Signed(path, label))
}

pub mod tools;
pub mod window;

#[cfg(test)]
mod tests;
