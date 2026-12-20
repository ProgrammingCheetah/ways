//! The command line: every verb listed, each in its own module, exiting 64 until it is built.
//!
//! Terse by default, `--json` for the spawner, `--more` for depth. A verb module
//! owns the printing and the exit code; the use case it calls lives in
//! [`crate::app`] and sees only ports.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::app::projects::Projects;
use crate::app::setup::ensure_homes;
use crate::app::test::TestName;
use crate::composition::Composition;
use crate::domain::{CommandPath, DEFAULT_TASK_TYPE, ReleaseVersion, RoleName, TicketId};
use crate::manifest::ProjectFiles;
use crate::ports::PrNumber;

pub mod ask;
pub mod asklog;
pub mod begin;
pub mod board;
pub mod bookkeeper;
pub mod brief;
mod build_release;
pub mod chair;
pub mod changes;
pub mod check;
pub mod clean;
pub mod do_action;
pub mod doctor;
pub mod epic;
pub mod exit;
pub mod forge;
pub mod guard;
pub mod hub;
pub mod json;
pub mod launch;
pub mod login;
pub mod mcp;
pub mod plan;
pub mod profile;
pub mod progress;
pub mod release;
pub mod report;
pub mod scheduler;
pub mod screen;
pub mod seat;
pub mod session;
pub mod session_box;
pub mod setup;
pub mod slice;
pub mod spawn;
pub mod spawn_ci_run;
pub mod spawn_launch;
pub mod spawn_phase;
pub mod spawn_start;
pub mod spawn_stop;
pub mod spawn_trace;
pub mod status;
pub mod steps;
pub mod test;
pub mod update;
mod version_name;
pub mod watch_view;

pub use exit::NOT_IMPLEMENTED;

/// `zaf`: the verb set of the AI framework.
#[derive(Debug, clap::Parser)]
#[command(
    name = "zaf",
    version,
    about = "The verb set of the AI framework: one project-blind binary."
)]
pub struct Cli {
    /// Structured output for the spawner.
    #[arg(long, global = true)]
    pub json: bool,
    /// More depth than the terse default.
    #[arg(long, global = true)]
    pub more: bool,
    /// The verb to run.
    #[command(subcommand)]
    pub verb: Verb,
}

