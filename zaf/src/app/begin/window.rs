//! The hand-off record of a session run in its own window (0.6.4 D16 to D21, I7).
//!
//! The chair writes `<state>/begin/<version>/<phase>.<handle>.window`: JSON, mode 600, in a
//! folder of mode 700, written whole. It holds the root, the version, the phase, the phase's
//! environment and a state: handed, then running, then ended. The ready token is in the record,
//! never on a command line. The record is zaf's own, never a contract (I7): its stored shape is
//! this module's alone.
//!
//! A record keeps its path from hand to removal. A window claims it by renaming it aside, which
//! one process alone can do, and puts it back as running; the chair withdraws it the same way and
//! removes it only while it is still handed. So a record is claimed at most once, and a withdrawn
//! one never.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use super::{READY_DIR, session_token};
use crate::app::actions::PhaseEnv;
use crate::app::release::Phase;
use crate::domain::DeliverableId;

/// How a window's session ended (D16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowEnd {
    /// The session exited with this code.
    Code(i32),
    /// The window was closed, or the session was hung up.
    HungUp,
}

/// Where a record's session is (D16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowState {
    /// The chair wrote the record; no window has claimed it yet.
    Handed,
    /// A window claimed the record and runs the session as `pid`, since `at`.
    Running {
        /// The session's process.
        pid: u32,
        /// When it started.
        at: SystemTime,
    },
    /// The session ended, at `at`.
    Ended {
        /// How it ended.
        end: WindowEnd,
        /// When it ended.
        at: SystemTime,
    },
}

/// One hand-off record (D16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowRecord {
    /// The project's root.
    pub root: PathBuf,
    /// The release.
    pub version: String,
    /// The phase the session runs.
    pub phase: Phase,
    /// The phase's environment, the ready file and `ZAF_DELIVERABLE` included.
    pub env: PhaseEnv,
    /// Where the session is.
    pub state: WindowState,
}

/// Why a window could not claim a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowRefusal {
    /// Another window claimed it first.
    Taken,
    /// The chair took it back (D20).
    Withdrawn,
    /// It could not be read or written: the error's sentence.
    Io(String),
}

/// A record's file name ends so.
const EXTENSION: &str = "window";
/// The name a record has while one window claims it.
const CLAIMING: &str = "claiming";
/// The name a record has while the chair withdraws it.
const WITHDRAWING: &str = "withdrawing";

/// `hand(state_dir, record)`: writes `record` whole and private under `state_dir`, handing back
/// its path, `<state>/begin/<version>/<phase>.<handle>.window`. The handle is a new
/// [`session_token`], never the ready file's token. The folder is made mode 700 and the file
/// mode 600, through a temporary file and a rename.
pub fn hand(state_dir: &Path, record: &WindowRecord) -> io::Result<PathBuf> {
    let version = path_part(&record.version)?;
    let folder = state_dir.join(READY_DIR).join(version);
    private_folder(&folder)?;
    let phase = super::phase_word(record.phase);
    let ready_name = record
        .env
        .ready
        .as_deref()
        .and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    loop {
        let handle = session_token();
        if ready_name.contains(&handle) {
            continue;
        }
        let path = folder.join(format!("{phase}.{handle}.{EXTENSION}"));
        if std::fs::symlink_metadata(&path).is_ok() {
            continue;
        }
        write_whole(&path, record)?;
        return Ok(path);
    }
}

/// `claim(path)`: takes the handed record at `path` for one window, once: it is renamed aside,
/// which only one process can do, and put back as running with this process's pid, so any later
/// claim finds it taken. A record the chair took back is refused as withdrawn.
pub fn claim(path: &Path) -> Result<WindowRecord, WindowRefusal> {
    let aside = beside(path, CLAIMING);
    if let Err(error) = std::fs::rename(path, &aside) {
        return Err(if error.kind() == io::ErrorKind::NotFound {
            missing_refusal(path)
        } else {
            WindowRefusal::Io(error.to_string())
        });
    }
    let io = |error: io::Error| WindowRefusal::Io(error.to_string());
    let mut record = match read_file(&aside) {
        Ok(record) => record,
        Err(error) => {
            let _ = put_back(&aside, path);
            return Err(io(error));
        }
    };
    if record.state != WindowState::Handed {
        put_back(&aside, path).map_err(io)?;
        return Err(WindowRefusal::Taken);
    }
    record.state = WindowState::Running {
        pid: std::process::id(),
        at: SystemTime::now(),
    };
    write_whole(&aside, &record).map_err(io)?;
    put_back(&aside, path).map_err(io)?;
    Ok(record)
}

