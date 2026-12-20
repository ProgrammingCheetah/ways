//! `zaf brief`: writes the task's context pack and prints its path and token estimate.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::Cli;
use super::exit::{BACKEND, OK, REFUSED, fail, fail_composition, note_design_paths};
use super::json::{or_say, print_json};
use super::slice::{VERSION_VAR, fail_slice};

use crate::adapters::process;
use crate::app::actions::{ActionName, Caller, RELEASE_VAR, parse, resolve_for};
use crate::app::brief::{
    ActionsView, Brief, BriefActionsError, BriefError, BriefPorts, BriefQuery, NodesChain,
    PhaseBrief, PhaseView, PrettyView, RUNS_DIR, WhyThisRun, brief_dir, brief_for_run,
    ensure_briefs_dir, unknown_page_line, why_this_run,
};
use crate::app::launch::{PAPERS_DIR, Paper, papers_release, stage_papers};
use crate::app::release::{design_text, design_vocabulary};
use crate::app::slice::{self, SliceQuery};
use crate::app::spawn::phase::Ports;
use crate::composition::Composition;
use crate::domain::plan::Vocabulary;
use crate::domain::{Instance, Release, RepoPath, Ticket, TicketId, TicketType};
use crate::ports::{BaseName, Board, Forge, PortError, PrNumber, Vcs};

/// The environment variable naming the instance a brief or an ask is for.
pub const INSTANCE_VAR: &str = "ZAF_INSTANCE";

/// The instance name when the environment names none: a run by hand.
pub const DEFAULT_INSTANCE: &str = "local";

/// The node tool the pack calls for each owned path.
const NODES_BINARY: &str = "nodes";

/// The file at the project root that marks a node tree.
const NODE_TREE_FILE: &str = "NODE.inf.json";

/// The phase whose pack carries Pretty's sections (0.6.3 D62).
const PRETTY_PHASE: &str = "pretty";

/// The phase whose pack carries Fast's brief (0.6.3 D64).
const FAST_PHASE: &str = "fast";

/// The phase whose pack carries a leg's brief (D46).
const WRITE_PHASE: &str = "write";

/// What a resumed phase's pack reads its diff and findings from, owned until the pack is built.
struct Resumed {
    pr: PrNumber,
    workspace: Option<PathBuf>,
    base: BaseName,
    forge: Box<dyn Forge>,
    vcs: Box<dyn Vcs>,
}

impl Resumed {
    fn view(&self) -> PhaseView<'_> {
        PhaseView {
            pr: self.pr,
            workspace: self.workspace.as_deref(),
            base: &self.base,
            forge: self.forge.as_ref(),
            vcs: self.vcs.as_ref(),
        }
    }
}

/// How a phase `zaf brief --phase` names is one of the task's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PhaseOf {
    /// The task's type lists it.
    Listed,
    /// A listed action names it as its `on-fail`: its pack says why it was started.
    OnFail,
}

/// Refuses a phase the task's type does not list: its `[phases]` list is the one for the
/// ticket's type, and a task with no type or no list for it has no phase to resume.
fn check_phase(
    path: &str,
    composition: &Composition,
    ticket: &Ticket,
    phase: &str,
) -> Result<PhaseOf, u8> {
    let kind = ticket.kind.as_ref().map(TicketType::as_str);
    let list = kind.and_then(|kind| composition.manifest().phase_list(kind, None));
    let list = list.as_deref();
    if list.is_some_and(|list| list.iter().any(|name| name.as_str() == phase)) {
        return Ok(PhaseOf::Listed);
    }
    if list.is_some_and(|list| is_on_fail_of(composition, list, phase)) {
        return Ok(PhaseOf::OnFail);
    }
    let reason = match (kind, list) {
        (None, _) => format!("{} has no type, so no phase list", ticket.id),
        (Some(kind), None) => format!("[phases] has no list for {kind}"),
        (Some(kind), Some(list)) => {
            let listed: Vec<&str> = list.iter().map(ActionName::as_str).collect();
            format!("the {kind} list is {}", listed.join(", "))
        }
    };
    crate::eprintln_zaf!(
        "zaf {path}: `{phase}` is not a phase of {}: {reason}",
        ticket.id
    );
    Err(REFUSED)
}

