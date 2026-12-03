//! `zaf setup --isolated <checkout> [--root <dir>]` (0.6.1 D2, M5): zaf's own place, made from
//! the team's checkout. The root holds `store.git`, a bare `--local` clone of the checkout whose
//! one remote, `source`, is the checkout, and `repo/`, zaf's clone of the store, with the
//! checkout's user, its untracked `CLAUDE.md` and `CLAUDE.local.md` copied in, an exclude for
//! zaf's files, and a `.zaf.toml` for the isolated, local-board, local-forge mode. The project is
//! registered in the machine's `projects.toml`.
//!
//! Least privilege by construction: the checkout's own remotes are never copied, and before it
//! answers, [`isolate`] reads back that the store's one remote is the checkout and the clone's one
//! remote is the store, so nothing in zaf's place holds the team's address.

use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use super::projects::Projects;
use super::setup::SetupError;
use crate::composition::{STORE_DIR, zaf_home};
use crate::domain::RepoPath;
use crate::manifest::{PROJECT_DIR, ROOT_FILE};

/// zaf's own place, as `isolate` made it; its shape, on one line:
/// `pub struct Isolated { pub root: PathBuf, pub store: PathBuf, pub repo: PathBuf, pub copied: Vec<RepoPath> }`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Isolated {
    /// The place's root.
    pub root: PathBuf,
    /// The bare store, `<root>/store.git`.
    pub store: PathBuf,
    /// zaf's clone of the store, `<root>/repo`, where the Engineer runs zaf.
    pub repo: PathBuf,
    /// The instruction files copied in from the checkout.
    pub copied: Vec<RepoPath>,
}

/// The folder under the zaf home that holds each project's own place, by default.
const ISOLATED_DIR: &str = "isolated";
/// zaf's clone's folder under the place's root, beside the store ([`STORE_DIR`]).
const REPO_DIR: &str = "repo";
/// The store's one remote: the team's checkout.
const SOURCE_REMOTE: &str = "source";
/// zaf's clone's one remote: the store.
const ORIGIN_REMOTE: &str = "origin";

/// The identity a clone does not copy, so it is copied by hand.
const IDENTITY_KEYS: [&str; 2] = ["user.name", "user.email"];

/// The branch the store's `HEAD` names once it is made: the one `store-sync` lands the default
/// base in (the checkout's `origin/main`, else `main`), since the manifest setup writes names no
/// `[isolated] base`. A bare clone's `HEAD` is the branch the checkout had out, and the local forge
/// answers `HEAD` as its default branch, which `base-open` opens the build on (D3).
pub const DEFAULT_BASE_BRANCH: &str = "main";

/// Makes zaf's own place from `checkout` under `root`, by default `<zaf home>/isolated/<project>`,
/// and registers its clone in the zaf home's `projects.toml`.
pub fn isolate(checkout: &Path, root: Option<&Path>) -> Result<Isolated, SetupError> {
    isolate_with_home(checkout, root, zaf_home().as_deref())
}

