//! `zaf board ready|claim|report|handoff|question|ruling|done|file|drop|lint`.
//!
//! The verbs that act as an instance (`claim`, `report`) read who it is from
//! [`INSTANCE_VAR`], which the spawner sets, in the form the board prints it:
//! `<role> instance <number> on #<epic>`.
//!
//! A `ruling` is checked as typed before the board is asked anything
//! ([`check_typed_ruling`]): an empty one, one holding a zaf machine line, or one with a gap a
//! shell left, exits `1` and writes nothing; `--as-written` sends a gap as it is. The hub's
//! answer ([`rule_in`]) is not checked for gaps. A `ruling` on an escalated question is then
//! refused inside Claude Code or with no terminal on stdin ([`Seat`]), as any ruling is there
//! while the manifest turns the Bookkeeper on; each exits `1` and names the chair or a terminal
//! of the Engineer's own as the way on (D17).
//!
//! A `question` asked inside a phase run (`ZAF_RUN`, which the launcher sets) of the task it is
//! raised on is also recorded in that run folder's `questions`; one that cannot be recorded exits
//! `2`, the question open, so asking again records it.

use std::path::Path;

use serde_json::json;

use super::exit::{BACKEND, OK, REFUSED, code_for, fail_composition};
use super::screen::Screen;
use super::seat::Seat;
use super::slice::print;
use super::{BoardAction, Cli};
use crate::app::board::{
    self, BoardError, ClaimCommand, DoneOutcome, FileOutcome, ReportCommand, RulingCommand,
    RulingSeat,
};
use crate::app::hub::controls::{self, Failure};
use crate::app::schedule::record;
use crate::composition::Composition;
use crate::domain::screen::{Line, Meaning, clean};
use crate::domain::{
    Instance, InstanceNumber, NewTask, RoleName, TaskProblem, Ticket, TicketId, TicketState,
    check_typed_ruling,
};
use crate::ports::{ClaimOutcome, NewQuestion, RUN_VAR};

/// The environment variable naming the instance a verb acts as.
pub const INSTANCE_VAR: &str = "ZAF_INSTANCE";

/// How many claims a role without a batch size holds at once.
const UNBATCHED: u32 = 1;

/// Records `question`, just raised on `on`, in the phase run this process runs inside (`ZAF_RUN`),
/// when that run is one of `on` that has not ended ([`record::record_question`]). Outside a run, or
/// in a run of another task or of no task, nothing is written.
fn record_in_run(on: TicketId, question: TicketId) -> Result<(), String> {
    let Some(run_dir) = std::env::var_os(RUN_VAR).filter(|dir| !dir.is_empty()) else {
        return Ok(());
    };
    record::record_question(Path::new(&run_dir), on, question).map(|_| ())
}

