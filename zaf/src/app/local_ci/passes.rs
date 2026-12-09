//! The record of passed trees (release 0.6.3, D76, I9): zaf's own cache at
//! `<state>/cache/gate-passes.jsonl`, never a contract. Only passes are recorded; a pass of zaf's
//! own gate and a pass of the forge's checks do not stand in for each other (D78).
//!
//! The file is a header `{"shape": 1}` and one line per pass, `{"kind", "tree", "inputs", "at",
//! "hash"}`, `hash` being the SHA-256 of the other four as they serialize. A file that does not
//! read, is of another shape, or holds a line whose hash fails is dropped whole: the cost is a run
//! again, never a false pass. It is written whole, to a temporary file renamed over it, under
//! `gate-passes.lock`. This module alone knows the file's layout (principle 7 of `solid`).
//!
//! Interface `gate-passes`: `pub enum PassKind { Gate, Forge } text_newtype! { InputsDigest } pub
//! struct GateKey { pub kind: PassKind, pub tree: TreeId, pub inputs: InputsDigest } pub fn
//! passed(state: &Path, key: &GateKey) -> bool; pub fn record_pass(state: &Path, key: &GateKey) ->
//! std::io::Result<()>`, and, as #2259 ruled, `pub fn passed_tree(state: &Path, kind: PassKind,
//! tree: &TreeId) -> bool` for the forge readers, which know the tree and not the checks' names.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::newtype::text_newtype;
use crate::ports::TreeId;

/// The shape of the file this module writes and reads.
const SHAPE: u32 = 1;

/// The folder of zaf's caches, under the state folder.
const CACHE_DIR: &str = "cache";

/// The record's file, in the cache folder.
const FILE: &str = "gate-passes.jsonl";

/// The lock that keeps two writers apart, in the cache folder.
const LOCK: &str = "gate-passes.lock";

/// Whose pass it is: zaf's own gate, or the forge's checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PassKind {
    /// zaf's own gate, `[gate] full`.
    Gate,
    /// The forge's checks at a commit.
    Forge,
}

text_newtype! {
    /// The SHA-256, in hex, of what a pass is keyed on besides its tree (D76): for a gate pass,
    /// the gate line, its environment, the container image and the toolchain's output; for a
    /// forge pass, the names of the checks that passed.
    InputsDigest
}

/// What a pass is keyed on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GateKey {
    /// Whose pass it is.
    pub kind: PassKind,
    /// The tree that passed.
    pub tree: TreeId,
    /// What else the pass depends on.
    pub inputs: InputsDigest,
}

/// One line of the file, without its hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Pass {
    kind: PassKind,
    tree: TreeId,
    inputs: InputsDigest,
    at: u64,
}

impl Pass {
    fn is(&self, key: &GateKey) -> bool {
        self.kind == key.kind && self.tree == key.tree && self.inputs == key.inputs
    }
}

/// A line as written: the pass and its hash.
#[derive(Serialize, Deserialize)]
struct Line {
    #[serde(flatten)]
    pass: Pass,
    hash: String,
}

/// The header line.
#[derive(Serialize, Deserialize)]
struct Header {
    shape: u32,
}

/// Whether a pass with exactly `key`'s kind, tree and inputs is recorded under `state`. A record
/// that is missing or does not read answers false.
pub fn passed(state: &Path, key: &GateKey) -> bool {
    load(&file_of(state)).is_some_and(|passes| passes.iter().any(|pass| pass.is(key)))
}

/// Whether any pass of `kind` is recorded under `state` for `tree`, whatever its inputs: the
/// forge readers know the tree and not the names of the checks (#2259).
pub fn passed_tree(state: &Path, kind: PassKind, tree: &TreeId) -> bool {
    load(&file_of(state)).is_some_and(|passes| {
        passes
            .iter()
            .any(|pass| pass.kind == kind && pass.tree == *tree)
    })
}

/// Records that `key` passed, once: a pass already recorded stays as it is. The whole file is
/// rewritten under the lock; a file that does not read is started again, so it holds this pass.
pub fn record_pass(state: &Path, key: &GateKey) -> io::Result<()> {
    let folder = state.join(CACHE_DIR);
    fs::create_dir_all(&folder)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join(LOCK))?;
    lock.lock()?;
    let file = file_of(state);
    let mut passes = load(&file).unwrap_or_default();
    if passes.iter().any(|pass| pass.is(key)) {
        return Ok(());
    }
    passes.push(Pass {
        kind: key.kind,
        tree: key.tree.clone(),
        inputs: key.inputs.clone(),
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs()),
    });
    store(&file, &passes)
}

fn file_of(state: &Path) -> PathBuf {
    state.join(CACHE_DIR).join(FILE)
}

/// The hex SHA-256 of a pass, as it serializes.
fn hash_of(pass: &Pass) -> Option<String> {
    let text = serde_json::to_string(pass).ok()?;
    let digest = Sha256::digest(text.as_bytes());
    Some(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The passes in `file`; none when it is missing, does not read, is of another shape, or any line
/// fails its hash.
fn load(file: &Path) -> Option<Vec<Pass>> {
    let text = fs::read_to_string(file).ok()?;
    let mut rows = text.lines();
    let header: Header = serde_json::from_str(rows.next()?).ok()?;
    if header.shape != SHAPE {
        return None;
    }
    rows.map(|row| {
        let line: Line = serde_json::from_str(row).ok()?;
        (hash_of(&line.pass)? == line.hash).then_some(line.pass)
    })
    .collect()
}

/// Writes `passes` to `file` whole, through a temporary file renamed over it.
fn store(file: &Path, passes: &[Pass]) -> io::Result<()> {
    let invalid = |error: serde_json::Error| io::Error::new(io::ErrorKind::InvalidData, error);
    let mut text = serde_json::to_string(&Header { shape: SHAPE }).map_err(invalid)?;
    text.push('\n');
    for pass in passes {
        let hash = hash_of(pass)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "a line does not hash"))?;
        let line = Line {
            pass: pass.clone(),
            hash,
        };
        text.push_str(&serde_json::to_string(&line).map_err(invalid)?);
        text.push('\n');
    }
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = file.with_file_name(name);
    fs::File::create(&temp).and_then(|mut out| out.write_all(text.as_bytes()))?;
    fs::rename(&temp, file).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}

#[cfg(test)]
mod tests;
