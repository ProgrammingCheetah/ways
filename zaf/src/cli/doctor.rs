//! `zaf doctor`: validate the manifest and verify the required tools.

use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use super::Cli;
use super::exit::{self, OK, REFUSED};
use super::json::print_json_pretty;
use super::screen::Screen;

use crate::adapters::process;
use crate::app::doctor::{
    BackendCheck, CommandOutput, Commands, Report, ZafLoginCheck, board_checks, container, doctor,
    forge_checks, home_actions_check, hub, local_board, older_actions_check,
};
use crate::app::hub::lan_address;
use crate::app::login;
use crate::app::preflight::{PreflightCheck, preflight};
use crate::composition::{Composition, CompositionError, zaf_home};
use crate::domain::without_deleted;
use crate::manifest::{BoardKind, CommandLine};
use crate::ports::{GateVerdict, Shell};

/// The shell exit codes for a program that is not there or cannot be run.
const NOT_FOUND: [&str; 2] = ["126", "127"];

/// [`Commands`] over the [`Shell`] port: a program and its arguments become one quoted line.
///
/// A program the shell cannot find is an `io::Error`, as a process that cannot start is.
pub struct ShellCommands {
    shell: Box<dyn Shell>,
}

impl ShellCommands {
    /// Runs commands through `shell`.
    ///
    /// An inherent constructor: it wraps a boxed port, which no std conversion names well.
    pub fn new(shell: Box<dyn Shell>) -> Self {
        Self { shell }
    }
}

impl Commands for ShellCommands {
    /// Output is stdout and stderr together, because some tools print their version on stderr.
    fn run(&self, program: &str, args: &[&str]) -> io::Result<CommandOutput> {
        let words: Vec<String> = std::iter::once(program)
            .chain(args.iter().copied())
            .map(quote)
            .collect();
        // The status line is how a missing program shows through `sh -c`; it never reaches the caller.
        let line = CommandLine::from(format!(
            "{}; status=$?; echo \"zaf-status:$status\"; exit $status",
            words.join(" ")
        ));
        let run = self
            .shell
            .run(&line)
            .map_err(|error| io::Error::other(error.to_string()))?;
        let (text, status) = run
            .output
            .rsplit_once("zaf-status:")
            .unwrap_or((run.output.as_str(), ""));
        if NOT_FOUND.contains(&status.trim()) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{program}: not installed"),
            ));
        }
        Ok(CommandOutput {
            text: text.to_owned(),
            success: run.verdict == GateVerdict::Passed,
        })
    }
}

/// The failed `backend` check of a port that could not be built.
fn unbuilt(error: &CompositionError) -> BackendCheck {
    BackendCheck {
        what: "backend".to_owned(),
        ok: false,
        detail: error.to_string(),
    }
}

/// Wraps text in single quotes for a POSIX shell.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Fills `report`'s board and forge checks by asking the project's backends; shared by
/// `zaf doctor` and the doctor run `zaf setup` ends with. A manifest with no `[forge]` asks no
/// forge. It asks the hub service's unit too, which never fails the report, and with
/// `[container]` the container runtime, on this host's OS (read here once, ruling #1664), and
/// zaf's own login. The project's own lines are [`add_project_checks`]'.
pub(super) fn add_backend_checks(report: &mut Report, composition: &Composition) {
    let zaf = std::env::current_exe()
        .map(without_deleted)
        .unwrap_or_else(|_| PathBuf::from("zaf"));
    report.container = composition
        .manifest()
        .container
        .as_ref()
        .zip(composition.container_probe(&zaf))
        .map(|(section, probe)| {
            let login = login::status(composition);
            container::check(section, probe.as_ref(), std::env::consts::OS, login)
        });
    report.hub = Some(hub::check(
        zaf_home().as_deref(),
        &ShellCommands::new(composition.shell()),
        lan_address(),
        &process::alive,
    ));
    add_project_checks(report, composition);
}

/// Fills `report`'s lines that read the project through its composition: the board's and the
/// forge's backends, a local board's folder and trust (read before the board is opened, which
/// makes the folder; 0.6.1 D4), the pack's actions in the project's zaf home (D8) and zaf's own
/// login (0.6.3 D56). A local board answers no token and no network check.
pub(crate) fn add_project_checks(report: &mut Report, composition: &Composition) {
    let manifest = composition.manifest();
    report.local_board = (manifest.board.kind == BoardKind::Local)
        .then(|| local_board::check(&composition.board_dir(), manifest.container.is_some()));
    report.home_actions = home_actions_check(composition.root(), manifest, &composition.home_dir());
    report.older_actions = older_actions_check(composition.root(), manifest);
    report.zaf_login = Some(ZafLoginCheck::judge(
        login::status(composition),
        SystemTime::now(),
    ));
    // The tick's own checks (0.6.3 E1 D3). Its profile failures are already `report.stale`'s,
    // which leaves out a profile never generated: the tick makes that one itself.
    report.preflight = preflight(composition)
        .into_iter()
        .filter(|failure| !matches!(failure.check, PreflightCheck::Profile(_)))
        .map(|failure| failure.to_string())
        .collect();
    report.board = match composition.board() {
        Ok(board) => board_checks(board.as_ref()),
        Err(error) => vec![unbuilt(&error)],
    };
    report.forge = match composition.forge() {
        Ok(forge) => forge_checks(forge.as_ref()),
        Err(CompositionError::Absent { .. }) => Vec::new(),
        Err(error) => vec![unbuilt(&error)],
    };
}

