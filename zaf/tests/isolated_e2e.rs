//! Isolated mode end to end (0.6.1 D2 to D7, D17): a scratch checkout whose `origin` is a bare
//! team repository; `zaf setup --isolated` makes zaf's own place from it; a fake epic of one task,
//! filed on the local board, is built by the scheduler (`zaf spawn --watch`) with a fake runner as
//! the programmer, through the local forge and the local CI, with the teams pack's own actions;
//! and the release delivers. The team's remote is as it was, and the checkout has one new branch,
//! `feature/<v>`, holding the programmer's change and none of zaf's files.
//!
//! Only fakes stand in: the runner line is a script that edits one file, and a stand-in `claude`
//! takes `zaf profile init`'s registration of zaf's MCP server. No `gh`, `jj`, `curl` or real
//! `claude` is on the search path, as on CI, so no forge or network is reached; git and the built
//! `zaf` do the rest.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

mod common;
use common::{Running, outcome};

use zaf::composition::Composition;
use zaf::domain::{
    CHALLENGER_ROLE, Instance, NewEpic, NewTask, Signature, TicketState, TicketType, with_release,
};

const VERSION: &str = "1.0.0";
const BRANCH: &str = "feature/1.0.0";

/// How long the whole build may take: a few ticks, each phase a process of its own. It stays
/// under the gate's per-test limit (nextest ends a test at three minutes, `.config/nextest.toml`),
/// so a build that stalls fails here, with the scheduler's output and the phase runs to show.
const BUILD_PATIENCE: Duration = Duration::from_secs(150);

/// How often the test asks the scheduler for a tick (`.zaf/tick.request`). A local CI run that
/// ends asks for none, so without these a gate still running when its tick gathers would be read
/// only at the next timer tick, a minute later (`[spawn] tick_minutes = 1`).
const TICK_ASK: Duration = Duration::from_secs(2);

/// The fake runner: the programmer, started by `zaf launch` in the task's workspace (`{root}`),
/// adds one line to `feature.txt` there and leaves the commit to `slice-pr`.
const PROGRAMMER: &str =
    "#!/bin/sh\nset -eu\necho \"the programmer's change\" >> \"$1/feature.txt\"\n";

const TASK_BODY: &str = "Goal: The project gains its feature file.\n\
    Owned paths: feature.txt\n\
    Interfaces: none\n\
    Design pages: none\n\
    Architecture: none\n\
    Acceptance:\n  - feature.txt holds the programmer's line\n\
    Tests: none\n\
    Security trigger: no\n\
    Model: sonnet\n\
    Size: S\n\
    Blocked by: none\n";

/// The stand-in `claude`: `zaf profile init` registers zaf's MCP server in each profile with
/// `claude mcp add-json` and reads it back with `claude mcp get zaf`; any other call fails, named.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
set -eu
case "$*" in
    "mcp add-json"*)
        mkdir -p "$CLAUDE_CONFIG_DIR"; : > "$CLAUDE_CONFIG_DIR/.fake-mcp" ;;
    "mcp get zaf")
        if [ -e "${CLAUDE_CONFIG_DIR:-/nonexistent}/.fake-mcp" ]; then
            printf 'zaf:\n  Scope: User config (available in all your projects)\n  Status: Connected\n  Type: stdio\n  Command: zaf\n  Args: mcp\n  Environment:\n\n'
        else
            echo "No MCP server found with name: zaf" >&2; exit 1
        fi ;;
    *) echo "fake claude: $*" >&2; exit 1 ;;
esac
"#;

/// The tools the test's search path leaves out: an isolated build of a git checkout needs none
/// of them, and CI has no `claude`.
const HIDDEN: [&str; 4] = ["gh", "jj", "claude", "curl"];

fn executable(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, text).expect("write");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("mode");
}

/// The scratch scene: the team's bare repository, its checkout, zaf's home, the user's home
/// every process of the test reads (`HOME`, with git's own configuration in it) and the folder
/// of tools zaf's search path holds.
struct Scene {
    temp: tempfile::TempDir,
    team: PathBuf,
    checkout: PathBuf,
    home: PathBuf,
    user: PathBuf,
    place: PathBuf,
    bin: PathBuf,
}

