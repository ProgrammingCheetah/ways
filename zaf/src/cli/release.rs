//! `zaf release new|label|number|to-label`: the Engineer's verbs on a release (0.6.6 D36, I6).
//! Every one is refused inside an instance, with the check epic signing uses. This module only
//! parses and prints; the work is in [`crate::app::releases`].
//!
//! - `zaf release new` prints the key of the release made, or of the New Release already there.
//! - `zaf release label <release> <label>` prints the release as it is now shown.
//! - `zaf release number <release> [<x.y.z>]` prints it too.
//! - `zaf release to-label <number> <label> --made <time>` prints the new key.
//!
//! A refusal exits 1 with one line; what cannot be read or written exits 2.

use std::io::{self, Read as _};
use std::time::SystemTime;

use serde_json::json;

use super::exit::{self, BACKEND, OK, REFUSED};
use super::json::{or_say, print_json};
use super::{Cli, ReleaseAction};
use crate::adapters::process;
use crate::app::epic::{SignGuard, instance_above};
use crate::app::releases::{
    GiveError, NewRelease, Releases, RenameError, ToLabel, ToLabelError, give_number, new_release,
    rename, to_label,
};
use crate::app::spawn::runs;
use crate::composition::Composition;
use crate::domain::{Label, Release, ReleaseNumber};

/// Why a verb did not do what it said: the exit code and one line.
type Failure = (u8, String);

/// Runs the verb.
pub fn run(cli: &Cli, action: &ReleaseAction) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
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
    match refuse_instance(&guard).and_then(|()| act(cli, &composition, action, &guard)) {
        Ok(()) => OK,
        Err((code, why)) => {
            crate::eprintln_zaf!("zaf {path}: {}", crate::domain::printable(&why));
            code
        }
    }
}

/// Refuses every release verb when an instance runs above this process.
fn refuse_instance(guard: &SignGuard) -> Result<(), Failure> {
    let runs = runs::read_all(guard.state_dir).map_err(|error| (BACKEND, error.to_string()))?;
    match instance_above(guard.ancestors, &runs, guard.alive) {
        Some(instance) => Err((REFUSED, inside(&instance))),
        None => Ok(()),
    }
}

fn inside(instance: &str) -> String {
    format!("refused inside {instance}: releases are the Engineer's")
}

/// Calls the function `action` names and prints what it gives back.
fn act(
    cli: &Cli,
    composition: &Composition,
    action: &ReleaseAction,
    guard: &SignGuard,
) -> Result<(), Failure> {
    match action {
        ReleaseAction::New => {
            let mut random = [0; 10];
            std::fs::File::open("/dev/urandom")
                .and_then(|mut source| source.read_exact(&mut random))
                .map_err(|error| (BACKEND, format!("no random bytes for the ID: {error}")))?;
            let made = new_release(
                composition.root(),
                composition.manifest(),
                &releases(composition),
                SystemTime::now(),
                random,
            )
            .map_err(|error: io::Error| (BACKEND, error.to_string()))?;
            let (key, outcome) = match &made {
                NewRelease::Made(key) => (key, "made"),
                NewRelease::There(key) => (key, "there"),
            };
            print(
                cli,
                &json!({ "release": key.as_str(), "outcome": outcome }),
                key.as_str(),
            );
        }
        ReleaseAction::Label { release, label } => {
            let renamed = rename(
                composition.root(),
                composition.manifest(),
                &releases(composition),
                release,
                label,
            )
            .map_err(rename_failure)?;
            print_release(cli, &renamed);
        }
        ReleaseAction::Number { release, number } => {
            let given = give_number(composition, release, number.as_deref(), guard)
                .map_err(give_failure)?;
            print_release(cli, &given);
        }
        ReleaseAction::ToLabel {
            number,
            label,
            made,
        } => {
            let request = ToLabel {
                number: ReleaseNumber::parse(number)
                    .ok_or_else(|| (REFUSED, format!("{number} is not a number x.y.z")))?,
                label: Label::parse(label).map_err(|why| (REFUSED, why.to_string()))?,
                made: *made,
            };
            let key = to_label(composition, &request, guard).map_err(|error| match error {
                ToLabelError::Refused(why) => (REFUSED, why),
                ToLabelError::Board(why) | ToLabelError::Io(why) => (BACKEND, why),
            })?;
            print(cli, &json!({ "release": key.as_str() }), key.as_str());
        }
    }
    Ok(())
}

/// The project's releases as they read now, the forge and the tags asked: what the Engineer's
/// release verbs judge by, here and in the chair.
pub fn releases(composition: &Composition) -> Releases {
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

fn print(cli: &Cli, value: &serde_json::Value, terse: &str) {
    if cli.json {
        or_say(print_json(value));
    } else {
        println!("{}", crate::domain::printable(terse));
    }
}

fn print_release(cli: &Cli, release: &Release) {
    let shown = release.shown();
    let value = json!({ "release": release.key.as_str(), "shown": shown });
    print(cli, &value, &shown);
}

fn no_such(name: &str) -> Failure {
    (REFUSED, format!("no release is called {name}"))
}

fn rename_failure(error: RenameError) -> Failure {
    match error {
        RenameError::Io(why) => (BACKEND, why),
        refused => (REFUSED, refused.to_string()),
    }
}

fn give_failure(error: GiveError) -> Failure {
    match error {
        GiveError::Refused(why) => (REFUSED, why.to_string()),
        GiveError::NoSuchRelease(name) => no_such(&name),
        GiveError::InsideInstance(instance) => (REFUSED, inside(&instance)),
        GiveError::Io(why) => (BACKEND, why),
    }
}
