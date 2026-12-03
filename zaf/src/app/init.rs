//! The questions `zaf setup` asks where a folder has no manifest: write a minimal manifest by asking.
//!
//! Five questions: project name, board kind, board, forge and the check command. Each is a
//! [`Question`], a label, one line on what it means and the default a blank answer takes (the
//! folder's name, the board kind the origin suggests, the `owner/name` of the git remote `origin`,
//! and no check command); [`questions`] lists them and the caller's drawer shows each as it likes.
//!
//! The board kind is asked on every origin and offers all four (0.6.1 D4): `github-issues`,
//! `github-projects`, `forgejo-issues` and `local`. Its answer decides what follows it: `local`
//! asks no repository and no token; `github-projects` asks the Project's number too; and
//! `forgejo-issues` asks the board's address, unless the origin is a Forgejo instance, whose
//! address the forge question finds. The
//! written manifest also carries the standard values a tick needs: the claude runner, the
//! roles the phase actions run as, the review steps, the phase lists, the pack's tag, the
//! tools the actions need (`[requires]`) and the merge commands no instance may run
//! (`[forbidden]`, so a merge goes through `slice-merge` alone).
//!
//! A GitHub `origin`, or none, writes GitHub's forge and offers `github-issues`. Any other
//! `origin` is taken for a Forgejo instance: one more question, the forge's address, follows the
//! forge, offering as its default the first of a short list of candidates built from the remote's
//! host that answers `GET /api/v1/version` (the probe is handed in, so this module reaches no
//! network itself); the manifest then names the forge kind `forgejo` with that `url`, the `repo`
//! and `token_env = "FORGEJO_TOKEN"`, offers `forgejo-issues` for the board, and leaves out what
//! only makes sense on GitHub (`gh`, unless the board chosen is GitHub's).

use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::app::profile::ProfileError;
use crate::manifest::{
    BoardKind, ForgeUrl, Manifest, ManifestError, ProjectFiles, ROOT_FILE, RepoName,
};

/// The file `init` writes.
pub const MANIFEST_FILE: &str = ROOT_FILE;

