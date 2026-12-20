//! `zaf forge open|merge|checks|head|default-branch|log`: the forge's writes and the reads the
//! standard actions wait on, for whichever forge `[forge]` names.
//!
//! `zaf forge open [--link] -- <head> <base> <title> <body>` prints the pull request's number alone, as 0.5.1 did, so every older `pr-open` keeps
//! working; with `--link` it prints the number on line 1 and the link on line 2, and `--json`
//! carries both. It says on stderr when one was already open for the head; with no base it opens
//! into the forge's default branch. With `--task <n>` the title and body are rendered through
//! `[forge] pr_title` and `pr_body` (0.6.1 D17); with none they go as given. `merge` prints nothing, merged now or before. `checks` prints one line per check,
//! `<bucket>\t<name>\t<link>`, the bucket one of `pass`, `fail`, `pending`, `skipping` or
//! `cancel` and the link empty when the forge gives none. `head` prints the head commit, or
//! nothing when the forge reports none. `default-branch` prints the forge's default branch name
//! alone on one line, or with `--json` an object with one field, `default_branch`; a forge that
//! is unreachable or refuses is exit 2. `log` prints what a person reads of a failed check's log,
//! or nothing when its link names no job. A refusal exits 1, a backend failure 2; a merge the
//! forge cannot make yet says `not mergeable yet`, so an action can wait and try again.

use serde_json::json;

use super::exit::{self, OK, REFUSED};
use super::json::{or_say, print_json};
use super::screen::Screen;
use super::{Cli, ForgeAction};
use crate::app::forge::pr_templates::{self, PrFields};
use crate::app::forge::{self, ForgeError};
use crate::app::release::build_name;
use crate::app::releases::release_key;
use crate::composition::Composition;
use crate::domain::TicketId;
use crate::ports::{
    BranchName, CheckLink, CheckName, MergeOutcome, MergeStrategy, NewPullRequest, Opened, PrBody,
    PrTitle,
};

/// Runs the verb.
pub fn run(cli: &Cli, action: &ForgeAction) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let forge = match composition.forge() {
        Ok(forge) => forge,
        Err(error) => return exit::fail_composition(&path, &error),
    };
    let forge = forge.as_ref();
    let done: Result<(), ForgeError> = match action {
        ForgeAction::Open {
            link: with_link,
            task,
            args,
        } => {
            let (head, base, title, body) = match args.as_slice() {
                [head, title, body] => (head, None, title, body),
                [head, base, title, body] => (head, Some(base), title, body),
                _ => unreachable!("clap takes three or four arguments"),
            };
            let (title, body) = match pr_text(&path, &composition, *task, title, body) {
                Ok(text) => text,
                Err(code) => return code,
            };
            let head_name = BranchName::from(head.as_str());
            let title = PrTitle::from(title.as_str());
            let body = PrBody::from(body.as_str());
            let opened = match base {
                Some(base) => forge::open(
                    forge,
                    &NewPullRequest {
                        head: head_name,
                        base: BranchName::from(base.as_str()),
                        title,
                        body,
                    },
                ),
                None => forge::open_on_default(forge, head_name, title, body),
            };
            opened.map(|opened| {
                let pr = opened.number();
                let link = opened.link();
                if let Opened::AlreadyOpen(_) = opened {
                    eprintln!("pull request {pr} is already open for {head}");
                }
                if cli.json {
                    let new = matches!(opened, Opened::New(_));
                    or_say(print_json(
                        &json!({ "pr": pr.get(), "opened": new, "link": link.as_str() }),
                    ));
                } else if *with_link {
                    println!("{}\n{link}", pr.get());
                } else {
                    println!("{}", pr.get());
                }
            })
        }
        ForgeAction::Merge {
            pr,
            squash,
            match_head_commit,
        } => {
            let strategy = if *squash {
                MergeStrategy::Squash
            } else {
                MergeStrategy::Merge
            };
            forge::merge(forge, *pr, strategy, match_head_commit.as_deref()).map(|outcome| {
                if cli.json {
                    let now = outcome == MergeOutcome::Merged;
                    or_say(print_json(&json!({ "pr": pr.get(), "merged_now": now })));
                }
            })
        }
        ForgeAction::Checks { pr } => forge::checks(forge, *pr)
            .map(|runs| {
                if cli.json {
                    let rows: Vec<_> = runs
                        .iter()
                        .map(|run| {
                            json!({
                                "bucket": run.bucket.to_string(),
                                "name": run.name.as_str(),
                                "link": run.link.as_ref().map(CheckLink::as_str),
                            })
                        })
                        .collect();
                    or_say(print_json(&json!(rows)));
                } else {
                    let lines: Vec<_> = runs.iter().map(forge::check_line).collect();
                    print!("{}", Screen::detect().draw(&lines));
                }
            })
            .map_err(ForgeError::from),
        ForgeAction::Head { pr } => forge::head(forge, *pr)
            .map(|head| {
                if cli.json {
                    or_say(print_json(&json!({ "pr": pr.get(), "head": head })));
                } else if let Some(head) = head {
                    println!("{head}");
                }
            })
            .map_err(ForgeError::from),
        ForgeAction::DefaultBranch => forge::default_branch(forge)
            .map(|branch| {
                if cli.json {
                    or_say(print_json(&json!({ "default_branch": branch.as_str() })));
                } else {
                    println!("{branch}");
                }
            })
            .map_err(ForgeError::from),
        ForgeAction::Log { name, link } => forge::log(
            forge,
            &CheckName::from(name.as_str()),
            &CheckLink::from(link.as_str()),
        )
        .map(|text| {
            if cli.json {
                or_say(print_json(&json!({ "log": text })));
            } else if let Some(text) = text {
                print!("{text}");
            }
        })
        .map_err(ForgeError::from),
    };
    match done {
        Ok(()) => OK,
        Err(ForgeError::Port(error)) => exit::fail(&path, &error),
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            REFUSED
        }
    }
}