/// Whether a listed phase's action declares `on-fail: <phase>`: the model action the tick starts
/// when that wait fails is a phase of the task though the list does not name it. A listed action
/// that cannot be found or read names no on-fail.
fn is_on_fail_of(composition: &Composition, list: &[ActionName], phase: &str) -> bool {
    let home = composition.home_dir();
    let home = std::path::absolute(&home).unwrap_or(home);
    list.iter().any(|name| {
        let vcs = composition.manifest().vcs_kind();
        let Ok(Some(found)) = resolve_for(vcs, composition.root(), &home, name.as_str()) else {
            return false;
        };
        let Ok(text) = std::fs::read_to_string(&found.path) else {
            return false;
        };
        parse(&found.path, &text)
            .ok()
            .and_then(|parsed| parsed.metadata.on_fail)
            .is_some_and(|on_fail| on_fail.as_str() == phase)
    })
}

/// The recorded pull request of the task and what reads its change; none when the task has no
/// pull request, and then the pack is today's. A record that cannot be read writes no pack, exit
/// 2: the phase would get the pack of a task with no pull request.
fn resume(
    path: &str,
    cli: &Cli,
    composition: &Composition,
    board: &dyn Board,
    task: TicketId,
) -> Result<Option<Resumed>, u8> {
    let records = composition.slice_records();
    let pr = match records.pr(task) {
        Ok(Some(pr)) => pr,
        Ok(None) => return Ok(None),
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: cannot read {task}'s pull request record: {error}");
            return Err(BACKEND);
        }
    };
    let query = SliceQuery {
        task,
        version: std::env::var(VERSION_VAR)
            .ok()
            .filter(|version| !version.is_empty()),
    };
    let target = slice::resolve(board, &composition.manifest().branches, &query)
        .map_err(|error| fail_slice(path, cli, &error))?;
    let forge = composition
        .forge()
        .map_err(|error| fail_composition(path, &error))?;
    let vcs = composition
        .vcs()
        .map_err(|error| fail_composition(path, &error))?;
    Ok(Some(Resumed {
        pr,
        workspace: records.workspace(task),
        base: target.base,
        forge,
        vcs,
    }))
}

/// Where the slice Pretty reviews is and the base it merges into.
struct PrettySlice {
    workspace: Option<PathBuf>,
    base: BaseName,
}

/// The slice of the task, for `--phase pretty`: no pull request exists yet, so the diff is read in
/// the recorded workspace against the task's base.
fn pretty_slice(
    path: &str,
    cli: &Cli,
    composition: &Composition,
    board: &dyn Board,
    task: TicketId,
) -> Result<PrettySlice, u8> {
    let query = SliceQuery {
        task,
        version: std::env::var(VERSION_VAR)
            .ok()
            .filter(|version| !version.is_empty()),
    };
    let target = slice::resolve(board, &composition.manifest().branches, &query)
        .map_err(|error| fail_slice(path, cli, &error))?;
    Ok(PrettySlice {
        workspace: composition.slice_records().workspace(task),
        base: target.base,
    })
}

/// An `on-fail` run's `## Why this run`, rendered: the ticket gathered as the tick gathers it. A
/// forge that cannot be built or a ticket that cannot be read writes the section with the reason
/// instead, so the pack is still written.
fn why_section(composition: &Composition, board: &dyn Board, task: TicketId) -> String {
    let forge = match composition.forge() {
        Ok(forge) => forge,
        Err(error) => return WhyThisRun::unread(&error.to_string()),
    };
    let root = composition.root();
    let state_dir = composition.state_dir();
    let home = composition.home_dir();
    let home = std::path::absolute(&home).unwrap_or(home);
    let version = std::env::var(VERSION_VAR).ok();
    let vcs = composition.vcs().ok();
    // A filter that cannot be built leaves every check expected, as a failed read does.
    let ci_filter = composition.ci_filter().ok();
    let ports = Ports {
        board,
        forge: forge.as_ref(),
        ci_filter: ci_filter.as_deref(),
        manifest: composition.manifest(),
        root,
        home: &home,
        state_dir: &state_dir,
        alive: &process::alive,
        version: version.as_deref(),
        now: std::time::SystemTime::now(),
        vcs: vcs.as_deref(),
    };
    let run_dir = state_dir
        .join(RUNS_DIR)
        .join(Instance::slug_of(&instance()));
    match why_this_run(&ports, task, &run_dir) {
        Ok(why) => why.render(),
        Err(reason) => WhyThisRun::unread(&reason),
    }
}