/// Loads the manifest (an error is printed and exits 1), checks the tools and folders and
/// asks the board's and the forge's backends (see [`board_checks`] and [`forge_checks`]), prints
/// one line per check, or the table with `--json`; exits 1 when anything fails. A manifest with
/// no `[forge]` asks no forge.
pub fn run(cli: &Cli) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return REFUSED;
        }
    };
    let commands = ShellCommands::new(composition.shell());
    let mut report = doctor(
        composition.root(),
        zaf_home().as_deref(),
        composition.manifest(),
        &commands,
    );
    add_backend_checks(&mut report, &composition);
    if cli.json {
        if let Err(error) = print_json_pretty(&report) {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return exit::BACKEND;
        }
    } else {
        print!("{}", drawn(&Screen::detect(), &report));
    }
    if report.passed() { OK } else { REFUSED }
}

/// The report as `screen` draws it: each check's line painted by its meaning. With colour off it
/// is [`Report::lines`], each ended by a newline.
fn drawn(screen: &Screen, report: &Report) -> String {
    screen.draw(&report.painted())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::adapters::shell::SystemShell;
    use crate::app::doctor::{ActionCheck, McpCheck, PathCheck, ToolCheck, ToolStatus};
    use crate::cli::screen::{Environment, code, strip_escapes};
    use crate::domain::screen::Meaning;

    fn screen(colour: bool) -> Screen {
        Screen::from_environment(Environment {
            stdout_is_terminal: colour,
            no_color: None,
            term: Some("xterm"),
        })
    }

    /// One passing check, one failing, and a project action that shadows a machine file.
    fn report() -> Report {
        let path = |what, ok| PathCheck {
            what,
            path: "/p/x".into(),
            ok,
        };
        Report {
            tools: vec![
                ToolCheck {
                    tool: "git".to_owned(),
                    wanted: ">=2".to_owned(),
                    status: ToolStatus::Ok {
                        found: "2.4.0".to_owned(),
                    },
                },
                ToolCheck {
                    tool: "jj".to_owned(),
                    wanted: ">=0.4".to_owned(),
                    status: ToolStatus::Missing,
                },
            ],
            design: None,
            design_index: None,
            workspaces: path("workspaces dir", true),
            actions_dir: path("project actions dir", true),
            logins: Vec::new(),
            zaf_login: None,
            session_lock: None,
            mcp: McpCheck::Ok,
            profile_mcp: Vec::new(),
            profile_gaps: Vec::new(),
            isolation: false,
            isolated_without_home: false,
            role_overrides: Vec::new(),
            packs: Vec::new(),
            stale: Vec::new(),
            actions: vec![ActionCheck {
                name: "gate".to_owned(),
                tier: "project".to_owned(),
                path: "/p/.zaf/actions/gate".into(),
                mode: Some("755".to_owned()),
                ok: true,
                problems: Vec::new(),
                shadows: Some("/home/.zaf/actions/gate".into()),
                notes: Vec::new(),
                machine_dependents: Vec::new(),
            }],
            actions_error: None,
            needed: Vec::new(),
            phases: Vec::new(),
            manifest: Vec::new(),
            unread: Vec::new(),
            no_design_section: false,
            board: Vec::new(),
            forge: Vec::new(),
            hub: None,
            container: None,
            local_board: None,
            home_actions: None,
            older_actions: Vec::new(),
            preflight: Vec::new(),
            old_guard_file: None,
            release_untold: None,
            release_files: Vec::new(),
            repository: None,
            git_version: None,
        }
    }

    #[test]
    fn the_coloured_report_stripped_is_the_plain_report() {
        let report = report();
        let coloured = drawn(&screen(true), &report);
        let plain = drawn(&screen(false), &report);
        assert!(coloured.contains('\x1b'));
        assert_eq!(strip_escapes(&coloured), plain);
        assert!(!plain.contains('\x1b'));
        let lines: String = report
            .lines()
            .iter()
            .map(|line| format!("{line}\n"))
            .collect();
        assert_eq!(plain, lines);
    }

    #[test]
    fn ok_is_green_a_failure_red_a_shadow_dim() {
        let coloured = drawn(&screen(true), &report());
        let paint = |meaning, text: &str| format!("\x1b[{}m{text}\x1b[0m", code(meaning));
        assert!(coloured.contains(&paint(Meaning::Done, "ok")));
        assert!(coloured.contains(&paint(Meaning::Failed, "missing")));
        assert!(coloured.contains(&paint(
            Meaning::Dim,
            "  /p/.zaf/actions/gate shadows the machine file /home/.zaf/actions/gate"
        )));
    }

    fn commands() -> ShellCommands {
        let dir = std::env::temp_dir();
        ShellCommands::new(Box::new(SystemShell::new(&dir, Duration::from_secs(30))))
    }

    #[test]
    fn a_program_and_its_arguments_run_quoted_and_the_output_comes_back() {
        let output = commands()
            .run("echo", &["a b", "it's"])
            .expect("echo is installed");
        assert_eq!(output.text, "a b it's\n");
        assert!(output.success);
    }

    #[test]
    fn a_failing_program_is_a_finished_run_with_its_output() {
        let output = commands()
            .run("sh", &["-c", "echo oops >&2; exit 3"])
            .expect("sh is installed");
        assert_eq!(output.text, "oops\n");
        assert!(!output.success);
    }

    #[test]
    fn a_program_that_is_not_installed_is_not_found() {
        let error = commands()
            .run("zaf-no-such-program", &["--version"])
            .expect_err("not installed");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
