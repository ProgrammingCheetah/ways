//! `zaf brief`: one context pack per task, so a programmer starts from a file instead of a look-around.
//!
//! The pack holds, in order: the ticket body, the questions raised on the task
//! with their rulings (`## Rulings`, newest last, so a settled question is not asked again),
//! the release's papers, signed or not (`## Release papers`),
//! each design page the ticket names
//! in full, for a planned ticket `## Areas` (each area it writes with its vocabulary note, D19),
//! `nodes chain <path>` for each owned path (or, when the cli passes no
//! chain, a note and the plain list of owned paths), the project's style file,
//! the actions the reader may read (`## Actions`: name, tier and description, left out when
//! there are none) and the interface help page. Each place gets one map, and a node that two
//! maps share is printed once, under the first place that reaches it.
//! A planned ticket's owned paths are the `existing` paths of the names it needs, provides or
//! implements ([`existing_paths`], D19), never a path from its prose; an older ticket's are its
//! `Owned paths` field.
//! A resumed phase's pack ([`brief_for_phase`] with a [`PhaseView`]) gains, after the rulings,
//! `## Diff` (the recorded pull request's change against its base), `## Findings` (the review
//! comments made at its current head and its failed checks) and `## Hand-off` (the comment the
//! exiting model left); a task with no recorded pull request gets today's pack. An `on-fail`
//! phase's pack ([`brief_for_run`]) also gains, straight after the ticket, `## Why this run`
//! ([`WhyThisRun`]): the phase that failed and how, and every ruling since the last model run.
//! It is written to `.zaf/briefs/<instance slug>/brief-<task>.md`, the slug being
//! [`Instance::slug_of`] of the instance's name: the briefs folder holds no key, so the
//! container mounts it read-only, while `runs/` (launch keys) is never mounted.

use std::collections::BTreeSet;
use std::fmt::{self, Write as _};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::actions::{Caller, ListedAction, ResolveError, list_actions};
use super::launch::Paper;
use super::plan::tickets::page_entries;
use crate::domain::plan::{Area, Name, PlannedTicket, Vocabulary};
use crate::domain::{Instance, PageId, TaskBody, Ticket, TicketId};
use crate::manifest::{VcsKind, project_dir};
use crate::ports::{Board, Design, NewQuestion, Page, PortError};

mod fast;
mod leg;
mod phase;
mod pretty;
mod why;

pub use fast::FAST_BRIEF;
pub use leg::LEG_BRIEF;
pub use phase::PhaseView;
pub use pretty::{PRETTY_BRIEF, PrettyView};

/// The brief of a model phase that has one of its own, added after the rulings (0.6.3 D62, D64).
#[derive(Clone, Copy)]
pub enum PhaseBrief<'a> {
    /// `pretty`: `## Pretty`, `## Diff` (the slice's change, written to a file beside the pack)
    /// and `## Division page`.
    Pretty(&'a PrettyView<'a>),
    /// `fast`: `## Fast`.
    Fast,
    /// `write`, a leg's phase: `## Leg` (D46).
    Leg,
}
pub use why::{CheckLogFile, Conflict, FailedRun, Ruling, WHY_HEADING, WhyThisRun, why_this_run};

/// The interface help page every brief ends with.
pub const INTERFACE_PAGE: &str = include_str!("../../../assets/interface.md");

/// The runs folder under the state folder, shared with the gate's logs.
pub const RUNS_DIR: &str = "runs";

/// The briefs folder under the state folder: packs and role briefs, which hold no key, so the
/// container mounts it read-only (0.6.3 D72).
pub const BRIEFS_DIR: &str = "briefs";

/// What the runs folder's `.gitignore` holds: everything in it is local.
const IGNORE_ALL: &str = "*\n";

/// Characters per token, for the estimate printed beside the pack.
const CHARS_PER_TOKEN: usize = 4;

/// The note written in place of the node chains when `nodes` is not on PATH.
pub const NODES_ABSENT_NOTE: &str = "No `nodes` binary on PATH; the node chains are skipped.";

/// The note written in place of the node chains when the project root has no node tree.
///
/// The cli passes no chain in that case, so a missing `nodes` binary reads the same.
pub const NO_NODE_TREE_NOTE: &str =
    "No node tree at the project root; the node chains are skipped.";

