//! `zaf spawn start --version <v>`: starts the project's scheduler detached and prints its pid
//! (M13, D19, I11).
//!
//! The start is the app layer's ([`crate::app::spawn::scheduler::start`], the launch
//! [`crate::app::spawn::scheduler::start_detached`] makes). This verb launches it at once and
//! checks nothing itself: the scheduler launched opens the branch, checks the base and places the
//! papers (0.6.5 design D1), and says a refusal in its log. This verb only validates the version as the hub's controls do ([`valid_version`]), lifts
//! the build's stop mark ([`mark::clear_stopped`], design 0.6.1 D14), which the chair's `b` never
//! does, runs it from the project's root over this machine's processes and says what happened.
//! A run the stop ended does not count once the mark is lifted, so only its phase runs again
//! ([`crate::app::schedule::record::read_run`]). A mark that cannot be removed exits `2` and starts
//! nothing. A new start
//! prints the pid and the log's path; a scheduler already holding the lock is handed back (its pid,
//! said to be running already) and nothing is started. Both exit `0`. An invalid version exits `1`
//! and starts nothing; a start that failed or ended at once (a step's refusal that early among
//! them), or a project that cannot be read, exits `2`. With `--json` it prints an object with `pid`, `started` and `log`, the log being
//! `null` for a scheduler handed back.

use std::path::Path;

use super::Cli;
use super::exit::{self, BACKEND, OK, REFUSED};
use crate::app::chair::ReleaseVersion;
use crate::app::check::base::check_base;
use crate::app::hub::controls::{Failure, valid_version};
use crate::app::release::{Design, missing_paths_refusal};
use crate::app::spawn::scheduler::{Processes, Start, no_number, red_base, start};
use crate::app::spawn::start_record::{self, StartEnd, StartRecord};
use crate::app::spawn::stop::mark;
use crate::app::versions::{Versions, refuse_build, refuse_start};
use crate::cli::build_release::{self, BuildRelease};
use crate::cli::json::json_line;
use crate::composition::{Composition, state_dir_of};
use crate::domain::ReleaseNumber;
use crate::manifest::Manifest;
use crate::ports::{CheckState, PortError, Vcs};

/// What the verb printed and the exit code it ends with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// The line (or the JSON) for stdout, when the verb succeeded.
    pub out: Option<String>,
    /// The line for stderr, when it did not.
    pub err: Option<String>,
    /// The exit code.
    pub code: u8,
    /// The pid of the start launched, whose record the verb then follows.
    pub launched: Option<u32>,
}

/// Runs `zaf spawn start --version <version>` from the project at the current directory, over this
/// machine's processes.
pub fn run(cli: &Cli, version: &str) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let release = match build_release::build(&composition, version) {
        Ok(release) => release,
        Err(error) => return build_release::fail(&path, &error),
    };
    if let Some(why) = archived_refusal(&composition, release.key.as_ref()) {
        crate::eprintln_zaf!("zaf {path}: {why}");
        return REFUSED;
    }
    follow_build(&composition, &release, cli.json, &path)
}

/// Starts the build of the release `name` names in a process of its own over this machine's
/// processes, says what happened (errors as `zaf <path>: …`) and follows a new start's record to
/// its end; the exit code of `zaf spawn start`. `epic sign` starts the build through it as well
/// (0.6.5 design E4).
pub(super) fn start_and_follow(
    composition: &Composition,
    name: &str,
    json: bool,
    path: &str,
) -> u8 {
    match build_release::build(composition, name) {
        Ok(release) => follow_build(composition, &release, json, path),
        Err(error) => build_release::fail(path, &error),
    }
}

/// [`start_and_follow`] of a release already found: its scheduler is given the number, and the
/// start's record, which names the release by its key, is followed by that.
fn follow_build(composition: &Composition, release: &BuildRelease, json: bool, path: &str) -> u8 {
    let machine = crate::cli::chair::build::machine::Real;
    let number = &release.number;
    start_and_follow_with(composition.root(), number, json, path, &machine, |pid| {
        follow_real(&composition.state_dir(), release.key.as_ref(), pid)
    })
}