/// Runs a board action.
pub fn run(cli: &Cli, action: &BoardAction) -> u8 {
    let path = cli.verb.path();
    if matches!(action, BoardAction::Drop { .. })
        && let Some(code) = refuse_instance(&path, std::env::var(INSTANCE_VAR).ok().as_deref())
    {
        return code;
    }
    if matches!(action, BoardAction::File { .. })
        && let Some(code) = super::exit::refuse_challenger_filing(&path)
    {
        return code;
    }
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return fail_composition(&path, &error),
    };
    let board = match composition.board() {
        Ok(board) => board,
        Err(error) => return fail_composition(&path, &error),
    };
    let board = board.as_ref();
    let done = match action {
        BoardAction::Ready => board::ready(board).map(|tickets| {
            let json: Vec<_> = tickets.iter().map(Ticket::summary).collect();
            let lines: Vec<String> = tickets
                .iter()
                .map(|ticket| format!("{} {}", ticket.id, ticket.title))
                .collect();
            let terse = if lines.is_empty() {
                "no ready tasks".to_owned()
            } else {
                lines.join("\n")
            };
            print(cli, &json!(json), terse)
        }),
        BoardAction::Claim { task } => {
            let instance = match instance(&path) {
                Ok(instance) => instance,
                Err(code) => return code,
            };
            let batch = composition
                .manifest()
                .roles
                .get(&instance.role)
                .and_then(|role| role.batch)
                .unwrap_or(UNBATCHED);
            let command = ClaimCommand {
                task: *task,
                instance,
                batch,
            };
            board::claim(board, &command).map(|outcome| {
                let (word, terse) = match outcome {
                    ClaimOutcome::Claimed => ("claimed", "claimed"),
                    ClaimOutcome::AlreadyHeld => ("already_held", "already held"),
                };
                let json = json!({ "task": task.get(), "outcome": word });
                print(cli, &json, format!("{task} {terse}"))
            })
        }
        BoardAction::Report { task, body } => {
            let instance = match instance(&path) {
                Ok(instance) => instance,
                Err(code) => return code,
            };
            let command = ReportCommand {
                task: *task,
                instance,
                body: body.clone(),
            };
            board::report_checked(board, &composition.state_dir(), &command).map(|outcome| {
                let json = json!({ "task": task.get(), "heartbeat": outcome.heartbeat });
                let lease = if outcome.heartbeat {
                    "; lease touched"
                } else {
                    ""
                };
                print(cli, &json, format!("{task} reported{lease}"))
            })
        }
        BoardAction::Handoff { task, text } => {
            let forge = match composition.forge() {
                Ok(forge) => forge,
                Err(error) => return fail_composition(&path, &error),
            };
            let records = composition.slice_records();
            board::handoff(forge.as_ref(), &records, *task, text).map(|pr| {
                let json = json!({ "task": task.get(), "pr": pr.get() });
                print(cli, &json, format!("{task} handed off on {pr}"))
            })
        }
        BoardAction::Review { task, phase } => {
            let text = match std::io::read_to_string(std::io::stdin()) {
                Ok(text) => text,
                Err(error) => {
                    crate::eprintln_zaf!("zaf {path}: reading standard input: {error}");
                    return BACKEND;
                }
            };
            let design = match composition.design() {
                Ok(design) => design,
                Err(error) => return fail_composition(&path, &error),
            };
            let page = &composition.manifest().pretty.page;
            board::review(board, design.as_deref(), page, *task, *phase, &text).map(|review| {
                let json = json!({
                    "task": task.get(),
                    "phase": phase.as_str(),
                    "findings": review.findings.len(),
                });
                print(
                    cli,
                    &json,
                    format!(
                        "{task} {} review posted: {} findings",
                        phase.as_str(),
                        review.findings.len()
                    ),
                )
            })
        }
        BoardAction::Question { on, text, door } => {
            let acting = std::env::var(INSTANCE_VAR)
                .ok()
                .and_then(|text| parse_instance(&text));
            let command = board::marked_for(
                acting.as_ref().map(|instance| &instance.role),
                NewQuestion {
                    on: *on,
                    text: text.clone(),
                    door: *door,
                },
            );
            board::question(board, &command).map(|number| {
                // A question asked inside a phase run is part of that run's record.
                if let Err(reason) = record_in_run(*on, number) {
                    crate::eprintln_zaf!(
                        "zaf {path}: question {number} is open on {on}, but its run did not record it: {reason}"
                    );
                    return BACKEND;
                }
                let json = json!({ "question": number.get(), "on": on.get(), "door": door });
                let kind = if *door { "door question" } else { "question" };
                print(cli, &json, format!("{kind} {number} on {on}"))
            })
        }
        BoardAction::Done { task } => {
            let forge = match composition.forge() {
                Ok(forge) => forge,
                Err(error) => return fail_composition(&path, &error),
            };
            let vcs = match composition.vcs() {
                Ok(vcs) => vcs,
                Err(error) => return fail_composition(&path, &error),
            };
            let records = composition.slice_records();
            board::done(board, forge.as_ref(), vcs.as_ref(), &records, *task).map(|outcome| {
                let (word, terse) = match outcome {
                    DoneOutcome::Marked => ("marked", "done"),
                    DoneOutcome::AlreadyDone => ("already_done", "already done"),
                };
                let json = json!({ "task": task.get(), "outcome": word });
                print(cli, &json, format!("{task} {terse}"))
            })
        }
        BoardAction::File {
            epic,
            title,
            body,
            body_file,
            group,
            kind,
            blocked,
        } => {
            let body = match read_body(&path, body.as_deref(), body_file.as_deref()) {
                Ok(body) => body,
                Err(code) => return code,
            };
            let task = NewTask {
                epic: *epic,
                title: title.as_str().into(),
                body: body.into(),
                state: if *blocked {
                    TicketState::Blocked
                } else {
                    TicketState::Ready
                },
                group: group.as_deref().map(Into::into),
                kind: kind.as_str().into(),
            };
            board::file(board, &task).map(|outcome| {
                let (word, terse) = match outcome {
                    FileOutcome::Filed(_) => ("filed", "filed"),
                    FileOutcome::AlreadyFiled(_) => ("already_filed", "already filed"),
                };
                let number = outcome.task();
                let json = json!({ "task": number.get(), "epic": epic.get(), "outcome": word });
                print(cli, &json, format!("{number} {terse} under {epic}"))
            })
        }
        BoardAction::Drop { task, reason } => board::drop_task(board, *task, reason).map(|()| {
            let json = json!({ "task": task.get(), "outcome": "dropped" });
            print(cli, &json, format!("{task} dropped"))
        }),
        // One line per problem: `<field>: <value as written> (accepts: <forms>)` for a bad
        // value, `<field>: missing` for a missing one, `line <n>: unknown field <label>` for an
        // unknown one. `--json` prints `{"issue": <n>, "problems": [{"field", "value", "accepts"}]}`.
        BoardAction::Lint { issue } => {
            let design = match composition.design() {
                Ok(design) => design,
                Err(error) => return fail_composition(&path, &error),
            };
            board::lint(board, design.as_deref(), *issue)
        }
        .map(|problems| {
            let json = json!({
                "issue": issue.get(),
                "problems": problems
                    .iter()
                    .map(|problem| json!({
                        "field": problem.name(),
                        "value": problem.value(),
                        "accepts": problem.accepts(),
                    }))
                    .collect::<Vec<_>>(),
            });
            // A body that parses prints nothing unless the JSON asks for its empty list.
            if cli.json {
                print(cli, &json, "");
            } else if !problems.is_empty() {
                print!("{}", Screen::detect().draw(&lint_lines(&problems)));
            }
            if problems.is_empty() { OK } else { REFUSED }
        }),
        BoardAction::Ruling {
            question,
            text,
            as_written,
        } => {
            // Only a ruling typed at a shell can have been eaten by one: the hub's answer is
            // checked for a zaf machine line alone, at its own edge.
            if let Err(refusal) = check_typed_ruling(text, *as_written) {
                crate::eprintln_zaf!("zaf {path}: {refusal}");
                if let Some(way_on) = refusal.way_on() {
                    crate::eprintln_zaf!("zaf {path}: {way_on}");
                }
                return REFUSED;
            }
            let command = RulingCommand {
                question: *question,
                ruling: text.clone(),
            };
            let seat = RulingSeat {
                refuses_the_engineers_word: Seat::here().refuses_the_engineers_word(),
                bookkeeper_on: composition.bookkeeper_on(),
            };
            board::ruling_at(board, &command, seat).map(|returned| {
                let json = json!({
                    "question": question.get(),
                    "ready": returned.map(TicketId::get),
                });
                let terse = match returned {
                    Some(task) => format!("{question} ruled; {task} ready"),
                    None => format!("{question} ruled"),
                };
                print(cli, &json, terse)
            })
        }
    };
    done.unwrap_or_else(|error| {
        crate::eprintln_zaf!("zaf {path}: {error}");
        exit_code(&error)
    })
}