/// The note written under a place whose map holds only nodes an earlier map printed.
pub const ALL_PRINTED_NOTE: &str = "Every node of this place's map is printed above.";

/// Runs `nodes chain <path>` and returns its output, or why it failed.
pub type NodesChain<'a> = &'a dyn Fn(&str) -> Result<String, String>;

/// Where the actions the pack lists are read, and who reads them.
#[derive(Debug, Clone, Copy)]
pub struct ActionsView<'a> {
    /// The project root, whose `.zaf/actions/` is the project tier.
    pub project_root: &'a Path,
    /// The machine's zaf home, whose `actions/` is the machine tier; `None` when the machine has
    /// none, and then only the project's actions are listed.
    pub home: Option<&'a Path>,
    /// Who reads the pack: an action their mode hides from them is not listed.
    pub caller: &'a Caller,
    /// The project's `[vcs]` kind: on a git project each name is listed as its git version.
    pub vcs: Option<VcsKind>,
}

/// What the pack is built for.
#[derive(Debug, Clone, Copy)]
pub struct BriefQuery<'a> {
    /// The task.
    pub task: TicketId,
    /// The instance the pack is for; one path segment, its folder under `runs`.
    pub instance: &'a str,
    /// The project's state folder, `.zaf`.
    pub state_dir: &'a Path,
    /// The project's style file, when it declares one.
    pub style: Option<&'a Path>,
    /// The release's vocabulary, whose notes the `## Areas` section of a planned ticket gives
    /// (D19); `None` when the release's design cannot be read, and each area is listed bare.
    pub vocabulary: Option<&'a Vocabulary>,
    /// The release's papers as [`stage_papers`](super::launch::stage_papers) returned them, listed
    /// in `## Release papers`; empty with no release, and the section is left out.
    pub papers: &'a [Paper],
}

/// What the use case reads through.
#[derive(Clone, Copy)]
pub struct BriefPorts<'a> {
    /// The board holding the ticket.
    pub board: &'a dyn Board,
    /// The design source; `None` when the project has none.
    pub design: Option<&'a dyn Design>,
    /// The `nodes` chain; `None` when the project has no node tree or `nodes` is not on PATH.
    pub nodes: Option<NodesChain<'a>>,
}

/// The written pack.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Brief {
    /// Where it was written.
    pub path: PathBuf,
    /// Its length in characters.
    pub chars: usize,
    /// The token estimate: characters over four.
    pub tokens: usize,
    /// The design page ids the ticket names that no page holds, each written in the pack as
    /// `unknown design page: <id>`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unknown_pages: Vec<String>,
}

/// Why no pack was written.
#[derive(Debug, thiserror::Error)]
pub enum BriefError {
    /// The board could not give the ticket.
    #[error("board: {0}")]
    Board(PortError),
    /// The design source failed while reading a named page.
    #[error("design: {0}")]
    Design(PortError),
    /// The forge failed while reading the pull request's findings or hand-off.
    #[error("forge: {0}")]
    Forge(PortError),
    /// The VCS failed while reading the pull request's diff.
    #[error("vcs: {0}")]
    Vcs(PortError),
    /// The instance is not a single path segment.
    #[error("`{0}` is not an instance name: one path segment, no `/`")]
    Instance(String),
    /// The pack could not be written.
    #[error("cannot write {path}: {source}")]
    Write {
        /// The file or folder.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
    },
}

