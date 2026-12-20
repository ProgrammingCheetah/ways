//! The pure types of the MCP server: a tool, a call to it, what the call returns, a progress
//! tick and the flag that stops a call. No protocol type crosses into the domain.

use std::ffi::OsString;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::epic::{CHALLENGER_ROLE, PLANNING_ROLE};
use super::{ReleaseVersion, RoleName, TicketId};

/// The role of the release instance, which files fix tasks as a re-plan (D20).
const RELEASE_ROLE: &str = "release";

/// The roles that may run `zaf test` (D11): the programmer, and the `implement` and `fix`
/// phases, whose programmer runs under the phase's role; and Pretty and Fast (0.6.3 D62, D64),
/// whose briefs run the task's tests after their fixes.
const TESTING_ROLES: &[&str] = &["programmer", "implement", "fix", "pretty", "fast"];

/// The roles that may run `zaf board review` (0.6.3, D62): Pretty and Fast.
const REVIEW_ROLES: &[&str] = &["pretty", "fast"];

/// The role that rules a batch of questions (release 0.6.2, D4).
const BOOKKEEPER_ROLE: &str = "bookkeeper";

/// What the Bookkeeper may run (0.6.2 D15): the verbs that only read, then `bookkeeper file` and
/// `bookkeeper check`. An allowlist, as its launch's tools are (D4), so a verb added later is
/// refused to it until it is named here.
const BOOKKEEPER_MAY_RUN: &[&[&str]] = &[
    &["board", "ready"],
    &["board", "lint"],
    &["epic", "list"],
    &["epic", "show"],
    &["epic", "wait"],
    &["plan", "check"],
    &["plan", "show"],
    &["plan", "verify"],
    &["spawn", "trace"],
    &["changes"],
    &["status"],
    &["asklog"],
    &["report"],
    &["guard"],
    &["doctor"],
    &["bookkeeper", "escalations"],
    &["bookkeeper", "report"],
    &["bookkeeper", "file"],
    &["bookkeeper", "check"],
];

/// What a planning session may run besides `epic file` (0.6.5 D39): the verbs that only read,
/// and `begin ready`. An allowlist, closed unless named, so a verb added later is refused to it
/// until it is named here.
const PLANNING_MAY_RUN: &[&[&str]] = &[
    &["board", "ready"],
    &["board", "lint"],
    &["epic", "list"],
    &["epic", "show"],
    &["epic", "wait"],
    &["plan", "check"],
    &["plan", "show"],
    &["plan", "verify"],
    &["spawn", "trace"],
    &["changes"],
    &["status"],
    &["asklog"],
    &["report"],
    &["guard"],
    &["doctor"],
    &["begin", "ready"],
];

/// Why a planning session's call is refused, one sentence (0.6.5 D39).
const PLANNING_REFUSED: &str = "A planning session reads, files its own version's epic with `epic file` and runs `begin ready`; raise anything else with the Engineer.";

/// Why a planning session's replace of another version's epic is refused (0.6.5 D39).
const PLANNING_OWN_VERSION: &str = "A planning session files, reads and replaces only epics of its own version; raise it with the Engineer.";

/// Whether the Bookkeeper is on for the project (0.6.2 D15, D22): a fact the composition hands
/// the policy, which never reads the manifest itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BookkeeperState {
    /// The Bookkeeper is off: the Engineer rules every question.
    #[default]
    Off,
    /// The Bookkeeper is on: it rules, and an escalated question is the Engineer's.
    On,
}

/// Who calls the MCP server, as the server read it once at start (D7).
///
/// A caller it cannot tell is no `McpCaller`: the probe refuses instead, so a call is never
/// treated as the Engineer's by default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpCaller {
    /// Neither `ZAF_INSTANCE` nor a running launch above: the Engineer's own session.
    Outside,
    /// An instance of this role, named by `ZAF_INSTANCE`.
    Instance(RoleName),
    /// A planning session of this version, in its box (0.6.5 D39).
    Planning(ReleaseVersion),
}

/// One tool the server lists: a verb of the binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSpec {
    /// The tool's name, the verb it runs.
    pub name: String,
    /// What the tool does, in a line.
    pub description: String,
    /// The JSON schema of the tool's input: `args`, `stdin`, `json` and `more`, none required.
    pub input_schema: serde_json::Value,
}

impl ToolSpec {
    /// The command line of `call`: `zaf [--json] [--more] <verb> <args…>`, one element per
    /// word, for a process to run directly: no shell, no quoting.
    pub fn command_line(&self, call: &ToolCall) -> Vec<OsString> {
        let mut line = vec![OsString::from("zaf")];
        if call.json {
            line.push("--json".into());
        }
        if call.more {
            line.push("--more".into());
        }
        line.push(self.name.as_str().into());
        line.extend(call.args.iter().map(OsString::from));
        line
    }
}

/// A request to run one tool.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolCall {
    /// The tool's name, the verb to run.
    pub tool: String,
    /// The verb's arguments, in order.
    pub args: Vec<String>,
    /// What the verb reads on its standard input, if anything.
    pub stdin: Option<String>,
    /// Whether the verb runs with `--json`.
    pub json: bool,
    /// Whether the verb runs with `--more`.
    pub more: bool,
}

/// The `_meta` key that carries a result's exit code.
///
/// The MCP spec's `_meta` key rules (modelcontextprotocol.io, latest spec, "General fields"):
/// a key is an optional prefix and a name. A prefix is dot-separated labels followed by a
/// slash; each label starts with a letter, ends with a letter or digit and holds letters,
/// digits and hyphens inside. A prefix whose second label is `modelcontextprotocol` or `mcp`
/// is reserved for MCP, and reverse DNS is only a SHOULD. A name begins and ends with an
/// alphanumeric and may hold hyphens, underscores and dots inside. `zaf/exit` follows all of
/// that: the one-label prefix `zaf` has no second label to reserve, and `exit` is a valid
/// name, so the key stays as the ticket names it.
pub const META_EXIT_KEY: &str = "zaf/exit";