/// The refusal of `board drop` for any caller with `ZAF_INSTANCE` set, whatever it holds: one
/// line naming the refusal and the way on, and `REFUSED`. `None` for a hand run. Called before
/// the board is composed, so nothing reaches it.
fn refuse_instance(path: &str, instance: Option<&str>) -> Option<u8> {
    instance.filter(|value| !value.is_empty()).map(|_| {
        crate::eprintln_zaf!(
            "zaf {path}: refused: dropping a task is the Engineer's; raise a question with `board question`"
        );
        REFUSED
    })
}

/// The body `board file` was given: the `--body` text, or the `--body-file` contents (`-` is
/// standard input). A file that does not read exits 2.
fn read_body(path: &str, body: Option<&str>, file: Option<&std::path::Path>) -> Result<String, u8> {
    if let Some(body) = body {
        return Ok(body.to_owned());
    }
    let Some(file) = file else {
        crate::eprintln_zaf!("zaf {path}: give --body or --body-file");
        return Err(BACKEND);
    };
    let read = if file.as_os_str() == "-" {
        std::io::read_to_string(std::io::stdin())
    } else {
        std::fs::read_to_string(file)
    };
    read.map_err(|error| {
        crate::eprintln_zaf!("zaf {path}: reading {}: {error}", file.display());
        BACKEND
    })
}