/// What `{version}` is for the release `named` names, the text of `ZAF_VERSION` (0.6.6 D8, D31):
/// its number, as the build's names take it (D25); empty with no name or no number yet.
fn pr_version(composition: &Composition, named: &str) -> String {
    let named = named.trim();
    if named.is_empty() {
        return String::new();
    }
    let key = release_key(composition, named);
    build_name(composition.root(), composition.manifest(), key.as_str()).unwrap_or_default()
}

/// The pull request's title and body as `zaf forge open` sends them: with a task, rendered
/// through `[forge] pr_title` and `pr_body` (0.6.1 D17), the epic read from the board by the task
/// and the version from the release `ZAF_VERSION` names; with none, as given (ruling #1645). A board that cannot be
/// read is exit 2 and a task under no epic is refused, each already reported.
fn pr_text(
    path: &str,
    composition: &Composition,
    task: Option<TicketId>,
    title: &str,
    body: &str,
) -> Result<(String, String), u8> {
    let manifest = composition.manifest();
    let (Some(task), Some(forge)) = (task, manifest.forge.as_ref()) else {
        return Ok((title.to_owned(), body.to_owned()));
    };
    let board = composition
        .board()
        .map_err(|error| exit::fail_composition(path, &error))?;
    let ticket = board.task(task).map_err(|error| exit::fail(path, &error))?;
    let Some(epic) = ticket.epic else {
        crate::eprintln_zaf!(
            "zaf {path}: task {task} is under no epic, so its pull request's text cannot be \
             rendered; open it with no --task to send the text as given"
        );
        return Err(REFUSED);
    };
    let fields = PrFields {
        title: title.to_owned(),
        body: body.to_owned(),
        task,
        epic,
        version: pr_version(
            composition,
            &std::env::var("ZAF_VERSION").unwrap_or_default(),
        ),
    };
    Ok(pr_templates::render_pr(
        forge,
        manifest.isolated.is_some(),
        &fields,
    ))
}

#[cfg(test)]
mod tests;