/// Why a pack with actions was not written.
#[derive(Debug, thiserror::Error)]
pub enum BriefActionsError {
    /// An actions folder or a file in it could not be read.
    #[error("actions: {0}")]
    Actions(ResolveError),
    /// The pack itself could not be built.
    #[error(transparent)]
    Brief(#[from] BriefError),
}

/// Builds the task's pack with no `## Actions` section, writes it and returns where, with its size.
pub fn brief(query: &BriefQuery<'_>, ports: &BriefPorts<'_>) -> Result<Brief, BriefError> {
    build(query, ports, &[], None, None, None)
}

/// Builds the task's pack, writes it and returns where, with its size.
///
/// The pack gains an `## Actions` section listing each project and machine action the view's
/// caller may read, unless there is none: then it is the pack [`brief`] writes.
pub fn brief_with_actions(
    query: &BriefQuery<'_>,
    ports: &BriefPorts<'_>,
    view: ActionsView<'_>,
) -> Result<Brief, BriefActionsError> {
    brief_for_phase(query, ports, view, None)
}

/// [`brief_with_actions`] for a resumed phase.
///
/// With a [`PhaseView`] (the task has a recorded pull request) the pack gains `## Diff`,
/// `## Findings` (those at the pull request's current head) and `## Hand-off`; with `None` it is
/// today's pack, byte for byte.
pub fn brief_for_phase(
    query: &BriefQuery<'_>,
    ports: &BriefPorts<'_>,
    view: ActionsView<'_>,
    phase: Option<&PhaseView<'_>>,
) -> Result<Brief, BriefActionsError> {
    brief_for_run(query, ports, view, phase, None, None)
}

/// [`brief_for_phase`] for an `on-fail` run: `why`, the rendered `## Why this run`
/// ([`WhyThisRun::render`]), stands straight after the ticket. With `None` it is
/// [`brief_for_phase`]'s pack, byte for byte. With a [`PhaseBrief`] the pack gains that phase's
/// own sections after the rulings: for `pretty`, `## Pretty`, `## Diff` (the slice's change,
/// written to a file beside the pack) and `## Division page`; for `fast`, `## Fast`; for `write`,
/// `## Leg`.
pub fn brief_for_run(
    query: &BriefQuery<'_>,
    ports: &BriefPorts<'_>,
    view: ActionsView<'_>,
    phase: Option<&PhaseView<'_>>,
    why: Option<&str>,
    own: Option<PhaseBrief<'_>>,
) -> Result<Brief, BriefActionsError> {
    // No machine home: the machine tier is pointed at the project's own folder, whose
    // `actions/` is the project tier. Every name then resolves to the project, so none is listed
    // from the machine.
    let project_folder = project_dir(view.project_root);
    let home = view.home.unwrap_or(&project_folder);
    let actions = list_actions(view.vcs, Some(view.project_root), home, view.caller)
        .map_err(BriefActionsError::Actions)?;
    Ok(build(query, ports, &actions, phase, why, own)?)
}

fn build(
    query: &BriefQuery<'_>,
    ports: &BriefPorts<'_>,
    actions: &[ListedAction],
    phase: Option<&PhaseView<'_>>,
    why: Option<&str>,
    own: Option<PhaseBrief<'_>>,
) -> Result<Brief, BriefError> {
    if !is_path_segment(query.instance) {
        return Err(BriefError::Instance(query.instance.to_owned()));
    }
    let ticket = ports.board.task(query.task).map_err(BriefError::Board)?;
    let template = ticket.task_body().ok();
    let pages = match (&template, ports.design) {
        (Some(body), Some(design)) => {
            named_pages(design, &body.design_pages().join("\n")).map_err(BriefError::Design)?
        }
        _ => Vec::new(),
    };
    let unknown = match (&template, ports.design) {
        (Some(body), Some(design)) => {
            unknown_pages(design, &body.design_pages()).map_err(BriefError::Design)?
        }
        _ => Vec::new(),
    };
    let questions = ports
        .board
        .questions_on(query.task)
        .map_err(BriefError::Board)?;
    // Read before anything is written, so a forge that fails leaves no half pack.
    let resumed = phase.map(phase::sections).transpose()?;
    ensure_briefs_dir(query.state_dir)
        .map_err(|source| write_error(&query.state_dir.join(BRIEFS_DIR), source))?;
    let dir = brief_dir(query.state_dir, query.instance);
    fs::create_dir_all(&dir).map_err(|source| write_error(&dir, source))?;
    let own_text = match own {
        None => None,
        Some(PhaseBrief::Pretty(view)) => {
            Some(pretty::sections(view, ports.design, &dir, query.task)?)
        }
        Some(PhaseBrief::Fast) => Some(fast::section()),
        Some(PhaseBrief::Leg) => Some(leg::section()),
    };
    let parts = Parts {
        ticket: &ticket,
        questions: &questions,
        template: template.as_ref(),
        pages: &pages,
        actions,
        resumed: resumed.as_deref(),
        why,
        unknown: &unknown,
        own: own_text.as_deref(),
    };
    let text = render(query, ports, &parts).expect("writing to a String cannot fail");

    let path = dir.join(format!("brief-{}.md", query.task.get()));
    fs::write(&path, &text).map_err(|source| write_error(&path, source))?;
    let chars = text.chars().count();
    Ok(Brief {
        path,
        chars,
        tokens: chars.div_ceil(CHARS_PER_TOKEN),
        unknown_pages: unknown,
    })
}

/// The pages a ticket's `Design pages` field names that the design source holds, in the order named.
///
/// The field is prose: every token that reads as a page id is tried, and a
/// token the source does not hold is prose, not an error.
pub(crate) fn named_pages(design: &dyn Design, field: &str) -> Result<Vec<Page>, PortError> {
    let mut seen: Vec<PageId> = Vec::new();
    let mut pages = Vec::new();
    for token in tokens(field) {
        let Ok(id) = token.parse::<PageId>() else {
            continue;
        };
        if seen.contains(&id) {
            continue;
        }
        seen.push(id.clone());
        match design.page(&id) {
            Ok(page) => pages.push(page),
            Err(PortError::NotFound(_)) => {}
            Err(other) => return Err(other),
        }
    }
    Ok(pages)
}

/// The paths an `Owned paths` field names, with trailing globs dropped, in the order named.
pub(crate) fn owned_paths(field: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for token in tokens(field).filter(|token| token.contains('/')) {
        let mut path = token;
        while let Some(stripped) = path
            .strip_suffix("/**")
            .or_else(|| path.strip_suffix("/*"))
            .or_else(|| path.strip_suffix('/'))
        {
            path = stripped;
        }
        if !path.is_empty() && !paths.iter().any(|known| known == path) {
            paths.push(path.to_owned());
        }
    }
    paths
}

/// The code paths of a planned ticket (D19): the `existing` path of each name its behaviours
/// need, provide or implement, read through the vocabulary (`vocabulary.notes`), in name order.
///
/// No path is read from the ticket's prose. A name with no `existing` path, or no vocabulary at
/// all, gives none.
pub(crate) fn existing_paths(
    planned: &PlannedTicket,
    vocabulary: Option<&Vocabulary>,
) -> Vec<String> {
    let Some(vocabulary) = vocabulary else {
        return Vec::new();
    };
    let names: BTreeSet<&Name> = planned
        .sections
        .iter()
        .flat_map(|section| {
            section
                .needs
                .iter()
                .chain(&section.provides)
                .chain(&section.implements)
        })
        .collect();
    let mut paths: Vec<String> = Vec::new();
    for name in names {
        let Some(path) = vocabulary.existing_path(name.as_str()) else {
            continue;
        };
        let path = path.to_string_lossy().into_owned();
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// Creates `<state>/runs` with its ignore-everything `.gitignore`, as the gate does.
pub(crate) fn ensure_runs_dir(state_dir: &Path) -> io::Result<PathBuf> {
    let runs = state_dir.join(RUNS_DIR);
    fs::create_dir_all(&runs)?;
    let ignore = runs.join(".gitignore");
    if !ignore.exists() {
        fs::write(&ignore, IGNORE_ALL)?;
    }
    Ok(runs)
}

/// The folder of `instance`'s packs, `<state>/briefs/<slug>`, which also holds the release papers
/// its brief staged (`papers/`): the briefs folder is mounted read-only in a build's container,
/// and `runs/` never is (0.6.3 D72, D19).
pub fn brief_dir(state_dir: &Path, instance: &str) -> PathBuf {
    state_dir.join(BRIEFS_DIR).join(Instance::slug_of(instance))
}

/// Creates `<state>/briefs` with its ignore-everything `.gitignore`.
pub(crate) fn ensure_briefs_dir(state_dir: &Path) -> io::Result<PathBuf> {
    let briefs = state_dir.join(BRIEFS_DIR);
    fs::create_dir_all(&briefs)?;
    let ignore = briefs.join(".gitignore");
    if !ignore.exists() {
        fs::write(&ignore, IGNORE_ALL)?;
    }
    Ok(briefs)
}

fn write_error(path: &Path, source: io::Error) -> BriefError {
    BriefError::Write {
        path: path.to_owned(),
        source,
    }
}

/// Whitespace-, comma- and semicolon-separated tokens, stripped of quoting and closing punctuation.
fn tokens(field: &str) -> impl Iterator<Item = &str> {
    field
        .split(|character: char| character.is_whitespace() || matches!(character, ',' | ';'))
        .map(|token| {
            token.trim_matches(|character: char| {
                matches!(
                    character,
                    '`' | '"' | '\'' | '(' | ')' | '[' | ']' | '.' | ':'
                )
            })
        })
        .filter(|token| !token.is_empty())
}

/// The nodes of one place's map that no earlier map printed, as one text, and records them in `printed`.
///
/// A map is the `nodes chain` output: node blocks split by blank lines, each
/// opening with a line that starts with the node's path. A node is the same
/// node when its path is, so two places under one folder share the folder's
/// nodes and the pack prints them once, under the first place.
fn unprinted_nodes(map: &str, printed: &mut Vec<String>) -> String {
    let mut kept: Vec<&str> = Vec::new();
    for block in map.trim().split("\n\n") {
        let block = block.trim_end();
        let Some(key) = block.split_whitespace().next() else {
            continue;
        };
        if printed.iter().any(|known| known == key) {
            continue;
        }
        printed.push(key.to_owned());
        kept.push(block);
    }
    kept.join("\n\n")
}

fn is_path_segment(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\'])
}

/// What the pack is written from, read before it is rendered.
struct Parts<'a> {
    ticket: &'a Ticket,
    questions: &'a [(Ticket, Option<String>)],
    template: Option<&'a TaskBody>,
    pages: &'a [Page],
    actions: &'a [ListedAction],
    /// The resumed phase's sections, when the task has a recorded pull request.
    resumed: Option<&'a str>,
    /// An `on-fail` run's `## Why this run`, rendered.
    why: Option<&'a str>,
    /// The page ids the ticket names that no page holds.
    unknown: &'a [String],
    /// The phase's own sections ([`PhaseBrief`]): Pretty's `## Pretty`, `## Diff` and
    /// `## Division page`, Fast's `## Fast`, or a leg's `## Leg`.
    own: Option<&'a str>,
}

/// The line that names a design page id no page holds, in the pack, on stderr and in the keeper's
/// answer.
pub fn unknown_page_line(id: &str) -> String {
    format!("unknown design page: {id}")
}

/// The page ids the `Design pages` fields name that no page of the design source holds, each once,
/// in the order named. An entry's first word is its id, unless it is `none` or does not open with a
/// letter or digit (the rule `zaf board lint` applies).
pub(crate) fn unknown_pages(
    design: &dyn Design,
    fields: &[&str],
) -> Result<Vec<String>, PortError> {
    let mut unknown: Vec<String> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for field in fields {
        for entry in page_entries(field) {
            let Some(word) = entry.split_whitespace().next() else {
                continue;
            };
            let id = word.trim_end_matches(['.', ':']);
            let is_id = id.starts_with(|c: char| c.is_alphanumeric()) && id != "none";
            if !is_id || seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let held = match id.parse::<PageId>() {
                Ok(page) => match design.page(&page) {
                    Ok(_) => true,
                    Err(PortError::NotFound(_)) => false,
                    Err(other) => return Err(other),
                },
                Err(_) => false,
            };
            if !held {
                unknown.push(id.to_owned());
            }
        }
    }
    Ok(unknown)
}

/// `## Areas`: each area a planned ticket writes, with its note from the vocabulary
/// (`vocabulary.notes`, D19). An area the vocabulary gives no note, such as one a plan added in
/// `New names:`, is listed bare.
fn write_areas(
    text: &mut String,
    areas: &BTreeSet<&Area>,
    vocabulary: Option<&Vocabulary>,
) -> fmt::Result {
    writeln!(text, "## Areas\n")?;
    if areas.is_empty() {
        writeln!(text, "The ticket writes no area.\n")?;
        return Ok(());
    }
    for area in areas {
        match vocabulary.and_then(|vocabulary| vocabulary.area_note(area.as_str())) {
            Some(note) => writeln!(text, "- `{area}`: {note}")?,
            None => writeln!(text, "- `{area}`")?,
        }
    }
    writeln!(text)
}

/// `## Release papers`: each of the release's papers, signed or not. Only a signed one was staged
/// into the instance's briefs folder ([`brief_dir`]), where the design source reads it, and it is
/// named by that copy.
fn write_papers(text: &mut String, papers: &[Paper]) -> fmt::Result {
    writeln!(text, "## Release papers\n")?;
    for paper in papers {
        let state = if paper.signed {
            "signed"
        } else {
            "unsigned, so not copied"
        };
        writeln!(text, "- `{}`: {state}", paper.name.as_str())?;
    }
    writeln!(text)
}

fn render(
    query: &BriefQuery<'_>,
    ports: &BriefPorts<'_>,
    parts: &Parts<'_>,
) -> Result<String, fmt::Error> {
    let Parts {
        ticket,
        questions,
        template,
        pages,
        actions,
        resumed,
        why,
        unknown,
        own,
    } = *parts;
    let mut text = String::new();
    writeln!(text, "# Brief: {} {}\n", ticket.id, ticket.title)?;

    writeln!(text, "## Ticket\n\n{}\n", ticket.body.as_str().trim_end())?;
    if template.is_none() {
        writeln!(
            text,
            "The body does not follow the task template, so no pages or paths are read from it.\n"
        )?;
    }

    if let Some(why) = why {
        write!(text, "{why}")?;
    }

    writeln!(text, "## Rulings\n")?;
    if questions.is_empty() {
        writeln!(text, "— none\n")?;
    }
    for (question, ruling) in questions {
        writeln!(text, "{} {}", question.id, NewQuestion::text_of(question))?;
        match ruling {
            Some(ruling) => writeln!(text, "ruling: {ruling}\n")?,
            None => writeln!(text, "open\n")?,
        }
    }

    if let Some(resumed) = resumed {
        write!(text, "{resumed}")?;
    }

    if let Some(own) = own {
        write!(text, "{own}")?;
    }

    if !query.papers.is_empty() {
        write_papers(&mut text, query.papers)?;
    }

    writeln!(text, "## Design pages\n")?;
    if ports.design.is_none() {
        writeln!(
            text,
            "The project declares no design source; the ticket is the design.\n"
        )?;
    } else if pages.is_empty() {
        writeln!(text, "The ticket names no page the design source holds.\n")?;
    }
    for id in unknown {
        writeln!(text, "{}", unknown_page_line(id))?;
    }
    if !unknown.is_empty() {
        writeln!(text)?;
    }
    for page in pages {
        writeln!(
            text,
            "### {} {} ({})\n\n{}\n",
            page.id,
            page.title,
            page.status,
            page.text.trim_end()
        )?;
    }

    if let Some(TaskBody::Planned(planned)) = template {
        let areas: BTreeSet<&Area> = planned
            .sections
            .iter()
            .flat_map(|section| &section.writes)
            .collect();
        write_areas(&mut text, &areas, query.vocabulary)?;
    }

    writeln!(text, "## Owned paths\n")?;
    let paths = template.map(|body| match body {
        TaskBody::Planned(planned) => existing_paths(planned, query.vocabulary),
        TaskBody::Template(_) => owned_paths(&body.owned_paths().join("\n")),
    });
    match (ports.nodes, paths) {
        (_, None) => {}
        (None, Some(paths)) => {
            writeln!(text, "{NO_NODE_TREE_NOTE}\n")?;
            for path in paths {
                writeln!(text, "- {path}")?;
            }
            writeln!(text)?;
        }
        (Some(chain), Some(paths)) => {
            let mut printed: Vec<String> = Vec::new();
            for path in paths {
                match chain(&path) {
                    Ok(output) => {
                        let nodes = unprinted_nodes(&output, &mut printed);
                        if nodes.is_empty() {
                            writeln!(text, "### {path}\n\n{ALL_PRINTED_NOTE}\n")?;
                        } else {
                            writeln!(text, "### {path}\n\n```\n{nodes}\n```\n")?;
                        }
                    }
                    Err(why) => {
                        writeln!(text, "### {path}\n\n```\nnodes failed: {why}\n```\n")?;
                    }
                }
            }
        }
    }

    writeln!(text, "## Style\n")?;
    match query.style {
        None => {
            writeln!(text, "The project declares no style file.\n")?;
        }
        Some(path) => match fs::read_to_string(path) {
            Ok(style) => {
                writeln!(text, "{}\n", style.trim_end())?;
            }
            Err(error) => {
                writeln!(
                    text,
                    "The style file {} could not be read: {error}\n",
                    path.display()
                )?;
            }
        },
    }

    if !actions.is_empty() {
        writeln!(text, "## Actions\n")?;
        for action in actions {
            writeln!(
                text,
                "- {} ({}): {}",
                action.name, action.tier, action.description
            )?;
        }
        writeln!(text)?;
    }

    writeln!(text, "## Interface\n\n{}", INTERFACE_PAGE.trim_end())?;
    Ok(text)
}

#[cfg(test)]
mod tests;
