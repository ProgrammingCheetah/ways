//! `zaf profile init`: generate the hermetic Claude profiles under `.zaf/profiles/`.

use super::exit::{self, BACKEND, OK, REFUSED};
use super::json::print_json_pretty;
use super::{Cli, ProfileAction};

use crate::app::profile;
use crate::composition::Composition;

/// Generates the profiles and prints each file written, or `nothing changed`; with
/// `--json` prints the report. Exits 1 when the installed pack is not the version the
/// manifest's tag asks for, and 2 when a file cannot be written or the pack cannot be
/// installed.
pub fn run(cli: &Cli, action: &ProfileAction) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let ProfileAction::Init = action;
    let shell = composition.shell();
    let generated = profile::zaf_has_login(&composition).and_then(|zaf_login| {
        profile::init(
            composition.root(),
            &composition.state_dir(),
            composition.manifest(),
            shell.as_ref(),
            zaf_login,
        )
    });
    let report = match generated {
        Ok(report) => report,
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return if error.is_refusal() { REFUSED } else { BACKEND };
        }
    };
    if cli.json {
        if let Err(error) = print_json_pretty(&report) {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return BACKEND;
        }
    } else {
        for line in report.lines() {
            println!("{line}");
        }
    }
    OK
}
