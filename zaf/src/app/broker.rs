//! The broker (D10 of 0.6.1): while the scheduler runs, it serves zaf's tools to the instances
//! on `<state>/broker/broker.sock` (mode 600), so an instance's environment holds no token.
//!
//! The wire (I8) is one JSON line each way: `{key, tool, args, stdin}` in, `{exit, stdout,
//! stderr}` out. The broker refuses an unknown key, applies the policy table to the role the
//! key's record names, never to the caller's environment, and runs the verb in the record's
//! workspace with the scheduler's environment. The wire's client end, [`BrokerClient`], is here
//! too, so this module alone knows the wire's shape: a launched instance's `zaf mcp` sends each
//! call through it.
//!
//! No message on the socket mints a key (#1574, ruled 2026-11-25). `zaf launch` writes each
//! launch's record at `<state>/runs/<run>/launch.toml`, mode 600, a path the profiles deny to
//! every instance; the broker holds no key in memory alone and reads an unknown key's record
//! from there ([`Keys`]). The record's shape is [`LaunchRecord`]; this module is the one that
//! knows it.
//!
//! A key lives as long as its launch. When the launch ends, `zaf launch` once its instance has
//! ended and [`crate::app::launch::end_recorded`] for one ended from outside, the mark
//! [`LAUNCH_ENDED`] is written beside the record ([`end_launch`]), and a key whose record has the
//! mark names nothing. The record itself is never rewritten, so its fields stay as ruling #1803
//! fixed them; a record with no mark beside it, as every record written before the mark, reads
//! as live.
//!
//! A verb the broker runs is a child `zaf` with the record's instance in `ZAF_INSTANCE` and
//! `ZAF_BROKERED` set, so it runs as [`crate::domain::Caller::Brokered`], and with `ZAF_RUN` set to
//! the phase run the record names, so a question it raises is recorded there (#1791); a launch
//! made outside a phase run gets no `ZAF_RUN`, whatever the scheduler's. `epic sign`, `board
//! ruling` and `release` are refused through the broker always (QA C1), whatever the policy table
//! says, the Bookkeeper's key included; `bookkeeper file` runs only for a key whose record names
//! the role `bookkeeper` (0.6.2 D15), since the key, not the caller's environment, is the real
//! boundary.
//!
//! A brokered verb is stopped with what asked for it. Its process group, its own, is appended to
//! the `groups` of the phase run the record names, so a stop of the build or of the task ends it
//! with the instance (D14); a verb whose group cannot be recorded there is ended at once. And
//! the wire's client keeps its end open until its reply, so a connection that closes first (an
//! instance that ended, a call it cancelled) cancels the verb: nobody is left to answer.
//!
//! In 0.6.1's plan this module is `broker.working`: the working broker and the working record,
//! which the scheduler, the launcher and `zaf mcp` wait for.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::adapters::verb_process::VerbProcess;
use crate::app::actions::{
    BROKERED, BROKERED_VAR, INSTANCE_VAR, RELEASE_VAR, ROOT_VAR, VERSION_VAR,
};
use crate::app::mcp::{LineChecker, PROGRAM, REFUSED_EXIT, USAGE_EXIT};
use crate::app::release::ReleaseFolder;
use crate::app::releases::Releases;
use crate::app::schedule::record::record_led_group;
use crate::app::spawn::papers::number_of;
use crate::composition::Composition;
use crate::domain::{
    BookkeeperState, Cancel, CommandPath, ForbiddenSection, Instance, McpCaller, McpVerdict,
    Policy, ReleaseVersion, RoleName, TicketId,
};
use crate::ports::{RUN_VAR, VerbOutcome, VerbRun, VerbRunner};

/// The folder under the state folder that holds the broker's socket and nothing else (0.6.3
/// D73). The container mounts the folder, not the socket, so the socket a restarted scheduler
/// binds is the one the container sees.
pub const BROKER_DIR: &str = "broker";

/// The broker's socket, in [`BROKER_DIR`].
const BROKER_SOCKET: &str = "broker.sock";

/// The broker's socket under the state folder `state`: `<state>/broker/broker.sock`.
pub fn socket_in(state: &Path) -> PathBuf {
    state.join(BROKER_DIR).join(BROKER_SOCKET)
}

/// A launch's record, in its run folder under `<state>/runs/`.
pub const LAUNCH_RECORD: &str = "launch.toml";

/// The mark beside a launch's record that its launch has ended: an empty file, mode 600. Once it
/// is there the record's key names nothing.
pub const LAUNCH_ENDED: &str = "launch.ended";

/// The folder of the run folders, under the state folder.
const RUNS: &str = "runs";

/// The bytes of a launch key: 256 random bits.
const KEY_BYTES: usize = 32;

/// The commands refused through the broker always (QA C1; 0.6.6 D36): signing, rulings and
/// releases are the Engineer's, whatever role a key names and whatever the policy table says.
const NEVER_BROKERED: [&[&str]; 3] = [&["epic", "sign"], &["board", "ruling"], &["release"]];

/// The command the broker runs only for a key whose launch record names [`BOOKKEEPER_ROLE`]
/// (0.6.2 D15): the Bookkeeper's one write, refused to every other key whatever the policy table
/// says.
const BOOKKEEPER_ONLY: &[&str] = &["bookkeeper", "file"];