/// [`isolate`] with the zaf home given instead of read from the environment; with none, `root`
/// must be named and nothing is registered.
///
/// Refused ([`SetupError::Isolate`]) when `checkout` is no git checkout, when the root lies inside
/// it, when the root already holds a store or a clone, or when a git or jj step fails. The
/// checkout is only read.
pub fn isolate_with_home(
    checkout: &Path,
    root: Option<&Path>,
    home: Option<&Path>,
) -> Result<Isolated, SetupError> {
    let checkout = checkout_root(checkout)?;
    let project = checkout
        .file_name()
        .map(OsStr::to_os_string)
        .ok_or_else(|| refused(format!("{} names no project", checkout.display())))?;
    let root = match root {
        Some(root) => resolved(root)?,
        None => {
            let home = home.ok_or_else(|| {
                refused("there is no zaf home to hold zaf's place: name it with --root".into())
            })?;
            resolved(&home.join(ISOLATED_DIR).join(&project))?
        }
    };
    if root.starts_with(&checkout) {
        return Err(refused(format!(
            "zaf's place {} lies inside the checkout {}: name a root outside it",
            root.display(),
            checkout.display()
        )));
    }
    let store = root.join(STORE_DIR);
    let repo = root.join(REPO_DIR);
    for made in [&store, &repo] {
        if made.exists() {
            return Err(refused(format!(
                "{} is already there: remove it or name another --root",
                made.display()
            )));
        }
    }
    fs::create_dir_all(&root)?;

    let mut clone_store: Vec<OsString> = ["clone", "--quiet", "--bare", "--local", "--origin"]
        .map(OsString::from)
        .to_vec();
    clone_store.extend([
        SOURCE_REMOTE.into(),
        checkout.clone().into(),
        store.clone().into(),
    ]);
    git(&root, &clone_store)?;
    let head = format!("refs/heads/{DEFAULT_BASE_BRANCH}");
    git(&store, &["symbolic-ref", "HEAD", head.as_str()])?;

    let jj = checkout.join(".jj").is_dir();
    if jj {
        run(
            Command::new("jj")
                .current_dir(&root)
                .args(["git", "clone", "--quiet", "--colocate"])
                .arg(&store)
                .arg(&repo),
            "jj git clone",
        )?;
    } else {
        let mut clone_repo: Vec<OsString> = ["clone", "--quiet", "--origin", ORIGIN_REMOTE]
            .map(OsString::from)
            .to_vec();
        clone_repo.extend([store.clone().into(), repo.clone().into()]);
        git(&root, &clone_repo)?;
    }

    for key in IDENTITY_KEYS {
        let Some(value) = resolved_config(&checkout, key)? else {
            continue;
        };
        // The store too: the local forge's squash merges are committed there (D5).
        for place in [&store, &repo] {
            git(place, &["config", key, &value])?;
        }
        if jj {
            run(
                Command::new("jj")
                    .current_dir(&repo)
                    .args(["config", "set", "--repo", key, &value]),
                "jj config set",
            )?;
        }
    }

    // The exclude comes before the files it names, so none is ever left to be committed.
    exclude(&repo, &[ROOT_FILE, &format!("{PROJECT_DIR}/")])?;
    let copied = copy_instructions(&checkout, &repo)?;
    write_new(&repo.join(ROOT_FILE), &manifest(&project, &checkout, jj))?;

    only_remote(&store, SOURCE_REMOTE, &checkout)?;
    only_remote(&repo, ORIGIN_REMOTE, &store)?;

    if let Some(home) = home {
        Projects::add(home, &repo)?;
    }
    Ok(Isolated {
        root,
        store,
        repo,
        copied,
    })
}

/// Copies the checkout's `CLAUDE.md` and `CLAUDE.local.md`, each the team's repository does not
/// track, to the root of `clone`, and names what it copied.
///
/// A file the checkout tracks comes with the clone, and one the clone tracks is never
/// overwritten. Each copy is named in the clone's `.git/info/exclude` before it is written, so it
/// is never committed. A copy already there is replaced, so an edit in the checkout reaches the
/// clone at the next call.
pub fn copy_instructions(checkout: &Path, clone: &Path) -> io::Result<Vec<RepoPath>> {
    let mut copied = Vec::new();
    for name in INSTRUCTION_FILES {
        let from = checkout.join(name);
        if !from.is_file() || tracks(checkout, name)? || tracks(clone, name)? {
            continue;
        }
        exclude(clone, &[name])?;
        fs::copy(&from, clone.join(name))?;
        copied.push(RepoPath::from(name));
    }
    Ok(copied)
}

/// The instruction files isolated mode copies in from the checkout, at the clone's root.
pub const INSTRUCTION_FILES: [&str; 2] = ["CLAUDE.md", "CLAUDE.local.md"];

