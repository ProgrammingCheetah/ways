//! The actions part of `zaf doctor` (docs/zaf-actions.md §3, §4, §5): every action either tier
//! provides, with its validity and its mode.
//!
//! A file is invalid when its metadata does not hold (a bad `mode`, `target` or `phases`, a
//! declared code `125`, a missing description or code `1`), when it is not executable, when its
//! `group` names a role the manifest does not have, or when its `on-fail` names no action or one
//! whose kind is not `model`. An invalid file fails the report and the
//! problem names the file, and the line when there is one.
//!
//! A file in a tier's `hooks` folder is checked as an action is, under the name `hooks/<file>`, and
//! is invalid when `<file>` is none of the hook events (`pre-tick`, `post-tick`, `post-phase`), or
//! when it declares `terminal: yes`, since a hook runs with no one at the terminal and is refused.
//!
//! Each name is resolved as `zaf do` resolves it, with the manifest's VCS, so on a git project a
//! `<name>.git` twin is the file checked.
//!
//! A project file that shadows a machine file gets a line naming both files. That does not
//! fail the report; a shadow whose declared run bits are wider than the shadowed file's gets a note
//! that the extra bits have no effect. A shadow of a file whose mode has no owner `w`, or whose
//! mode cannot be read, fails it, since a run would refuse it. Needed names are not here.
//!
//! An action that the project's steps resolve to in the machine tier carries those steps as its
//! machine dependents (docs/zaf-actions.md §2, the zip test's named exception): the project depends
//! on this machine for it. They are listed under the action and never fail the report.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::needed::machine_dependents;
use super::paint::{bold, piece, with_commands};
use crate::app::actions::{
    ActionKind, ActionMetadata, ActionMode, HOOK_EVENTS, HOOK_HAS_NO_TERMINAL, HOOKS_DIR,
    ResolveError, Resolved, Tier, can_shadow, hook_file_in, list_for, list_hooks, parse,
    resolve_for, resolve_in_for, same_file,
};
use crate::domain::screen::{Line, Meaning};
use crate::manifest::{Manifest, VcsKind, project_dir};

/// Any of the three execute bits.
const EXECUTE_BITS: u32 = 0o111;

/// One action, checked.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ActionCheck {
    /// The action's name.
    pub name: String,
    /// The tier its file is in, `project` or `machine`.
    pub tier: String,
    /// The file.
    pub path: PathBuf,
    /// The mode it declares, three octal digits; none when its metadata does not hold, so no mode
    /// can be read.
    pub mode: Option<String>,
    /// Whether the file is a valid action.
    pub ok: bool,
    /// What is wrong with it, one entry per problem, each naming the file.
    pub problems: Vec<String>,
    /// The machine file this project file shadows; none when it shadows nothing.
    pub shadows: Option<PathBuf>,
    /// What is worth knowing and does not fail the report, such as a shadow's run bits that have no
    /// effect.
    pub notes: Vec<String>,
    /// The project's steps that resolve to the machine's file of this name, one entry each, worded
    /// as a needed name's callers are. The machine file is this entry's own when it is a machine
    /// action, and the one in `shadows` when a project file shadows it and a step names
    /// `--tier machine`. Each is a dependency of the project on this machine (§2, the zip test's
    /// named exception); none fails the report.
    pub machine_dependents: Vec<String>,
}

impl ActionCheck {
    /// `action <name> (<tier>): ok, mode 755`, or `invalid` with a line per problem under it, as
    /// pieces: `ok` done, `invalid` and each problem red, a shadow and
    /// the notes dim, the name a noun.
    pub(super) fn painted(&self) -> Vec<Line> {
        let (state, meaning) = if self.ok {
            ("ok", Meaning::Done)
        } else {
            ("invalid", Meaning::Failed)
        };
        let mode = self
            .mode
            .as_deref()
            .map_or_else(|| "mode unknown".to_owned(), |mode| format!("mode {mode}"));
        let mut lines = vec![vec![
            bold("action "),
            piece(Meaning::Noun, &self.name),
            bold(format!(" ({}): ", self.tier)),
            piece(meaning, state),
            bold(format!(", {mode}")),
        ]];
        lines.extend(self.shadows.iter().map(|over| {
            vec![piece(
                Meaning::Dim,
                format!(
                    "  {} shadows the machine file {}",
                    self.path.display(),
                    over.display()
                ),
            )]
        }));
        lines.extend(self.machine_dependents.iter().map(|step| {
            with_commands(
                Meaning::Dim,
                &format!("  the project depends on this machine: {step}"),
            )
        }));
        lines.extend(
            self.notes
                .iter()
                .map(|note| with_commands(Meaning::Dim, &format!("  {note}"))),
        );
        lines.extend(
            self.problems
                .iter()
                .map(|problem| with_commands(Meaning::Failed, &format!("  {problem}"))),
        );
        lines
    }
}