/// The role whose key may run [`BOOKKEEPER_ONLY`].
const BOOKKEEPER_ROLE: &str = "bookkeeper";

/// The longest request line read, stdin included; a longer one is refused unread.
const MAX_REQUEST: u64 = 16 * 1024 * 1024;

/// How long a connection may take to send its request.
const READ_WAIT: Duration = Duration::from_secs(60);

/// How often the broker looks for a new connection, and so how soon it sees a stop.
const ACCEPT_POLL: Duration = Duration::from_millis(20);

/// How often the broker looks whether the client of a call that runs has gone away.
const HANGUP_POLL: Duration = Duration::from_millis(100);

/// The 256-bit random key one launch gets: it names the launch's [`LaunchRecord`].
///
/// Its text form, in `ZAF_KEY`, on the wire and in the record, is 64 lowercase hex digits.
/// `Debug` never prints it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LaunchKey([u8; KEY_BYTES]);

impl LaunchKey {
    /// A new key of 256 bits from the operating system's random source.
    pub fn generate() -> Result<Self, BrokerError> {
        let mut key = [0; KEY_BYTES];
        fs::File::open("/dev/urandom")?.read_exact(&mut key)?;
        Ok(Self(key))
    }

    /// Whether `self` and `other` are the same key, in a time that does not depend on where
    /// they differ.
    fn matches(&self, other: &Self) -> bool {
        self.0
            .iter()
            .zip(&other.0)
            .fold(0, |differ, (one, two)| differ | (one ^ two))
            == 0
    }
}

impl fmt::Debug for LaunchKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LaunchKey(..)")
    }
}

impl fmt::Display for LaunchKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// Text that is not a launch key: anything but 64 lowercase hex digits.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a launch key: {KEY_BYTES} bytes as 64 lowercase hex digits")]
pub struct NotAKey;

impl FromStr for LaunchKey {
    type Err = NotAKey;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (pairs, rest) = text.as_bytes().as_chunks::<2>();
        if pairs.len() != KEY_BYTES || !rest.is_empty() {
            return Err(NotAKey);
        }
        let mut key = [0; KEY_BYTES];
        for (byte, [high, low]) in key.iter_mut().zip(pairs) {
            *byte = hex_digit(*high)? << 4 | hex_digit(*low)?;
        }
        Ok(Self(key))
    }
}

/// One lowercase hex digit's value.
fn hex_digit(digit: u8) -> Result<u8, NotAKey> {
    match digit {
        b'0'..=b'9' => Ok(digit - b'0'),
        b'a'..=b'f' => Ok(digit - b'a' + 10),
        _ => Err(NotAKey),
    }
}

/// What a launch key names: one launch's record, `<state>/runs/<run>/launch.toml`, mode 600.
///
/// In the file, a TOML table: `key` (the key's text), `instance` (`<role> instance <n> on
/// #<epic>`), `role`, `task` (the ticket number), `workspace` (an absolute path) and, for a launch
/// made inside a phase run, `phase_run` (an absolute path).
///
/// From 0.6.1's release the file is a stored format (ruling #1803): a field may be added as
/// optional, none renamed or removed. A record with no `phase_run` reads as a launch with no phase
/// run. That the launch has ended is not in the record but beside it ([`LAUNCH_ENDED`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRecord {
    /// The launch's key.
    pub key: LaunchKey,
    /// The instance launched.
    pub instance: Instance,
    /// The role the broker's policy is applied to.
    pub role: RoleName,
    /// The ticket it works on: its task, or its epic for a launch on a whole epic.
    pub task: TicketId,
    /// The workspace the broker runs its verbs in.
    pub workspace: PathBuf,
    /// The phase run folder the launcher inherited as `ZAF_RUN`, which the broker's verbs for
    /// this launch run with, so a question raised through it is recorded in that run (D14);
    /// none for a launch made outside a phase run.
    pub phase_run: Option<PathBuf>,
    /// The version a planning session is bound to (0.6.5 D39): a key whose record names one is
    /// answered as [`McpCaller::Planning`] of that version, whatever its role says.
    pub planning: Option<ReleaseVersion>,
}

/// The record as the file holds it, before it is checked.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordFile {
    key: String,
    instance: String,
    role: String,
    task: u64,
    workspace: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    phase_run: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    planning: Option<String>,
}

/// The one field read of a record that may not be the key's.
#[derive(Debug, serde::Deserialize)]
struct KeyOnly {
    key: String,
}

impl LaunchRecord {
    /// Writes the record into the run folder `run` as [`LAUNCH_RECORD`], mode 600, and hands
    /// back its path. A record already there is never overwritten.
    pub fn write(&self, run: &Path) -> Result<PathBuf, BrokerError> {
        let path = run.join(LAUNCH_RECORD);
        let file = RecordFile {
            key: self.key.to_string(),
            instance: self.instance.to_string(),
            role: self.role.to_string(),
            task: self.task.get(),
            workspace: self.workspace.clone(),
            phase_run: self.phase_run.clone(),
            planning: self.planning.as_ref().map(ToString::to_string),
        };
        let text = toml::to_string(&file).map_err(|error| BrokerError::Record {
            path: path.clone(),
            why: error.to_string(),
        })?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?
            .write_all(text.as_bytes())?;
        Ok(path)
    }