/// The clone's exclude file, which names every file zaf put in the clone and never commits.
const EXCLUDE_FILE: &str = ".git/info/exclude";

/// The instruction files copied into `clone`, as paths at its root: each of
/// [`INSTRUCTION_FILES`] that the clone's `.git/info/exclude` names (setup's mark of a copy, D2)
/// and that is there. None for a project that is not isolated, whose exclude names none.
pub fn copied_instructions(clone: &Path) -> Vec<PathBuf> {
    let Ok(exclude) = std::fs::read_to_string(clone.join(EXCLUDE_FILE)) else {
        return Vec::new();
    };
    let excluded: Vec<&str> = exclude.lines().map(excluded_name).collect();
    INSTRUCTION_FILES
        .iter()
        .filter(|name| excluded.contains(name))
        .map(|name| clone.join(name))
        .filter(|path| path.is_file())
        .collect()
}

/// An exclude line as the name it covers at the root: trimmed, its leading `/` dropped.
fn excluded_name(line: &str) -> &str {
    line.trim().trim_start_matches('/')
}

/// Adds to `clone`'s `.git/info/exclude` a line `/<name>` for each of `names` it does not name yet.
fn exclude(clone: &Path, names: &[&str]) -> io::Result<()> {
    let path = clone.join(EXCLUDE_FILE);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let named: Vec<&str> = text.lines().map(excluded_name).collect();
    let mut added = String::new();
    if !text.is_empty() && !text.ends_with('\n') {
        added.push('\n');
    }
    let mut any = false;
    for name in names {
        if !named.contains(name) {
            added.push_str(&format!("/{name}\n"));
            any = true;
        }
    }
    if !any {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?
        .write_all(added.as_bytes())
}

/// Whether the git repository at `dir` tracks `name` at its root.
fn tracks(dir: &Path, name: &str) -> io::Result<bool> {
    let output = git_command(dir)
        .args(["ls-files", "-z", "--", name])
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "git ls-files in {}: {}",
            dir.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(!output.stdout.is_empty())
}

/// The top of the git checkout at `path`, canonical; refused when it is none.
fn checkout_root(path: &Path) -> Result<PathBuf, SetupError> {
    let shown = path.display();
    if !path.is_dir() {
        return Err(refused(format!("{shown} is no folder, so no git checkout")));
    }
    let output = git_command(path)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|error| refused(format!("git cannot run: {error}")))?;
    if !output.status.success() {
        return Err(refused(format!("{shown} is no git checkout")));
    }
    let top = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok(fs::canonicalize(top)?)
}

/// `path` made absolute and canonical as far as it exists: a link or a `..` in a folder that is
/// there is resolved, and the rest, still to be made, is joined on.
fn resolved(path: &Path) -> io::Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let mut rest = Vec::new();
    let mut existing = absolute.as_path();
    while !existing.exists() {
        let (Some(parent), Some(name)) = (existing.parent(), existing.file_name()) else {
            break;
        };
        rest.push(name.to_owned());
        existing = parent;
    }
    let mut out = fs::canonicalize(existing)?;
    out.extend(rest.iter().rev());
    Ok(out)
}

/// The value git resolves for `key` in `dir`, with the user's own config read; none when unset.
fn resolved_config(dir: &Path, key: &str) -> Result<Option<String>, SetupError> {
    let output = git_command(dir)
        .args(["config", "--get", key])
        .output()
        .map_err(|error| refused(format!("git cannot run: {error}")))?;
    match output.status.code() {
        Some(0) => {
            let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            Ok((!value.is_empty()).then_some(value))
        }
        // git config --get: 1 is an unset key.
        Some(1) => Ok(None),
        _ => Err(failed(&format!("git config --get {key}"), &output)),
    }
}