/// `withdraw(path)`: takes an unclaimed record back for the chair; true when it was taken back.
/// Once it is, no claim succeeds. A record a window claimed stays, and this is false.
pub fn withdraw(path: &Path) -> bool {
    let aside = beside(path, WITHDRAWING);
    if std::fs::rename(path, &aside).is_err() {
        return false;
    }
    match read_file(&aside) {
        Ok(record) if record.state == WindowState::Handed => std::fs::remove_file(&aside).is_ok(),
        _ => {
            let _ = put_back(&aside, path);
            false
        }
    }
}

/// `update(path, state)`: writes the record's new state whole: running, then ended (D18).
pub fn update(path: &Path, state: WindowState) -> io::Result<()> {
    let mut record = read(path)?;
    record.state = state;
    write_whole(path, &record)
}

/// `read(path)`: the record at `path`, for the chair's poll (D19). A record a window is claiming
/// at that moment is read where it stands aside.
pub fn read(path: &Path) -> io::Result<WindowRecord> {
    match read_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => read_file(&beside(path, CLAIMING))
            .or_else(|_| read_file(&beside(path, WITHDRAWING)))
            .map_err(|_| error),
        read => read,
    }
}

/// `remove(path)`: removes the record once its sign question is answered (D21).
pub fn remove(path: &Path) -> io::Result<()> {
    std::fs::remove_file(path)
}

/// `records(state_dir, version)`: each record of `version` under `state_dir`, with its path,
/// in the order of their paths (D21). A file that does not read as a record is left out.
pub fn records(state_dir: &Path, version: &str) -> Vec<(PathBuf, WindowRecord)> {
    let Ok(version) = path_part(version) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(state_dir.join(READY_DIR).join(version)) else {
        return Vec::new();
    };
    let mut found: Vec<(PathBuf, WindowRecord)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension() == Some(OsStr::new(EXTENSION)))
        .filter_map(|path| read_file(&path).ok().map(|record| (path, record)))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// `command_line(zaf, record)`: the window's command, `<zaf> begin window <record>` (D17); it
/// never holds the ready token, which stays in the record.
pub fn command_line(zaf: &Path, record: &Path) -> Vec<OsString> {
    vec![
        zaf.as_os_str().to_owned(),
        OsString::from("begin"),
        OsString::from("window"),
        record.as_os_str().to_owned(),
    ]
}

/// `text` as one path part: refused when empty, `.`, `..` or holding a separator, so a version
/// cannot point the record outside its folder.
fn path_part(text: &str) -> io::Result<&str> {
    if text.is_empty() || text == "." || text == ".." || text.contains(['/', '\0']) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{text:?} is no version a record's folder can be named for"),
        ));
    }
    Ok(text)
}

/// Makes `folder` and those above it, and sets `folder` itself to mode 700.
fn private_folder(folder: &Path) -> io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
}

/// The name a record has while it stands aside, `<path>.<suffix>`.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(suffix);
    PathBuf::from(name)
}

/// Puts the record standing aside at `aside` back at `path`, never over a record written there
/// meanwhile: that one is newer, and the one aside is dropped.
fn put_back(aside: &Path, path: &Path) -> io::Result<()> {
    match std::fs::hard_link(aside, path) {
        Ok(()) => std::fs::remove_file(aside),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => std::fs::remove_file(aside),
        Err(error) => Err(error),
    }
}

/// Why a claim found no record at `path`: one a window is claiming, or has put back, is taken;
/// one the chair is withdrawing is taken only when it is no longer handed; else it is withdrawn.
fn missing_refusal(path: &Path) -> WindowRefusal {
    if std::fs::symlink_metadata(path).is_ok()
        || std::fs::symlink_metadata(beside(path, CLAIMING)).is_ok()
    {
        return WindowRefusal::Taken;
    }
    match read_file(&beside(path, WITHDRAWING)) {
        Ok(record) if record.state != WindowState::Handed => WindowRefusal::Taken,
        _ => WindowRefusal::Withdrawn,
    }
}