    /// The record `text` holds, read from `path`.
    fn parse(path: &Path, text: &str) -> Result<Self, BrokerError> {
        let bad = |why: String| BrokerError::Record {
            path: path.to_path_buf(),
            why,
        };
        let file: RecordFile = toml::from_str(text).map_err(|error| bad(error.to_string()))?;
        let key = file
            .key
            .parse()
            .map_err(|error: NotAKey| bad(error.to_string()))?;
        let instance: Instance = file
            .instance
            .parse()
            .map_err(|error: crate::domain::IdError| bad(error.to_string()))?;
        let role = RoleName::from(file.role.as_str());
        if instance.role != role {
            return Err(bad(format!(
                "its role `{role}` is not its instance's, `{}`",
                instance.role
            )));
        }
        if !file.workspace.is_absolute() {
            return Err(bad("its workspace is not an absolute path".to_owned()));
        }
        if file
            .phase_run
            .as_ref()
            .is_some_and(|run| !run.is_absolute())
        {
            return Err(bad("its phase run is not an absolute path".to_owned()));
        }
        Ok(Self {
            key,
            instance,
            role,
            task: TicketId::from(file.task),
            workspace: file.workspace,
            phase_run: file.phase_run,
            planning: match file.planning.as_deref() {
                None => None,
                Some("") => return Err(bad("its planning version is empty".to_owned())),
                Some(version) => Some(ReleaseVersion::from(version)),
            },
        })
    }

    /// The record in the run folder `run`, read and checked as [`Keys::find`] reads one, whether
    /// or not its launch has ended: what a test of an ended launch reads its record with.
    #[cfg(test)]
    pub(crate) fn read(run: &Path) -> Result<Self, BrokerError> {
        let path = run.join(LAUNCH_RECORD);
        trusted(&path, &fs::symlink_metadata(&path)?)?;
        Self::parse(&path, &fs::read_to_string(&path)?)
    }
}

/// Marks the launch recorded in the run folder `run` ended, with [`LAUNCH_ENDED`] beside its
/// record, so its key names nothing from now on. A folder that holds no record is left as it is,
/// and a launch marked twice stays marked.
pub fn end_launch(run: &Path) -> Result<(), BrokerError> {
    // A record that cannot be looked at is still marked: the mark only takes a key away.
    if fs::symlink_metadata(run.join(LAUNCH_RECORD))
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        return Ok(());
    }
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(run.join(LAUNCH_ENDED))?;
    Ok(())
}

/// Whether the launch recorded in the run folder `run` has ended: anything at its
/// [`LAUNCH_ENDED`] path ends it.
fn ended(run: &Path) -> Result<bool, BrokerError> {
    match fs::symlink_metadata(run.join(LAUNCH_ENDED)) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// The keys the broker knows: the launch records under one state folder, read from disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys {
    state: PathBuf,
}

impl Keys {
    /// The keys of the launches recorded under `state`, the state folder.
    ///
    /// Nothing is read now: every [`Keys::find`] reads the records as they stand, so a launch
    /// recorded later is known, and one whose run folder is gone is not.
    pub fn load(state: &Path) -> Result<Self, BrokerError> {
        Ok(Self {
            state: state.to_path_buf(),
        })
    }

    /// The record `key` names, read from the state folder; none for an unknown key, and none for
    /// the key of a launch that has ended ([`end_launch`]).
    ///
    /// A record that does not read is passed by, as it names no key; the one that names `key`
    /// must also be a plain file of this user's, open to nobody else, or it is an error.
    pub fn find(&self, key: &LaunchKey) -> Result<Option<LaunchRecord>, BrokerError> {
        let runs = match fs::read_dir(self.state.join(RUNS)) {
            Ok(runs) => runs,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        for run in runs {
            let run = run?.path();
            let path = run.join(LAUNCH_RECORD);
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let named = toml::from_str::<KeyOnly>(&text)
                .ok()
                .and_then(|only| only.key.parse::<LaunchKey>().ok());
            if !named.is_some_and(|named| named.matches(key)) {
                continue;
            }
            trusted(&path, &meta)?;
            if ended(&run)? {
                return Ok(None);
            }
            return LaunchRecord::parse(&path, &text).map(Some);
        }
        Ok(None)
    }
}

/// A record the broker may trust: a plain file (no link), owned by this user, mode 600 or less.
fn trusted(path: &Path, meta: &fs::Metadata) -> Result<(), BrokerError> {
    let bad = |why: &str| BrokerError::Record {
        path: path.to_path_buf(),
        why: why.to_owned(),
    };
    if !meta.file_type().is_file() {
        return Err(bad("it is not a plain file"));
    }
    // SAFETY: geteuid has no preconditions and cannot fail.
    if meta.uid() != unsafe { libc::geteuid() } {
        return Err(bad("another user owns it"));
    }
    if meta.mode() & 0o077 != 0 {
        return Err(bad("others may read or write it; its mode must be 600"));
    }
    Ok(())
}

/// Why the broker could not serve, or could not read a key.
#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    /// The socket or a launch record could not be opened, read or written.
    #[error("broker: {0}")]
    Io(#[from] std::io::Error),
    /// A launch record is there and does not read.
    #[error("launch record {} does not read: {why}", .path.display())]
    Record {
        /// The record's file.
        path: PathBuf,
        /// What is wrong with it.
        why: String,
    },
}

/// The keys of the sessions being served, each with the caller it names (0.6.5 D39).
///
/// A session's opener opens its key here ([`Sessions::open`]) and holds the [`SessionKey`] it gets
/// back for as long as it serves the session's tools. When that is dropped, because serving ended
/// or its handle was let go, the key and its caller go with it, so a later call with the key names
/// no caller. Nothing here ends a process.
#[derive(Debug, Clone, Default)]
pub struct Sessions {
    table: Arc<Mutex<Vec<(LaunchKey, McpCaller)>>>,
}

impl Sessions {
    /// Opens `key` as the key of `caller`'s session; it names `caller` until the returned handle
    /// is dropped.
    pub fn open(&self, key: LaunchKey, caller: McpCaller) -> SessionKey {
        self.locked().push((key.clone(), caller));
        SessionKey {
            sessions: self.clone(),
            key,
        }
    }