/// Refuses unless the repository at `dir` has exactly one remote, `name`, whose URL is `url` and
/// which has no push URL of its own.
fn only_remote(dir: &Path, name: &str, url: &Path) -> Result<(), SetupError> {
    let listed = git(dir, &["config", "--get-regexp", r"^remote\."])?;
    let wanted_url = url.to_string_lossy();
    let mut found_url = false;
    for line in listed.lines() {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        let Some((remote, setting)) = key
            .strip_prefix("remote.")
            .and_then(|rest| rest.rsplit_once('.'))
        else {
            continue;
        };
        if remote != name || setting.eq_ignore_ascii_case("pushurl") {
            return Err(refused(format!(
                "{} holds a remote setting zaf did not make ({key}): remove {}",
                dir.display(),
                dir.display()
            )));
        }
        if setting.eq_ignore_ascii_case("url") {
            if value != wanted_url {
                return Err(refused(format!(
                    "{}'s remote {name} reaches {value}, not {wanted_url}",
                    dir.display()
                )));
            }
            found_url = true;
        }
    }
    if found_url {
        Ok(())
    } else {
        Err(refused(format!(
            "{} has no remote {name} at {wanted_url}",
            dir.display()
        )))
    }
}

/// The `.zaf.toml` of zaf's clone: the project, its VCS, the local board and forge, the
/// `[isolated]` section naming the checkout, and instances in a clean environment.
fn manifest(project: &OsStr, checkout: &Path, jj: bool) -> String {
    let quoted = |text: &str| toml::Value::String(text.to_owned()).to_string();
    let name = quoted(&project.to_string_lossy());
    let source = quoted(&checkout.to_string_lossy());
    let vcs = if jj { "jj" } else { "git" };
    format!(
        "# zaf's own place for {source}, made by `zaf setup --isolated`. Run zaf from this folder.\n\
         \n\
         [project]\n\
         name = {name}\n\
         \n\
         [vcs]\n\
         kind = \"{vcs}\"\n\
         \n\
         [board]\n\
         kind = \"local\"\n\
         \n\
         [forge]\n\
         kind = \"local\"\n\
         \n\
         [isolated]\n\
         source = {source}\n\
         \n\
         [environment.instances]\n\
         clean = true\n"
    )
}

/// Writes `text` to a new file at `path`; one already there is refused, never overwritten.
fn write_new(path: &Path, text: &str) -> Result<(), SetupError> {
    match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(mut file) => Ok(file.write_all(text.as_bytes())?),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(refused(format!(
            "{} is already there: the team's repository tracks it",
            path.display()
        ))),
        Err(error) => Err(error.into()),
    }
}

/// `git -C <dir>`, with git's own location variables cleared and no prompt; the user's config is
/// read, since the identity is resolved from it.
fn git_command(dir: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir);
    for name in ["GIT_DIR", "GIT_INDEX_FILE", "GIT_WORK_TREE"] {
        command.env_remove(name);
    }
    command.env("GIT_TERMINAL_PROMPT", "0");
    command.env("LC_ALL", "C");
    command
}

/// Runs `git -C <dir> <args>`: its stdout, or a refusal naming the step.
fn git<S: AsRef<OsStr>>(dir: &Path, args: &[S]) -> Result<String, SetupError> {
    let shown: Vec<String> = args
        .iter()
        .map(|arg| arg.as_ref().to_string_lossy().into_owned())
        .collect();
    run(
        git_command(dir).args(args),
        &format!("git {}", shown.join(" ")),
    )
}

/// Runs `command`: its stdout, or a refusal naming `step` with what it said.
fn run(command: &mut Command, step: &str) -> Result<String, SetupError> {
    let output = command
        .output()
        .map_err(|error| refused(format!("{step} cannot run: {error}")))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(failed(step, &output))
    }
}

fn failed(step: &str, output: &Output) -> SetupError {
    refused(format!(
        "{step} failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

fn refused(message: String) -> SetupError {
    SetupError::Isolate(message)
}

#[cfg(test)]
mod tests;