/// Why no manifest was written.
#[derive(Debug, thiserror::Error)]
pub enum InitError {
    /// A manifest is already there; init never overwrites one.
    #[error("{0} already exists; edit it instead")]
    Exists(PathBuf),
    /// A required answer was left blank.
    #[error("{0} is required")]
    Blank(&'static str),
    /// The input ended before every question was answered.
    #[error("input ended before `{0}` was answered")]
    Closed(&'static str),
    /// An answer is not one the question takes; nothing was written.
    #[error("{label}: `{answer}` is not {wanted}")]
    Answer {
        /// The question answered.
        label: &'static str,
        /// What was typed.
        answer: String,
        /// What the question takes.
        wanted: String,
    },
    /// The answers make a manifest that does not load; nothing was written.
    #[error(transparent)]
    Invalid(#[from] ManifestError),
    /// The folder is no repository: neither `.jj` nor `.git` is there; nothing was asked.
    #[error("{0} is not a repository; run `git init` or `jj git init` first")]
    NoRepository(PathBuf),
    /// The marketplace's current pack tag could not be learned; nothing was written.
    #[error("the pack's current tag: {0}")]
    Pack(#[from] ProfileError),
    /// Reading the answers or writing the file failed.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// One question init asks: what it is called, what it means and the answer a blank line takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The name the question goes by, also what a refusal names.
    pub label: &'static str,
    /// One line on what the answer is for.
    pub meaning: String,
    /// What a blank answer takes.
    pub default: Option<String>,
    /// Whether a blank answer with no default is refused; the check command may be blank.
    pub required: bool,
}

impl Question {
    /// The question as plain text: its label padded to 14 and its meaning on one line, then the
    /// prompt `  › ` with the default in brackets when there is one.
    pub fn plain(&self) -> String {
        let default = self
            .default
            .as_deref()
            .map_or_else(String::new, |default| format!("[{default}] "));
        format!("  {:<14} {}\n  › {default}", self.label, self.meaning)
    }
}

/// How a question is shown before its answer is read: the whole text, prompt included.
pub type Draw<'a> = &'a dyn Fn(&Question) -> String;

/// The kind of repository a folder holds, as init writes it to `[vcs] kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Repository {
    Jj,
    Git,
}

impl Repository {
    /// `.jj` first (a colocated repository has both and is jj), then a `.git` folder or file;
    /// none for a folder that is neither.
    fn of(dir: &Path) -> Option<Self> {
        if dir.join(".jj").is_dir() {
            Some(Self::Jj)
        } else if dir.join(".git").exists() {
            Some(Self::Git)
        } else {
            None
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Jj => "jj",
            Self::Git => "git",
        }
    }
}

/// What the folder and its `origin` say init can offer.
struct Facts {
    folder: Option<String>,
    origin: Origin,
}

impl Facts {
    fn of(dir: &Path) -> Self {
        Self {
            folder: folder_name(dir),
            origin: origin_of(dir),
        }
    }

    /// The `owner/name` the remote names, when it names one.
    fn remote(&self) -> Option<String> {
        match &self.origin {
            Origin::Github(repo) => Some(repo.clone()),
            Origin::Other(other) => Some(other.repo().to_string()),
            Origin::None => None,
        }
    }

    /// Whether the origin is taken for a Forgejo instance.
    fn forgejo(&self) -> bool {
        matches!(self.origin, Origin::Other(_))
    }

    /// The board kind a blank answer takes: the origin's own issues.
    fn default_kind(&self) -> BoardKind {
        if self.forgejo() {
            BoardKind::ForgejoIssues
        } else {
            BoardKind::GithubIssues
        }
    }

    fn name(&self) -> Question {
        Question {
            label: "Project name",
            meaning: "what zaf calls this project".to_owned(),
            default: self.folder.clone(),
            required: true,
        }
    }

    fn kind(&self) -> Question {
        let kinds: Vec<String> = BOARD_KINDS.iter().map(ToString::to_string).collect();
        Question {
            label: "Board kind",
            meaning: format!("how your tickets are kept: {}", kinds.join(", ")),
            default: Some(self.default_kind().to_string()),
            required: true,
        }
    }

    /// The board's repository, for every kind but `local`, which has none.
    fn board(&self, kind: BoardKind) -> Option<Question> {
        let issues = match kind {
            BoardKind::GithubIssues => "GitHub issues",
            BoardKind::GithubProjects => "GitHub issues, on a Project,",
            BoardKind::ForgejoIssues => "Forgejo issues",
            BoardKind::Local => return None,
        };
        Some(Question {
            label: "Board",
            meaning: format!("where your tickets live: {issues} of owner/name"),
            default: self.remote(),
            required: true,
        })
    }

    /// The questions that follow the board's repository for `kind`: a Project's number, or a
    /// Forgejo board's address when the forge question will not find it.
    fn board_details(&self, kind: BoardKind) -> Vec<Question> {
        match kind {
            BoardKind::GithubProjects => vec![Question {
                label: "Board project",
                meaning: "the GitHub Project's number among its owner's projects".to_owned(),
                default: None,
                required: true,
            }],
            BoardKind::ForgejoIssues if !self.forgejo() => vec![Question {
                label: "Board address",
                meaning: "where the board's Forgejo answers: its base address, \
                          e.g. https://forge.example"
                    .to_owned(),
                default: None,
                required: true,
            }],
            _ => Vec::new(),
        }
    }

    fn forge(&self) -> Question {
        Question {
            label: "Forge",
            meaning: "where pull requests open: owner/name".to_owned(),
            default: self.remote(),
            required: true,
        }
    }

    fn forge_address(&self) -> Option<Question> {
        self.forgejo().then(|| Question {
            label: "Forge address",
            meaning: "where the forge answers: its base address, e.g. https://forge.example"
                .to_owned(),
            default: None,
            required: true,
        })
    }

    fn check(&self) -> Question {
        Question {
            label: "Check command",
            meaning: "the command that proves the code is good, e.g. cargo test (empty: none)"
                .to_owned(),
            default: None,
            required: false,
        }
    }

    /// The questions asked when the board kind takes its default.
    fn list(&self) -> Vec<Question> {
        let kind = self.default_kind();
        let mut list = vec![self.name(), self.kind()];
        list.extend(self.board(kind));
        list.extend(self.board_details(kind));
        list.push(self.forge());
        list.extend(self.forge_address());
        list.push(self.check());
        list
    }
}

/// The board kinds setup offers, in the order it lists them: all four (0.6.1 D4).
const BOARD_KINDS: [BoardKind; 4] = [
    BoardKind::GithubIssues,
    BoardKind::GithubProjects,
    BoardKind::ForgejoIssues,
    BoardKind::Local,
];

/// The board kind `answer` names, its case ignored; refused naming the four otherwise.
fn board_kind(label: &'static str, answer: String) -> Result<BoardKind, InitError> {
    BOARD_KINDS
        .into_iter()
        .find(|kind| kind.to_string().eq_ignore_ascii_case(&answer))
        .ok_or_else(|| InitError::Answer {
            label,
            answer,
            wanted: format!(
                "one of {}",
                BOARD_KINDS.map(|kind| kind.to_string()).join(", ")
            ),
        })
}

/// The board as answered, ready to be written as `[board]`.
enum Board {
    /// `github-issues` of a repository.
    Issues { repo: String },
    /// `github-projects`: a repository's issues on the Project numbered `project`.
    Projects { repo: String, project: u64 },
    /// `forgejo-issues` of a repository on the instance at `url`.
    Forgejo { repo: String, url: String },
    /// `local`: files under the state folder, with no repository and no token.
    Local,
}

impl Board {
    /// The `[board]` section, its trailing blank line included.
    fn section(&self) -> String {
        match self {
            Self::Issues { repo } => {
                format!(
                    "[board]\nkind = \"github-issues\"\nrepo = {}\n",
                    quoted(repo)
                )
            }
            Self::Projects { repo, project } => format!(
                "[board]\nkind = \"github-projects\"\nrepo = {}\nproject = {project}\n",
                quoted(repo)
            ),
            Self::Forgejo { repo, url } => format!(
                "[board]\nkind = \"forgejo-issues\"\nurl = {}\nrepo = {}\n\
                 token_env = \"{TOKEN_ENV}\"\n",
                quoted(url),
                quoted(repo)
            ),
            Self::Local => "[board]\nkind = \"local\"\n".to_owned(),
        }
    }

    /// Whether the board is reached through `gh`.
    fn github(&self) -> bool {
        matches!(self, Self::Issues { .. } | Self::Projects { .. })
    }
}

/// The questions `init` asks in `dir` when the board kind takes its default, in order, with the
/// defaults known before any answer: a GitHub origin, or none, gives five; any other origin gives
/// six, the forge's address among them with no default (finding one asks the network, which only
/// [`init_with_home`] does). With no `origin` the forge question has none either: it takes the
/// board's answer.
pub fn questions(dir: &Path) -> Vec<Question> {
    Facts::of(dir).list()
}

/// Shows `question`, reads one line and returns it trimmed, or the default on a blank one; a
/// blank one with no default is refused naming the question when it is required.
fn put(
    input: &mut dyn BufRead,
    output: &mut dyn Write,
    draw: Draw<'_>,
    question: &Question,
) -> Result<String, InitError> {
    write!(output, "{}", draw(question))?;
    output.flush()?;
    let mut line = String::new();
    if input.read_line(&mut line)? == 0 {
        return Err(InitError::Closed(question.label));
    }
    let answer = line.trim();
    match (answer.is_empty(), &question.default) {
        (false, _) => Ok(answer.to_owned()),
        (true, Some(default)) => Ok(default.clone()),
        (true, None) if question.required => Err(InitError::Blank(question.label)),
        (true, None) => Ok(String::new()),
    }
}

/// The board the answers name: `repo` is the board question's answer (none for `local`),
/// `details` the answers to [`Facts::board_details`] and `forge_url` the forge's address, which a
/// Forgejo board on a Forgejo origin shares. A Project number that is not one is refused.
fn answered_board(
    kind: BoardKind,
    repo: Option<String>,
    details: Vec<(&'static str, String)>,
    forge_url: Option<&str>,
) -> Result<Board, InitError> {
    let repo = || {
        repo.clone()
            .expect("every kind but local asks its repository")
    };
    let detail = details.into_iter().next();
    Ok(match kind {
        BoardKind::GithubIssues => Board::Issues { repo: repo() },
        BoardKind::GithubProjects => {
            let (label, answer) = detail.expect("a Project board asks its number");
            let project = answer.parse::<u64>().map_err(|_| InitError::Answer {
                label,
                answer: answer.clone(),
                wanted: "a Project's number".to_owned(),
            })?;
            Board::Projects {
                repo: repo(),
                project,
            }
        }
        BoardKind::ForgejoIssues => {
            let url = match &detail {
                Some((_, answer)) => answer.trim_end_matches('/'),
                None => forge_url.expect("a Forgejo origin asks the forge's address"),
            };
            Board::Forgejo {
                repo: repo(),
                url: url.to_owned(),
            }
        }
        BoardKind::Local => Board::Local,
    })
}

/// How a Forgejo instance is reached from a remote's address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    /// The remote's host, without user or port.
    host: String,
    /// The scheme and port the remote itself uses when it is an http(s) remote.
    http: Option<(String, Option<u16>)>,
    /// The repository the remote names.
    repo: RepoName,
}

impl Remote {
    /// The `owner/name` the remote names.
    pub fn repo(&self) -> &RepoName {
        &self.repo
    }

    /// The host the remote names.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The base URLs a Forgejo instance on this remote's host may answer at, most likely first:
    /// the remote's own scheme, host and port when it is an http(s) remote, then `https://<host>`,
    /// `http://<host>:3000` and `http://<host>`; none twice.
    pub fn candidates(&self) -> Vec<ForgeUrl> {
        let host = &self.host;
        let mut urls = Vec::new();
        if let Some((scheme, port)) = &self.http {
            urls.push(match port {
                Some(port) => format!("{scheme}://{host}:{port}"),
                None => format!("{scheme}://{host}"),
            });
        }
        urls.push(format!("https://{host}"));
        urls.push(format!("http://{host}:3000"));
        urls.push(format!("http://{host}"));
        let mut seen: Vec<String> = Vec::new();
        for url in urls {
            if !seen.contains(&url) {
                seen.push(url);
            }
        }
        seen.into_iter().map(ForgeUrl::from).collect()
    }
}

/// What the git remote `origin` says about the forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// No `origin`, or one that names no repository on a host.
    None,
    /// A GitHub repository, as `owner/name`.
    Github(String),
    /// Any other host: taken for a Forgejo instance.
    Other(Remote),
}

/// Reads a remote URL: GitHub ones as before, any other ssh, scp-like or http(s) address as a
/// [`Remote`] naming `owner/name`, with or without `.git`.
pub fn parse_origin(url: &str) -> Origin {
    if let Some(repo) = github_repo(url) {
        return Origin::Github(repo);
    }
    match other_remote(url) {
        Some(remote) if !remote.host.eq_ignore_ascii_case("github.com") => Origin::Other(remote),
        _ => Origin::None,
    }
}

/// `host[:port]` of an authority without its user part: the host, and the port when it is one.
fn host_and_port(authority: &str) -> Option<(String, Option<u16>)> {
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port.parse::<u16>().ok()?)),
        None => (authority, None),
    };
    let valid = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    valid.then(|| (host.to_owned(), port))
}

