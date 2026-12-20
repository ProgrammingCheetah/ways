//! `zaf do`: list the actions the caller may read, run one, or print the file a name resolves to.
//!
//! Parses and prints; [`crate::app::actions`] spawns, logs and times out. Exit 0 prints nothing
//! beyond what `--more` or `--json` asks for. `FAIL` and `NOT_RUN` go to stderr, the way every
//! verb reports what went wrong, and what was asked for goes to stdout.

use std::ffi::OsString;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use super::Cli;
use super::exit::{BACKEND, OK};
use super::json::{or_say, print_json};
use super::slice::VERSION_VAR;
use crate::app::actions::{
    Caller, MINUTE, Nesting, PhaseEnv, RELEASE_VAR, Refused, RunOutcome, RunRelease, RunRequest,
    RunResult, RunStep, SliceContext, Terminal, Tier, last_lines, list_actions, read_action,
    refuse_forbidden, run_action,
};
use crate::composition::{Composition, CompositionError, zaf_home};
use crate::manifest::{ActionsSection, EnvRelease, HOME_FILE, VcsKind};

/// How many lines of the log a `FAIL` shows.
pub(super) const TAIL_LINES: usize = 10;

/// What `zaf do` takes. Flags come before the name: everything after it goes to the body as
/// given, `--json` and `--help` included.
#[derive(Debug, clap::Args)]
pub struct DoArgs {
    /// Print the file the name resolves to instead of running it.
    #[arg(long)]
    pub show: bool,
    /// Skip the project tier: run the machine's action of that name, as when the project's file
    /// shadows it. Only `machine` is a tier to name; the mode and phase checks apply as ever.
    #[arg(long, value_enum, value_name = "TIER")]
    pub tier: Option<TierFlag>,
    /// The action's name and its arguments; no name lists every action the caller may read.
    #[arg(
        value_name = "NAME [ARGS]",
        trailing_var_arg = true,
        allow_hyphen_values = true
    )]
    pub words: Vec<OsString>,
}

/// The tiers `--tier` names: the machine's alone, since the project's is what a name resolves to
/// first anyway. A clap usage error, exit 2, for any other value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum TierFlag {
    /// The machine's `~/.zaf/actions/`.
    Machine,
}

impl From<TierFlag> for Tier {
    fn from(flag: TierFlag) -> Self {
        match flag {
            TierFlag::Machine => Self::Machine,
        }
    }
}

/// Runs the verb.
pub fn run(cli: &Cli, args: &DoArgs) -> u8 {
    let path = cli.verb.path();
    let only = args.tier.map(Tier::from);
    match (args.words.split_first(), args.show) {
        (None, _) if only.is_some() => {
            crate::eprintln_zaf!("zaf {path}: --tier takes an action name");
            BACKEND
        }
        (None, false) => list(cli, &path),
        (Some((name, [])), true) => show(cli, &name.to_string_lossy(), only),
        (_, true) => {
            crate::eprintln_zaf!("zaf {path}: --show takes one name");
            BACKEND
        }
        (Some((name, rest)), false) => {
            let name = name.to_string_lossy();
            let outcome = run_named(&name, rest, only, this_terminal(), VersionFrom::Env);
            print_outcome(cli, &outcome)
        }
    }
}

/// Where a run takes its release version from: the version a `target: task` action names its
/// slice by, that fills `{version}` in the manifest's `[env]`, and that its body gets as
/// `ZAF_VERSION`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum VersionFrom<'a> {
    /// `ZAF_VERSION` of this process, none when it is unset or blank: a run someone asked for,
    /// and a verb's step run on its behalf.
    Env,
    /// This version, whatever this process's environment holds: the tick's own `--version`,
    /// which a tick started by hand or by `zaf spawn --watch` has nowhere else.
    Given(&'a str),
}

impl VersionFrom<'_> {
    /// The version, none when there is none or it is blank.
    fn version(self) -> Option<String> {
        match self {
            Self::Env => std::env::var(VERSION_VAR).ok(),
            Self::Given(version) => Some(version.to_owned()),
        }
        .filter(|version| !version.is_empty())
    }
}