/// Builds a task's context pack; with a phase, a resumed one when the task has a pull request, and
/// for an `on-fail` phase one that says why it was started.
pub fn run(cli: &Cli, task: TicketId, phase: Option<&str>) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return fail_composition(&path, &error),
    };
    let board = match composition.board() {
        Ok(board) => board,
        Err(error) => return fail_composition(&path, &error),
    };
    let mut why = None;
    let mut pretty = None;
    let resumed = match phase {
        None => None,
        Some(phase) => {
            let ticket = match board.task(task) {
                Ok(ticket) => ticket,
                Err(error) => return fail(&path, &error),
            };
            match check_phase(&path, &composition, &ticket, phase) {
                Ok(PhaseOf::Listed) => {}
                Ok(PhaseOf::OnFail) => {
                    why = Some(why_section(&composition, board.as_ref(), task));
                }
                Err(code) => return code,
            }
            if phase == PRETTY_PHASE {
                pretty = match pretty_slice(&path, cli, &composition, board.as_ref(), task) {
                    Ok(slice) => Some(slice),
                    Err(code) => return code,
                };
            }
            match resume(&path, cli, &composition, board.as_ref(), task) {
                Ok(resumed) => resumed,
                Err(code) => return code,
            }
        }
    };
    // In the instance's briefs folder, which a build's container mounts read-only; `runs/` it never
    // mounts (D72). Staged before the design source is read, so the ticket may name a paper's page.
    let own_briefs = brief_dir(&composition.state_dir(), &instance());
    let release = match brief_release(&composition) {
        Ok(release) => release,
        Err(error) => return fail(&path, &error),
    };
    let papers = match release_papers(&composition, release.as_ref(), &own_briefs) {
        Ok(papers) => papers,
        Err(error) => return fail(&path, &error),
    };
    let design = match composition.design_with_papers(&own_briefs) {
        Ok(design) => design,
        Err(error) => return fail_composition(&path, &error),
    };
    let caller = match Caller::from_env() {
        Ok(caller) => caller,
        Err(reason) => {
            crate::eprintln_zaf!("zaf {path}: {reason}");
            return REFUSED;
        }
    };
    let instance = instance();
    let state_dir = composition.state_dir();
    let root = composition.root().to_owned();
    let nodes = nodes_for(&root, std::env::var_os("PATH").as_deref());
    let chain = nodes
        .as_deref()
        .map(|binary| move |owned: &str| nodes_chain(binary, &root, owned));
    let style = style_file(&composition);
    let vocabulary = release
        .as_ref()
        .and_then(|release| release_vocabulary(&composition, release));
    let query = BriefQuery {
        task,
        instance: &instance,
        state_dir: &state_dir,
        style: style.as_deref(),
        vocabulary: vocabulary.as_ref(),
        papers: &papers,
    };
    let ports = BriefPorts {
        board: board.as_ref(),
        design: design.as_deref(),
        nodes: chain.as_ref().map(|chain| chain as NodesChain<'_>),
    };
    let home = composition.home_dir();
    let view = ActionsView {
        project_root: composition.root(),
        home: Some(&home),
        caller: &caller,
        vcs: composition.manifest().vcs_kind(),
    };
    let phase_view = resumed.as_ref().map(Resumed::view);
    let pretty_vcs = match &pretty {
        Some(_) => match composition.vcs() {
            Ok(vcs) => Some(vcs),
            Err(error) => return fail_composition(&path, &error),
        },
        None => None,
    };
    let pretty_view = pretty
        .as_ref()
        .zip(pretty_vcs.as_deref())
        .map(|(slice, vcs)| PrettyView {
            workspace: slice.workspace.as_deref(),
            base: &slice.base,
            vcs,
            page: &composition.manifest().pretty.page,
        });
    let own = match (&pretty_view, phase) {
        (Some(view), _) => Some(PhaseBrief::Pretty(view)),
        (None, Some(FAST_PHASE)) => Some(PhaseBrief::Fast),
        (None, Some(WRITE_PHASE)) => Some(PhaseBrief::Leg),
        (None, _) => None,
    };
    match brief_for_run(
        &query,
        &ports,
        view,
        phase_view.as_ref(),
        why.as_deref(),
        own,
    ) {
        Ok(brief) => {
            for id in &brief.unknown_pages {
                crate::eprintln_zaf!("{}", unknown_page_line(id));
            }
            print_brief(&brief, cli.json)
        }
        Err(BriefActionsError::Brief(error)) => fail_brief(&path, error, &composition),
        Err(error @ BriefActionsError::Actions(_)) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
    }
}