/// Every action of the project's tier and the machine's, checked against the manifest's roles.
///
/// Each name is resolved as `zaf do` resolves it, with the manifest's VCS: on a git project a
/// `<name>.git` is the file checked, and the machine file it shadows is the one that tier gives.
/// Without a zaf home only the project's tier is read. An actions folder that cannot be read is
/// the second part of the answer, its error.
pub(super) fn check_actions(
    root: &Path,
    zaf_home: Option<&Path>,
    manifest: &Manifest,
) -> (Vec<ActionCheck>, Option<String>) {
    // With no home there is no machine tier. `list` always takes one, so it is given the project's
    // own folder, whose `actions` the project tier already covers.
    let project_folder = project_dir(root);
    let machine_home = zaf_home.unwrap_or(&project_folder);
    let vcs = manifest.vcs.as_ref().map(|vcs| vcs.kind);
    let mut dependents = machine_dependents(root, zaf_home, manifest);
    let found = list_for(vcs, root, machine_home)
        .and_then(|actions| list_hooks(root, machine_home).map(|hooks| [actions, hooks].concat()));
    match found {
        Ok(found) => (
            found
                .iter()
                .map(|found| {
                    let mut check = check_action(found, manifest, vcs, root, machine_home);
                    check.machine_dependents = dependents.remove(&found.name).unwrap_or_default();
                    check
                })
                .collect(),
            None,
        ),
        Err(error) => (Vec::new(), Some(unreadable(&error))),
    }
}

fn unreadable(error: &ResolveError) -> String {
    format!("actions: {error}")
}

fn check_action(
    found: &Resolved,
    manifest: &Manifest,
    vcs: Option<VcsKind>,
    root: &Path,
    machine_home: &Path,
) -> ActionCheck {
    let file = found.path.as_path();
    let mut problems = Vec::new();
    let mut mode = None;
    let mut own = None;
    match fs::read_to_string(file) {
        Err(error) => problems.push(format!("{}: cannot read: {error}", file.display())),
        Ok(text) => match parse(file, &text) {
            Err(error) => problems.push(error.to_string()),
            Ok(parsed) => {
                mode = Some(parsed.metadata.mode.to_string());
                problems.extend(unknown_roles(file, &parsed.metadata, manifest));
                problems.extend(bad_on_fail(file, &parsed.metadata, vcs, root, machine_home));
                problems.extend(terminal_hook(found, &parsed.metadata));
                own = Some(parsed.metadata);
            }
        },
    }
    if let Some(problem) = not_executable(file) {
        problems.push(problem);
    }
    problems.extend(unknown_event(found));
    let shadows = shadowed_file(found, vcs, root, machine_home);
    let mut notes = Vec::new();
    if let Some(over) = &shadows {
        match shadow_verdict(file, own.as_ref(), over) {
            Ok(note) => notes.extend(note),
            Err(problem) => problems.push(problem),
        }
    }
    ActionCheck {
        name: found.name.clone(),
        tier: found.tier.to_string(),
        path: found.path.clone(),
        mode,
        ok: problems.is_empty(),
        problems,
        shadows,
        notes,
        machine_dependents: Vec::new(),
    }
}

/// The machine file a project file shadows; none for a file that shadows nothing, which includes a
/// project and a machine whose two tiers are one folder. An action's machine file is the one `zaf
/// do` takes in that tier for `vcs`, a `.git` twin included.
fn shadowed_file(
    found: &Resolved,
    vcs: Option<VcsKind>,
    root: &Path,
    machine_home: &Path,
) -> Option<PathBuf> {
    found.shadows?;
    let over = match hook_name(&found.name) {
        Some(file) => hook_file_in(Tier::Machine, root, machine_home, file),
        None => resolve_in_for(vcs, Tier::Machine, root, machine_home, &found.name),
    }
    .ok()??
    .path;
    (!same_file(&found.path, &over)).then_some(over)
}

/// The file name of a hook, from its name `hooks/<file>`; none for an action.
fn hook_name(name: &str) -> Option<&str> {
    name.strip_prefix(HOOKS_DIR)?.strip_prefix('/')
}

/// A problem when a hook's file name is no hook event.
fn unknown_event(found: &Resolved) -> Option<String> {
    let file = hook_name(&found.name)?;
    (!HOOK_EVENTS.contains(&file)).then(|| {
        format!(
            "{}:1: unknown hook event {file} (the events are {})",
            found.path.display(),
            HOOK_EVENTS.join(", ")
        )
    })
}