/// Every verb.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum Verb {
    /// Read and write the board.
    Board {
        /// What to do on the board.
        #[command(subcommand)]
        action: BoardAction,
    },
    /// Ask the keeper up to five questions about the design.
    Ask {
        /// The task whose named pages are searched first.
        #[arg(short, long)]
        task: TicketId,
        /// Each question as `<kind>: <question>`.
        #[arg(required = true, num_args = 1..=5)]
        questions: Vec<String>,
    },
    /// Build a task's context pack: ticket, named pages, owned paths, style, help.
    Brief {
        /// The task.
        task: TicketId,
        /// The phase action the pack is for, one of its task type's `[phases]` list; a task with
        /// a pull request then gets its diff, new findings and hand-off. The call is
        /// `zaf brief <task> --phase <action>`, refused with exit 1 for an unlisted action.
        #[arg(long)]
        phase: Option<String>,
    },
    /// Run the configured check steps for a task, a pull request or a milestone.
    Check {
        /// The target.
        target: String,
        /// Read the last results without running.
        #[arg(long)]
        status: bool,
        /// For `tree`: the commit whose tree is asked after.
        commit: Option<String>,
        /// For `tree`: whose pass is asked, `gate` (the default) or `forge`.
        #[arg(long)]
        kind: Option<String>,
        /// For `base`: the version whose integration branch is checked; `ZAF_VERSION` without it.
        #[arg(long)]
        version: Option<String>,
    },
    /// A task's change: stat first, hunks on request.
    Changes {
        /// The task.
        task: TicketId,
        /// Show the hunks of this file.
        #[arg(long)]
        path: Option<String>,
    },
    /// End the processes without a terminal under a merged or dropped task's recorded workspace,
    /// then drop the workspace; a process with a terminal is named and left running.
    Clean {
        /// The task.
        task: TicketId,
    },
    /// Start a role's model in a workspace, with no token in its environment, and wait for it.
    Launch {
        /// The role, whose `[roles.<role>]` gives the model, effort, turns and profile.
        role: RoleName,
        /// The workspace the instance works in.
        #[arg(long)]
        dir: PathBuf,
        /// The prompt it starts on.
        #[arg(long)]
        prompt: String,
    },
    /// Run one named test, the `[gate] tests` line, in the current workspace with the gate's
    /// environment (no token reaches it); exit 0 when it passes, 1 when it fails or is refused.
    Test {
        /// The test's name, as a task's `Tests:` field gives it.
        name: TestName,
    },
    /// Check a task's acceptance lines and declared interfaces.
    Verify {
        /// The task.
        task: TicketId,
    },
    /// Open, publish, merge or drop a task's slice.
    Slice {
        /// What to do with the slice.
        #[command(subcommand)]
        action: SliceAction,
    },
    /// Run the spawner's tick, or start one phase action of a task.
    #[command(args_conflicts_with_subcommands = true)]
    Spawn {
        /// What to start; none runs the tick.
        #[command(subcommand)]
        action: Option<SpawnAction>,
        /// One tick, then exit; while a scheduler runs (`--watch`), ask it for the tick instead.
        #[arg(long)]
        once: bool,
        /// The milestone's version the launched instances build (`ZAF_VERSION`).
        #[arg(long)]
        version: Option<String>,
        /// Plan the tick and print each launch's command line; launch nothing, write nothing.
        #[arg(long)]
        dry_run: bool,
        /// With `--once` and no scheduler running: exit 0 at once, doing nothing, when another
        /// tick holds `spawn.lock`.
        #[arg(long, requires = "once")]
        no_wait: bool,
        /// Run the project's scheduler in the foreground until SIGINT or SIGTERM: one tick at a
        /// time, at once, whenever asked and each `[spawn] tick_minutes`; it holds
        /// `.zaf/scheduler.lock` and starts again as a new zaf binary once one is installed.
        #[arg(long, conflicts_with_all = ["once", "dry_run"])]
        watch: bool,
    },
    /// The ask log: top pages, recurring questions, gaps.
    Asklog,
    /// Board, running instances, slots, guard and open questions, on one screen.
    Status,
    /// The weekly table: tokens per role, findings by source, rounds per task, cycle time; `--epics` one row per epic; `--times` minutes per planned task of the 0.5.x epics against the graph-planned ones.
    Report(report::ReportArgs),
    /// The budget state the spawner reads.
    Guard,
    /// Validate the manifest and verify the required tools.
    Doctor,
    /// Make the project's `.zaf/` and the zaf home, run doctor and print what is left to do;
    /// `--isolated <checkout>` makes zaf's own place from a team's checkout instead.
    Setup {
        /// The team's checkout to make zaf's own place from: a bare store and zaf's clone of it.
        #[arg(long, value_name = "CHECKOUT")]
        isolated: Option<std::path::PathBuf>,
        /// Where zaf's own place goes; default `<zaf home>/isolated/<project>`.
        #[arg(long, value_name = "DIR", requires = "isolated")]
        root: Option<std::path::PathBuf>,
    },
    /// Manage the context profiles.
    Profile {
        /// What to do with the profiles.
        #[command(subcommand)]
        action: ProfileAction,
    },
    /// List the actions, run one, or print the file a name resolves to.
    Do(do_action::DoArgs),
    /// The live view of what is happening; `zaf hub report` is the tool-call hook.
    #[command(args_conflicts_with_subcommands = true)]
    Hub {
        /// What to do; none draws the hub.
        #[command(subcommand)]
        action: Option<HubAction>,
        /// Serve the frame as a web page on every interface at this port, for anyone on the
        /// LAN, and redraw it when a report arrives; 0 takes a free port. Reading needs no login;
        /// a control needs the key the hub makes at start.
        #[arg(long, value_name = "PORT")]
        port: Option<u16>,
        /// Serve the page with every control refused, whatever key comes with it, and the state
        /// telling the page there are no controls.
        #[arg(long, requires = "port")]
        read_only: bool,
    },
    /// A model's phases on a task: declare them, then report each change.
    Progress {
        /// What to do with the phases.
        #[command(subcommand)]
        action: ProgressAction,
    },
    /// Replace this zaf with the newest release; up to date prints nothing.
    Update {
        /// Only say whether a newer release is out (exit 1 when one is); change nothing.
        #[arg(long, conflicts_with = "yes")]
        check: bool,
        /// Run the whole plan with assumed answers, no terminal needed: yes to going on and to the
        /// pack line, each action replaced unless you edited it, and one last line naming what was
        /// replaced and what was kept. Exit 2 when a step failed; inside an instance it changes
        /// nothing.
        #[arg(long)]
        yes: bool,
    },
    /// The open epics and where each stands; the Engineer's signature on one.
    Epic {
        /// What to do with the epics.
        #[command(subcommand)]
        action: EpicAction,
    },
    /// A plan before it is filed, checked against the epic's release vocabulary; an epic's graph
    /// as its tickets read now.
    Plan {
        /// What to do with the plan.
        #[command(subcommand)]
        action: PlanAction,
    },
    /// The Engineer's start of a release: the phase due for a version, or, with none due, its open
    /// epics to sign. Refused inside an instance and where there is no terminal.
    #[command(subcommand_negates_reqs = true, args_conflicts_with_subcommands = true)]
    Begin {
        /// `ready`: what a phase's session runs once it judges its document done.
        #[command(subcommand)]
        action: Option<BeginAction>,
        /// The version to begin.
        #[arg(long, required = true)]
        version: Option<String>,
        /// `--phase <understanding|objectives|design>`: open that phase's shell even when it is
        /// not due, to change a signed document; design is refused while the objectives are not
        /// signed.
        #[arg(long, value_enum)]
        phase: Option<begin::BeginPhase>,
        /// `--deliverable DL<n>`: with `--phase understanding`, reopen the Understanding on that
        /// Deliverable alone; an id the Understanding does not hold is refused.
        #[arg(long, requires = "phase")]
        deliverable: Option<String>,
    },
    /// The Engineer's verbs on a release: New Release, its label, its number, and turning one
    /// numbered before labels into a label. Refused inside an instance.
    Release {
        /// What to do with the release.
        #[command(subcommand)]
        action: ReleaseAction,
    },
    /// The forge `[forge]` names: open and merge pull requests, read their checks and head.
    Forge {
        /// What to do on the forge.
        #[command(subcommand)]
        action: ForgeAction,
    },
    /// The Bookkeeper's answer set: file it (the Bookkeeper's alone) or check it; list the open
    /// escalations, report a version's questions and the Bookkeeper's runs, or resume it after a
    /// failed run.
    Bookkeeper {
        /// What to do: with the answer set on stdin, or a read of the board.
        #[command(subcommand)]
        action: BookkeeperAction,
    },
    /// zaf's own model login: save the token a run is launched with, or say when it ends. The
    /// Engineer's alone.
    Login {
        /// What to do with the login.
        #[command(subcommand)]
        action: LoginAction,
    },
    /// Serve zaf's verbs as MCP tools over stdin and stdout, for a client that starts it.
    ///
    /// Each visible verb is a tool, `mcp__zaf__<verb>`, taking `args`, `stdin`, `json` and
    /// `more`; the result is one text block, `isError` and `_meta["zaf/exit"]`. Verbs run in
    /// `ZAF_ROOT`, else `CLAUDE_PROJECT_DIR`, else this server's own directory.
    ///
    /// The contract, the waits and the working directory are written in the MCP section of
    /// docs/zaf-actions.md (§5.4).
    #[command(hide = true)]
    Mcp,
}