/// Prints where the pack is, or the pack's record as JSON.
fn print_brief(brief: &Brief, json: bool) -> u8 {
    if json {
        or_say(print_json(&serde_json::json!(brief)));
    } else {
        println!("{}", brief.path.display());
        println!("~{} tokens", brief.tokens);
    }
    OK
}

/// Reports why no pack was written and returns the exit code.
fn fail_brief(path: &str, error: BriefError, composition: &Composition) -> u8 {
    match error {
        BriefError::Board(error) | BriefError::Forge(error) | BriefError::Vcs(error) => {
            fail(path, &error)
        }
        BriefError::Design(error) => {
            note_design_paths(path, composition);
            fail(path, &error)
        }
        BriefError::Instance(_) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            REFUSED
        }
        BriefError::Write { .. } => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
    }
}

/// The style file `[style] path` names, resolved against the project root.
fn style_file(composition: &Composition) -> Option<PathBuf> {
    let style = composition.manifest().style.as_ref()?;
    Some(composition.root().join(&style.path))
}

/// The release this run is for: the one `ZAF_VERSION` names, else, for one with no number yet,
/// the one `ZAF_RELEASE` names (0.6.6 D8, D26); none with neither.
fn brief_release(composition: &Composition) -> Result<Option<Release>, PortError> {
    [VERSION_VAR, RELEASE_VAR]
        .iter()
        .find_map(|var| std::env::var(var).ok().filter(|name| !name.is_empty()))
        .map(|name| papers_release(composition, &name))
        .transpose()
}

/// The papers of `release`, staged into `dir`, the instance's briefs folder (`papers.stage`), each
/// signed one named by its staged copy, which the instance reads whether it runs on the host or in
/// the build's container; none with no release, or an instance name that is not one folder of
/// `briefs` (the pack refuses it).
fn release_papers(
    composition: &Composition,
    release: Option<&Release>,
    dir: &Path,
) -> Result<Vec<Paper>, PortError> {
    let Some(release) = release else {
        return Ok(Vec::new());
    };
    let name = instance();
    if name.contains(['/', '\\']) || name == "." || name == ".." {
        return Ok(Vec::new());
    }
    ensure_briefs_dir(&composition.state_dir())
        .map_err(|error| PortError::Backend(format!("cannot make the briefs folder: {error}")))?;
    let mut papers = stage_papers(composition, release, dir)?;
    let staged = std::path::absolute(dir.join(PAPERS_DIR)).unwrap_or_else(|_| dir.join(PAPERS_DIR));
    for paper in papers.iter_mut().filter(|paper| paper.signed) {
        if let Some(file) = Path::new(paper.name.as_str()).file_name() {
            paper.name = RepoPath::from(staged.join(file).display().to_string());
        }
    }
    Ok(papers)
}