/// What `POST /api/answer` runs: the ruling of `zaf board ruling`, from the project at `root`
/// ([`controls::rule`]). A project whose manifest or board cannot be composed is a failure of a
/// backend, as for the verb.
pub fn rule_in(
    root: &Path,
    home: Option<&Path>,
    question: TicketId,
    ruling: &str,
) -> Result<Option<TicketId>, Failure> {
    let composition = Composition::discover_with_home(root, home)
        .map_err(|error| Failure::Failed(error.to_string()))?;
    let board = composition
        .board()
        .map_err(|error| Failure::Failed(error.to_string()))?;
    controls::rule(board.as_ref(), question, ruling)
}

/// One line for each problem: the field's name as a noun, the rest as a failure. The rest quotes
/// the issue body, so it goes through [`clean`]: no control character of the board's reaches the
/// terminal inside painted output. Drawn plain, the lines are the problems' own text.
fn lint_lines(problems: &[TaskProblem]) -> Vec<Line> {
    problems
        .iter()
        .map(|problem| {
            let text = clean(&problem.to_string());
            let name = clean(&problem.name());
            match text.strip_prefix(&name) {
                Some(rest) => vec![
                    (Meaning::Noun, name.as_str().into()),
                    (Meaning::Failed, rest.into()),
                ],
                None => vec![(Meaning::Failed, text.as_str().into())],
            }
        })
        .collect()
}

/// The exit code a board error comes to.
pub(super) fn exit_code(error: &BoardError) -> u8 {
    match error {
        BoardError::BatchFull { .. }
        | BoardError::NotInLand { .. }
        | BoardError::NoPullRequest(_)
        | BoardError::NotATask(_)
        | BoardError::NotAnOpeningState(_)
        | BoardError::PlannedAsGraph
        | BoardError::GraphChanged { .. }
        | BoardError::NoSuchType { .. }
        | BoardError::EscalatedElsewhere(_)
        | BoardError::BadReview(_)
        | BoardError::NoPrinciples { .. }
        | BoardError::BookkeeperOn => REFUSED,
        // A read that failed is no answer about the task: exit 2, never a refusal.
        BoardError::Unreadable(_) | BoardError::Record(_) | BoardError::LaunchUnreadable(_) => {
            BACKEND
        }
        BoardError::Port(error) => code_for(error),
    }
}

/// The instance this process acts as, from [`INSTANCE_VAR`]; a missing or unreadable one exits 2.
fn instance(path: &str) -> Result<Instance, u8> {
    let text = std::env::var(INSTANCE_VAR).unwrap_or_default();
    parse_instance(&text).ok_or_else(|| {
        crate::eprintln_zaf!(
            "zaf {path}: set {INSTANCE_VAR} to `<role> instance <number> on #<epic>`, got `{text}`"
        );
        BACKEND
    })
}

/// Reads an instance in the form it displays as: `team instance 3 on #12`.
fn parse_instance(text: &str) -> Option<Instance> {
    let (role, rest) = text.trim().split_once(" instance ")?;
    let (number, epic) = rest.split_once(" on ")?;
    if role.is_empty() || role.contains(char::is_whitespace) {
        return None;
    }
    let instance = Instance {
        role: RoleName::from(role),
        epic: epic.parse::<TicketId>().ok()?,
        number: InstanceNumber::from(number.parse::<u32>().ok()?),
    };
    Some(instance)
}

#[cfg(test)]
mod tests;