/// A problem when a hook declares `terminal: yes`: a run refuses it, so it would never run.
fn terminal_hook(found: &Resolved, metadata: &ActionMetadata) -> Option<String> {
    (metadata.terminal && hook_name(&found.name).is_some()).then(|| {
        format!(
            "{}: `terminal: yes` on a hook: {HOOK_HAS_NO_TERMINAL}",
            found.path.display()
        )
    })
}

/// What a shadow of `over` comes to: a note when its run bits are wider than those of `over`, a
/// problem when `over` may not be shadowed. `own` is none when the shadow's own metadata does not
/// hold, which its own problems already say.
fn shadow_verdict(
    file: &Path,
    own: Option<&ActionMetadata>,
    over: &Path,
) -> Result<Option<String>, String> {
    let (file, over_name) = (file.display(), over.display());
    let theirs = fs::read_to_string(over)
        .map_err(|error| format!("cannot read {over_name}: {error}"))
        .and_then(|text| parse(over, &text).map_err(|error| error.to_string()))
        .map_err(|reason| format!("{file} may not shadow {over_name}: it has no mode: {reason}"))?
        .metadata;
    if !can_shadow(theirs.mode) {
        let mode = theirs.mode;
        return Err(format!(
            "{file} may not shadow {over_name}: its mode {mode} has no owner w"
        ));
    }
    Ok(own.filter(|own| widens(own, &theirs)).map(|own| {
        format!(
            "{file}: mode {} has run bits wider than mode {} of {over_name}: the extra bits have no effect",
            own.mode, theirs.mode
        )
    }))
}

/// Whether `own` lets any caller run what `theirs` does not: the Engineer, a role either names in
/// its group, or any other role. A role is read by the group digit of the file that names it and by
/// the others digit of the file that does not, as a run does.
fn widens(own: &ActionMetadata, theirs: &ActionMetadata) -> bool {
    if own.mode.owner().run() && !theirs.mode.owner().run() {
        return true;
    }
    let named = own.group.iter().chain(&theirs.group).map(Some);
    std::iter::once(None).chain(named).any(|role| {
        run_bit(own.mode, &own.group, role) && !run_bit(theirs.mode, &theirs.group, role)
    })
}

/// Whether `mode` lets a role run: the group digit when `group` names it, the others digit when it
/// does not. No role is one that neither file names.
fn run_bit(mode: ActionMode, group: &[String], role: Option<&String>) -> bool {
    match role {
        Some(role) if group.contains(role) => mode.group().run(),
        _ => mode.others().run(),
    }
}

/// One problem when `group` names roles the manifest does not have.
fn unknown_roles(file: &Path, metadata: &ActionMetadata, manifest: &Manifest) -> Option<String> {
    let roles: Vec<&str> = manifest
        .roles
        .keys()
        .map(|role| -> &str { role.as_ref() })
        .collect();
    let unknown: Vec<&str> = metadata
        .group
        .iter()
        .map(String::as_str)
        .filter(|named| !roles.contains(named))
        .collect();
    if unknown.is_empty() {
        return None;
    }
    Some(format!(
        "{}: group names no role: {} (the roles are {})",
        file.display(),
        unknown.join(", "),
        roles.join(", ")
    ))
}

/// One problem when `on-fail` names no action either tier provides, or one whose kind is not
/// `model` (docs/zaf-actions.md §5.1): what a failed wait or `zaf`-kind phase starts must be a
/// model.
fn bad_on_fail(
    file: &Path,
    metadata: &ActionMetadata,
    vcs: Option<VcsKind>,
    root: &Path,
    machine_home: &Path,
) -> Option<String> {
    let name = metadata.on_fail.as_ref()?.as_str();
    let head = format!("{}: on-fail `{name}`", file.display());
    let found = match resolve_for(vcs, root, machine_home, name) {
        Ok(Some(found)) => found,
        Ok(None) => return Some(format!("{head} names no action")),
        Err(error) => return Some(format!("{head} names no action: {error}")),
    };
    let kind = match fs::read_to_string(&found.path)
        .map_err(|error| error.to_string())
        .and_then(|text| parse(&found.path, &text).map_err(|error| error.to_string()))
    {
        Ok(parsed) => parsed.metadata.kind,
        Err(reason) => return Some(format!("{head} names an action that is invalid: {reason}")),
    };
    match kind {
        Some(ActionKind::Model) => None,
        Some(kind) => Some(format!("{head} names an action of kind {kind}, not model")),
        None => Some(format!("{head} names an action with no kind, not model")),
    }
}

/// A problem when the file has no execute bit. A file as a whole has no line of its own, so the
/// problem is put on line 1.
fn not_executable(file: &Path) -> Option<String> {
    let mode = fs::metadata(file).ok()?.permissions().mode();
    (mode & EXECUTE_BITS == 0).then(|| format!("{}:1: not executable", file.display()))
}