/// `zaf release …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum ReleaseAction {
    /// Make a release labelled New Release and print its key; one not archived is handed back.
    New,
    /// Rename a release that is not out.
    Label {
        /// The release, by any of its names.
        release: String,
        /// Its new label.
        label: String,
    },
    /// Give a release whose epics are all signed its number.
    Number {
        /// The release, by any of its names.
        release: String,
        /// The number, `x.y.z`; the next patch when none is given.
        number: Option<String>,
    },
    /// Turn a release numbered before labels into a label, under a new ID, which is printed.
    ToLabel {
        /// The number it goes by now.
        number: String,
        /// The label it takes.
        label: String,
        /// When it was made, an RFC 3339 time (`2026-11-17T00:00:00Z`).
        #[arg(long, value_name = "TIME", value_parser = humantime::parse_rfc3339)]
        made: std::time::SystemTime,
    },
}

/// `zaf login …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum LoginAction {
    /// Save the token of `claude setup-token`, typed at this terminal: it takes no argument and
    /// reads no pipe. Refused inside Claude Code and with no terminal on stdin.
    Save,
    /// Say when the saved token was saved and when it ends, about a year later; never the token.
    Status,
}

/// `zaf bookkeeper …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum BookkeeperAction {
    /// File the answer set on stdin: each escalation, then each ruling with the Bookkeeper's mark,
    /// or nothing and one line per refusal. Refused to every caller but the Bookkeeper.
    File,
    /// Run `file`'s checks on the answer set on stdin and file nothing, against the caller's own
    /// run, or the named one.
    Check {
        /// The Bookkeeper run to check against, as `bookkeeper instance <n> on #<epic>`.
        #[arg(long, value_name = "INSTANCE")]
        run: Option<String>,
    },
    /// Print each open escalated question with what the Engineer needs to answer it, worked out
    /// from the board on each call: the question, the ticket it holds, why it was escalated, the
    /// recommended answer, the questions that rest on it and how to answer. Open to every caller.
    Escalations,
    /// Resume the Bookkeeper after a failed run: record the time, so a run that ended before it
    /// no longer counts as failed. The Engineer's alone: refused to every instance.
    Resume,
    /// Report the version's questions, each in one section (ruled by the Bookkeeper, escalated,
    /// ruled by the Engineer without escalation, still open) with a count line, and each Bookkeeper
    /// run against its batch: worked out from the board and the run folders on each call. Open to
    /// every caller.
    Report {
        /// The version whose questions are reported.
        #[arg(long)]
        version: String,
    },
}

/// `zaf forge …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum ForgeAction {
    /// Open a pull request for a branch into a base and print its number alone, or with `--link`
    /// its number and then its link; one already open for the branch is handed back instead, and
    /// nothing is opened. The arguments are `<head> [<base>] <title> <body>`: with no base the
    /// pull request goes into the forge's default branch. With `--task` the title and body are
    /// rendered through `[forge] pr_title` and `pr_body`; with none they go as given.
    Open {
        /// Print the pull request's link on line 2, after its number.
        #[arg(long)]
        link: bool,
        /// The task the pull request is for, `7` or `#7`: its title and body are then rendered
        /// through `[forge] pr_title` and `pr_body`, the epic read from the board and the version
        /// from `ZAF_VERSION`.
        #[arg(long, value_name = "TASK")]
        task: Option<TicketId>,
        /// `<head> [<base>] <title> <body>`: the branch the pull request carries, the branch it
        /// merges into (the forge's default branch when left out), its title and its body, which
        /// may be empty.
        #[arg(
            required = true,
            num_args = 3..=4,
            allow_hyphen_values = true,
            value_name = "ARG"
        )]
        args: Vec<String>,
    },
    /// Merge a pull request with a merge commit, or squashed; one already merged is quiet. A
    /// merge the forge cannot make yet exits 1 saying `not mergeable yet`.
    Merge {
        /// The pull request, `7` or `#7`.
        pr: PrNumber,
        /// Squash its commits into one.
        #[arg(long)]
        squash: bool,
        /// Merge only while the pull request's head is this commit.
        #[arg(long, value_name = "SHA")]
        match_head_commit: Option<String>,
    },
    /// The checks on a pull request's head, one line each: bucket, name and link, tab-separated.
    Checks {
        /// The pull request, `7` or `#7`.
        pr: PrNumber,
    },
    /// The commit a pull request's head is at; nothing when the forge reports none.
    Head {
        /// The pull request, `7` or `#7`.
        pr: PrNumber,
    },
    /// The forge's default branch, its name alone on one line.
    DefaultBranch,
    /// What a person reads of a failed check's log: the job's failed lines, or the check's link
    /// on a forge with no log API; nothing when the link names no job.
    Log {
        /// The check's name, as `checks` prints it.
        #[arg(allow_hyphen_values = true)]
        name: String,
        /// The check's link, as `checks` prints it.
        link: String,
    },
}

