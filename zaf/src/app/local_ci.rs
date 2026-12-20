//! The local CI (0.6.1 D6, M4, I6): a pull request on the local forge has no outside CI, so each
//! tick starts the gate, with no model, for each open local pull request whose head has no record
//! and no running run, while a CI checkout (`<state>/ci/<slot>`) is free, and for the
//! integration branch's new head after each merge. A run is a detached process with its own run
//! folder ([`run`]); it writes the head's check record. The gate runs with every `token_env` name
//! removed. [`gate_tree`] runs the gate on one tree, as delivery asks (D7). [`gate_command`] is
//! what a run starts: the gate inside the build's container when `[container]` is set (D13).
//!
//! The CI checkouts are this module's one decision (principle 7 of `solid`): how many there are,
//! how one is taken and how it is made a head or a tree ([`checkout`]). The records are read and
//! written through the check-record module alone, and the pull requests through the Forge port.
//!
//! A pending record whose run still lives counts as a record, so a run never starts twice for one
//! head; one whose run died reads as none (the check-record module), so it starts again. Ticks are
//! kept apart by an OS lock on `<state>/ci/tick.lock`: a tick that finds it held starts nothing.
//!
//! The ruled shape of a started run (#1542):
//! `pub struct CiStarted { pub commit: CommitId, pub slot: u32, pub run: PathBuf }`

mod checkout;
mod gate_command;
mod gate_key;
mod gate_tree;
mod passes;
pub mod run;

use std::fs::{self, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use self::checkout::{take_free, tree_in_store};
use crate::adapters::local_forge::check_record::{CheckRecord, Timestamp, read_check, write_check};
use crate::app::actions::VERSION_VAR;
use crate::app::schedule::binary;
use crate::app::schedule::gather::integration_branch_of;
use crate::composition::Composition;
use crate::domain::ReleaseNumber;
use crate::manifest::ForgeKind;
use crate::ports::{CheckState, CommitId, Forge, PortError, PrNumber};

pub use gate_command::gate_command;
pub use gate_key::{forge_key, gate_key};
pub use gate_tree::{gate_tree, gate_tree_for, gate_tree_logged};
pub use passes::{GateKey, InputsDigest, PassKind, passed, passed_tree, record_pass};

/// The folder of the CI checkouts, under the state folder.
const CHECKOUTS_DIR: &str = "ci";

/// The lock that keeps two ticks' starts apart, in the checkouts' folder.
const TICK_LOCK: &str = "tick.lock";

/// The folder of `composition`'s CI checkouts, `<state>/ci`: each checkout is `<state>/ci/<slot>`.
pub fn checkouts_dir(composition: &Composition) -> PathBuf {
    composition.state_dir().join(CHECKOUTS_DIR)
}

/// The repository a CI checkout is a worktree of: the store beside the project, or the project's
/// own where there is no store.
pub fn gate_repository(composition: &Composition) -> PathBuf {
    let store = composition.store_dir();
    if store.is_dir() {
        store
    } else {
        composition.root().to_owned()
    }
}

/// A gate run the tick started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiStarted {
    /// The head it checks.
    pub commit: CommitId,
    /// The CI checkout it runs in.
    pub slot: u32,
    /// Its run folder.
    pub run: PathBuf,
}

impl CiStarted {
    /// The tick's line for this run: `ci <commit> in checkout <slot>`.
    pub fn line(&self) -> String {
        let short: String = self.commit.as_str().chars().take(12).collect();
        format!("ci {short} in checkout {}", self.slot)
    }
}

/// Starts the gate for each head that needs one while a CI checkout is free, once a tick, and
/// names the runs it started, for the build toward `ZAF_VERSION`. Nothing on a forge that is not
/// local; refused on a local one when `ZAF_VERSION` is not set.
pub fn ci_tick(composition: &Composition) -> Result<Vec<CiStarted>, PortError> {
    if !is_local(composition) {
        return Ok(Vec::new());
    }
    ci_tick_for(composition, &version_here()?)
}

/// [`ci_tick`] for the build toward `version`, which the tick knows: each run is started from the
/// one path to start zaf with.
pub fn ci_tick_for(composition: &Composition, version: &str) -> Result<Vec<CiStarted>, PortError> {
    if !is_local(composition) {
        return Ok(Vec::new());
    }
    let zaf = binary::path_to_start().map_err(PortError::Unavailable)?;
    ci_tick_with(composition, version, &zaf)
}