    /// The caller `key` names: none for an unknown key and for the key of a session that ended.
    pub fn caller(&self, key: &LaunchKey) -> Option<McpCaller> {
        self.locked()
            .iter()
            .find(|(open, _)| open.matches(key))
            .map(|(_, caller)| caller.clone())
    }

    /// The table, whatever a panicking holder left: a list of pairs is never half-written.
    fn locked(&self) -> std::sync::MutexGuard<'_, Vec<(LaunchKey, McpCaller)>> {
        self.table
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// An open session's key, held by its opener; dropping it ends the key.
#[derive(Debug)]
pub struct SessionKey {
    sessions: Sessions,
    key: LaunchKey,
}

impl SessionKey {
    /// The key, for the session's environment.
    pub fn key(&self) -> &LaunchKey {
        &self.key
    }
}

impl Drop for SessionKey {
    fn drop(&mut self) {
        self.sessions
            .locked()
            .retain(|(open, _)| !open.matches(&self.key));
    }
}

/// Builds the runner of one call for the launch its key names.
type RunnerFor = dyn Fn(&LaunchRecord) -> Box<dyn VerbRunner> + Send + Sync;

/// What answers a request: the keys, the line checker, the manifest's `[forbidden]` and the
/// runner of a launch's calls.
struct Service {
    /// The launches' keys; none for the broker of one session, which knows its own key alone.
    keys: Option<Keys>,
    /// The one session this service answers, when it is a session's (0.6.5 D39).
    session: Option<SessionAccess>,
    checker: Arc<dyn LineChecker>,
    forbidden: ForbiddenSection,
    runner_for: Box<RunnerFor>,
    /// The release the body of an epic names, or none when it names none or cannot be read:
    /// what a planning session's `epic show` is judged by.
    epic_release: Box<EpicRelease>,
    /// The key of the release a command names, or none when no release has that name: what a
    /// planning session's command is judged by (0.6.6 D31).
    release_key: Box<ReleaseKey>,
}

/// Reads the release of an epic off the board.
type EpicRelease = dyn Fn(TicketId) -> Option<String> + Send + Sync;

/// Resolves a release name to its key.
type ReleaseKey = dyn Fn(&str) -> Option<ReleaseVersion> + Send + Sync;

/// The key of the release `name` names in the project at `root` (D8), read as it stands now;
/// none when no release has the name or the project cannot be read, so the call is refused.
fn release_key(root: &Path, name: &str) -> Option<ReleaseVersion> {
    let composition = Composition::discover(root).ok()?;
    let vcs = composition.vcs().ok();
    let forge = composition.forge().ok();
    let releases = Releases::read(
        composition.root(),
        composition.manifest(),
        &composition.state_dir(),
        vcs.as_deref(),
        forge.as_deref(),
    );
    releases
        .resolve(name)
        .ok()
        .map(|release| release.key.clone())
}

/// What a session's service holds: the key it was given and the version it plans, in memory only
/// (0.6.5 I6), and the runner of its verbs in the project's root.
struct SessionAccess {
    key: LaunchKey,
    version: ReleaseVersion,
    root: PathBuf,
    /// The runner of one call, made at each call ([`session_runner`]).
    runner_for: Box<dyn Fn() -> VerbProcess + Send + Sync>,
}

/// One request on the wire (I8).
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    key: String,
    tool: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    stdin: Option<String>,
}

/// One reply on the wire (I8).
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct Reply {
    exit: i32,
    stdout: String,
    stderr: String,
}

impl From<VerbOutcome> for Reply {
    fn from(outcome: VerbOutcome) -> Self {
        Self {
            exit: outcome.exit,
            stdout: outcome.stdout,
            stderr: outcome.stderr,
        }
    }
}

impl Reply {
    /// A reply with no output, `stderr` its one line and `exit` its code.
    fn says(exit: i32, stderr: impl Into<String>) -> Self {
        Self {
            exit,
            stdout: String::new(),
            stderr: stderr.into(),
        }
    }
}

/// How often a client waiting on its reply looks at its cancel flag.
const REPLY_POLL: Duration = Duration::from_millis(100);

/// The client end of the wire (I8): what a launched instance's `zaf mcp` sends each call
/// through, with the key its launch was given.
#[derive(Debug, Clone)]
pub struct BrokerClient {
    socket: PathBuf,
    key: LaunchKey,
}

impl BrokerClient {
    /// A client of the broker on `socket` (`ZAF_BROKER`), calling with `key` (`ZAF_KEY`).
    pub fn new(socket: PathBuf, key: LaunchKey) -> Self {
        Self { socket, key }
    }