impl Scene {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temp dir");
        let path = |name: &str| temp.path().join(name);
        let scene = Self {
            team: path("team.git"),
            checkout: path("project"),
            home: path("zaf-home"),
            user: path("user-home"),
            place: path("place"),
            bin: path("bin"),
            temp,
        };
        for dir in [&scene.home, &scene.user, &scene.bin] {
            fs::create_dir_all(dir).expect("folder");
        }
        // The stand-in `claude`, then every tool the machine offers but the hidden ones.
        executable(&scene.bin.join("claude"), FAKE_CLAUDE);
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        for dir in std::env::split_paths(&inherited) {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                if !HIDDEN.contains(&name.to_string_lossy().as_ref()) {
                    // The first folder on the path wins, as it would in a search.
                    let _ = std::os::unix::fs::symlink(entry.path(), scene.bin.join(&name));
                }
            }
        }
        fs::write(
            scene.user.join(".gitconfig"),
            "[user]\n\tname = Test Author\n\temail = author@example.com\n\
             [init]\n\tdefaultBranch = main\n",
        )
        .expect("gitconfig");
        scene
    }

    /// The repository the scheduler builds in: zaf's clone.
    fn repo(&self) -> PathBuf {
        self.place.join("repo")
    }

    /// Runs `git` in `dir` under the test's own configuration; its stdout, trimmed.
    fn git(&self, dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("HOME", &self.user)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .expect("git");
        assert!(
            output.status.success(),
            "git {args:?} in {}: {}",
            dir.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// Every ref of a repository and the commit it is at, one per line.
    fn refs(&self, dir: &Path) -> Vec<String> {
        self.git(dir, &["for-each-ref", "--format=%(refname) %(objectname)"])
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The built `zaf` in `dir`, with the scene's homes, a search path of the built binary's
    /// folder and the scene's tools, and no caller's zaf state.
    fn zaf(&self, dir: &Path, args: &[&str]) -> Command {
        let built = Path::new(env!("CARGO_BIN_EXE_zaf"))
            .parent()
            .expect("the binary's folder")
            .to_owned();
        let search = std::env::join_paths([built, self.bin.clone()]).expect("search path");
        let mut command = Command::new(env!("CARGO_BIN_EXE_zaf"));
        command
            .args(args)
            .current_dir(dir)
            .env("PATH", search)
            .env("HOME", &self.user)
            .env("ZAF_HOME", &self.home)
            .env("CLAUDE_CONFIG_DIR", self.user.join(".claude"))
            .env("GIT_CONFIG_NOSYSTEM", "1");
        for var in [
            "ZAF_INSTANCE",
            "ZAF_VERSION",
            "ZAF_VCS",
            "ZAF_ROOT",
            "ZAF_STATE",
            "ZAF_WORKSPACES",
            "ZAF_ACTION",
            "ZAF_DEPTH",
            "ZAF_ACTION_CHAIN",
            "ZAF_ACTION_LOG",
            "ZAF_RUN",
            "ZAF_KEY",
            "ZAF_BROKER",
            "CLAUDECODE",
            "CLAUDE_PROJECT_DIR",
            "GIT_DIR",
            "GIT_WORK_TREE",
        ] {
            command.env_remove(var);
        }
        command
    }

    /// The team: a bare repository and a checkout whose `origin` it is, `main` pushed, and an
    /// instruction file the team does not track.
    fn team_project(&self) {
        let temp = self.temp.path();
        self.git(temp, &["init", "-q", "--bare", "team.git"]);
        self.git(temp, &["init", "-q", "project"]);
        fs::write(self.checkout.join("feature.txt"), "first\n").expect("file");
        self.git(&self.checkout, &["add", "feature.txt"]);
        self.git(&self.checkout, &["commit", "-qm", "Start the project"]);
        self.git(
            &self.checkout,
            &["remote", "add", "origin", &self.team.to_string_lossy()],
        );
        self.git(&self.checkout, &["push", "-q", "origin", "main"]);
        // `origin/main` is the base zaf takes, as of this fetch.
        self.git(&self.checkout, &["fetch", "-q", "origin"]);
        fs::write(
            self.checkout.join("CLAUDE.md"),
            "# The team's instructions\n",
        )
        .expect("file");
    }

    /// `zaf setup --isolated <checkout> --root <place>`, then what setup leaves to the Engineer:
    /// the manifest's build settings, the pack's actions, the signed papers and the profiles.
    fn isolate(&self) {
        let (code, stdout, stderr) = outcome(
            &self
                .zaf(
                    self.temp.path(),
                    &[
                        "setup",
                        "--isolated",
                        &self.checkout.to_string_lossy(),
                        "--root",
                        &self.place.to_string_lossy(),
                    ],
                )
                .output()
                .expect("zaf setup --isolated"),
        );
        assert_eq!(code, 0, "setup --isolated:\n{stdout}{stderr}");
        let repo = self.repo();

        let programmer = self.temp.path().join("programmer");
        executable(&programmer, PROGRAMMER);
        let manifest = repo.join(".zaf.toml");
        let made = fs::read_to_string(&manifest).expect("setup's manifest");
        let runner = toml::Value::String(format!("{} {{root}}", programmer.display()));
        fs::write(
            &manifest,
            format!(
                "{made}\n\
                 [branches]\nintegration = \"feature/{{version}}\"\ntask = \"feature/{{version}}-{{epic}}-{{task}}\"\n\n\
                 [gate]\nfull = \"grep -q \\\"the programmer's change\\\" feature.txt\"\n\n\
                 [phases]\nTask = [\"implement\", \"ci\", \"review\", \"merge\"]\n\n\
                 [spawn]\ntick_minutes = 1\n\n\
                 [runners.claude]\ncommand = {runner}\n\n\
                 [roles.implement]\nmodel = \"sonnet\"\neffort = \"high\"\nprofile = \"build\"\nturns = 5\n"
            ),
        )
        .expect("manifest");

        // The pack's actions, as `zaf setup` installs them.
        let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/teams/actions");
        for entry in fs::read_dir(&shipped).expect("the pack's actions") {
            let entry = entry.expect("entry");
            let text = fs::read_to_string(entry.path()).expect("the shipped action");
            executable(&repo.join(".zaf/actions").join(entry.file_name()), &text);
        }

        // The release's papers, signed, in the excluded `.zaf/` (D3).
        let papers = repo.join(".zaf/releases").join(VERSION);
        fs::create_dir_all(&papers).expect("papers");
        for (name, body) in [
            ("objectives.md", "# Objectives\n"),
            ("design.md", "# Design\n"),
        ] {
            fs::write(
                papers.join(name),
                zaf::domain::DocumentSignature::sign(body, SystemTime::UNIX_EPOCH),
            )
            .expect("paper");
        }

        let (code, stdout, stderr) = outcome(
            &self
                .zaf(&repo, &["profile", "init"])
                .output()
                .expect("zaf profile init"),
        );
        assert_eq!(code, 0, "profile init:\n{stdout}{stderr}");
    }

    /// The fake epic on the local board: signed and challenged, of release [`VERSION`], with one
    /// ready task.
    fn file_epic(&self) {
        let composition =
            Composition::load_with_home(&self.repo(), Some(&self.home)).expect("the project loads");
        let board = composition.board().expect("the local board opens");
        let body = with_release(VERSION, "The project gains its feature file.");
        let epic = board
            .file_epic(&NewEpic {
                title: "The feature file".into(),
                body: body.as_str().into(),
            })
            .expect("the epic is filed");
        board
            .sign(
                epic,
                &Signature::of(&body.as_str().into(), SystemTime::now()),
            )
            .expect("the epic is signed");
        let challenger = Instance {
            role: CHALLENGER_ROLE.into(),
            epic,
            number: 1.into(),
        };
        board
            .report(epic, &challenger, "pass")
            .expect("the challenger reports");
        board
            .file_task(&NewTask {
                epic,
                title: "Add the programmer's line to feature.txt".into(),
                body: TASK_BODY.into(),
                state: TicketState::Ready,
                group: None,
                kind: TicketType::task(),
            })
            .expect("the task is filed");
    }

    /// Waits for the checkout to have `refs/heads/<BRANCH>`, failing with what the scheduler said
    /// and its log past [`BUILD_PATIENCE`].
    fn await_delivery(&self, scheduler: &Running) {
        let deadline = Instant::now() + BUILD_PATIENCE;
        let mut asked = Instant::now();
        let wanted = format!("refs/heads/{BRANCH} ");
        while !self
            .refs(&self.checkout)
            .iter()
            .any(|line| line.starts_with(&wanted))
        {
            // A question is the build stopping for the Engineer: nothing comes after it.
            let stopped = scheduler.stdout().contains("waiting on you");
            assert!(
                Instant::now() < deadline && !stopped,
                "nothing was delivered:\n--- stdout\n{}\n--- stderr\n{}\n--- phase runs\n{}",
                scheduler.stdout(),
                scheduler.stderr(),
                self.phase_runs()
            );
            if asked.elapsed() >= TICK_ASK {
                self.ask_for_tick();
                asked = Instant::now();
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// Asks the scheduler for a tick as a verb does: one line added to `.zaf/tick.request`, which
    /// the next look serves and clears.
    fn ask_for_tick(&self) {
        let mut request = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.repo().join(".zaf/tick.request"))
            .expect("the tick request");
        writeln!(request, "2027-01-15T08:00:00Z isolated e2e").expect("ask for a tick");
    }

    /// Every file of every phase run, for a failure to show.
    fn phase_runs(&self) -> String {
        let dir = self.repo().join(".zaf").join(zaf::app::actions::PHASES_DIR);
        let mut runs: Vec<PathBuf> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|run| run.path())
            .collect();
        runs.sort();
        let mut text = String::new();
        for run in runs {
            text.push_str(&format!("=== {}\n", run.display()));
            for file in fs::read_dir(&run).into_iter().flatten().flatten() {
                let body = fs::read_to_string(file.path()).unwrap_or_default();
                text.push_str(&format!(
                    "--- {}\n{body}\n",
                    file.file_name().to_string_lossy()
                ));
            }
        }
        text
    }
}

#[test]
fn isolated_release_leaves_one_local_branch_and_team_untouched() {
    let scene = Scene::new();
    scene.team_project();
    let team_before = scene.refs(&scene.team);
    let checkout_before = scene.refs(&scene.checkout);

    scene.isolate();
    scene.file_epic();

    let mut scheduler =
        Running::start(scene.zaf(&scene.repo(), &["spawn", "--watch", "--version", VERSION]));
    scene.await_delivery(&scheduler);
    scheduler.signal("TERM");
    scheduler.wait_exit();

    // The team's remote is as it was.
    assert_eq!(
        scene.refs(&scene.team),
        team_before,
        "nothing reaches the team"
    );

    // The checkout has one new branch, and no ref of its own moved.
    let after = scene.refs(&scene.checkout);
    let added: Vec<&String> = after
        .iter()
        .filter(|line| !checkout_before.contains(line))
        .collect();
    let gone: Vec<&String> = checkout_before
        .iter()
        .filter(|line| !after.contains(line))
        .collect();
    assert_eq!(added.len(), 1, "one new ref: {added:?}");
    assert!(
        added[0].starts_with(&format!("refs/heads/{BRANCH} ")),
        "the new ref is {BRANCH}: {added:?}"
    );
    assert!(gone.is_empty(), "no ref of the checkout moved: {gone:?}");

    // The branch holds the programmer's change on the team's main, and none of zaf's files.
    let main = scene.git(&scene.checkout, &["rev-parse", "refs/heads/main"]);
    scene.git(
        &scene.checkout,
        &["merge-base", "--is-ancestor", &main, BRANCH],
    );
    let feature = scene.git(&scene.checkout, &["show", &format!("{BRANCH}:feature.txt")]);
    assert_eq!(feature, "first\nthe programmer's change");
    let changed = scene.git(
        &scene.checkout,
        &["diff", "--name-only", &format!("main...{BRANCH}")],
    );
    assert_eq!(changed, "feature.txt", "only the task's file is delivered");
    // The local forge squash-merges with the templates' isolated defaults: one commit, its message
    // the task's title, naming no local number.
    let log = scene.git(
        &scene.checkout,
        &["log", "--format=%s", &format!("main..{BRANCH}")],
    );
    assert_eq!(log, "Add the programmer's line to feature.txt", "{log}");
}