/// What a tool call returns, shaped for the client: one block of text, whether it is an
/// error, and the exit code for `_meta`. No structured content is ever produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolResult {
    /// The verb's standard output, then its standard error, in one block; when the exit is
    /// not 0, a last line `exit <n>` follows.
    pub text: String,
    /// Whether the exit is not 0.
    pub is_error: bool,
    /// The verb's exit code, always carried, for `_meta` under [`META_EXIT_KEY`]. Exit codes
    /// keep their meanings: 0, 1, 2, 64, and for `do` 125 and the action's own.
    pub exit: i32,
}

/// A sign of life from a running call: how long it has run and the last line it wrote to
/// standard error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tick {
    /// Time since the call started.
    pub elapsed: Duration,
    /// The last line the call wrote to standard error, if it has written one.
    pub last_stderr: Option<String>,
}

/// A shared flag that asks a running call to stop; the adapter polls it.
///
/// Clones share the flag: cancelling one cancels all.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    /// A flag not yet raised.
    pub fn new() -> Self {
        Self::default()
    }

    /// Raises the flag; raising it again changes nothing.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether the flag is raised.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// The parsed command a call runs, as policy reads it: the words of its path and the flags that
/// matter, never its text. The words are `Verb::path()` split on spaces, then the action's name
/// when the verb is `do` (`["forge", "merge"]`, `["do", "land"]`, `["board", "claim"]`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandPath {
    /// The path's words.
    pub words: Vec<String>,
    /// Whether `spawn` was given `--watch`.
    pub watch: bool,
    /// Whether `hub` serves (`--port` was given).
    pub serves: bool,
    /// The epic the command names (`epic show <epic>`), if it names one.
    pub epic: Option<TicketId>,
    /// The version the command names or, for a command on an epic, the version that epic builds
    /// toward: `epic file --version`, or the release the broker read off `epic`. A planning
    /// session's policy reads it (0.6.5 D39).
    pub version: Option<String>,
    /// Whether `epic file` was given `--replace`.
    pub replaces: bool,
    /// The version of the epic `--replace` names, as the composition read it from the board;
    /// `None` when it could not tell, which a planning session is refused.
    pub replaced_version: Option<ReleaseVersion>,
}

impl CommandPath {
    /// The path of `words`, with no flag.
    pub fn new<I, S>(words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            words: words.into_iter().map(Into::into).collect(),
            watch: false,
            serves: false,
            epic: None,
            version: None,
            replaces: false,
            replaced_version: None,
        }
    }
}

/// The `[forbidden]` lines that start with `zaf`, each read by its words with flags dropped.
///
/// A line is read as `zaf` then words: a word starting with `-` is a flag and is dropped
/// (`--tier` takes a value, which is dropped too), so `zaf do --tier machine land` reads as
/// `do land` and `zaf --more forge merge` as `forge merge`. A line that does not start with
/// `zaf` (`gh pr merge`) is no zaf path and never matches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForbiddenSection {
    lines: Vec<Vec<String>>,
}

impl ForbiddenSection {
    /// The section of the manifest's `forbidden.commands`.
    pub fn new<'a>(commands: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            lines: commands.into_iter().filter_map(Self::words).collect(),
        }
    }

    /// The words of a `zaf` line with flags dropped; `None` for any other line.
    fn words(command: &str) -> Option<Vec<String>> {
        let mut raw = command.split_whitespace();
        if raw.next()? != "zaf" {
            return None;
        }
        let mut words = Vec::new();
        while let Some(word) = raw.next() {
            if word == "--tier" {
                raw.next();
            } else if !word.starts_with('-') {
                words.push(word.to_owned());
            }
        }
        Some(words)
    }

    /// `forbids(&CommandPath) -> bool`: whether some line names `path`.
    ///
    /// The path's words begin with the line's words, so `zaf forge merge` names `forge merge`,
    /// and a line naming a whole verb names its subcommands. A bare `do` path (no action) is
    /// not `do land`; a line of `zaf` alone names nothing.
    pub fn forbids(&self, path: &CommandPath) -> bool {
        self.lines
            .iter()
            .any(|line| !line.is_empty() && path.words.starts_with(line))
    }
}

/// What the policy decides for one call: run it, or refuse it before a child starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The call may start.
    Run,
    /// The call is refused: one line of what was refused and one of the way on.
    Refuse {
        /// What was refused, as the command line (`zaf epic sign`).
        what: String,
        /// The way on, from the policy table.
        way_on: &'static str,
    },
}

/// Who a policy row refuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    /// Every caller, the Engineer's own session included.
    Everyone,
    /// An instance; an outside caller runs it.
    Instance,
    /// An instance of one of these roles; an outside caller runs it.
    Roles(&'static [&'static str]),
    /// An instance of any role but these; an outside caller runs it.
    AllInstancesBut(&'static [&'static str]),
    /// Every caller but an instance of this role, the Engineer's own session included.
    EveryoneBut(&'static str),
    /// The outside caller while the Bookkeeper is on; an instance is not judged by this row.
    OutsideWhileBookkeeperOn,
}

impl Refused {
    /// Whether a row refusing `self` applies to `caller`, with the Bookkeeper `bookkeeper`.
    fn applies(self, caller: &McpCaller, bookkeeper: BookkeeperState) -> bool {
        match (self, caller) {
            (Self::Everyone, _) | (Self::Instance, McpCaller::Instance(_)) => true,
            // A planning session is judged before the rows (`Policy::judge_planning`).
            (_, McpCaller::Planning(_)) => false,
            (Self::Roles(roles), McpCaller::Instance(role)) => roles.contains(&role.as_str()),
            (Self::AllInstancesBut(roles), McpCaller::Instance(role)) => {
                !roles.contains(&role.as_str())
            }
            (Self::EveryoneBut(kept), McpCaller::Instance(role)) => role.as_str() != kept,
            (Self::EveryoneBut(_), McpCaller::Outside) => true,
            (Self::OutsideWhileBookkeeperOn, McpCaller::Outside) => {
                bookkeeper == BookkeeperState::On
            }
            (Self::Instance | Self::Roles(_) | Self::AllInstancesBut(_), McpCaller::Outside)
            | (Self::OutsideWhileBookkeeperOn, McpCaller::Instance(_)) => false,
        }
    }
}