    /// Sends one call, `tool` with `args` and `stdin`, and hands back the broker's answer.
    ///
    /// Nothing runs here: what the broker refuses comes back as its refusal. A broker that
    /// does not answer, or answers off the wire's shape, is an outcome with its reason on
    /// `stderr` and exit 2, as a run that could not start is; so is a call `cancel` stops.
    pub fn send(
        &self,
        tool: &str,
        args: Vec<String>,
        stdin: Option<String>,
        cancel: &Cancel,
    ) -> VerbOutcome {
        let request = Request {
            key: self.key.to_string(),
            tool: tool.to_owned(),
            args,
            stdin,
        };
        match self.exchange(&request, cancel) {
            Ok(Some(reply)) => VerbOutcome {
                stdout: reply.stdout,
                stderr: reply.stderr,
                exit: reply.exit,
            },
            Ok(None) => failed("zaf mcp: the call was cancelled".to_owned()),
            Err(why) => failed(format!(
                "zaf mcp: the broker on {} did not answer: {why}; a launched instance's calls go through the scheduler's broker",
                self.socket.display()
            )),
        }
    }

    /// Writes `request` and reads the reply, or none when `cancel` is raised first.
    fn exchange(&self, request: &Request, cancel: &Cancel) -> io::Result<Option<Reply>> {
        let mut stream = UnixStream::connect(&self.socket)?;
        let mut line = serde_json::to_string(request).map_err(io::Error::other)?;
        line.push('\n');
        stream.write_all(line.as_bytes())?;
        stream.set_read_timeout(Some(REPLY_POLL))?;
        let mut reader = BufReader::new(stream);
        let mut reply = Vec::new();
        loop {
            if cancel.is_cancelled() {
                return Ok(None);
            }
            // A read that timed out keeps what it read; the next one goes on from there.
            match reader.read_until(b'\n', &mut reply) {
                Ok(_) => break,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                Err(error) => return Err(error),
            }
        }
        if !reply.ends_with(b"\n") {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "it closed before its reply ended",
            ));
        }
        serde_json::from_slice(&reply)
            .map(Some)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

/// The outcome of a call the client could not carry: `why` on `stderr`, exit 2.
fn failed(why: String) -> VerbOutcome {
    VerbOutcome {
        stdout: String::new(),
        stderr: why,
        exit: USAGE_EXIT,
    }
}

/// Whether `path` is the command `words` names, or one under it.
fn names(path: &CommandPath, words: &[&str]) -> bool {
    path.words.len() >= words.len()
        && path
            .words
            .iter()
            .zip(words)
            .all(|(word, named)| word == named)
}

/// The watch on a connection while its call runs: it raises its [`Cancel`] once the client has
/// gone away, read as the end of its stream or an error on it, and ends when it is dropped.
///
/// The wire's client sends nothing after its request line and keeps its end open until the
/// reply, so a client that shuts its sending half is gone too. What a client does send after its
/// line is no request, and is read only to be passed by.
struct Hangup {
    cancel: Cancel,
    done: Arc<AtomicBool>,
}

impl Hangup {
    /// Watches `stream` on a thread of its own, through a handle of its own.
    fn watch(stream: &UnixStream) -> io::Result<Self> {
        let mut probe = stream.try_clone()?;
        probe.set_read_timeout(Some(HANGUP_POLL))?;
        let cancel = Cancel::new();
        let done = Arc::new(AtomicBool::new(false));
        let (raise, finished) = (cancel.clone(), Arc::clone(&done));
        thread::spawn(move || {
            let mut passed = [0; 64];
            while !finished.load(Ordering::SeqCst) {
                match probe.read(&mut passed) {
                    Ok(0) => {
                        raise.cancel();
                        break;
                    }
                    Ok(_) => {}
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock
                                | io::ErrorKind::TimedOut
                                | io::ErrorKind::Interrupted
                        ) => {}
                    Err(_) => {
                        raise.cancel();
                        break;
                    }
                }
            }
        });
        Ok(Self { cancel, done })
    }
}

impl Drop for Hangup {
    fn drop(&mut self) {
        // The thread sees it within one poll and lets its handle go.
        self.done.store(true, Ordering::SeqCst);
    }
}