/// `zaf begin …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum BeginAction {
    /// Mark the phase's document done: write the file `ZAF_READY` names, so the chair that opened
    /// the session ends it and asks for the signature. Exit 1 when `ZAF_READY` is unset.
    Ready,
    /// Run the phase session a hand-off record names, on this terminal: the chair's window. It
    /// signs nothing; refused inside an instance and where there is no terminal.
    Window {
        /// The hand-off record the chair wrote.
        record: std::path::PathBuf,
    },
}

/// `zaf epic …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum EpicAction {
    /// List the open epics, each with its stage and its tasks done.
    List,
    /// Show one open epic and its tasks, closed ones too, each with its state and group; with
    /// `--more`, the epic's body under them.
    Show {
        /// The epic.
        epic: TicketId,
    },
    /// Sign an epic as its body reads now; an edit voids it. Signs only from a terminal of the
    /// Engineer's own, outside Claude Code (refused with `Sign in zaf's chair.` otherwise), and
    /// refused inside an instance; the chair signs too.
    Sign {
        /// The epic.
        epic: TicketId,
    },
    /// File an epic of a version, its body on stdin under a `Release: <version>` line, and print
    /// its id; an open epic of the version with that title is handed back instead.
    File {
        /// The version the epic builds toward.
        #[arg(long)]
        version: String,
        /// The epic's title.
        #[arg(long, allow_hyphen_values = true)]
        title: String,
        /// Give this unsigned open epic the new text instead of filing one; a signed or closed
        /// epic is refused (exit 1).
        #[arg(long, value_name = "EPIC")]
        replace: Option<TicketId>,
    },
    /// Run the behaviours check and the `Done when:` check on a signed epic and print only their
    /// failures, one line each, and nothing on a pass; with `--json`, the failures as a list. Exit
    /// 1 for any failure, an epic with no `Done when:` line or an epic not signed.
    Check {
        /// The epic.
        epic: TicketId,
    },
    /// Wait until the epic needs the Engineer (a question on it or its tasks waits), a problem
    /// shows or the epic is done, then print `epic show` and the open questions; with nothing by
    /// `--minutes`, print `nothing yet` and exit 0.
    Wait {
        /// The epic.
        epic: TicketId,
        /// How long to wait, in minutes.
        #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u32).range(1..))]
        minutes: u32,
    },
}

/// `zaf plan …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum PlanAction {
    /// Read the plan on stdin as a plan of the epic and print its refusals, one line each with
    /// its kind, exit 1; or its measures before and after the optimiser, exit 0. It writes
    /// nothing to the board or the repository.
    Check {
        /// The epic the plan is of: its release gives the vocabulary.
        epic: TicketId,
    },
    /// File the plan on stdin as the plan of the epic: check it as `check` does, post the plan
    /// record, file each ticket once in natural id order, close each `Drop:` ticket as not
    /// planned, post the filing mark, and print one summary line. A refused plan posts nothing
    /// and exits 1, as does a run while the epic's last record has no mark.
    File {
        /// The epic the plan is of: its release gives the vocabulary.
        epic: TicketId,
    },
    /// Print an epic's graph as its tickets read now: its layers with their node ids, the chain,
    /// the width of each layer, the work, and the critical path's nodes in order with its length.
    /// Exit 1, with one line, for an epic with no planned tickets. It writes nothing. With
    /// `--before` it prints the graph as its plan records wrote it; an epic filed before 0.6.0
    /// has one view, headed "planned before 0.6.0", with or without it.
    Show {
        /// The epic whose graph is shown.
        epic: TicketId,
        /// Print the graph as planned, from the epic's plan records.
        #[arg(long)]
        before: bool,
    },
    /// Hold an epic's graph to O3's structural checks: print nothing and exit 0 when it breaks
    /// none, otherwise one line for each failure and exit 1. It writes nothing. An epic filed
    /// before 0.6.0 exits 1 with one line, "planned before 0.6.0: plan verify checks graph
    /// epics".
    Verify {
        /// The epic whose graph is verified: its release gives the vocabulary.
        epic: TicketId,
    },
    /// Post `<!-- zaf:plan-again -->` and the note on the epic, which asks for planning once
    /// more; the scheduler's tick acts on it, this verb only writes it. Refused to every
    /// instance; the Engineer's session, a terminal and the chair run it.
    ///
    /// A ruling of yours asks for no re-plan by itself; only a Bookkeeper's ruling with a
    /// `Re-plan scope:` line does. The note ends the re-plan brief.
    Again {
        /// The epic to plan again.
        epic: TicketId,
        /// Why, in a few words (optional).
        note: Option<String>,
    },
}