/// [`start_and_follow`] over the given `processes`, the new start's record followed by `follow`
/// (given the pid launched).
pub(super) fn start_and_follow_with(
    root: &Path,
    version: &str,
    json: bool,
    path: &str,
    processes: &dyn Processes,
    follow: impl FnOnce(u32) -> u8,
) -> u8 {
    let said = start_said(root, version, processes, json);
    if let Some(out) = &said.out {
        println!("{out}");
    }
    if let Some(err) = &said.err {
        crate::eprintln_zaf!("zaf {path}: {err}");
    }
    match (said.launched, said.code, json) {
        (Some(pid), OK, false) => follow(pid),
        _ => said.code,
    }
}

/// Follows the start's record on this machine: polled every 200 ms, and given 30 s to show its
/// first record.
pub(super) fn follow_real(state_dir: &Path, version: &str, pid: u32) -> u8 {
    let mut waited = 0;
    follow(
        pid,
        &ReleaseVersion::from(version),
        &mut || start_record::read(state_dir),
        &mut || {
            waited += 1;
            std::thread::sleep(std::time::Duration::from_millis(200));
            waited <= 150
        },
        &mut |line| println!("{line}"),
    )
}

/// Waits on the record of the start `pid` launched for `version`, saying each step as it comes,
/// until it is up or refused (the end), and returns the exit code that end gives: `0` up, `1`
/// refused, `2` when no record of the start ever showed. `read` gives the record now; `wait`
/// pauses and says whether to go on while no record has shown; `say` prints one line. No logic of
/// the start is here: only what its record says.
pub fn follow(
    pid: u32,
    version: &ReleaseVersion,
    read: &mut dyn FnMut() -> Option<StartRecord>,
    wait: &mut dyn FnMut() -> bool,
    say: &mut dyn FnMut(&str),
) -> u8 {
    let mut said_step = None;
    loop {
        let record = read().filter(|r| r.process.pid == pid && &r.version == version);
        let Some(record) = record else {
            if !wait() && said_step.is_none() {
                say("the start left no record");
                return BACKEND;
            }
            continue;
        };
        if said_step != Some(record.step) {
            say(record.step.label());
            said_step = Some(record.step);
        }
        match &record.end {
            Some(StartEnd::Up) => return OK,
            Some(StartEnd::Refused {
                why,
                failing,
                output,
            }) => {
                say(&format!("refused: {why}"));
                if !failing.is_empty() {
                    let names: Vec<&str> = failing.iter().map(AsRef::as_ref).collect();
                    say(&format!("failing: {}", names.join(", ")));
                }
                if let Some(output) = output {
                    say(&format!("output: {}", output.display()));
                }
                return REFUSED;
            }
            None => {
                wait();
            }
        }
    }
}

/// The refusal of a start of a version whose state allows no work (0.6.5 design D36): the one
/// check, at the entry, before anything is launched.
pub fn archived_refusal(composition: &Composition, version: &str) -> Option<String> {
    let vcs = composition.vcs().ok();
    let versions = Versions::read(
        composition.root(),
        composition.manifest(),
        vcs.as_deref(),
        None,
    );
    refuse_start(&versions, &ReleaseVersion::from(version))
}

/// The refusals the chair's `b` and the hub's watch run before they start anything; this verb runs
/// none, since the process it launches checks for itself
/// ([`crate::app::spawn::scheduler::run_start`]). First a release with no number
/// ([`refuse_build`]), then the design's `existing` paths the integration branch does not hold
/// ([`start_refusal`], D17), then a red base, or one that cannot be checked ([`red_base_refusal`],
/// D12). `None` when the start may go on; a project with no version control has no paths checked.
///
/// `version` is any of the release's names (the hub's is its number), resolved once here (0.6.6
/// design D8): the papers are read by its key, the base is its number's (D25). A name no release
/// has stands for both, as a release numbered before labels does.
pub fn pre_start_refusal(composition: &Composition, version: &str) -> Option<String> {
    if let Some(why) = refuse_build(composition, version) {
        return Some(why);
    }
    let (key, number) = match build_release::build(composition, version) {
        Ok(release) => (release.key.to_string(), release.number),
        Err(_) => (version.to_owned(), version.to_owned()),
    };
    if let Ok(vcs) = composition.vcs()
        && let Some(why) = start_refusal(
            composition.root(),
            composition.manifest(),
            vcs.as_ref(),
            &key,
        )
    {
        return Some(why);
    }
    let state = ReleaseNumber::parse(&number)
        .ok_or_else(|| no_number(&key))
        .and_then(|number| check_base(composition, &number));
    red_base_refusal(&state, &number, &key)
}