impl Service {
    /// The reply to one request line. Nothing runs unless the key names a record and the call
    /// passes the policy for the record's role; a verb that runs is stopped once `cancel` is
    /// raised.
    fn answer(&self, line: &str, cancel: &Cancel) -> Reply {
        let request: Request = match serde_json::from_str(line) {
            Ok(request) => request,
            Err(error) => {
                return Reply::says(
                    USAGE_EXIT,
                    format!(
                        "zaf broker: a request is one JSON line {{key, tool, args, stdin}}: {error}"
                    ),
                );
            }
        };
        let key = request.key.parse::<LaunchKey>();
        if let (Ok(key), Some(session)) = (&key, &self.session)
            && session.key.matches(key)
        {
            return self.answer_session(session, request.tool, request.args, request.stdin, cancel);
        }
        let found = key.map(|key| match &self.keys {
            Some(keys) => keys.find(&key),
            None => Ok(None),
        });
        let record = match found {
            Ok(Ok(Some(record))) => record,
            Err(NotAKey) | Ok(Ok(None)) => {
                return Reply::says(
                    REFUSED_EXIT,
                    "zaf broker: the launch key is unknown, or its launch has ended; an instance gets its key from `zaf launch`",
                );
            }
            Ok(Err(error)) => return Reply::says(USAGE_EXIT, format!("zaf broker: {error}")),
        };
        let mut argv = vec![PROGRAM.to_owned(), request.tool];
        argv.extend(request.args);
        let mut path = match self.checker.check(&argv) {
            Ok(path) => path,
            Err(message) => return Reply::says(USAGE_EXIT, message),
        };
        // A planning session's call on an epic is judged by that epic's version, read off the
        // board here, never taken from the caller.
        if record.planning.is_some()
            && path.version.is_none()
            && let Some(epic) = path.epic
        {
            path.version = (self.epic_release)(epic);
        }
        if let Some(refusal) = self.refusal(&record, &path) {
            return Reply::says(REFUSED_EXIT, refusal);
        }
        let run = VerbRun {
            argv,
            stdin: request.stdin,
            cwd: record.workspace.clone(),
        };
        (self.runner_for)(&record).run(run, &|_| {}, cancel).into()
    }

    /// The reply to a call of the session's own key: judged as a planning session of its
    /// version (0.6.5 D39), then run in the project's root.
    fn answer_session(
        &self,
        session: &SessionAccess,
        tool: String,
        args: Vec<String>,
        stdin: Option<String>,
        cancel: &Cancel,
    ) -> Reply {
        let mut argv = vec![PROGRAM.to_owned(), tool];
        argv.extend(args);
        let mut path = match self.checker.check(&argv) {
            Ok(path) => path,
            Err(message) => return Reply::says(USAGE_EXIT, message),
        };
        // The epic's version is read off the board here, never taken from the caller.
        if path.version.is_none()
            && let Some(epic) = path.epic
        {
            path.version = (self.epic_release)(epic);
        }
        if NEVER_BROKERED.iter().any(|never| names(&path, never)) {
            return Reply::says(
                REFUSED_EXIT,
                format!(
                    "zaf {} is refused through the broker: signing, rulings and releases are the Engineer's",
                    path.words.join(" ")
                ),
            );
        }
        let caller = McpCaller::Planning(session.version.clone());
        if let McpVerdict::Refuse { what, way_on } = Policy::judge_named(
            &caller,
            &path,
            &self.forbidden,
            BookkeeperState::Off,
            &self.release_key,
        ) {
            return Reply::says(REFUSED_EXIT, format!("{what} is refused: {way_on}"));
        }
        let run = VerbRun {
            argv,
            stdin,
            cwd: session.root.clone(),
        };
        (session.runner_for)().run(run, &|_| {}, cancel).into()
    }

    /// The one line that refuses `path` to `role`, if anything does. `NEVER_BROKERED` holds for
    /// every role, the Bookkeeper's included; `bookkeeper file` runs only for the Bookkeeper's
    /// key, and then only as far as the policy table lets it.
    fn refusal(&self, record: &LaunchRecord, path: &CommandPath) -> Option<String> {
        let role = &record.role;
        if NEVER_BROKERED.iter().any(|never| names(path, never)) {
            return Some(format!(
                "zaf {} is refused through the broker: signing and rulings are the Engineer's, in zaf's chair",
                path.words.join(" ")
            ));
        }
        if names(path, BOOKKEEPER_ONLY) && role.as_str() != BOOKKEEPER_ROLE {
            return Some(format!(
                "zaf {} is refused through the broker to the role `{role}`: only the Bookkeeper files an answer set",
                path.words.join(" ")
            ));
        }
        // The key's record names the caller: a planning session of a version, or an instance.
        let caller = record.planning.as_ref().map_or_else(
            || McpCaller::Instance(role.clone()),
            |version| McpCaller::Planning(version.clone()),
        );
        // The broker's caller is never the outside one, which is the Bookkeeper's state's only
        // concern.
        match Policy::judge_named(
            &caller,
            path,
            &self.forbidden,
            BookkeeperState::Off,
            &self.release_key,
        ) {
            McpVerdict::Run => None,
            McpVerdict::Refuse { what, way_on } => Some(format!("{what} is refused: {way_on}")),
        }
    }