/// `zaf progress …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum ProgressAction {
    /// Declare the phases this model goes through, in order: `plan [<task>] <phase>…`. A first
    /// word that is a ticket number is the task; with none, the ticket `ZAF_INSTANCE` names.
    Plan {
        /// The task (optional), then the phases, one word each.
        #[arg(required = true, num_args = 1..)]
        words: Vec<String>,
        /// The role the phases are for; the role `ZAF_INSTANCE` names when not given.
        #[arg(long)]
        role: Option<String>,
    },
    /// Report that this model is now in one of its declared phases: `at [<task>] <phase>`. One
    /// word is the phase, two are the task and the phase.
    At {
        /// The task (optional), then the phase, as declared.
        #[arg(required = true, num_args = 1..=2)]
        words: Vec<String>,
        /// The role the phase is for; the role `ZAF_INSTANCE` names when not given.
        #[arg(long)]
        role: Option<String>,
    },
}

/// `zaf spawn …`, beside the flags of the tick.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum SpawnAction {
    /// Start a task's current phase action as a process of its own and return at once.
    Phase {
        /// The task.
        task: TicketId,
        /// The phase action: the task's current one.
        action: String,
    },
    /// Start the project's scheduler detached and print its pid and log; a scheduler that already
    /// holds the lock is handed back (its pid) and nothing is started.
    Start {
        /// The milestone's version the scheduler's instances build (`ZAF_VERSION`).
        #[arg(long)]
        version: String,
    },
    /// End the instance running a task, with every process of its group, and release the task's
    /// claim, so a later tick can start it again. With no task, stop the whole build: mark it
    /// stopped, end every live phase run and the scheduler, and release their claims.
    Stop {
        /// The task; none stops the whole build.
        task: Option<TicketId>,
    },
    /// Print where the tickets moved, tick by tick and oldest first, from the trace each real tick
    /// leaves in `.zaf/ticks.jsonl`; `--more` adds what each tick did. It only reads.
    Trace {
        /// Only this ticket's moves.
        ticket: Option<TicketId>,
        /// Only the ticks from this time on: an RFC 3339 time (`2026-11-12T17:00:00Z`), or a span
        /// back from now such as `2h` or `3d`.
        #[arg(long, value_parser = since_arg)]
        since: Option<std::time::SystemTime>,
    },
    /// The launcher `phase` starts: runs the action of a phase run folder and waits on it.
    #[command(hide = true)]
    PhaseRun {
        /// The phase run folder.
        run_folder: PathBuf,
    },
    /// The supervisor of a planning or challenger launch the tick started: runs the launch of a
    /// run folder through `zaf launch`, then records how it ended.
    #[command(hide = true)]
    LaunchRun {
        /// The launch's run folder, `.zaf/runs/<instance slug>`.
        run_folder: PathBuf,
    },
    /// A local CI run the tick starts: runs `[gate] full` on a run folder's commit in its CI
    /// checkout and writes the commit's check record.
    #[command(hide = true)]
    CiRun {
        /// The CI run folder.
        run_folder: PathBuf,
    },
}

/// A `--since` of `zaf spawn trace`, read now ([`crate::app::schedule::trace::listing::since`]).
fn since_arg(text: &str) -> Result<std::time::SystemTime, String> {
    crate::app::schedule::trace::listing::since(text, std::time::SystemTime::now())
}

/// `zaf hub …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum HubAction {
    /// Leave a report of the tool call on stdin: the profiles' `PostToolUse` hook. Prints
    /// nothing and exits 0 whatever it is given.
    Report,
    /// Print the link that carries the running hub's key, from a terminal outside any instance:
    /// exit 1 inside an instance, or when no hub runs.
    Link,
    /// Run the hub as a systemd user service: it starts with the session on a fixed port and
    /// restarts when it stops.
    Service {
        /// What to do with the service.
        #[command(subcommand)]
        action: ServiceAction,
    },
}

/// `zaf hub service …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum ServiceAction {
    /// Write the unit, enable it and start it; a unit already there is replaced. Linux only.
    Install {
        /// The port the hub serves; 7777 when none is given.
        #[arg(long, value_name = "PORT")]
        port: Option<u16>,
    },
    /// Stop the service, disable it and delete the unit; none installed is no failure.
    Remove,
}