/// [`ci_tick_for`] starting each run with the zaf binary `zaf`.
pub fn ci_tick_with(
    composition: &Composition,
    version: &str,
    zaf: &Path,
) -> Result<Vec<CiStarted>, PortError> {
    if !is_local(composition) {
        return Ok(Vec::new());
    }
    let dir = checkouts_dir(composition);
    fs::create_dir_all(&dir).map_err(|error| failed(&dir, &error))?;
    let lock_path = dir.join(TICK_LOCK);
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(|error| failed(&lock_path, &error))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(Vec::new()),
        Err(TryLockError::Error(error)) => return Err(failed(&lock_path, &error)),
    }
    let forge = composition
        .forge()
        .map_err(|error| PortError::Unavailable(error.to_string()))?;
    let records = composition.forge_records_dir();
    let slots = ci_slots(composition);
    let mut started = Vec::new();
    for commit in heads(composition, forge.as_ref(), version)? {
        if read_check(&records, &commit).is_some() {
            continue;
        }
        if record_if_tree_passed(composition, version, &records, &commit) {
            continue;
        }
        let Some(taken) = take_free(&dir, slots)? else {
            break;
        };
        let slot = taken.slot;
        let run = run::start(composition, version, zaf, &commit, taken)?;
        started.push(CiStarted { commit, slot, run });
    }
    Ok(started)
}

/// Records a passed check for `commit` at once, with no run, when its tree already passed zaf's
/// gate for the build toward `version` (D77): the record of passed trees is asked as the gate asks
/// it, and what passed is never run again. Whether it did; a tree that cannot be read, a key that
/// cannot be made or a record that cannot be written is no pass, and the head runs.
fn record_if_tree_passed(
    composition: &Composition,
    version: &str,
    records: &Path,
    commit: &CommitId,
) -> bool {
    let Some(tree) = tree_in_store(&composition.store_dir(), commit) else {
        return false;
    };
    let Ok(key) = gate_key(composition, version, &tree) else {
        return false;
    };
    let state = composition.state_dir();
    if !passed(&state, &key) {
        return false;
    }
    let Ok((relative, _)) = run::new_run_dir(&state) else {
        return false;
    };
    let output = relative.join(run::OUTPUT_FILE);
    let note = format!("passed at once: tree {tree} already passed the gate\n");
    if fs::write(state.join(&output), note).is_err() {
        return false;
    }
    let now = Timestamp::new(SystemTime::now());
    let record = CheckRecord {
        state: CheckState::Passed,
        output,
        started: now,
        ended: Some(now),
        run: relative,
    };
    write_check(records, commit, &record).is_ok()
}

/// The heads the local CI checks, each once: the integration branch's once a pull request has
/// merged, first, since the next merge waits on it; then each open pull request's, lowest number
/// first.
fn heads(
    composition: &Composition,
    forge: &dyn Forge,
    version: &str,
) -> Result<Vec<CommitId>, PortError> {
    let mut open = Vec::new();
    let mut any_merged = false;
    // The local forge numbers its pull requests from 1 with no gap.
    for number in 1.. {
        let pr = PrNumber::from(number);
        match forge.merged(pr) {
            Ok(true) => any_merged = true,
            Ok(false) => {
                if let Some(head) = forge.head(pr)? {
                    open.push(CommitId::from(head.as_str()));
                }
            }
            Err(PortError::NotFound(_)) => break,
            Err(error) => return Err(error),
        }
    }
    let mut heads = Vec::new();
    if any_merged
        && let Some(branch) = ReleaseNumber::parse(version)
            .and_then(|number| integration_branch_of(&composition.manifest().branches, &number))
        && let Some(head) = forge.branch_checks(&branch)?.head
    {
        heads.push(head);
    }
    for head in open {
        if !heads.contains(&head) {
            heads.push(head);
        }
    }
    Ok(heads)
}

/// Whether the project's forge is the local one.
fn is_local(composition: &Composition) -> bool {
    composition
        .manifest()
        .forge
        .as_ref()
        .is_some_and(|forge| forge.kind == ForgeKind::Local)
}

/// How many CI checkouts the project keeps: `[forge] ci_slots`, by default one.
fn ci_slots(composition: &Composition) -> u32 {
    composition
        .manifest()
        .forge
        .as_ref()
        .map_or(crate::manifest::DEFAULT_CI_SLOTS, |forge| forge.ci_slots())
}

/// The build's version, from `ZAF_VERSION`; refused when it is not set.
fn version_here() -> Result<String, PortError> {
    std::env::var(VERSION_VAR)
        .ok()
        .filter(|version| !version.is_empty())
        .ok_or_else(|| {
            PortError::Unavailable(format!(
                "the local CI needs the build's version: set {VERSION_VAR}"
            ))
        })
}

/// A file system failure at `path`.
fn failed(path: &Path, error: &std::io::Error) -> PortError {
    PortError::Backend(format!("{}: {error}", path.display()))
}