    /// Reads one request from `stream` and writes its reply. The call is cancelled once its
    /// client has gone away ([`Hangup`]).
    fn serve_one(&self, mut stream: UnixStream) -> io::Result<()> {
        stream.set_read_timeout(Some(READ_WAIT))?;
        let mut reader = BufReader::new((&stream).take(MAX_REQUEST + 1));
        let mut line = String::new();
        let reply = match reader.read_line(&mut line) {
            Ok(_) if line.ends_with('\n') => {
                let hangup = Hangup::watch(&stream)?;
                self.answer(&line, &hangup.cancel)
            }
            Ok(_) => Reply::says(
                USAGE_EXIT,
                "zaf broker: a request is one line, ended by a newline, under 16 MiB",
            ),
            Err(error) => Reply::says(
                USAGE_EXIT,
                format!("zaf broker: the request does not read: {error}"),
            ),
        };
        drop(reader);
        let mut text = serde_json::to_string(&reply).map_err(io::Error::other)?;
        text.push('\n');
        stream.write_all(text.as_bytes())
    }
}

/// A broker serving on its socket. It serves until it is dropped, and removes its socket then.
#[derive(Debug)]
pub struct Broker {
    socket: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Broker {
    /// The socket it serves on, for `ZAF_BROKER`.
    pub fn socket(&self) -> &Path {
        &self.socket
    }
}

impl Drop for Broker {
    fn drop(&mut self) {
        // The accepting thread sees the stop within one poll, whether or not its socket's
        // path still exists.
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = fs::remove_file(&self.socket);
    }
}

/// Serves zaf's tools on `socket` (mode 600) to the launches `keys` knows, with
/// `composition`'s `[forbidden]` and the scheduler's environment. `checker` parses a call's line
/// as the binary would, for the policy to read.
///
/// `version` is the version the host builds, which every brokered verb runs with as `ZAF_VERSION`.
///
/// A socket another broker answers on is an error; one left by a broker that is gone is replaced.
pub fn serve(
    composition: &Composition,
    socket: &Path,
    keys: Keys,
    checker: Arc<dyn LineChecker>,
    version: Option<&str>,
) -> Result<Broker, BrokerError> {
    serve_running(
        composition,
        socket,
        keys,
        checker,
        VerbProcess::new(),
        version,
    )
}

/// [`serve`], with each launch's verbs run by `process` in place of this binary: a broker served
/// from a test's own process runs the built binary through a [`VerbProcess::standing_in`].
pub fn serve_running(
    composition: &Composition,
    socket: &Path,
    keys: Keys,
    checker: Arc<dyn LineChecker>,
    process: VerbProcess,
    version: Option<&str>,
) -> Result<Broker, BrokerError> {
    let commands = &composition.manifest().forbidden.commands;
    let version = version.map(str::to_owned);
    let root = composition.root().to_path_buf();
    let epic_root = root.clone();
    let release_root = root.clone();
    let service = Service {
        release_key: Box::new(move |name| release_key(&release_root, name)),
        epic_release: Box::new(move |epic| {
            let composition = Composition::discover(&epic_root).ok()?;
            let board = composition.board().ok()?;
            let epic = board.epic(epic).ok()?;
            epic.release().map(str::to_owned)
        }),
        keys: Some(keys),
        session: None,
        checker,
        forbidden: ForbiddenSection::new(commands.iter().map(AsRef::as_ref)),
        runner_for: Box::new(move |record: &LaunchRecord| -> Box<dyn VerbRunner> {
            Box::new(verb_runner(
                process.clone(),
                &root,
                record,
                version.as_deref(),
            ))
        }),
    };
    listen(socket, service)
}

/// Serves the tools of one planning session of `version` on `socket` (mode 600) to the caller
/// that holds `key`, which only this process knows (0.6.5 D39, I6): no launch record names it.
/// Its verbs run by `process` in the project's root, with the variables of [`session_runner`].
/// `checker` parses a call's line as the binary would.
pub fn serve_for_session(
    composition: &Composition,
    socket: &Path,
    key: LaunchKey,
    version: &ReleaseVersion,
    checker: Arc<dyn LineChecker>,
    process: VerbProcess,
) -> Result<Broker, BrokerError> {
    let commands = &composition.manifest().forbidden.commands;
    let root = composition.root().to_path_buf();
    let epic_root = root.clone();
    let folder = ReleaseFolder::of(&root, composition.manifest(), version.as_str());
    let (planned, runner_root) = (version.clone(), root.clone());
    let release_root = root.clone();
    let service = Service {
        release_key: Box::new(move |name| release_key(&release_root, name)),
        epic_release: Box::new(move |epic| {
            let composition = Composition::discover(&epic_root).ok()?;
            let board = composition.board().ok()?;
            board.epic(epic).ok()?.release().map(str::to_owned)
        }),
        keys: None,
        session: Some(SessionAccess {
            key,
            version: version.clone(),
            root,
            runner_for: Box::new(move || {
                session_runner(process.clone(), &runner_root, &folder, &planned)
            }),
        }),
        checker,
        forbidden: ForbiddenSection::new(commands.iter().map(AsRef::as_ref)),
        runner_for: Box::new(|_| Box::new(VerbProcess::new())),
    };
    listen(socket, service)
}

/// `process` made the runner of one call of the planning session of `release`, whose papers are
/// in `folder` (0.6.6 D26): `ZAF_RELEASE` is the release's key, and `ZAF_VERSION` its number,
/// read as it stands now. With no number, or a `release.toml` that does not read, the verb has no
/// `ZAF_VERSION`, not even one of the host's.
fn session_runner(
    process: VerbProcess,
    root: &Path,
    folder: &ReleaseFolder,
    release: &ReleaseVersion,
) -> VerbProcess {
    let mut vars = vec![
        (ROOT_VAR.into(), root.as_os_str().to_owned()),
        (RELEASE_VAR.into(), release.as_str().into()),
        (BROKERED_VAR.into(), BROKERED.into()),
    ];
    if let Ok(Some(number)) = number_of(folder, release) {
        vars.push((VERSION_VAR.into(), number.as_str().into()));
    }
    process
        .without(vec![RUN_VAR.into(), VERSION_VAR.into()])
        .brokered(vars)
}

/// `process` made the runner of `record`'s verbs: [`brokered_vars`] set over the scheduler's
/// environment, whose own `ZAF_RUN`, if it has one, no verb inherits, so a verb's phase run is
/// the record's alone. Each verb's process group is appended to that phase run's `groups`, so a
/// stop that ends the phase run ends the verb too (D14).
fn verb_runner(
    process: VerbProcess,
    root: &Path,
    record: &LaunchRecord,
    version: Option<&str>,
) -> VerbProcess {
    let process = process
        .without(vec![RUN_VAR.into()])
        .brokered(brokered_vars(root, record, version));
    match record.phase_run.clone() {
        Some(run) => process.on_start(move |group| {
            let leader = crate::adapters::process::holder_of(group.get());
            record_led_group(&run, group, leader.as_ref())
                .map_err(|error| format!("the phase run {}: {error}", run.display()))
        }),
        None => process,
    }
}

/// The variables a brokered verb runs with: its instance, marked as come through the broker, and
/// the project root as `ZAF_ROOT` (a workspace may hold a manifest of its own, so discovery reads
/// the root and does not walk to it), the version the scheduler builds as `ZAF_VERSION`, when the
/// broker's host builds one, and the phase run its launch inherited as `ZAF_RUN`, when it had
/// one. The scheduler's own environment carries no `ZAF_VERSION`, so without it a brokered `zaf
/// do sync-base` could not name the integration branch, whose pattern holds `{version}`.
fn brokered_vars(
    root: &Path,
    record: &LaunchRecord,
    version: Option<&str>,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    let mut vars = vec![
        (ROOT_VAR.into(), root.as_os_str().to_owned()),
        (INSTANCE_VAR.into(), record.instance.to_string().into()),
        (BROKERED_VAR.into(), BROKERED.into()),
    ];
    if let Some(version) = version {
        vars.push((VERSION_VAR.into(), version.into()));
    }
    if let Some(run) = &record.phase_run {
        vars.push((RUN_VAR.into(), run.clone().into_os_string()));
    }
    vars
}

/// Binds `socket`, mode 600 from the first moment it can be reached, and serves `service` on a
/// thread of its own, each connection on a thread of its own.
fn listen(socket: &Path, service: Service) -> Result<Broker, BrokerError> {
    let folder = socket.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    clear(socket)?;
    // Bound under a name of its own, made 600, then moved into place, so the path the
    // instances are given is never open wider. A call that reaches the binding first still
    // needs a key. The binding is beside the socket's folder, not in it: that folder holds
    // the socket alone, and a socket's path has little room to grow.
    let name = socket
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| BROKER_SOCKET.to_owned());
    let binding = folder
        .parent()
        .unwrap_or(folder)
        .join(format!(".{name}.{}", std::process::id()));
    let _ = fs::remove_file(&binding);
    let listener = UnixListener::bind(&binding)?;
    let placed = fs::set_permissions(&binding, fs::Permissions::from_mode(0o600))
        .and_then(|()| fs::rename(&binding, socket));
    if let Err(error) = placed {
        let _ = fs::remove_file(&binding);
        return Err(error.into());
    }
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = Arc::clone(&stop);
    let service = Arc::new(service);
    // Accepts without blocking, so a stop is seen within one poll even when the socket's path
    // is gone and nothing can connect to wake the thread.
    listener.set_nonblocking(true)?;
    let thread = thread::spawn(move || {
        while !stopped.load(Ordering::SeqCst) {
            let stream = match listener.accept() {
                Ok((stream, _)) => stream,
                Err(_) => {
                    thread::sleep(ACCEPT_POLL);
                    continue;
                }
            };
            let service = Arc::clone(&service);
            thread::spawn(move || {
                // A client that went away has nobody to tell.
                let _ = stream
                    .set_nonblocking(false)
                    .and_then(|()| service.serve_one(stream));
            });
        }
    });
    Ok(Broker {
        socket: socket.to_path_buf(),
        stop,
        thread: Some(thread),
    })
}

/// Makes room for a socket at `socket`: an error when a broker answers there or something not a
/// socket is there, and a stale socket is removed.
fn clear(socket: &Path) -> Result<(), BrokerError> {
    let meta = match fs::symlink_metadata(socket) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if !meta.file_type().is_socket() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} is there and is not a socket", socket.display()),
        )
        .into());
    }
    if UnixStream::connect(socket).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("a broker already answers on {}", socket.display()),
        )
        .into());
    }
    fs::remove_file(socket)?;
    Ok(())
}

#[cfg(test)]
mod tests;
