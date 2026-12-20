//! `zaf status`: the board, running instances, slots, guard and open questions on one screen,
//! with every live zaf instance of the machine read from the process table. With `[phases]`, the
//! open tickets are gathered as the tick gathers them and the screen shows where the core places
//! each ([`Status::with_placement`]); a gather that fails is one warning on stderr, and the screen
//! shows the labels' word instead.

use super::Cli;
use super::exit::{self, BACKEND, OK};
use super::json::{or_say, print_json_pretty};
use super::screen::Screen;
use crate::adapters::{clock, process};
use crate::app::chair::ReleaseVersion;
use crate::app::release::{self, DueRelease};
use crate::app::schedule::gather::{gather_for, read_lists};
use crate::app::status::{self, BookkeeperLine, Status, StatusError};
use crate::app::{profile, workspaces};
use crate::composition::Composition;
use crate::domain::{BatchRule, Epic, Ticket};
use crate::ports::Board;

/// Prints the screen.
pub fn run(cli: &Cli) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let board = match composition.board() {
        Ok(board) => board,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    print_status(cli, &composition, board.as_ref())
}

/// The releases of the project whose objectives or design are due, from its release folders, the
/// board's open `epics` and the released check: what `zaf status` and `zaf epic list` both read.
pub(super) fn due_releases(composition: &Composition, epics: &[Epic]) -> Vec<DueRelease> {
    let (root, manifest) = (composition.root(), composition.manifest());
    let vcs = composition.vcs().ok();
    let forge = composition.forge().ok();
    let state_dir = composition.state_dir();
    release::due_releases(root, manifest, epics, &|version| {
        release::is_released_by(
            &state_dir,
            root,
            manifest,
            vcs.as_deref(),
            forge.as_deref(),
            version,
        )
    })
}

/// The screen for a project over the given board, with the machine's live instances and, with
/// `[phases]`, the core's placement; a gather that fails is one warning on stderr.
fn screen(composition: &Composition, board: &dyn Board) -> Result<Status, StatusError> {
    let spawn = &composition.manifest().spawn;
    // The open epics and the open questions are read once and shared by the screen, the releases
    // due and the placement.
    let (epics, questions) = read_lists(board)?;
    let screen = status::status(
        board,
        &composition.state_dir(),
        spawn.slots,
        &process::alive,
        &epics,
        &questions,
    )?
    .with_machine(&process::displayed())
    .with_budget(spawn.budget())
    .with_project(
        composition.manifest().project.name.as_ref(),
        composition.root(),
    );
    let screen = screen.with_releases(&due_releases(composition, &epics));
    let screen = screen.with_versions(status::versions::read(
        composition.root(),
        composition.manifest(),
        &composition.state_dir(),
        composition.vcs().ok().as_deref(),
        composition.forge().ok().as_deref(),
    ));
    let screen = with_bookkeeper_line(composition, board, screen, &questions);
    Ok(
        match gather_for(composition, board, None, &epics, &questions) {
            Ok(Some(gathered)) => screen.with_placement(&gathered, std::time::SystemTime::now()),
            Ok(None) => screen,
            Err(error) => {
                crate::eprintln_zaf!("zaf status: warning: the placement was not read: {error}");
                screen
            }
        },
    )
}

/// The key of the release `name` names; a name no release has stands as it is, since the screen
/// is never refused.
fn line_release(composition: &Composition, name: &str) -> ReleaseVersion {
    crate::app::releases::release_key(composition, name)
}

/// The release of the `bookkeeper` line: the one the scheduler runs for, else the one `named`,
/// the text of `ZAF_VERSION`, names; none when neither says.
fn line_version(
    composition: &Composition,
    scheduler: Option<&str>,
    named: Option<&str>,
) -> Option<ReleaseVersion> {
    scheduler
        .or_else(|| named.map(str::trim).filter(|name| !name.is_empty()))
        .map(|name| line_release(composition, name))
}

/// The screen with its `bookkeeper` line: the version is the one the project's scheduler runs
/// for, else the one `ZAF_VERSION` names, read by its release's key. A read that fails is the
/// line's `could not read`, never the screen's.
fn with_bookkeeper_line(
    composition: &Composition,
    board: &dyn Board,
    screen: Status,
    questions: &[Ticket],
) -> Status {
    let section = &composition.manifest().bookkeeper;
    let rule = BatchRule {
        start_at: section.start_at,
        quiet: section.quiet,
        longest_wait: section.longest_wait,
    };
    let named = std::env::var("ZAF_VERSION").ok();
    let version = line_version(composition, screen.scheduler_version(), named.as_deref());
    let now = std::time::SystemTime::now();
    let line = BookkeeperLine::read(
        board,
        &rule,
        composition.bookkeeper_on(),
        version.as_ref(),
        questions,
        !screen.bookkeepers.is_empty(),
        (now, clock::utc_offset(now)),
    );
    screen.with_bookkeeper(line)
}

/// The status as `terminal` draws it: each piece in its meaning's colour where colour is allowed,
/// else the plain text of [`Status::render`]. The board's words went through `clean` in
/// [`Status::lines`], so no piece of them can carry an escape into the painted output.
fn draw(terminal: &Screen, status: &Status, more: bool) -> String {
    terminal.draw(&status.lines(more))
}

/// Reads and prints the screen for a project over the given board.
fn print_status(cli: &Cli, composition: &Composition, board: &dyn Board) -> u8 {
    let path = cli.verb.path();
    let state_dir = composition.state_dir();
    match screen(composition, board) {
        Ok(screen) => {
            let workspaces = composition
                .root()
                .join(&composition.manifest().workspaces.path);
            let unknown = workspaces::unknown(&workspaces, &composition.slice_records());
            let screen = screen
                .with_stale(profile::stale_homes(
                    composition.root(),
                    &state_dir,
                    composition.manifest(),
                ))
                .with_unknown_workspaces(unknown);
            let used: Vec<String> = crate::app::spawn::profile_use::in_use(
                &state_dir,
                composition.manifest(),
                &crate::adapters::process::alive,
            )
            .map(|used| used.iter().map(ToString::to_string).collect())
            .unwrap_or_default();
            let screen = screen.with_in_use(&used);
            if cli.json {
                or_say(print_json_pretty(&screen));
            } else {
                print!("{}", draw(&Screen::detect(), &screen, cli.more));
            }
            OK
        }
        Err(StatusError::Board(error)) => exit::fail(&path, &error),
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
    }
}

#[cfg(test)]
mod tests;
