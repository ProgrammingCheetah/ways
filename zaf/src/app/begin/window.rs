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

use serde::{Deserialize, Serialize};

use super::{READY_DIR, session_token};
use crate::app::actions::{PhaseEnv, RunRelease};
use crate::app::release::Phase;
use crate::domain::DeliverableId;
use crate::ports::Holder;

/// How a window's session ended (D16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowEnd {
    /// The session exited with this code.
    Code(i32),
    /// The window was closed, or the session was hung up.
    HungUp,
}

/// Where a record's session is (D16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowState {
    /// The chair wrote the record; no window has claimed it yet.
    Handed,
    /// A window claimed the record and runs the session as `process`. A holder with an empty
    /// start is an old record's: it counts as running only while its process is a zaf.
    Running {
        /// The session's process, with the time the OS says it started.
        process: Holder,
    },
    /// The session ended.
    Ended {
        /// How it ended.
        end: WindowEnd,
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
    sweep(state_dir, std::time::SystemTime::now());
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

/// `claim(path, this)`: takes the handed record at `path` for one window, once: it is renamed
/// aside, which only one process can do, and put back as running as `this`, so any later claim
/// finds it taken. `this` is the claiming process with the start time the OS reports for it, so a
/// pid the OS hands out again is not taken for this window. A record the chair took back is
/// refused as withdrawn.
pub fn claim(path: &Path, this: Holder) -> Result<WindowRecord, WindowRefusal> {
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
    record.state = WindowState::Running { process: this };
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
        Ok(record) if record.state == WindowState::Handed => {
            let gone = std::fs::remove_file(&aside).is_ok();
            if let (true, Some(ready)) = (gone, record.env.ready.as_deref()) {
                remove_ready(ready);
            }
            gone
        }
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

/// `project_of(path)`: the project's root the record at `path` names (D20). `zaf begin window`
/// runs in that project, whatever folder it is typed in.
pub fn project_of(path: &Path) -> io::Result<PathBuf> {
    read(path).map(|record| record.root)
}

/// `remove(path)`: removes the record once its sign question is answered (D21), and the ready
/// file it names with it (D20).
pub fn remove(path: &Path) -> io::Result<()> {
    let ready = read_file(path).ok().and_then(|record| record.env.ready);
    std::fs::remove_file(path)?;
    if let Some(ready) = ready {
        remove_ready(&ready);
    }
    Ok(())
}

/// Removes a ready file: only a regular file, never what a link points at.
fn remove_ready(ready: &Path) {
    if std::fs::symlink_metadata(ready).is_ok_and(|meta| meta.file_type().is_file()) {
        let _ = std::fs::remove_file(ready);
    }
}

/// How long a handed record may wait for a window before it is taken as never to be claimed.
pub const HANDED_FOR: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// `sweep(state_dir, now)`: removes each record still handed whose file was written more than
/// [`HANDED_FOR`] before `now`, with its ready file; a claimed record is left. Returns how many
/// records it removed.
pub fn sweep(state_dir: &Path, now: std::time::SystemTime) -> usize {
    let Ok(versions) = std::fs::read_dir(state_dir.join(READY_DIR)) else {
        return 0;
    };
    let mut removed = 0;
    for version in versions.filter_map(Result::ok) {
        let Ok(entries) = std::fs::read_dir(version.path()) else {
            continue;
        };
        for path in entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension() == Some(OsStr::new(EXTENSION)))
        {
            let old = std::fs::symlink_metadata(&path)
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|written| now.duration_since(written).ok())
                .is_some_and(|age| age > HANDED_FOR);
            let handed = read_file(&path).is_ok_and(|record| record.state == WindowState::Handed);
            if old && handed && withdraw(&path) {
                removed += 1;
            }
        }
    }
    removed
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

/// `session_above(state_dir, ancestors)`: the release of a running window session whose process
/// is in `ancestors` (a process and every process above it), as `<phase> session of <version>`.
/// None when no running session is above. A record that does not read is left out.
pub fn session_above(state_dir: &Path, ancestors: &[crate::ports::Holder]) -> Option<String> {
    let versions = std::fs::read_dir(state_dir.join(READY_DIR)).ok()?;
    let mut names: Vec<String> = versions
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names.iter().find_map(|version| {
        records(state_dir, version)
            .into_iter()
            .find_map(|(_, record)| {
                let WindowState::Running { process } = record.state else {
                    return None;
                };
                ancestors
                    .iter()
                    .any(|holder| holder.pid == process.pid)
                    .then(|| format!("{} session of {}", super::phase_word(record.phase), version))
            })
    })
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
    Running {
        pid: u32,
        /// The start time the OS reports; a record written before it was kept has none.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        at: String,
    },
    Ended {
        code: Option<i32>,
    },
}

impl From<&WindowRecord> for Stored {
    fn from(record: &WindowRecord) -> Self {
        let env = &record.env;
        Self {
            root: record.root.clone(),
            version: record.version.clone(),
            phase: record.phase.name().to_owned(),
            env: StoredEnv {
                version: env.release.key().to_owned(),
                phase: env.phase.clone(),
                release_dir: env.release.dir().to_owned(),
                input: env.input.clone(),
                ready: env.ready.clone(),
                deliverable: env.deliverable.clone(),
            },
            state: match &record.state {
                WindowState::Handed => StoredState::Handed,
                WindowState::Running { process } => StoredState::Running {
                    pid: process.pid,
                    at: process.start.clone(),
                },
                WindowState::Ended { end } => StoredState::Ended {
                    code: match end {
                        WindowEnd::Code(code) => Some(*code),
                        WindowEnd::HungUp => None,
                    },
                },
            },
        }
    }
}

impl Stored {
    /// The record this stored shape holds; a phase or a time that does not read is invalid data.
    fn into_record(self) -> io::Result<WindowRecord> {
        let invalid = |what: String| io::Error::new(io::ErrorKind::InvalidData, what);
        let phase = [Phase::Understanding, Phase::Objectives, Phase::Design]
            .into_iter()
            .find(|phase| phase.name() == self.phase)
            .ok_or_else(|| invalid(format!("{:?} is no phase a window runs", self.phase)))?;
        let state = match self.state {
            StoredState::Handed => WindowState::Handed,
            StoredState::Running { pid, at } => WindowState::Running {
                process: Holder { pid, start: at },
            },
            StoredState::Ended { code } => WindowState::Ended {
                end: code.map_or(WindowEnd::HungUp, WindowEnd::Code),
            },
        };
        Ok(WindowRecord {
            root: self.root,
            version: self.version,
            phase,
            env: PhaseEnv {
                release: RunRelease::read(&self.env.release_dir, &self.env.version),
                phase: self.env.phase,
                input: self.env.input,
                ready: self.env.ready,
                deliverable: self.env.deliverable,
                lock: None,
                header: None,
            },
            state,
        })
    }
}

pub mod resume;
pub mod session;

#[cfg(test)]
mod tests;