/// Where a run happens: the project when there is one, and the home.
struct Place {
    root: Option<PathBuf>,
    /// The project, for the board and branch patterns a `target: task` run names its slice from.
    project: Option<Composition>,
    home: PathBuf,
    /// `[actions]`: the bound and the settings of every action. Outside a project, the home's.
    actions: ActionsSection,
}

impl Place {
    /// The project's `[vcs]` kind: none outside a project and for a manifest with none.
    fn vcs(&self) -> Option<VcsKind> {
        self.project
            .as_ref()
            .and_then(|project| project.manifest().vcs_kind())
    }

    /// Finds the place from the current directory. Outside a project the bound comes from the
    /// home's `config.toml`, the only manifest there is. A broken manifest is an error, never
    /// outside a project: the project's actions must not silently turn into the machine's.
    fn here() -> Result<Self, String> {
        Self::found(Composition::discover_here(), zaf_home())
    }

    /// [`here`](Self::here) from `start` instead of the current directory: the chair runs a phase
    /// in the project of the tab it was started from.
    fn at(start: &Path) -> Result<Self, String> {
        Self::found(Composition::discover(start), zaf_home())
    }

    /// The place of what was discovered. In a project the home is the project's, whose
    /// `actions/` is the machine tier: `[state] home` when it names one, else the machine's
    /// (0.6.1 D8). Outside a project it is `machine_home`.
    fn found(
        discovered: Result<Composition, CompositionError>,
        machine_home: Option<PathBuf>,
    ) -> Result<Self, String> {
        match discovered {
            Ok(composition) => Ok(Self {
                home: absolute_home(composition.home_dir())?,
                root: Some(composition.root().to_owned()),
                actions: composition.manifest().actions.clone(),
                project: Some(composition),
            }),
            Err(CompositionError::NoProject { .. }) => {
                let home = machine_home.ok_or("no zaf home: set ZAF_HOME or HOME")?;
                let home = absolute_home(home)?;
                Ok(Self {
                    root: None,
                    project: None,
                    actions: machine_actions(&home)?,
                    home,
                })
            }
            Err(error) => Err(error.to_string()),
        }
    }
}

/// `home` as an absolute path, for the bodies that run in another directory.
fn absolute_home(home: PathBuf) -> Result<PathBuf, String> {
    std::path::absolute(&home)
        .map_err(|error| format!("cannot read the zaf home {}: {error}", home.display()))
}

/// `[actions]` of the home's `config.toml`, the default when it has none: outside a project, the
/// bound and the settings a run gets.
fn machine_actions(home: &Path) -> Result<ActionsSection, String> {
    let file = home.join(HOME_FILE);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("cannot read {}: {error}", file.display())),
    };
    let invalid = |error: &dyn std::fmt::Display| format!("{}: {error}", file.display());
    let table: toml::Table = text.parse().map_err(|error| invalid(&error))?;
    let section: ActionsSection = table
        .get("actions")
        .cloned()
        .map(toml::Value::try_into)
        .transpose()
        .map_err(|error| invalid(&error))?
        .unwrap_or_default();
    if section.timeout_minutes == 0 {
        return Err(invalid(&"[actions] timeout_minutes must be at least 1"));
    }
    Ok(section)
}

/// Whether this process has a terminal: its stdin and its stdout both are one. A model's shell, a
/// pipe and a detached launch have none, so a `terminal: yes` action is refused there.
pub(super) fn this_terminal() -> Terminal {
    if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
        Terminal::Present
    } else {
        Terminal::Absent
    }
}

/// The run of one name, with everything that stops it before the body as `NOT_RUN`. `terminal` is
/// whether the caller has one: [`this_terminal`] for a run someone asked for here, and
/// [`Terminal::Absent`] for a step a verb runs on its own, where no one is there to answer.
/// `version` says where the release version comes from: [`VersionFrom::Env`] but for the tick.
pub(super) fn run_named(
    name: &str,
    args: &[OsString],
    only: Option<Tier>,
    terminal: Terminal,
    version: VersionFrom<'_>,
) -> RunOutcome {
    run_named_in(name, args, only, terminal, version, None)
}