/// `zaf board …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum BoardAction {
    /// List the ready tasks.
    Ready,
    /// Claim a task under a lease.
    Claim {
        /// The task.
        task: TicketId,
    },
    /// Write the instance's status comment on a task.
    Report {
        /// The task.
        task: TicketId,
        /// The report.
        body: String,
    },
    // The verb as typed: zaf board handoff <task> "<text>"
    /// Leave the hand-off comment on a task's recorded pull request; a second call replaces it.
    Handoff {
        /// The task.
        task: TicketId,
        /// The hand-off.
        text: String,
    },
    /// Post the review read from standard input on a task, marked `<!-- zaf:review <phase> -->`:
    /// findings `- [<principle>] <file>:<line>: <what> — fixed|asked #<q>`, or `No finding.`;
    /// a text that is not one is refused and nothing is posted.
    Review {
        /// The task.
        task: TicketId,
        /// `pretty` (each finding names a principle of `[pretty] page`) or `fast` (tagged `fast`).
        #[arg(long)]
        phase: crate::domain::pretty::ReviewPhase,
    },
    /// Raise a question for the Engineer on an issue.
    Question {
        /// The issue that waits.
        on: TicketId,
        /// The question.
        text: String,
        /// A one-way decision.
        #[arg(long)]
        door: bool,
    },
    // The verb as typed: zaf board ruling <question> '<answer>' [--as-written]
    /// Record the Engineer's ruling on a question; an empty answer, or one with a gap a shell left, is refused.
    ///
    /// A gap is two or more spaces in a row inside a line: what a shell leaves where it ate
    /// text in backticks or after `$` inside double quotes. Such an answer exits 1 and nothing
    /// is written: quote the answer in single quotes, or pass --as-written.
    Ruling {
        /// The question.
        question: TicketId,
        /// The ruling; in single quotes, so the shell leaves it as typed.
        text: String,
        /// Send the ruling exactly as it is, gaps included; an empty one is still refused.
        #[arg(long)]
        as_written: bool,
    },
    /// Mark a task done once its work has landed: in land, or when its recorded pull request has merged.
    Done {
        /// The task.
        task: TicketId,
    },
    /// File a task under an epic, its body in the task template; a title the epic already has is not filed twice.
    File {
        /// The epic.
        epic: TicketId,
        /// The task's title.
        title: String,
        /// The task's body.
        #[arg(
            long,
            conflicts_with = "body_file",
            required_unless_present = "body_file"
        )]
        body: Option<String>,
        /// A file holding the task's body; `-` reads standard input.
        #[arg(long)]
        body_file: Option<PathBuf>,
        /// The task's group (its `group:<name>` label on GitHub).
        #[arg(long)]
        group: Option<String>,
        /// The task's issue type, by the forge's name; the repository must define it.
        #[arg(long = "type", value_name = "NAME", default_value = DEFAULT_TASK_TYPE)]
        kind: String,
        /// Open it blocked, not ready: its `Blockers` are not done yet.
        #[arg(long)]
        blocked: bool,
    },
    /// Close a task as not planned and post the reason; refused to every instance.
    Drop {
        /// The task.
        task: TicketId,
        /// Why it is dropped; posted on the task.
        reason: String,
    },
    /// Name every field of a task's body that does not follow the template.
    Lint {
        /// The task.
        issue: TicketId,
    },
}

/// `zaf slice …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum SliceAction {
    /// Open the task's slice and workspace.
    Open {
        /// The task.
        task: TicketId,
    },
    /// Publish the slice and open or update its pull request.
    Pr {
        /// The task.
        task: TicketId,
    },
    /// Merge the slice's pull request when the merge conditions hold.
    Merge {
        /// The task.
        task: TicketId,
    },
    /// Drop the slice and its workspace.
    Drop {
        /// The task.
        task: TicketId,
        /// The release the slice's branches build toward, in place of `ZAF_VERSION`.
        #[arg(long, value_parser = slice::release_version)]
        version: Option<ReleaseVersion>,
    },
}

/// `zaf profile …`.
#[derive(Debug, clap::Subcommand, strum::IntoStaticStr)]
#[strum(serialize_all = "kebab-case")]
pub enum ProfileAction {
    /// Generate the profiles from the manifest.
    Init,
}

impl Verb {
    /// The verb as typed, with its action for verbs that take one (`board claim`).
    pub fn path(&self) -> String {
        let verb: &'static str = self.into();
        if let Self::Hub {
            action: Some(HubAction::Service { action }),
            ..
        } = self
        {
            let action: &'static str = action.into();
            return format!("{verb} service {action}");
        }
        let action: Option<&'static str> = match self {
            Self::Board { action } => Some(action.into()),
            Self::Slice { action } => Some(action.into()),
            Self::Profile { action } => Some(action.into()),
            Self::Hub { action, .. } => action.as_ref().map(Into::into),
            Self::Spawn { action, .. } => action.as_ref().map(Into::into),
            Self::Progress { action } => Some(action.into()),
            Self::Epic { action } => Some(action.into()),
            Self::Plan { action } => Some(action.into()),
            Self::Forge { action } => Some(action.into()),
            Self::Bookkeeper { action } => Some(action.into()),
            Self::Login { action } => Some(action.into()),
            Self::Release { action } => Some(action.into()),
            Self::Begin { action, .. } => action.as_ref().map(Into::into),
            _ => None,
        };
        action.map_or_else(|| verb.to_owned(), |action| format!("{verb} {action}"))
    }

    /// The parsed command as policy reads it: the words of [`Self::path`], then the action's
    /// name for `do`, with the two flags that matter (`spawn --watch`, `hub --port`).
    pub fn command_path(&self) -> CommandPath {
        let mut words: Vec<String> = self.path().split(' ').map(str::to_owned).collect();
        if let Self::Do(args) = self
            && let Some(name) = args.words.first()
        {
            words.push(name.to_string_lossy().into_owned());
        }
        let mut path = CommandPath::new(words);
        path.watch = matches!(self, Self::Spawn { watch: true, .. });
        path.serves = matches!(self, Self::Hub { port: Some(_), .. });
        match self {
            Self::Epic {
                action: EpicAction::Show { epic },
            } => path.epic = Some(*epic),
            Self::Epic {
                action: EpicAction::File { version, .. },
            } => path.version = Some(version.clone()),
            _ => {}
        }
        path
    }
}