/// The vocabulary of `release`, read from its design as the file stands in its key's folder
/// (ruling #1465); `None` with no design to read.
fn release_vocabulary(composition: &Composition, release: &Release) -> Option<Vocabulary> {
    let key = release.key.as_str();
    let design = design_text(composition.root(), composition.manifest(), key)?;
    Some(design_vocabulary(&design))
}

/// The instance this run is for, from `ZAF_INSTANCE`, or `local`.
pub(crate) fn instance() -> String {
    std::env::var(INSTANCE_VAR)
        .ok()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_INSTANCE.to_owned())
}

/// The `nodes` binary to chain with, only when the project root holds a node tree.
///
/// Without `<root>/NODE.inf.json`, `nodes` would walk up and chart whatever
/// tree lies above the project, so the chains are skipped instead.
fn nodes_for(root: &Path, path_var: Option<&OsStr>) -> Option<PathBuf> {
    if !root.join(NODE_TREE_FILE).is_file() {
        return None;
    }
    find_on_path(NODES_BINARY, path_var?)
}

/// The first executable file named `name` in the PATH value `path`.
fn find_on_path(name: &str, path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Runs `nodes chain <owned>` at the project root.
fn nodes_chain(binary: &Path, root: &Path, owned: &str) -> Result<String, String> {
    let output = Command::new(binary)
        .arg("chain")
        .arg(owned)
        .current_dir(root)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(format!("{}: {}", output.status, stderr.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn composition(extra: &str) -> (tempfile::TempDir, Composition) {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = format!(
            "[project]\nname = \"example\"\n[board]\nkind = \"github-issues\"\nrepo = \"owner/example\"\n{extra}"
        );
        std::fs::write(root.path().join("ZAF.toml"), manifest).expect("manifest");
        let composition = Composition::load_with_home(root.path(), None).expect("composition");
        (root, composition)
    }

    #[test]
    fn the_style_file_comes_from_the_manifest_and_is_absent_without_one() {
        let (_root, none) = composition("");
        assert_eq!(style_file(&none), None);
        let (root, declared) = composition("[style]\npath = \"docs/style.md\"\n");
        assert_eq!(
            style_file(&declared),
            Some(root.path().join("docs/style.md"))
        );
    }

    /// A temp dir holding a fake `nodes` file, and its path as a PATH value.
    fn fake_nodes_on_path() -> (tempfile::TempDir, std::ffi::OsString, PathBuf) {
        let bin = tempfile::tempdir().expect("temp dir");
        let binary = bin.path().join(NODES_BINARY);
        std::fs::write(&binary, "#!/bin/sh\n").expect("fake nodes");
        let path_var = std::env::join_paths([bin.path()]).expect("path value");
        (bin, path_var, binary)
    }

    #[test]
    fn a_root_without_a_node_tree_gets_no_nodes_even_with_the_binary_on_path() {
        let (_bin, path_var, _binary) = fake_nodes_on_path();
        let root = tempfile::tempdir().expect("temp dir");
        assert_eq!(nodes_for(root.path(), Some(&path_var)), None);
    }

    #[test]
    fn a_root_with_a_node_tree_gets_the_binary_found_on_path() {
        let (_bin, path_var, binary) = fake_nodes_on_path();
        let root = tempfile::tempdir().expect("temp dir");
        std::fs::write(root.path().join(NODE_TREE_FILE), "{}").expect("node tree");
        assert_eq!(nodes_for(root.path(), Some(&path_var)), Some(binary));
    }

    #[test]
    fn a_root_with_a_node_tree_but_no_binary_gets_no_nodes() {
        let root = tempfile::tempdir().expect("temp dir");
        std::fs::write(root.path().join(NODE_TREE_FILE), "{}").expect("node tree");
        let empty = tempfile::tempdir().expect("temp dir");
        let path_var = std::env::join_paths([empty.path()]).expect("path value");
        assert_eq!(nodes_for(root.path(), Some(&path_var)), None);
        assert_eq!(nodes_for(root.path(), None), None);
    }
}