/// `owner/name` of a path such as `/zuri/ways.git`: exactly two parts.
fn two_part_repo(path: &str) -> Option<RepoName> {
    let path = path.trim().trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    let valid =
        |part: &str| !part.is_empty() && !part.contains('/') && !part.contains(char::is_whitespace);
    (valid(owner) && valid(name)).then(|| RepoName::from(format!("{owner}/{name}")))
}

fn other_remote(url: &str) -> Option<Remote> {
    let url = url.trim();
    if let Some((scheme, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_once('/')?;
        let (host, port) = host_and_port(authority)?;
        let http = matches!(scheme, "http" | "https").then(|| (scheme.to_owned(), port));
        if http.is_none() && !matches!(scheme, "ssh" | "git" | "git+ssh" | "ssh+git") {
            return None;
        }
        return Some(Remote {
            host,
            http,
            repo: two_part_repo(path)?,
        });
    }
    // scp-like: [user@]host:owner/name
    let (authority, path) = url.split_once(':')?;
    if authority.contains('/') || path.starts_with("//") {
        return None;
    }
    let (host, port) = host_and_port(authority)?;
    if port.is_some() {
        return None;
    }
    Some(Remote {
        host,
        http: None,
        repo: two_part_repo(path)?,
    })
}

/// The `owner/name` of a GitHub remote URL, ssh or https; none for any other.
fn github_repo(url: &str) -> Option<String> {
    let url = url.trim();
    let path = [
        "git@github.com:",
        "ssh://git@github.com/",
        "git://github.com/",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix))
    .or_else(|| {
        let rest = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))?;
        let rest = rest.split_once('@').map_or(rest, |(_, host)| host);
        rest.strip_prefix("github.com/")
    })?;
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    let valid =
        |part: &str| !part.is_empty() && !part.contains('/') && !part.contains(char::is_whitespace);
    (valid(owner) && valid(name)).then(|| format!("{owner}/{name}"))
}