/// Parses the arguments and runs the verb; returns the process exit code.
pub fn run<I, T>(args: I) -> u8
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    // Bare `zaf` is caught before clap, so a verb stays required everywhere else (D1).
    if args.len() == 1
        && !cfg!(test)
        && let Some(code) = run_bare()
    {
        return code;
    }
    <Cli as clap::Parser>::try_parse_from(args.clone()).map_or_else(
        |error| {
            // Printing help or an error is best effort: a closed stream changes nothing.
            let _ = error.print();
            u8::try_from(error.exit_code()).unwrap_or(2)
        },
        |cli| {
            // In a planning session's shell the tools answer from outside (0.6.5 D39): the
            // line goes to the process that opened the session and nothing runs here. `zaf mcp`
            // forwards by itself.
            if !matches!(cli.verb, Verb::Mcp)
                && let Some(client) = session::from_environment()
            {
                return session::forward(&client, &args);
            }
            // What a session's tools parse a call's line with, for the openers that serve them.
            crate::app::mcp::install_checker(std::sync::Arc::new(mcp::Catalog::new(
                <Cli as clap::CommandFactory>::command(),
            )));
            // The unit tests call `run` in-process from the crate's own folder: they must
            // never make the real zaf home or this repository's `.zaf/`.
            // The hook runs after every tool call and prints nothing: it makes nothing either.
            let hook = matches!(
                cli.verb,
                Verb::Hub {
                    action: Some(HubAction::Report),
                    ..
                }
            );
            // Updating the binary touches no project and makes no home.
            // The MCP server makes nothing either: the verbs it runs make their own.
            let homeless = matches!(
                cli.verb,
                Verb::Setup { .. } | Verb::Update { .. } | Verb::Mcp
            );
            if !cfg!(test) && !hook && !homeless {
                first_run();
            }
            dispatch(&cli)
        },
    )
}

/// Bare `zaf` on a terminal (D1): the chair, on this project's tab or on the machine's projects,
/// or three lines where there is no project at all. None with no terminal, or inside an instance,
/// so clap prints the usage on stderr and exits 2, as before.
fn run_bare() -> Option<u8> {
    use std::io::IsTerminal;
    let terminal = std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && std::env::var_os(board::INSTANCE_VAR).is_none();
    if !terminal {
        return None;
    }
    let here = std::env::current_dir().ok()?;
    let home = crate::composition::zaf_home();
    let project = project_root(&here, home.as_deref());
    match chair::bare(terminal, project) {
        chair::Bare::Usage => None,
        chair::Bare::Open(project) => {
            first_run();
            Some(chair::open(&project, home.as_deref()))
        }
        chair::Bare::Nowhere => {
            print!("{}", chair::nowhere(&screen::Screen::detect()));
            Some(exit::OK)
        }
    }
}

/// Makes a missing project `.zaf/` and zaf home before the verb runs, one line on stderr when
/// it made anything and nothing on stdout. Outside a project only the zaf home is made. A
/// failure is reported and the verb still runs: it will say what it needs itself.
pub fn first_run() {
    let Ok(here) = std::env::current_dir() else {
        return;
    };
    first_run_at(&here, crate::composition::zaf_home().as_deref());
}

/// [`first_run`] from `here` with the zaf `home` given instead of read from the environment.
pub fn first_run_at(here: &Path, home: Option<&Path>) {
    let root = project_root(here, home);
    match ensure_homes(root.as_deref(), home) {
        Ok(homes) => {
            if let Some(notice) = homes.notice() {
                eprintln!("{notice}");
            }
        }
        Err(error) => crate::eprintln_zaf!("zaf: cannot make the zaf homes: {error}"),
    }
    join_the_list(root.as_deref(), home);
}

/// Puts the project at `root` on the zaf home's list of projects: the first verb to run from
/// its root does it, and a project already on the list is left as it is. Outside a project, or
/// with no zaf home, there is nothing to add. A failure is reported and the verb still runs.
pub fn join_the_list(root: Option<&Path>, home: Option<&Path>) {
    if let (Some(root), Some(home)) = (root, home)
        && let Err(error) = Projects::add(home, root)
    {
        crate::eprintln_zaf!("zaf: cannot add the project to the list in the zaf home: {error}");
    }
}