/// Writes `record` to `path` whole: into a new mode-600 file beside it, never through a link,
/// then renamed over it.
fn write_whole(path: &Path, record: &WindowRecord) -> io::Result<()> {
    let text = serde_json::to_string_pretty(&Stored::from(record)).map_err(io::Error::other)?;
    let temp = beside(path, &format!("{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&temp)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        file.write_all(text.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        std::fs::rename(&temp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// Reads the record at `path`, never through a link.
fn read_file(path: &Path) -> io::Result<WindowRecord> {
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    let stored: Stored = serde_json::from_str(&text)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    stored.into_record()
}

/// The record as it is stored: the shape is this module's decision alone (D16, I7).
#[derive(Serialize, Deserialize)]
struct Stored {
    root: PathBuf,
    version: String,
    phase: String,
    env: StoredEnv,
    state: StoredState,
}

/// The phase's environment as it is stored.
#[derive(Serialize, Deserialize)]
struct StoredEnv {
    version: String,
    phase: String,
    release_dir: PathBuf,
    input: Option<PathBuf>,
    ready: Option<PathBuf>,
    deliverable: Option<DeliverableId>,
}

/// The state as it is stored; a time is RFC 3339 to the nanosecond, and an end with no code is a
/// hang-up.
#[derive(Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
enum StoredState {
    Handed,
    Running { pid: u32, at: String },
    Ended { code: Option<i32>, at: String },
}

impl From<&WindowRecord> for Stored {
    fn from(record: &WindowRecord) -> Self {
        let stamp = |at: SystemTime| humantime::format_rfc3339_nanos(at).to_string();
        let env = &record.env;
        Self {
            root: record.root.clone(),
            version: record.version.clone(),
            phase: record.phase.name().to_owned(),
            env: StoredEnv {
                version: env.version.clone(),
                phase: env.phase.clone(),
                release_dir: env.release_dir.clone(),
                input: env.input.clone(),
                ready: env.ready.clone(),
                deliverable: env.deliverable.clone(),
            },
            state: match record.state {
                WindowState::Handed => StoredState::Handed,
                WindowState::Running { pid, at } => StoredState::Running { pid, at: stamp(at) },
                WindowState::Ended { end, at } => StoredState::Ended {
                    code: match end {
                        WindowEnd::Code(code) => Some(code),
                        WindowEnd::HungUp => None,
                    },
                    at: stamp(at),
                },
            },
        }
    }
}

impl Stored {
    /// The record this stored shape holds; a phase or a time that does not read is invalid data.
    fn into_record(self) -> io::Result<WindowRecord> {
        let invalid = |what: String| io::Error::new(io::ErrorKind::InvalidData, what);
        let time = |at: &str| {
            humantime::parse_rfc3339(at).map_err(|_| invalid(format!("{at:?} is no time")))
        };
        let phase = [Phase::Understanding, Phase::Objectives, Phase::Design]
            .into_iter()
            .find(|phase| phase.name() == self.phase)
            .ok_or_else(|| invalid(format!("{:?} is no phase a window runs", self.phase)))?;
        let state = match self.state {
            StoredState::Handed => WindowState::Handed,
            StoredState::Running { pid, at } => WindowState::Running {
                pid,
                at: time(&at)?,
            },
            StoredState::Ended { code, at } => WindowState::Ended {
                end: code.map_or(WindowEnd::HungUp, WindowEnd::Code),
                at: time(&at)?,
            },
        };
        Ok(WindowRecord {
            root: self.root,
            version: self.version,
            phase,
            env: PhaseEnv {
                version: self.env.version,
                phase: self.env.phase,
                release_dir: self.env.release_dir,
                input: self.env.input,
                ready: self.env.ready,
                deliverable: self.env.deliverable,
            },
            state,
        })
    }
}

pub mod resume;
pub mod session;

#[cfg(test)]
mod tests;