/// What the git remote `origin` of `dir` says; [`Origin::None`] without git or a remote.
fn origin_of(dir: &Path) -> Origin {
    let out = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(dir)
        .output();
    match out {
        Ok(out) if out.status.success() => parse_origin(&String::from_utf8_lossy(&out.stdout)),
        _ => Origin::None,
    }
}

/// The folder's name, when it has one that is text.
fn folder_name(dir: &Path) -> Option<String> {
    dir.file_name()?.to_str().map(str::to_owned)
}

fn quoted(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

/// Learns the marketplace's current pack tag, such as `teams-v2.0.0`; called once, after the
/// answers are in and before anything is written.
pub type LearnTag<'a> = &'a mut dyn FnMut() -> Result<String, ProfileError>;

/// The standard values every new project's manifest carries after its own sections: ways'
/// runner command and timeout, the roles the phase actions and `review-epic` run as, the review
/// steps and the phase lists. `[pack] tag` follows them.
const STANDARD: &str = r#"
[runners.claude]
command = "claude -p {prompt} --model {model} --add-dir {root}"
timeout_minutes = 45

[roles.programmer]
model = "sonnet"
effort = "high"
profile = "lean"
turns = 150

[roles.implement]
model = "sonnet"
effort = "high"
profile = "lean"
turns = 150

[roles.fix]
model = "sonnet"
effort = "high"
profile = "lean"
turns = 150

[roles.merge]
model = "sonnet"
effort = "high"
profile = "lean"
turns = 1

[roles.release]
model = "opus"
effort = "xhigh"
profile = "build"
turns = 200

[roles.designer]
model = "opus"
effort = "xhigh"
profile = "build"
turns = 200

[check.pr]
steps = ["ci"]

[phases]
Task = ["implement", "ci", "review", "merge"]
Bug = ["implement", "ci", "review", "merge"]
"#;

/// The denies of a GitHub project: `gh pr merge` and `jj git push` are denied.
const GITHUB_TOOLS: &str = r#"
[forbidden]
commands = [
  "gh pr merge",
  "jj git push",
  "zaf forge merge",
  "zaf do pr-merge",
  "zaf do --tier machine pr-merge",
]
"#;

/// The denies of a Forgejo project: `jj git push` and the merges are denied.
const FORGEJO_TOOLS: &str = r#"
[forbidden]
commands = [
  "jj git push",
  "zaf forge merge",
  "zaf do pr-merge",
  "zaf do --tier machine pr-merge",
]
"#;

/// The tools the actions need: `jj` for a jj project only (install.sh checks git), and `gh` for
/// a GitHub one.
fn requires(repository: Repository, github: bool) -> String {
    let mut text = String::from("\n[requires]\n");
    if repository == Repository::Jj {
        text.push_str("jj = \"*\"\n");
    }
    if github {
        text.push_str("gh = \"*\"\n");
    }
    text
}

/// The variable a Forgejo project's token is read from.
const TOKEN_ENV: &str = "FORGEJO_TOKEN";

/// Whether a candidate base URL answers as a Forgejo or Gitea instance; called in the order of
/// [`Remote::candidates`], and it must not wait long on any one.
pub type ProbeForge<'a> = &'a mut dyn FnMut(&ForgeUrl) -> bool;

/// Writes `<dir>/.zaf.toml` from answers read on `input`, prompting on `output`;
/// returns the file's path. Refuses, before asking anything, when `dir` holds any manifest
/// file. `learn_tag` gives `[pack] tag`; no instance is probed, so a remote that is not GitHub's
/// leaves `forge url` with no default. See [`init_with_home`] to leave the zaf home's own
/// `config.toml` out of that check.
pub fn init(
    dir: &Path,
    learn_tag: LearnTag<'_>,
    input: &mut dyn BufRead,
    output: &mut dyn Write,
) -> Result<PathBuf, InitError> {
    init_with_home(
        dir,
        None,
        learn_tag,
        &mut |_| false,
        &Question::plain,
        input,
        output,
    )
}

/// [`init`] knowing the zaf `home`: when `dir/.zaf` is the zaf home, its `config.toml` is the
/// machine's, not a project manifest, and does not make init refuse. Each question is shown as
/// `draw` says.
pub fn init_with_home(
    dir: &Path,
    home: Option<&Path>,
    learn_tag: LearnTag<'_>,
    probe: ProbeForge<'_>,
    draw: Draw<'_>,
    input: &mut dyn BufRead,
    output: &mut dyn Write,
) -> Result<PathBuf, InitError> {
    let path = dir.join(MANIFEST_FILE);
    let found = ProjectFiles::find(dir, home);
    if let Some(existing) = found.root.or(found.folder).or(found.legacy) {
        return Err(InitError::Exists(existing));
    }
    let repository =
        Repository::of(dir).ok_or_else(|| InitError::NoRepository(dir.to_path_buf()))?;
    let facts = Facts::of(dir);
    let mut ask = |question: &Question| put(input, output, draw, question);
    let name = ask(&facts.name())?;
    let kind_question = facts.kind();
    let kind = board_kind(kind_question.label, ask(&kind_question)?)?;
    let repo = facts
        .board(kind)
        .map(|question| ask(&question))
        .transpose()?;
    let mut details = Vec::new();
    for question in facts.board_details(kind) {
        details.push((question.label, ask(&question)?));
    }
    let mut forge_question = facts.forge();
    if forge_question.default.is_none() {
        forge_question.default = repo.clone();
    }
    let forge = ask(&forge_question)?;
    let url = match (&facts.origin, facts.forge_address()) {
        (Origin::Other(other), Some(mut address)) => {
            writeln!(output, "looking for a Forgejo instance on {}", other.host())?;
            let found = other
                .candidates()
                .into_iter()
                .find(|candidate| probe(candidate));
            address.default = found.as_ref().map(|found| found.as_str().to_owned());
            let url = put(input, output, draw, &address)?;
            Some(url.trim_end_matches('/').to_owned())
        }
        _ => None,
    };
    let gate = put(input, output, draw, &facts.check())?;
    let board = answered_board(kind, repo, details, url.as_deref())?;

    let vcs = repository.kind();
    let forge_section = match &url {
        Some(url) => format!(
            "[forge]\nkind = \"forgejo\"\nurl = {}\nrepo = {}\ntoken_env = \"{TOKEN_ENV}\"\n",
            quoted(url),
            quoted(&forge),
        ),
        None => format!("[forge]\nkind = \"github\"\nrepo = {}\n", quoted(&forge)),
    };
    let mut text = format!(
        "[project]\nname = {}\n\n{}\n[vcs]\nkind = \"{vcs}\"\n\n{forge_section}",
        quoted(&name),
        board.section(),
    );
    if !gate.is_empty() {
        text.push_str(&format!("\n[gate]\nfull = {}\n", quoted(&gate)));
    }
    text.push_str(STANDARD);
    text.push_str(&requires(repository, url.is_none() || board.github()));
    text.push_str(if url.is_some() {
        FORGEJO_TOOLS
    } else {
        GITHUB_TOOLS
    });
    text.push_str(&format!("\n[pack]\ntag = {}\n", quoted(&learn_tag()?)));
    text.parse::<Manifest>()?;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| match error.kind() {
            io::ErrorKind::AlreadyExists => InitError::Exists(path.clone()),
            _ => InitError::Io(error),
        })?;
    file.write_all(text.as_bytes())?;
    Ok(path)
}

#[cfg(test)]
mod tests;