/// [`run_named`] as a step of the phase run folder `run`, which the body gets as `ZAF_RUN`: the
/// tick's inline run of a `zaf`-kind action, so a question it raises is recorded in its run; the
/// step is told the body's process once it has started.
pub(super) fn run_named_in(
    name: &str,
    args: &[OsString],
    only: Option<Tier>,
    terminal: Terminal,
    version: VersionFrom<'_>,
    run: Option<RunStep<'_>>,
) -> RunOutcome {
    run_named_with(name, args, only, terminal, version, run, None)
}

/// [`run_named`] for a release phase's action: `zaf begin` runs it on its terminal with `phase`'s
/// environment, the version being the one begun.
pub(super) fn run_named_phase(name: &str, terminal: Terminal, phase: PhaseEnv) -> RunOutcome {
    let version = phase.release.key().to_owned();
    run_named_with(
        name,
        &[],
        None,
        terminal,
        VersionFrom::Given(&version),
        None,
        Some(phase),
    )
}

/// [`run_named_phase`] in the project at `root`, from its root rather than the current directory:
/// the chair runs a release phase of the tab on screen, on the pseudo-terminal it holds.
///
/// The session runs in the box the port makes (0.6.5 D38): the pane asks for it, it builds no box
/// of its own.
pub(in crate::cli) fn run_named_phase_in(
    root: &Path,
    name: &str,
    terminal: Terminal,
    phase: PhaseEnv,
) -> RunOutcome {
    let phase = super::session_box::boxed(root, phase);
    let version = phase.release.key().to_owned();
    run_named_at(
        Some(root),
        name,
        &[],
        None,
        terminal,
        VersionFrom::Given(&version),
        None,
        Some(phase),
    )
}

/// [`run_named`] for the chair's own calls in the project at `root`, from its root: `name` run
/// with `args` and no terminal for it, the version being the one given.
pub(in crate::cli) fn run_named_args_in(
    root: &Path,
    name: &str,
    args: &[OsString],
    version: &str,
) -> RunOutcome {
    run_named_at(
        Some(root),
        name,
        args,
        None,
        Terminal::Absent,
        VersionFrom::Given(version),
        None,
        None,
    )
}

/// [`run_named_phase`] for `zaf begin window`: the phase's action on the window's terminal, told
/// the session's process once it has started.
/// The session runs in the box the port makes (0.6.5 D38).
pub(super) fn run_named_window(
    root: &Path,
    name: &str,
    terminal: Terminal,
    phase: PhaseEnv,
    started: &dyn Fn(u32),
) -> RunOutcome {
    let phase = super::session_box::boxed(root, phase);
    let version = phase.release.key().to_owned();
    let step = RunStep {
        dir: None,
        head: None,
        started,
    };
    run_named_at(
        Some(root),
        name,
        &[],
        None,
        terminal,
        VersionFrom::Given(&version),
        Some(step),
        Some(phase),
    )
}

fn run_named_with(
    name: &str,
    args: &[OsString],
    only: Option<Tier>,
    terminal: Terminal,
    version: VersionFrom<'_>,
    run: Option<RunStep<'_>>,
    phase: Option<PhaseEnv>,
) -> RunOutcome {
    run_named_at(None, name, args, only, terminal, version, run, phase)
}