/// The project root for `here`: the one discovery finds, else, when a manifest is broken, the
/// nearest directory up the tree that holds any manifest file; `None` outside a project.
pub fn project_root(here: &Path, home: Option<&Path>) -> Option<PathBuf> {
    if let Ok(composition) = Composition::discover_with_home(here, home) {
        return Some(composition.root().to_owned());
    }
    here.ancestors()
        .find(|dir| !ProjectFiles::find(dir, home).is_empty())
        .map(Path::to_owned)
}

/// Runs a parsed command line: each verb goes to its module; an unbuilt one says so and exits 64.
/// A verb that changed something then leaves its report for the hub. The unit tests run verbs
/// in-process from the crate's own folder and must not write this repository's reports.
pub fn dispatch(cli: &Cli) -> u8 {
    let code = run_verb(cli);
    if !cfg!(test) {
        hub::leave_report(&cli.verb, code);
    }
    code
}

fn run_verb(cli: &Cli) -> u8 {
    match &cli.verb {
        Verb::Board { action } => board::run(cli, action),
        Verb::Ask { task, questions } => ask::run(cli, *task, questions),
        Verb::Brief { task, phase } => brief::run(cli, *task, phase.as_deref()),
        Verb::Check {
            target,
            status,
            commit,
            kind,
            version,
        } => match target.as_str() {
            "base" if !*status && commit.is_none() && kind.is_none() => {
                check::base(cli, version.as_deref())
            }
            "base" => {
                crate::eprintln_zaf!("zaf check: `base` takes only --version");
                exit::REFUSED
            }
            _ if version.is_some() => {
                crate::eprintln_zaf!("zaf check: --version goes with `base`: `check base`");
                exit::REFUSED
            }
            _ => check::run(cli, target, *status, commit.as_deref(), kind.as_deref()),
        },
        Verb::Changes { task, path } => changes::run(cli, *task, path.as_deref()),
        Verb::Clean { task } => clean::run(cli, *task),
        Verb::Launch { role, dir, prompt } => launch::run(cli, role, dir, prompt),
        Verb::Test { name } => test::run(cli, name),
        Verb::Verify { task } => check::verify(cli, *task),
        Verb::Slice { action } => slice::run(cli, action),
        Verb::Asklog => asklog::run(cli),
        Verb::Doctor => doctor::run(cli),
        Verb::Setup {
            isolated: Some(checkout),
            root,
        } => setup::run_isolated(checkout, root.as_deref()),
        Verb::Setup { .. } => setup::run(cli),
        Verb::Status => status::run(cli),
        Verb::Report(args) => report::run(cli, args),
        Verb::Guard => guard::run(cli),
        Verb::Spawn {
            action: Some(SpawnAction::Phase { task, action }),
            ..
        } => spawn_phase::run(cli, *task, action),
        Verb::Spawn {
            action: Some(SpawnAction::Start { version }),
            ..
        } => spawn_start::run(cli, version),
        Verb::Spawn {
            action: Some(SpawnAction::Stop { task: Some(task) }),
            ..
        } => spawn_stop::run(cli, *task),
        Verb::Spawn {
            action: Some(SpawnAction::Stop { task: None }),
            ..
        } => spawn_stop::run_build(cli),
        Verb::Spawn {
            action: Some(SpawnAction::Trace { ticket, since }),
            ..
        } => spawn_trace::run(cli, *ticket, *since),
        Verb::Spawn {
            action: Some(SpawnAction::PhaseRun { run_folder }),
            ..
        } => spawn_phase::launcher(cli, run_folder),
        Verb::Spawn {
            action: Some(SpawnAction::LaunchRun { run_folder }),
            ..
        } => spawn_launch::run(cli, run_folder),
        Verb::Spawn {
            action: Some(SpawnAction::CiRun { run_folder }),
            ..
        } => spawn_ci_run::ci_run(cli, run_folder),
        Verb::Spawn {
            action: None,
            once,
            version,
            dry_run,
            no_wait,
            watch,
        } => {
            if *watch {
                spawn::watch(cli, version.as_deref())
            } else {
                spawn::run(cli, *once, version.as_deref(), *dry_run, *no_wait)
            }
        }
        Verb::Profile { action } => profile::run(cli, action),
        Verb::Do(args) => do_action::run(cli, args),
        Verb::Hub {
            action,
            port,
            read_only,
        } => hub::run(cli, action.as_ref(), *port, *read_only),
        Verb::Progress { action } => progress::run(cli, action),
        Verb::Update { check, yes } => update::run(cli, *check, *yes),
        Verb::Epic { action } => epic::run(cli, action),
        Verb::Plan { action } => plan::run(cli, action),
        Verb::Begin {
            action: Some(BeginAction::Ready),
            ..
        } => begin::ready(cli),
        Verb::Begin {
            action: Some(BeginAction::Window { record }),
            ..
        } => begin::window(cli, record),
        Verb::Begin {
            action: None,
            version,
            phase,
            deliverable,
        } => begin::run(
            cli,
            version.as_deref().unwrap_or_default(),
            *phase,
            deliverable.as_deref(),
        ),
        Verb::Forge { action } => forge::run(cli, action),
        Verb::Bookkeeper { action } => bookkeeper::run(cli, action),
        Verb::Login { action } => login::run(cli, action),
        Verb::Release { action } => release::run(cli, action),
        Verb::Mcp => mcp::run(cli),
    }
}

#[cfg(test)]
mod tests;