/// The refusal of a start whose design names `existing` paths the integration branch does not
/// hold, every one listed; `None` when all are there. The one check of the release vocabulary,
/// as the signing of the design runs it.
pub fn start_refusal(
    root: &Path,
    manifest: &Manifest,
    vcs: &dyn Vcs,
    version: &str,
) -> Option<String> {
    missing_paths_refusal(root, manifest, vcs, version, Design::Signed, None)
}

/// The refusal of a start whose `check base` came back red; `None` otherwise. A check that could
/// not say refuses nothing here: before a release's first start its branch is not there yet, and
/// the start itself checks again once it has opened it
/// ([`crate::app::spawn::scheduler::run_start`]). `base` is the build's number, `key` the release's
/// key, which the command it names takes. The start consults the check and never runs the gate
/// itself (D12, E4).
pub fn red_base_refusal(
    state: &Result<CheckState, PortError>,
    base: &str,
    key: &str,
) -> Option<String> {
    match state {
        Ok(CheckState::Failed) => Some(red_base(base, key)),
        _ => None,
    }
}

fn not_valid(version: &str) -> String {
    format!(
        "{version:?} is not a version: use letters, digits, dots, hyphens, underscores and plus \
         signs, never starting with a hyphen"
    )
}

/// The start of the scheduler of the project at `root` for `version` over `processes`, as the
/// verb says it.
pub fn start_said(root: &Path, version: &str, processes: &dyn Processes, json: bool) -> Said {
    if !valid_version(version) {
        return Said {
            out: None,
            err: Some(not_valid(version)),
            code: REFUSED,
            launched: None,
        };
    }
    if let Err(error) = mark::clear_stopped(&state_dir_of(root)) {
        return Said {
            out: None,
            err: Some(format!("could not lift the build's stop mark: {error}")),
            code: BACKEND,
            launched: None,
        };
    }
    let release = ReleaseVersion::from(version);
    match start(root, &release, processes) {
        Ok(start) => Said {
            out: Some(line(root, &start, json)),
            err: None,
            code: OK,
            launched: match start {
                Start::Started { pid, .. } => Some(pid),
                Start::Running(_) => None,
            },
        },
        Err(Failure::Refused(why)) => Said {
            out: None,
            err: Some(why),
            code: REFUSED,
            launched: None,
        },
        Err(Failure::Failed(why)) => Said {
            out: None,
            err: Some(why),
            code: BACKEND,
            launched: None,
        },
    }
}

/// `path` as it reads from `root`: relative when it is inside.
fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn line(root: &Path, start: &Start, json: bool) -> String {
    match start {
        Start::Started { pid, log } => {
            if json {
                json_line(&serde_json::json!({
                    "pid": pid,
                    "started": true,
                    "log": shown(root, log),
                }))
                .unwrap_or_default()
            } else {
                format!("started scheduler pid {pid}; log {}", shown(root, log))
            }
        }
        Start::Running(holding) => {
            if json {
                json_line(&serde_json::json!({
                    "pid": holding.pid,
                    "started": false,
                    "log": serde_json::Value::Null,
                }))
                .unwrap_or_default()
            } else {
                format!(
                    "scheduler already running: pid {}, since {} (zaf {}, --version {})",
                    holding.pid, holding.since, holding.zaf, holding.version
                )
            }
        }
    }
}

#[cfg(test)]
mod tests;