/// The run of one name, from `at` (the project's root, which is also the body's directory) or,
/// with none, from the current directory.
#[allow(
    clippy::too_many_arguments,
    reason = "the run's request, spread as its callers give it"
)]
fn run_named_at(
    at: Option<&Path>,
    name: &str,
    args: &[OsString],
    only: Option<Tier>,
    terminal: Terminal,
    version: VersionFrom<'_>,
    run: Option<RunStep<'_>>,
    phase: Option<PhaseEnv>,
) -> RunOutcome {
    let not_run = |reason| RunOutcome::not_run(name, None, reason);
    let place = match at.map_or_else(Place::here, Place::at) {
        Ok(place) => place,
        Err(reason) => return not_run(reason),
    };
    let cwd = match at.map_or_else(std::env::current_dir, |root| Ok(root.to_owned())) {
        Ok(cwd) => cwd,
        Err(error) => return not_run(format!("no current directory: {error}")),
    };
    let nesting = match Nesting::from_env() {
        Ok(nesting) => nesting,
        Err(reason) => return not_run(reason),
    };
    let caller = match Caller::from_env() {
        Ok(caller) => caller,
        Err(reason) => return not_run(reason),
    };
    // Before any file is read: a name `[forbidden]` holds back is refused whatever it resolves
    // to, unless this call runs inside another action's body.
    let forbidden = place
        .project
        .as_ref()
        .map(|project| &project.manifest().forbidden.commands[..])
        .unwrap_or_default();
    if let Some(reason) =
        refuse_forbidden(name, forbidden.iter().map(AsRef::as_ref), &caller, &nesting)
    {
        return not_run(reason);
    }
    // Built here and not asked of the board: a run without a target never reads it, and a board
    // that cannot be built stops only the runs that need it.
    let board = place
        .project
        .as_ref()
        .map(|project| project.board().map_err(|error| error.to_string()));
    // The same for the forge and the version control, which only an action with `phases` reads.
    let forge = place
        .project
        .as_ref()
        .map(|project| project.forge().map_err(|error| error.to_string()));
    let vcs = place
        .project
        .as_ref()
        .map(|project| project.vcs().map_err(|error| error.to_string()));
    let version = version.version();
    // The release is read once, here: a phase brings its own.
    let release = match &phase {
        Some(phase) => Some(phase.release.clone()),
        None => place
            .project
            .as_ref()
            .zip(place.root.as_deref())
            .and_then(|(project, root)| {
                let inherited = std::env::var(RELEASE_VAR).ok();
                RunRelease::of_run(
                    root,
                    project.manifest(),
                    version.as_deref(),
                    inherited.as_deref(),
                )
            }),
    };
    let slice = place
        .project
        .as_ref()
        .zip(board.as_ref())
        .zip(forge.as_ref())
        .zip(vcs.as_ref())
        .map(|(((project, board), forge), vcs)| SliceContext {
            board: board.as_ref().map(|board| &**board).map_err(Clone::clone),
            forge: forge.as_ref().map(|forge| &**forge).map_err(Clone::clone),
            vcs: vcs.as_ref().map(|vcs| &**vcs).map_err(Clone::clone),
            branches: &project.manifest().branches,
            release: release.clone(),
        });
    // The table of the project the run is in; the machine's actions have none. A value that
    // needs a version the caller has not set is left unset, and the run goes on.
    let env = place
        .project
        .as_ref()
        .zip(place.root.as_deref())
        .map(|(project, root)| {
            // The run's own release, so `{version}` is its number and unset without one, and
            // `{release}` its key; a run for none knows only its version.
            let env_release = match &release {
                Some(release) => EnvRelease::new(release.number(), release.key()),
                None => EnvRelease::of_version(version.as_deref()),
            };
            project.manifest().env.resolve(root, env_release)
        })
        .unwrap_or_default();
    let request = RunRequest {
        name,
        args,
        cwd: &cwd,
        project_root: place.root.as_deref(),
        places: place.project.as_ref().map(Composition::action_places),
        home: &place.home,
        timeout_minutes: place.actions.timeout_minutes,
        minute: MINUTE,
        nesting,
        caller,
        only,
        slice,
        env,
        manifest: place.project.as_ref().map(|project| project.manifest()),
        terminal,
        run,
        phase: None,
        vcs: place
            .project
            .as_ref()
            .and_then(|project| project.manifest().vcs.clone()),
        settings: place
            .actions
            .settings(name)
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
    };
    run_action(&match phase {
        Some(phase) => request.with_phase(phase),
        None => request,
    })
}