/// How a policy row names a command.
#[derive(Debug, Clone, Copy)]
enum Names {
    /// Every path whose words begin with these.
    Path(&'static [&'static str]),
    /// Every path whose words begin with `path` but not with `except`.
    PathBut {
        path: &'static [&'static str],
        except: &'static [&'static str],
    },
    /// Every path whose words begin with none of these.
    AllBut(&'static [&'static [&'static str]]),
    /// `hub` serving (`--port`).
    Serving,
    /// `spawn --watch`.
    Watching,
    /// Each `zaf …` line of the manifest's `[forbidden]`.
    Forbidden,
}

impl Names {
    fn hits(self, path: &CommandPath, forbidden: &ForbiddenSection) -> bool {
        let starts = |prefix: &[&str]| {
            path.words.len() >= prefix.len()
                && path
                    .words
                    .iter()
                    .zip(prefix)
                    .all(|(word, prefix)| word == prefix)
        };
        match self {
            Self::Path(prefix) => starts(prefix),
            Self::PathBut {
                path: prefix,
                except,
            } => starts(prefix) && !starts(except),
            Self::AllBut(kept) => !kept.iter().any(|prefix| starts(prefix)),
            Self::Serving => path.serves,
            Self::Watching => path.watch,
            Self::Forbidden => forbidden.forbids(path),
        }
    }
}

/// One row of D9's table.
struct Row {
    names: &'static [Names],
    refused: Refused,
    way_on: &'static str,
}

/// D9's table, in the order a call is judged. The Bookkeeper's row comes first, so every write
/// refused to it gets its one way on (0.6.2 D15); then the rows refused to every caller, so a
/// command both of them name gets the way on that holds for the Engineer too. `do release` and
/// `do ship` have no row (Q5); they stay under the action modes and `[forbidden]`.
const ROWS: [Row; 22] = [
    Row {
        names: &[Names::AllBut(BOOKKEEPER_MAY_RUN)],
        refused: Refused::Roles(&[BOOKKEEPER_ROLE]),
        way_on: "The Bookkeeper rules or escalates through `bookkeeper file`.",
    },
    Row {
        names: &[Names::Path(&["bookkeeper", "file"])],
        refused: Refused::EveryoneBut(BOOKKEEPER_ROLE),
        way_on: "Only the Bookkeeper files an answer set; rule with `board ruling` in your own terminal, or in zaf's chair.",
    },
    Row {
        names: &[Names::Path(&["board", "ruling"])],
        refused: Refused::OutsideWhileBookkeeperOn,
        way_on: "The Bookkeeper rules; an escalated question is yours: answer it in zaf's chair.",
    },
    Row {
        names: &[Names::Path(&["epic", "sign"])],
        refused: Refused::Everyone,
        way_on: "Sign in zaf's chair.",
    },
    Row {
        names: &[Names::PathBut {
            path: &["begin"],
            except: &["begin", "ready"],
        }],
        refused: Refused::Everyone,
        way_on: "Understanding, objectives and design are the Engineer's interviews: open zaf's chair in a terminal (`zaf`).",
    },
    Row {
        names: &[
            Names::Serving,
            Names::Path(&["hub", "report"]),
            Names::Watching,
        ],
        refused: Refused::Everyone,
        way_on: "they never end, or are the hook's own; `spawn start --version <v>` starts the scheduler",
    },
    Row {
        names: &[Names::Path(&["hub", "link"])],
        refused: Refused::Everyone,
        way_on: "The control link carries the hub's key, which is the Engineer's: run `zaf hub link` in a terminal of your own.",
    },
    Row {
        names: &[Names::Forbidden],
        refused: Refused::Instance,
        way_on: "Forbidden by the manifest; only `slice-merge` and `release` merge.",
    },
    Row {
        names: &[Names::Path(&["board", "ruling"])],
        refused: Refused::Instance,
        way_on: "Rulings are the Engineer's: raise a question.",
    },
    Row {
        names: &[
            Names::Path(&["update"]),
            Names::Path(&["setup"]),
            Names::Path(&["profile"]),
            Names::Path(&["hub", "service"]),
        ],
        refused: Refused::Instance,
        way_on: "It changes the machine; the Engineer runs it.",
    },
    Row {
        names: &[Names::Path(&["bookkeeper", "resume"])],
        refused: Refused::Instance,
        way_on: "Resuming the Bookkeeper is the Engineer's: raise a question on the task.",
    },
    Row {
        names: &[Names::Path(&["login"])],
        refused: Refused::Instance,
        way_on: "zaf's login is the Engineer's: raise a question on the task.",
    },
    Row {
        names: &[Names::Path(&["release"])],
        refused: Refused::Instance,
        way_on: "Releases are the Engineer's: raise a question on the task.",
    },
    Row {
        names: &[
            Names::PathBut {
                path: &["spawn"],
                except: &["spawn", "trace"],
            },
            Names::Path(&["board", "claim"]),
            Names::Path(&["board", "done"]),
            Names::Path(&["slice"]),
        ],
        refused: Refused::Instance,
        way_on: "zaf moves tickets; nobody moves themselves.",
    },
    Row {
        names: &[Names::Path(&["clean"])],
        refused: Refused::Instance,
        way_on: "zaf cleans a finished task's workspace through `slice-merge` and `slice-drop`.",
    },
    Row {
        names: &[Names::Path(&["launch"])],
        refused: Refused::Instance,
        way_on: "zaf starts every instance through its own actions; nobody starts one.",
    },
    Row {
        names: &[
            Names::Path(&["plan", "file"]),
            Names::Path(&["board", "file"]),
            Names::Path(&["epic", "file"]),
        ],
        refused: Refused::Roles(&[CHALLENGER_ROLE]),
        way_on: "The challenger files nothing: report with `board report`, or raise a question with `board question`.",
    },
    Row {
        names: &[Names::Path(&["plan", "file"])],
        refused: Refused::AllInstancesBut(&[PLANNING_ROLE, RELEASE_ROLE]),
        way_on: "Only the planning and release instances file a plan; raise a question on the task.",
    },
    Row {
        names: &[
            Names::Path(&["board", "file"]),
            Names::Path(&["epic", "file"]),
        ],
        refused: Refused::Roles(&[PLANNING_ROLE]),
        way_on: "A plan is filed as a graph: use `plan file`.",
    },
    Row {
        names: &[Names::Path(&["plan", "again"])],
        refused: Refused::Instance,
        way_on: "Planning again is the Engineer's: raise a question on the task.",
    },
    Row {
        names: &[Names::Path(&["test"])],
        refused: Refused::AllInstancesBut(TESTING_ROLES),
        way_on: "Only a programmer runs a named test in its workspace; read the check with `check <task> --status`.",
    },
    Row {
        names: &[Names::Path(&["board", "review"])],
        refused: Refused::AllInstancesBut(REVIEW_ROLES),
        way_on: "Only the pretty and fast instances review a slice; report with `board report`.",
    },
];

/// The MCP's policy: who may run which command (D9). Pure: it reads the parsed command, never
/// its text, and does nothing but answer.
#[derive(Debug, Clone, Copy)]
pub struct Policy;

impl Policy {
    /// Judges one call by its caller and its parsed command path, against the manifest's
    /// `[forbidden]`, with the Bookkeeper `bookkeeper` as the composition read it.
    pub fn judge(
        caller: &McpCaller,
        path: &CommandPath,
        forbidden: &ForbiddenSection,
        bookkeeper: BookkeeperState,
    ) -> Verdict {
        Self::judge_named(caller, path, forbidden, bookkeeper, &|_| None)
    }

    /// [`Policy::judge`] with `resolve`, which gives the key of the release a name names, or none
    /// when no release has it (0.6.6 D8, D31): a planning session's command may name its own
    /// release by any of its names. `judge` knows the key alone.
    pub fn judge_named(
        caller: &McpCaller,
        path: &CommandPath,
        forbidden: &ForbiddenSection,
        bookkeeper: BookkeeperState,
        resolve: &dyn Fn(&str) -> Option<ReleaseVersion>,
    ) -> Verdict {
        // A planning session is judged by its own allow-list, never by the rows: a command it
        // does not name is refused, so a verb no row names does not run.
        if let McpCaller::Planning(version) = caller {
            return Self::judge_planning(version, path, resolve);
        }
        for row in &ROWS {
            if row.refused.applies(caller, bookkeeper)
                && row.names.iter().any(|names| names.hits(path, forbidden))
            {
                return Verdict::Refuse {
                    what: Self::what(path),
                    way_on: row.way_on,
                };
            }
        }
        Verdict::Run
    }

    /// A planning session's call (0.6.5 D39): closed unless named, so a verb added later is
    /// refused. `epic file` and `epic show` run for the session's own version only (the version
    /// the command names, or the broker read off the epic), and `--replace` only on an epic of
    /// that version. A name the command gives is resolved to its release's key before it is
    /// compared (0.6.6 D31); the session's own key is a key already, which D8 looks for first.
    fn judge_planning(
        version: &ReleaseVersion,
        path: &CommandPath,
        resolve: &dyn Fn(&str) -> Option<ReleaseVersion>,
    ) -> Verdict {
        let starts = |prefix: &[&str]| {
            path.words.len() >= prefix.len() && path.words.iter().zip(prefix).all(|(w, p)| w == p)
        };
        let refuse = |way_on| Verdict::Refuse {
            what: Self::what(path),
            way_on,
        };
        let own = path.version.as_deref().is_some_and(|name| {
            name == version.as_str() || resolve(name).as_ref() == Some(version)
        });
        if starts(&["epic", "file"]) {
            // A file that names no version is the session's own; one that names another is not.
            if path.version.is_some() && !own {
                return refuse(PLANNING_OWN_VERSION);
            }
            if path.replaces && path.replaced_version.as_ref() != Some(version) {
                return refuse(PLANNING_OWN_VERSION);
            }
            return Verdict::Run;
        }
        if starts(&["epic", "show"]) && !own {
            return refuse(PLANNING_OWN_VERSION);
        }
        if PLANNING_MAY_RUN.iter().any(|prefix| starts(prefix)) {
            Verdict::Run
        } else {
            refuse(PLANNING_REFUSED)
        }
    }

    /// The command line that was refused.
    fn what(path: &CommandPath) -> String {
        let mut line = String::from("zaf");
        for word in &path.words {
            line.push(' ');
            line.push_str(word);
        }
        if path.watch {
            line.push_str(" --watch");
        }
        if path.serves {
            line.push_str(" --port");
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::RoleName;

    /// ways' own `[forbidden]` list (`.zaf.toml`).
    const WAYS: [&str; 9] = [
        "gh pr merge",
        "jj git push",
        "zaf forge merge",
        "zaf do pr-merge",
        "zaf do land",
        "zaf do ship",
        "zaf do --tier machine pr-merge",
        "zaf do --tier machine land",
        "zaf do --tier machine ship",
    ];

    #[test]
    fn forbidden_section_matches_forge_merge() {
        let section = ForbiddenSection::new(WAYS);
        assert!(section.forbids(&CommandPath::new(["forge", "merge"])));
        assert!(section.forbids(&CommandPath::new(["do", "land"])));
        assert!(section.forbids(&CommandPath::new(["do", "pr-merge"])));
    }

    #[test]
    fn forbidden_section_drops_flags_and_tier_value() {
        let section =
            ForbiddenSection::new(["zaf do --tier machine land", "zaf --more forge merge"]);
        assert!(section.forbids(&CommandPath::new(["do", "land"])));
        assert!(section.forbids(&CommandPath::new(["forge", "merge"])));
        // The tier's value is no word: `machine` names nothing.
        assert!(!section.forbids(&CommandPath::new(["do", "machine"])));
        assert!(!section.forbids(&CommandPath::new(["machine"])));
    }

    #[test]
    fn forbidden_section_ignores_non_zaf_lines() {
        let section = ForbiddenSection::new(WAYS);
        assert!(!section.forbids(&CommandPath::new(["gh", "pr", "merge"])));
        assert!(!section.forbids(&CommandPath::new(["pr", "merge"])));
        assert!(!section.forbids(&CommandPath::new(["git", "push"])));
        let section = ForbiddenSection::new(["gh pr merge", "zafx forge merge"]);
        assert!(!section.forbids(&CommandPath::new(["forge", "merge"])));
    }

    #[test]
    fn forbidden_section_leaves_other_paths() {
        let section = ForbiddenSection::new(WAYS);
        assert!(!section.forbids(&CommandPath::new(["forge", "show"])));
        assert!(!section.forbids(&CommandPath::new(["do", "slice-pr"])));
        assert!(!section.forbids(&CommandPath::new(["board", "ready"])));
        // A bare `do` and a bare `forge` are not the forbidden command.
        assert!(!section.forbids(&CommandPath::new(["do"])));
        assert!(!section.forbids(&CommandPath::new(["forge"])));
        assert!(!section.forbids(&CommandPath::default()));
        assert!(!ForbiddenSection::default().forbids(&CommandPath::new(["do", "land"])));
    }

    const SIGN: &str = "Sign in zaf's chair.";
    const BEGIN: &str = "Understanding, objectives and design are the Engineer's interviews: open zaf's chair in a terminal (`zaf`).";
    const NEVER_END: &str =
        "they never end, or are the hook's own; `spawn start --version <v>` starts the scheduler";
    const FORBIDDEN: &str = "Forbidden by the manifest; only `slice-merge` and `release` merge.";
    const RULING: &str = "Rulings are the Engineer's: raise a question.";
    const MACHINE: &str = "It changes the machine; the Engineer runs it.";
    const HUB_LINK: &str = "The control link carries the hub's key, which is the Engineer's: run `zaf hub link` in a terminal of your own.";
    const LANE: &str = "zaf moves tickets; nobody moves themselves.";
    const LAUNCH: &str = "zaf starts every instance through its own actions; nobody starts one.";
    const CLEAN: &str =
        "zaf cleans a finished task's workspace through `slice-merge` and `slice-drop`.";

    fn instance() -> McpCaller {
        McpCaller::Instance(RoleName::from("programmer"))
    }

    fn refuse(what: &str, way_on: &'static str) -> Verdict {
        Verdict::Refuse {
            what: what.to_owned(),
            way_on,
        }
    }

    fn judge(caller: &McpCaller, path: &CommandPath) -> Verdict {
        judge_with(caller, path, BookkeeperState::Off)
    }

    fn judge_with(caller: &McpCaller, path: &CommandPath, bookkeeper: BookkeeperState) -> Verdict {
        Policy::judge(caller, path, &ForbiddenSection::new(WAYS), bookkeeper)
    }

    fn watching(words: &[&str]) -> CommandPath {
        CommandPath {
            watch: true,
            ..CommandPath::new(words.iter().copied())
        }
    }

    fn serving(words: &[&str]) -> CommandPath {
        CommandPath {
            serves: true,
            ..CommandPath::new(words.iter().copied())
        }
    }

    #[test]
    fn board_review_refused_to_roles_but_pretty_and_fast() {
        let path = CommandPath::new(["board", "review"]);
        for role in ["pretty", "fast"] {
            let caller = McpCaller::Instance(RoleName::from(role));
            assert_eq!(judge(&caller, &path), Verdict::Run, "{role}");
        }
        for role in [
            "programmer",
            "challenger",
            "planning",
            "release",
            "bookkeeper",
        ] {
            let caller = McpCaller::Instance(RoleName::from(role));
            assert!(
                matches!(judge(&caller, &path), Verdict::Refuse { .. }),
                "{role}"
            );
        }
    }

    #[test]
    fn release_tool_is_the_engineers_in_the_policy() {
        const WAY_ON: &str = "Releases are the Engineer's: raise a question on the task.";
        for words in [
            &["release"][..],
            &["release", "new"],
            &["release", "label"],
            &["release", "number"],
            &["release", "to-label"],
        ] {
            let path = CommandPath::new(words.iter().copied());
            let what = format!("zaf {}", words.join(" "));
            for role in ["programmer", "planning", "release", "team"] {
                let caller = McpCaller::Instance(RoleName::from(role));
                assert_eq!(
                    judge(&caller, &path),
                    refuse(&what, WAY_ON),
                    "{role}: {what}"
                );
            }
            // The Bookkeeper's and a planning session's own allow-lists refuse it first.
            for caller in [
                McpCaller::Instance(RoleName::from("bookkeeper")),
                McpCaller::Planning(ReleaseVersion::from("0.6.6")),
            ] {
                assert!(
                    matches!(judge(&caller, &path), Verdict::Refuse { .. }),
                    "{what}"
                );
            }
            assert_eq!(judge(&McpCaller::Outside, &path), Verdict::Run, "{what}");
        }
    }

    #[test]
    fn policy_table_every_row_both_callers() {
        // (path, what, way on, refused to Outside too)
        let rows: Vec<(CommandPath, &str, &'static str, bool)> = vec![
            (
                CommandPath::new(["epic", "sign"]),
                "zaf epic sign",
                SIGN,
                true,
            ),
            (CommandPath::new(["begin"]), "zaf begin", BEGIN, true),
            (serving(&["hub"]), "zaf hub --port", NEVER_END, true),
            (
                CommandPath::new(["hub", "report"]),
                "zaf hub report",
                NEVER_END,
                true,
            ),
            (watching(&["spawn"]), "zaf spawn --watch", NEVER_END, true),
            (
                CommandPath::new(["forge", "merge"]),
                "zaf forge merge",
                FORBIDDEN,
                false,
            ),
            (
                CommandPath::new(["do", "land"]),
                "zaf do land",
                FORBIDDEN,
                false,
            ),
            (
                CommandPath::new(["do", "pr-merge"]),
                "zaf do pr-merge",
                FORBIDDEN,
                false,
            ),
            (
                CommandPath::new(["board", "ruling"]),
                "zaf board ruling",
                RULING,
                false,
            ),
            (CommandPath::new(["update"]), "zaf update", MACHINE, false),
            (CommandPath::new(["setup"]), "zaf setup", MACHINE, false),
            (
                CommandPath::new(["login", "save"]),
                "zaf login save",
                "zaf's login is the Engineer's: raise a question on the task.",
                false,
            ),
            (
                CommandPath::new(["profile", "init"]),
                "zaf profile init",
                MACHINE,
                false,
            ),
            (
                CommandPath::new(["hub", "link"]),
                "zaf hub link",
                HUB_LINK,
                true,
            ),
            (
                CommandPath::new(["hub", "service", "install"]),
                "zaf hub service install",
                MACHINE,
                false,
            ),
            (CommandPath::new(["spawn"]), "zaf spawn", LANE, false),
            (
                CommandPath::new(["spawn", "start"]),
                "zaf spawn start",
                LANE,
                false,
            ),
            (
                CommandPath::new(["spawn", "stop"]),
                "zaf spawn stop",
                LANE,
                false,
            ),
            (
                CommandPath::new(["board", "claim"]),
                "zaf board claim",
                LANE,
                false,
            ),
            (
                CommandPath::new(["board", "done"]),
                "zaf board done",
                LANE,
                false,
            ),
            (
                CommandPath::new(["slice", "open"]),
                "zaf slice open",
                LANE,
                false,
            ),
            (CommandPath::new(["clean"]), "zaf clean", CLEAN, false),
            (CommandPath::new(["launch"]), "zaf launch", LAUNCH, false),
        ];
        for (path, what, way_on, outside_too) in rows {
            assert_eq!(judge(&instance(), &path), refuse(what, way_on), "{what}");
            let outside = if outside_too {
                refuse(what, way_on)
            } else {
                Verdict::Run
            };
            assert_eq!(judge(&McpCaller::Outside, &path), outside, "{what}");
        }
    }

    #[test]
    fn policy_forbidden_refused_to_instance_runs_outside() {
        for words in [["forge", "merge"], ["do", "land"]] {
            let path = CommandPath::new(words);
            assert!(matches!(
                judge(&instance(), &path),
                Verdict::Refuse {
                    way_on: FORBIDDEN,
                    ..
                }
            ));
            assert_eq!(judge(&McpCaller::Outside, &path), Verdict::Run);
        }
        // With no `[forbidden]` line, the same command runs for an instance.
        let none = ForbiddenSection::default();
        let path = CommandPath::new(["forge", "merge"]);
        assert_eq!(
            Policy::judge(&instance(), &path, &none, BookkeeperState::Off),
            Verdict::Run
        );
    }

    #[test]
    fn policy_open_paths_run() {
        // `do ship` is on ways' `[forbidden]` list but has no row of its own (Q5), so it is
        // judged against a manifest that does not list it.
        let section = ForbiddenSection::new(["zaf forge merge"]);
        let open = [
            CommandPath::new(["begin", "ready"]),
            CommandPath::new(["spawn", "trace"]),
            CommandPath::new(["do", "release"]),
            CommandPath::new(["do", "ship"]),
            CommandPath::new(["board", "ready"]),
            CommandPath::new(["hub"]),
        ];
        for path in &open {
            for caller in [McpCaller::Outside, instance()] {
                assert_eq!(
                    Policy::judge(&caller, path, &section, BookkeeperState::Off),
                    Verdict::Run
                );
            }
        }
        // `do release` and `do ship` also run under ways' own `[forbidden]` for Outside.
        for action in ["release", "ship"] {
            let path = CommandPath::new(["do", action]);
            assert_eq!(judge(&McpCaller::Outside, &path), Verdict::Run);
        }
        // `spawn` with no flag is the tick: it runs for Outside.
        assert_eq!(
            judge(&McpCaller::Outside, &CommandPath::new(["spawn"])),
            Verdict::Run
        );
    }

    const PLAN_FILE: &str =
        "Only the planning and release instances file a plan; raise a question on the task.";
    const USE_PLAN_FILE: &str = "A plan is filed as a graph: use `plan file`.";

    fn role(name: &str) -> McpCaller {
        McpCaller::Instance(RoleName::from(name))
    }

    #[test]
    fn policy_planning_refused_board_file() {
        let planning = role("planning");
        for words in [["board", "file"], ["epic", "file"]] {
            let path = CommandPath::new(words);
            let what = format!("zaf {} {}", words[0], words[1]);
            assert_eq!(judge(&planning, &path), refuse(&what, USE_PLAN_FILE));
            // Other roles are not refused by this row.
            assert_eq!(judge(&role("release"), &path), Verdict::Run);
            assert_eq!(judge(&instance(), &path), Verdict::Run);
        }
        assert_eq!(
            judge(&planning, &CommandPath::new(["plan", "file"])),
            Verdict::Run
        );
    }

    const CHALLENGER_FILES_NOTHING: &str = "The challenger files nothing: report with `board report`, or raise a question with `board question`.";

    fn challenger_refused(words: [&str; 2]) {
        let what = format!("zaf {} {}", words[0], words[1]);
        assert_eq!(
            judge(&role("challenger"), &CommandPath::new(words)),
            refuse(&what, CHALLENGER_FILES_NOTHING)
        );
    }

    #[test]
    fn policy_challenger_refused_plan_file() {
        challenger_refused(["plan", "file"]);
        // Other roles keep the plan row's own refusal.
        let want = refuse("zaf plan file", PLAN_FILE);
        for name in ["programmer", "team"] {
            assert_eq!(
                judge(&role(name), &CommandPath::new(["plan", "file"])),
                want,
                "{name}"
            );
        }
    }

    #[test]
    fn plan_again_refused_to_every_instance() {
        let path = CommandPath::new(["plan", "again"]);
        let want = refuse(
            "zaf plan again",
            "Planning again is the Engineer's: raise a question on the task.",
        );
        for name in [
            "programmer",
            "team",
            "keeper",
            "planning",
            "challenger",
            "release",
            "designer",
        ] {
            assert_eq!(judge(&role(name), &path), want, "{name}");
        }
        // The Bookkeeper has its own, earlier row.
        assert!(matches!(
            judge(&role("bookkeeper"), &path),
            Verdict::Refuse { .. }
        ));
        // The Engineer's session, a terminal and the chair run it.
        assert_eq!(judge(&McpCaller::Outside, &path), Verdict::Run);
    }

    #[test]
    fn policy_challenger_refused_board_file() {
        challenger_refused(["board", "file"]);
    }

    #[test]
    fn policy_challenger_refused_epic_file() {
        challenger_refused(["epic", "file"]);
    }

    #[test]
    fn policy_challenger_allowed_board_report_and_question() {
        for words in [["board", "report"], ["board", "question"]] {
            assert_eq!(
                judge(&role("challenger"), &CommandPath::new(words)),
                Verdict::Run
            );
        }
    }

    #[test]
    fn policy_release_allowed_plan_file() {
        let path = CommandPath::new(["plan", "file"]);
        assert_eq!(judge(&role("release"), &path), Verdict::Run);
        assert_eq!(judge(&role("planning"), &path), Verdict::Run);
    }

    #[test]
    fn policy_engineer_not_refused_by_roles() {
        for words in [["plan", "file"], ["board", "file"], ["epic", "file"]] {
            assert_eq!(
                judge(&McpCaller::Outside, &CommandPath::new(words)),
                Verdict::Run
            );
        }
    }

    #[test]
    fn policy_test_runs_for_the_programming_roles_only() {
        let path = CommandPath::new(["test"]);
        for name in ["programmer", "implement", "fix", "pretty", "fast"] {
            assert_eq!(judge(&role(name), &path), Verdict::Run, "{name}");
        }
        assert_eq!(judge(&McpCaller::Outside, &path), Verdict::Run);
        let want = refuse(
            "zaf test",
            "Only a programmer runs a named test in its workspace; read the check with `check <task> --status`.",
        );
        for name in [
            "team",
            "release",
            "planning",
            "challenger",
            "keeper",
            "merge",
        ] {
            assert_eq!(judge(&role(name), &path), want, "{name}");
        }
    }

    #[test]
    fn policy_sign_refused_to_every_caller() {
        let path = CommandPath::new(["epic", "sign"]);
        let want = refuse("zaf epic sign", SIGN);
        assert_eq!(judge(&McpCaller::Outside, &path), want);
        assert_eq!(judge(&instance(), &path), want);
        // Other `epic` verbs are not the row.
        assert_eq!(
            judge(&instance(), &CommandPath::new(["epic", "show"])),
            Verdict::Run
        );
    }

    const BOOKKEEPER_WRITES: &str = "The Bookkeeper rules or escalates through `bookkeeper file`.";
    const ONLY_THE_BOOKKEEPER_FILES: &str = "Only the Bookkeeper files an answer set; rule with `board ruling` in your own terminal, or in zaf's chair.";
    const THE_BOOKKEEPER_RULES: &str =
        "The Bookkeeper rules; an escalated question is yours: answer it in zaf's chair.";

    const BOTH_STATES: [BookkeeperState; 2] = [BookkeeperState::Off, BookkeeperState::On];

    #[test]
    fn mcp_bookkeeper_may_only_read_file_and_check() {
        let bookkeeper = role("bookkeeper");
        let runs: &[&[&str]] = &[
            &["board", "ready"],
            &["board", "lint"],
            &["epic", "list"],
            &["epic", "show"],
            &["epic", "wait"],
            &["plan", "check"],
            &["plan", "show"],
            &["plan", "verify"],
            &["spawn", "trace"],
            &["changes"],
            &["status"],
            &["asklog"],
            &["report"],
            &["guard"],
            &["doctor"],
            &["bookkeeper", "escalations"],
            &["bookkeeper", "report"],
            &["bookkeeper", "file"],
            &["bookkeeper", "check"],
        ];
        for state in BOTH_STATES {
            for words in runs {
                let path = CommandPath::new(words.iter().copied());
                assert_eq!(
                    judge_with(&bookkeeper, &path, state),
                    Verdict::Run,
                    "{words:?}"
                );
            }
        }
        let refused: &[&[&str]] = &[
            &["board", "question"],
            &["board", "report"],
            &["board", "ruling"],
            &["board", "claim"],
            &["board", "handoff"],
            &["board", "done"],
            &["board", "file"],
            &["plan", "file"],
            &["epic", "file"],
            &["epic", "sign"],
            &["begin"],
            &["progress", "plan"],
            &["progress", "at"],
            &["ask"],
            &["brief"],
            &["check"],
            &["verify"],
            &["test"],
            &["slice", "open"],
            &["do", "slice-pr"],
            &["do"],
            &["forge", "merge"],
            &["forge", "open"],
            &["spawn"],
            &["hub"],
            &["launch"],
            &["clean"],
            &["setup"],
            &["update"],
            &["bookkeeper"],
            &["bookkeeper", "anything-new"],
            &[],
        ];
        for state in BOTH_STATES {
            for words in refused {
                let path = CommandPath::new(words.iter().copied());
                let what = Policy::what(&path);
                assert_eq!(
                    judge_with(&bookkeeper, &path, state),
                    refuse(&what, BOOKKEEPER_WRITES),
                    "{words:?}"
                );
            }
        }
        // A read with a flag that never ends is refused too, by its own row.
        let watching_trace = watching(&["spawn", "trace"]);
        assert_eq!(
            judge(&bookkeeper, &watching_trace),
            refuse("zaf spawn trace --watch", NEVER_END)
        );
        // The allowlist is the Bookkeeper's alone: another role keeps its own rows.
        assert_eq!(
            judge(&instance(), &CommandPath::new(["board", "question"])),
            Verdict::Run
        );
    }

    #[test]
    fn mcp_bookkeeper_file_refused_to_every_other_caller() {
        let path = CommandPath::new(["bookkeeper", "file"]);
        let want = refuse("zaf bookkeeper file", ONLY_THE_BOOKKEEPER_FILES);
        for state in BOTH_STATES {
            assert_eq!(judge_with(&McpCaller::Outside, &path, state), want);
            for name in [
                "programmer",
                "implement",
                "fix",
                "team",
                "release",
                "planning",
                "challenger",
                "keeper",
                "merge",
            ] {
                assert_eq!(judge_with(&role(name), &path, state), want, "{name}");
            }
            assert_eq!(judge_with(&role("bookkeeper"), &path, state), Verdict::Run);
        }
        // `bookkeeper check` files nothing: the row names `file` alone.
        let check = CommandPath::new(["bookkeeper", "check"]);
        assert_eq!(judge(&McpCaller::Outside, &check), Verdict::Run);
        assert_eq!(judge(&instance(), &check), Verdict::Run);
    }

    #[test]
    fn bookkeeper_resume_refused_to_every_instance() {
        let path = CommandPath::new(["bookkeeper", "resume"]);
        let roles = [
            "programmer",
            "team",
            "planning",
            "challenger",
            "release",
            "pretty",
            "fast",
            "keeper",
            "bookkeeper",
        ];
        for state in BOTH_STATES {
            for name in roles {
                let verdict = judge_with(&role(name), &path, state);
                assert!(matches!(verdict, Verdict::Refuse { .. }), "{name} resumes");
            }
            assert_eq!(judge_with(&McpCaller::Outside, &path, state), Verdict::Run);
        }
    }

    fn planning() -> McpCaller {
        McpCaller::Planning(ReleaseVersion::from("0.6.5"))
    }

    fn refused_to_planning(words: &[&str]) {
        let path = CommandPath::new(words.iter().copied());
        assert_eq!(
            judge(&planning(), &path),
            refuse(&Policy::what(&path), PLANNING_REFUSED),
            "{words:?}"
        );
    }

    #[test]
    fn planning_session_cannot_start_a_build() {
        refused_to_planning(&["spawn", "start"]);
        refused_to_planning(&["spawn"]);
    }

    #[test]
    fn planning_session_cannot_rule_on_a_question() {
        refused_to_planning(&["board", "ruling"]);
        refused_to_planning(&["epic", "sign"]);
    }

    #[test]
    fn planning_session_cannot_release() {
        refused_to_planning(&["do", "release"]);
        refused_to_planning(&["do", "ship"]);
        refused_to_planning(&["forge", "merge"]);
    }

    #[test]
    fn verb_not_on_the_list_is_refused_to_a_planning_session() {
        for words in [
            &["verb", "added", "later"][..],
            &["board", "file"],
            &["plan", "file"],
            &["begin"],
            &["launch"],
        ] {
            refused_to_planning(words);
        }
        for words in [&["status"][..], &["begin", "ready"]] {
            let path = CommandPath::new(words.iter().copied());
            assert_eq!(judge(&planning(), &path), Verdict::Run, "{words:?}");
        }
    }

    /// A project whose release 0.6.5 is labelled "Own", and 0.6.4 "Other".
    fn resolve(name: &str) -> Option<ReleaseVersion> {
        match name {
            "0.6.5" | "Own" => Some(ReleaseVersion::from("0.6.5")),
            "0.6.4" | "Other" => Some(ReleaseVersion::from("0.6.4")),
            _ => None,
        }
    }

    /// The planning session's verdict on `words` naming the release `name`.
    fn judge_naming(words: &[&str], name: &str) -> Verdict {
        let path = CommandPath {
            version: Some(name.to_owned()),
            ..CommandPath::new(words.iter().copied())
        };
        let none = ForbiddenSection::default();
        Policy::judge_named(&planning(), &path, &none, BookkeeperState::Off, &resolve)
    }

    #[test]
    fn planning_policy_resolves_the_name_before_comparing() {
        for words in [["epic", "file"], ["epic", "show"]] {
            for name in ["Own", "0.6.5"] {
                assert_eq!(judge_naming(&words, name), Verdict::Run, "{words:?} {name}");
            }
        }
    }

    #[test]
    fn planning_policy_refuses_another_release_named_by_label() {
        for (words, what) in [
            (["epic", "file"], "zaf epic file"),
            (["epic", "show"], "zaf epic show"),
        ] {
            for name in ["Other", "0.6.4", "No release has this"] {
                assert_eq!(
                    judge_naming(&words, name),
                    refuse(what, PLANNING_OWN_VERSION),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn planning_session_cannot_replace_an_epic_of_another_version() {
        let replace = |version: Option<&str>| CommandPath {
            replaces: true,
            replaced_version: version.map(ReleaseVersion::from),
            ..CommandPath::new(["epic", "file"])
        };
        assert_eq!(judge(&planning(), &replace(Some("0.6.5"))), Verdict::Run);
        for other in [Some("0.6.4"), None] {
            assert_eq!(
                judge(&planning(), &replace(other)),
                refuse("zaf epic file", PLANNING_OWN_VERSION),
                "{other:?}"
            );
        }
        let plain = CommandPath::new(["epic", "file"]);
        assert_eq!(judge(&planning(), &plain), Verdict::Run);
    }

    #[test]
    fn mcp_outside_caller_rules_nothing_while_the_bookkeeper_is_on() {
        let path = CommandPath::new(["board", "ruling"]);
        assert_eq!(
            judge_with(&McpCaller::Outside, &path, BookkeeperState::On),
            refuse("zaf board ruling", THE_BOOKKEEPER_RULES)
        );
        // Off, the Engineer's session rules as before.
        assert_eq!(
            judge_with(&McpCaller::Outside, &path, BookkeeperState::Off),
            Verdict::Run
        );
        // An instance's refusal stands unchanged, on or off.
        for state in BOTH_STATES {
            assert_eq!(
                judge_with(&instance(), &path, state),
                refuse("zaf board ruling", RULING)
            );
        }
        // Being on refuses the outside caller nothing else.
        for words in [["board", "question"], ["epic", "show"], ["board", "file"]] {
            assert_eq!(
                judge_with(
                    &McpCaller::Outside,
                    &CommandPath::new(words),
                    BookkeeperState::On
                ),
                Verdict::Run
            );
        }
    }
}