/// Prints a run's outcome and returns its code.
pub(super) fn print_outcome(cli: &Cli, outcome: &RunOutcome) -> u8 {
    if cli.json {
        or_say(print_json(&serde_json::json!({
            "result": outcome.result.to_string(),
            "name": outcome.name,
            "tier": outcome.tier.map(|tier| tier.to_string()),
            "exit": outcome.exit,
            "meaning": outcome.meaning,
            "seconds": outcome.seconds,
            "log": outcome.log.as_ref().map(|log| log.display().to_string()),
        })));
        return outcome.exit;
    }
    if let Some(headline) = outcome.headline() {
        eprintln!("{headline}");
    }
    if let Some(log) = &outcome.log {
        if cli.more {
            print_whole(log);
        } else if outcome.result == RunResult::Fail && !outcome.on_terminal {
            // A body on the terminal wrote there, so its log holds none of its lines to quote.
            print_tail(log);
        }
    }
    outcome.exit
}

/// `--more`: the whole log after the run.
fn print_whole(log: &Path) {
    let copied = std::fs::File::open(log)
        .and_then(|mut file| std::io::copy(&mut file, &mut std::io::stdout().lock()));
    if let Err(error) = copied {
        crate::eprintln_zaf!("zaf do: cannot read {}: {error}", log.display());
    }
}

/// The last lines of the log, under the `FAIL` line they explain.
fn print_tail(log: &Path) {
    match last_lines(log, TAIL_LINES) {
        Ok(lines) => {
            for line in lines {
                eprintln!("{line}");
            }
        }
        Err(error) => crate::eprintln_zaf!("zaf do: cannot read {}: {error}", log.display()),
    }
}

/// `zaf do`: name, tier and description of every action the caller may read. A caller that cannot
/// be told is an error, with nothing listed.
fn list(cli: &Cli, path: &str) -> u8 {
    let found = Place::here().and_then(|place| Ok((place, Caller::from_env()?)));
    let (place, caller) = match found {
        Ok(found) => found,
        Err(reason) => {
            crate::eprintln_zaf!("zaf {path}: {reason}");
            return BACKEND;
        }
    };
    let listed = match list_actions(place.vcs(), place.root.as_deref(), &place.home, &caller) {
        Ok(listed) => listed,
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return BACKEND;
        }
    };
    if cli.json {
        let rows: Vec<_> = listed
            .iter()
            .map(|action| {
                let mut row = serde_json::json!({
                    "name": action.name,
                    "tier": action.tier.to_string(),
                    "description": action.description,
                });
                // Only an action that declares a kind has one to show.
                if let Some(kind) = action.kind {
                    row["kind"] = kind.to_string().into();
                }
                // Likewise `terminal`: shown only where it is declared.
                if action.terminal {
                    row["terminal"] = true.into();
                }
                row
            })
            .collect();
        or_say(print_json(&serde_json::Value::Array(rows)));
        return OK;
    }
    let width = listed.iter().map(|a| a.name.len()).max().unwrap_or(0);
    for action in &listed {
        println!(
            "{name:<width$}  {tier:<7}  {description}",
            name = action.name,
            tier = action.tier.to_string(),
            description = action.description,
        );
    }
    OK
}

/// `zaf do --show <name>`: the file, byte for byte, when the caller may read it.
fn show(cli: &Cli, name: &str, only: Option<Tier>) -> u8 {
    let bytes = Place::here()
        .and_then(|place| Ok((place, Caller::from_env()?)))
        .map_err(Refused::before_the_file)
        .and_then(|(place, caller)| {
            read_action(
                place.vcs(),
                place.root.as_deref(),
                &place.home,
                name,
                only,
                &caller,
            )
        });
    match bytes {
        Ok(bytes) => {
            let _ = std::io::stdout().write_all(&bytes);
            OK
        }
        Err(refused) => print_outcome(
            cli,
            &RunOutcome::not_run(name, refused.tier, refused.reason),
        ),
    }
}

#[cfg(test)]
mod tests;
