//! What the command-line tests share: a project in a temp dir, the fake `gh`
//! scene, and running the built binary inside it.

#![allow(dead_code, reason = "each test crate uses its own part of this module")]

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zaf::app::spawn::stop::mark::{clear_stopped, stopped};

/// The repository the manifest names for the board and the forge.
pub const REPO: &str = "example/tracker";

/// The login both fake forges say their token posts as (`gh api user`, Forgejo's `GET /user`):
/// the author a scene gives the zaf comments the board is to trust.
pub const OWN_LOGIN: &str = "zaf-bot";

/// A temp dir holding a project root and a scene for the fake `gh` in `tests/fixtures/`.
pub struct Project {
    /// The broker [`Project::serve_broker`] serves, if any; first, so it stops before the temp
    /// dir goes.
    broker: Option<zaf::app::broker::Broker>,
    pub temp: tempfile::TempDir,
    pub root: PathBuf,
    /// The zaf home every run gets (`ZAF_HOME`), empty, so the machine's own
    /// `~/.zaf/config.toml` never reaches a test.
    pub home: PathBuf,
    /// The user's `HOME` every run gets, empty, so the machine's own home (its git and jj
    /// settings, its Claude folder) never reaches a test.
    pub user_home: PathBuf,
    scene: PathBuf,
    responses: usize,
    env: Vec<(String, String)>,
}

impl Project {
    /// An empty project root with `manifest` as its `.zaf.toml`. A test that exercises the
    /// retired `ZAF.toml` writes that file itself.
    pub fn new(manifest: &str) -> Self {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path().join("repo");
        let scene = temp.path().join("gh-scene");
        let home = temp.path().join("zaf-home");
        let user_home = temp.path().join("home");
        fs::create_dir_all(&home).expect("home");
        fs::create_dir_all(&user_home).expect("user home");
        fs::create_dir_all(&root).expect("root");
        fs::create_dir_all(&scene).expect("scene");
        // `gh` is logged in as [`OWN_LOGIN`]; the rule takes no response number, so a scene's
        // own responses count from 0.
        fs::write(
            scene.join("response-own-login"),
            format!(r#"{{"login":"{OWN_LOGIN}"}}"#),
        )
        .expect("response");
        // A paged issue list holds nothing unless a test gives its page with `on_first`.
        fs::write(
            scene.join("response-empty-page"),
            r#"{"data":{"repository":{"issues":{"pageInfo":{"endCursor":null},"nodes":[]}}}}"#,
        )
        .expect("empty page");
        fs::write(
            scene.join("rules"),
            "api user\t0\tresponse-own-login\n\
             api graphql *-f label=*\t0\tresponse-empty-page\n",
        )
        .expect("rules");
        fs::write(root.join(".zaf.toml"), manifest).expect("manifest");
        Self {
            broker: None,
            temp,
            root,
            home,
            user_home,
            scene,
            responses: 0,
            env: Vec::new(),
        }
    }

    /// Gives the project a release folder for `version`, so a verb given that name finds the
    /// release (0.6.6 D8).
    pub fn release(&self, version: &str) {
        fs::create_dir_all(self.root.join(".teams/releases").join(version))
            .expect("the release folder");
    }

    /// Serves the project's broker for as long as the project lives, as its scheduler would
    /// (0.6.1 D10): an action's `zaf launch` then finds one answering, and a launched instance's
    /// calls through it run the built `zaf` with the environment every run of this project gets,
    /// as a scheduler started by [`Project::command_in`] would hand its verbs. Call it after the
    /// last [`Project::env`].
    pub fn serve_broker(&mut self) -> &mut Self {
        use std::os::unix::fs::PermissionsExt;
        let command = self.command_in(&self.root, &[]);
        let mut script = String::from("#!/bin/sh\n");
        for (key, value) in command.get_envs() {
            let key = key.to_str().expect("utf-8");
            // The broker sets the instance and the phase run; the caller's own are never the
            // verb's.
            if key == "ZAF_INSTANCE" || key == "ZAF_RUN" {
                continue;
            }
            match value {
                Some(value) => script.push_str(&format!(
                    "export {key}='{}'\n",
                    value.to_str().expect("utf-8").replace('\'', r"'\''")
                )),
                None => script.push_str(&format!("unset {key}\n")),
            }
        }
        script.push_str(&format!("exec '{}' \"$@\"\n", zaf_binary().display()));
        let wrapper = self.temp.path().join("broker-zaf");
        fs::write(&wrapper, script).expect("the broker's zaf");
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).expect("mode");
        let composition = zaf::composition::Composition::load_with_home(&self.root, None)
            .expect("the project loads");
        let state = composition.state_dir();
        fs::create_dir_all(&state).expect("the state folder");
        let keys = zaf::app::broker::Keys::load(&state).expect("the keys");
        let checker =
            zaf::cli::mcp::Catalog::new(<zaf::cli::Cli as clap::CommandFactory>::command());
        let process = zaf::adapters::verb_process::VerbProcess::standing_in(
            wrapper,
            zaf::adapters::verb_process::TICK_INTERVAL,
        );
        self.broker = Some(
            zaf::app::broker::serve_running(
                &composition,
                &zaf::app::spawn::scheduler::broker_socket(&composition),
                keys,
                Arc::new(checker),
                process,
                None,
            )
            .expect("the broker serves"),
        );
        self
    }

    /// Stops the broker [`Project::serve_broker`] serves, as a scheduler that exits does.
    pub fn stop_broker(&mut self) {
        self.broker = None;
    }

    /// Answers `gh` calls whose joined argv matches the glob `pattern` with `stdout`.
    pub fn on(&mut self, pattern: &str, stdout: &str) -> &mut Self {
        self.rule(pattern, 0, stdout)
    }

    /// Fails `gh` calls matching `pattern` with exit code 1 and `stderr`.
    pub fn fail_on(&mut self, pattern: &str, stderr: &str) -> &mut Self {
        self.rule(pattern, 1, stderr)
    }

    /// Answers `gh` calls matching `pattern` with `stdout` before any rule given earlier, so a
    /// scene can change between two runs of the binary.
    pub fn on_first(&mut self, pattern: &str, stdout: &str) -> &mut Self {
        self.rule_first(pattern, 0, stdout)
    }

    /// Fails `gh` calls matching `pattern` with exit code 1 and `stderr`, before any rule given
    /// earlier.
    pub fn fail_first(&mut self, pattern: &str, stderr: &str) -> &mut Self {
        self.rule_first(pattern, 1, stderr)
    }

    fn rule_first(&mut self, pattern: &str, status: u8, text: &str) -> &mut Self {
        let response = format!("response-{}", self.responses);
        self.responses += 1;
        fs::write(self.scene.join(&response), text).expect("response");
        let rules = self.scene.join("rules");
        let earlier = fs::read_to_string(&rules).expect("rules");
        fs::write(
            &rules,
            format!("{pattern}\t{status}\t{response}\n{earlier}"),
        )
        .expect("rules");
        self
    }

    fn rule(&mut self, pattern: &str, status: u8, text: &str) -> &mut Self {
        let response = format!("response-{}", self.responses);
        self.responses += 1;
        fs::write(self.scene.join(&response), text).expect("response");
        let mut rules = OpenOptions::new()
            .append(true)
            .open(self.scene.join("rules"))
            .expect("rules");
        writeln!(rules, "{pattern}\t{status}\t{response}").expect("rule");
        self
    }

    /// Sets an environment variable for every later run.
    pub fn env(&mut self, key: &str, value: &str) -> &mut Self {
        self.env.push((key.to_owned(), value.to_owned()));
        self
    }

    /// The empty `HOME` every run of the project gets (a folder in the project's temp dir), so
    /// the machine's own home never reaches the run.
    pub fn own_home(&mut self) -> PathBuf {
        self.user_home.clone()
    }

    /// Runs the built `zaf` at the project root with the fake `gh` first on PATH.
    pub fn zaf(&self, args: &[&str]) -> Output {
        self.zaf_in(&self.root, args)
    }

    /// Runs the built `zaf` with a terminal (a pty the test opens) on its stdin, and its stdout
    /// and stderr captured.
    pub fn zaf_with_terminal_stdin(&self, args: &[&str]) -> Output {
        use std::os::fd::{FromRawFd, OwnedFd};
        let (mut master, mut slave) = (-1, -1);
        // SAFETY: both out-pointers are valid ints; the rest may be null.
        let opened = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(opened, 0, "openpty");
        // SAFETY: openpty gave two fresh descriptors nothing else owns.
        let (_master, slave) =
            unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
        let mut command = self.command_in(&self.root, args);
        command.stdin(Stdio::from(slave));
        command.output().expect("run zaf")
    }

    /// Runs the built `zaf` in `dir`.
    pub fn zaf_in(&self, dir: &Path, args: &[&str]) -> Output {
        self.command_in(dir, args).output().expect("run zaf")
    }

    /// The `zaf` command `zaf_in` runs, not yet started: for a test that must not block on it.
    pub fn command_in(&self, dir: &Path, args: &[&str]) -> Command {
        self.command_of(zaf_binary(), dir, args)
    }

    /// The command `command_in` makes, of the zaf binary at `program`: a copy, for a test that
    /// replaces the binary a scheduler runs.
    pub fn command_of(&self, program: &Path, dir: &Path, args: &[&str]) -> Command {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let search_path = std::env::join_paths(
            std::iter::once(fixtures).chain(std::env::split_paths(&inherited)),
        )
        .expect("search path");
        let mut command = zaf_command_of(program, &self.home, &self.user_home);
        command
            .args(args)
            .current_dir(dir)
            .env("PATH", search_path)
            .env("FAKE_GH_DIR", &self.scene)
            // A suite run inside Claude Code is not a run of the Engineer's own.
            .env_remove("CLAUDECODE");
        // A suite run inside an action (the gate is one) must not hand its caller's
        // action state to the runs it makes, nor its phase run, which records the questions
        // asked inside it.
        for var in [
            "ZAF_ROOT",
            "ZAF_ACTION",
            "ZAF_DEPTH",
            "ZAF_ACTION_CHAIN",
            "ZAF_ACTION_LOG",
            "ZAF_RUN",
            // The caller's `[vcs] program`: a git action run by a jj project's gate would
            // call jj under git's name.
            "ZAF_VCS_PROGRAM",
            "ZAF_VCS_RETRIES",
            "ZAF_VCS_RETRY_WAIT",
            // A brokered caller's mark: it demands a `ZAF_INSTANCE` the suite removed.
            "ZAF_BROKERED",
            // `zaf mcp` finds its project here when `ZAF_ROOT` is not set, so a suite run
            // inside Claude Code would read the Engineer's own project.
            "CLAUDE_PROJECT_DIR",
        ] {
            command.env_remove(var);
        }
        for (key, value) in &self.env {
            command.env(key, value);
        }
        command
    }

    /// Writes the four `slice-*` actions into the project's `.zaf/actions`: zaf ships none, and
    /// `zaf doctor` (and so `zaf setup`) fails while a needed name has no provider.
    pub fn provide_slice_actions(&self) {
        use std::os::unix::fs::PermissionsExt;
        let actions = self.root.join(".zaf/actions");
        for name in ["slice-open", "slice-pr", "slice-merge", "slice-drop"] {
            write(
                &actions,
                name,
                "#!/bin/sh\n# zaf description: a slice step\n# zaf 1: failed\ntrue\n",
            );
            fs::set_permissions(actions.join(name), fs::Permissions::from_mode(0o755))
                .expect("mode");
        }
    }

    /// Makes the project ready for the build start of `version` (`zaf spawn --watch` runs it on a
    /// fresh start): `[vcs] kind = "jj"` in the manifest, a jj repository whose default branch is
    /// pushed to a bare remote (`remote.git`, beside the project) unless `remote` is false, the
    /// objectives and the design of `version` signed, and the shipped `base-open` and
    /// `papers-commit` as the project's actions. Run it after the project's other files are in
    /// place: the first commit holds them.
    pub fn ready_to_build(&mut self, version: &str, remote: bool) {
        use std::os::unix::fs::PermissionsExt;
        use std::time::UNIX_EPOCH;
        let manifest = self.root.join(".zaf.toml");
        let text = fs::read_to_string(&manifest).expect("manifest");
        // `base-open` asks `zaf forge default-branch`, which the fake `gh` answers `main`: the
        // actions get the built `zaf` first on their path, so no stand-in `zaf` can say it.
        self.on_first("api repos/* --jq .default_branch", "main\n");
        let forge = if text.contains("[forge]") {
            ""
        } else {
            "\n[forge]\nkind = \"github\"\nrepo = \"example/tracker\"\n"
        };
        fs::write(&manifest, format!("{text}{forge}\n[vcs]\nkind = \"jj\"\n")).expect("manifest");
        write(&self.root, ".gitignore", ".zaf/*\n!.zaf/actions/\n");
        let shipped = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/teams/actions");
        for name in ["base-open", "papers-commit"] {
            let body = fs::read_to_string(shipped.join(name)).expect("the shipped action");
            write(&self.root, &format!(".zaf/actions/{name}"), &body);
            fs::set_permissions(
                self.root.join(".zaf/actions").join(name),
                fs::Permissions::from_mode(0o750),
            )
            .expect("mode");
        }
        jj(&self.root, &["git", "init", "."]);
        jj(
            &self.root,
            &["config", "set", "--repo", "user.name", "Test Author"],
        );
        jj(
            &self.root,
            &["config", "set", "--repo", "user.email", "a@example.com"],
        );
        if remote {
            let bare = self.temp.path().join("remote.git");
            run(
                self.temp.path(),
                "git",
                &["init", "-q", "--bare", "remote.git"],
            );
            jj(
                &self.root,
                &["git", "remote", "add", "origin", &bare.to_string_lossy()],
            );
        }
        jj(&self.root, &["commit", "-m", "Start the project"]);
        jj(&self.root, &["bookmark", "create", "main", "-r", "@-"]);
        if remote {
            jj(&self.root, &["git", "push", "--bookmark", "main"]);
        }
        for (name, body) in [
            ("objectives.md", "# Objectives\n"),
            ("design.md", "# Design\n"),
        ] {
            write(
                &self.root,
                &format!(".teams/releases/{version}/{name}"),
                &zaf::domain::DocumentSignature::sign(body, UNIX_EPOCH),
            );
        }
    }

    /// Every `gh` call's argv, joined by spaces, in order.
    pub fn gh_calls(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.scene.join("calls")) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries.map(|entry| entry.expect("entry").path()).collect();
        files.sort();
        files
            .iter()
            .map(|file| {
                let argv = fs::read(file).expect("call");
                let text = String::from_utf8_lossy(&argv);
                text.trim_end_matches('\0').replace('\0', " ")
            })
            .collect()
    }
}

/// Holds the scheduler lock of `project` as a running scheduler does, until the returned file is
/// dropped: its `flock`, which says a scheduler runs, and its line naming this test's process,
/// which says where (`pid <this test>, since 2027-01-15T08:00:00Z (zaf 0.3.1, --version 0.3.0)`).
pub fn scheduler_up(project: &Project) -> fs::File {
    let me = zaf::adapters::process::holder_of(std::process::id()).expect("this process");
    let line = serde_json::json!({
        "pid": me.pid,
        "start": me.start,
        "since": "2027-01-15T08:00:00Z",
        "zaf": "0.3.1",
        "version": "0.3.0",
    });
    let state = project.root.join(".zaf");
    fs::create_dir_all(&state).expect("state");
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(state.join("scheduler.lock"))
        .expect("the lock file");
    file.lock().expect("the lock");
    file.write_all(format!("{line}\n").as_bytes())
        .expect("the lock line");
    file
}

/// Serves the broker of the project at `root` from this test's process, as its scheduler would
/// (0.6.1 D10), until the returned broker is dropped: an action's `zaf launch` then finds one
/// answering. It is the real broker, with the binary's own line checker; no scheduler lock is
/// taken, so nothing reads a scheduler as running.
pub fn broker_up(root: &Path) -> zaf::app::broker::Broker {
    let composition =
        zaf::composition::Composition::load_with_home(root, None).expect("the project loads");
    let checker = zaf::cli::mcp::Catalog::new(<zaf::cli::Cli as clap::CommandFactory>::command());
    zaf::app::spawn::scheduler::serve_broker(&composition, Arc::new(checker), None)
        .expect("the broker serves")
}

/// The exit code, stdout and stderr of a run, for asserting on.
/// Starts `command`'s child with SIGINT at its default disposition, whatever the parent ignores
/// (0.6.5 D42), and its blocked-signal mask cleared.
pub fn interrupt_at_default(command: &mut Command) -> &mut Command {
    use std::os::unix::process::CommandExt;
    use zaf::adapters::process::CleanSignals;
    command.clean_signals();
    // SAFETY: `signal` is async-signal-safe and touches no memory of the parent.
    unsafe {
        command.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            Ok(())
        });
    }
    command
}

pub fn outcome(output: &Output) -> (i32, String, String) {
    (
        output.status.code().expect("exit code"),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// A tick's stdout without its first line when that line is the `tick HH:MM` header, which reads
/// the wall clock: what is left is what two ticks of the same scene print alike, whichever minute
/// each began in.
pub fn without_tick_line(stdout: &str) -> &str {
    match stdout.split_once('\n') {
        Some((first, rest)) if first.starts_with("tick ") => rest,
        None if stdout.starts_with("tick ") => "",
        _ => stdout,
    }
}

/// The `HOME` a git or jj run in `dir` takes when `dir` is inside a [`Project`]'s folder: that
/// project's own user home, which is where a zaf run of the project looks, so the settings jj
/// keeps under the user's config (its per-repo config) are the ones zaf finds. Nothing for a
/// `dir` outside any project.
pub fn jj_home(dir: &Path) -> Vec<(&'static str, PathBuf)> {
    dir.ancestors()
        .find(|up| up.join("home").is_dir() && up.join("zaf-home").is_dir())
        .map(|up| vec![("HOME", up.join("home"))])
        .unwrap_or_default()
}

/// Runs a program in `dir` and returns its stdout; a failure fails the test.
pub fn run(dir: &Path, program: &str, args: &[&str]) -> String {
    let output = Command::new(program)
        .args(args)
        .current_dir(dir)
        .envs(jj_home(dir))
        .output()
        .expect("spawn");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{program} {args:?} failed: {stderr}"
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Runs `jj` in `dir` without a pager or colour.
pub fn jj(dir: &Path, args: &[&str]) -> String {
    let mut full_args = vec!["--no-pager", "--color=never"];
    full_args.extend_from_slice(args);
    run(dir, "jj", &full_args)
}

/// Writes a file under `dir`, creating its parents.
pub fn write(dir: &Path, path: &str, content: &str) {
    let file = dir.join(path);
    fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
    fs::write(file, content).expect("write");
}

/// The folder of the fake `gh` and the other fixtures.
pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// For a test that runs actions inside its own process, where the running binary is the test's and
/// not zaf: a file where `$ZAF_HOME/state` goes, so the folder with a `zaf` link to the running
/// binary cannot be made and an action's `PATH` falls back to the binary's folder (it says so on
/// stderr). The `zaf` it names on `PATH` is then the built one ([`path_with_zaf`]), not the test.
pub fn no_zaf_link_folder(home: &Path) {
    fs::write(home.join("state"), "").expect("block state/bin");
}

/// The built `zaf` binary. A test file never names the binary itself (the architecture test
/// `every_test_runs_zaf_with_its_own_home` holds it to that): it asks here for the path, to copy
/// or to put in a wrapper, and for a run it asks [`zaf_command`].
pub fn zaf_binary() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_zaf"))
}

/// The folder that holds the built `zaf`.
pub fn zaf_folder() -> PathBuf {
    zaf_binary()
        .parent()
        .expect("the binary's folder")
        .to_owned()
}

/// A command of the built `zaf` that runs with a zaf home and a user `HOME` of its own: the one
/// way a test starts zaf. Both folders are the caller's (a temp dir's), so neither the machine's
/// `~/.zaf` nor its `~` reaches the run, and the caller's instance and version are dropped.
pub fn zaf_command(zaf_home: &Path, user_home: &Path) -> Command {
    zaf_command_of(zaf_binary(), zaf_home, user_home)
}

/// The variables that make a run one for a release (0.6.6 design I4), which every test's zaf
/// runs without unless the test sets them.
pub const RELEASE_VARS: [&str; 4] = [
    "ZAF_VERSION",
    "ZAF_RELEASE",
    "ZAF_RELEASE_LABEL",
    "ZAF_RELEASE_DIR",
];

/// [`zaf_command`] of the zaf binary at `program`: a copy, for a test that replaces the binary a
/// scheduler runs.
pub fn zaf_command_of(program: &Path, zaf_home: &Path, user_home: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .env("ZAF_HOME", zaf_home)
        .env("HOME", user_home)
        // The empty `HOME` holds no jj or git identity (a repo's jj settings live under the
        // `HOME` of whoever set them), so the run carries one.
        .env("JJ_USER", "Test Author")
        .env("JJ_EMAIL", "a@example.com")
        .env("GIT_AUTHOR_NAME", "Test Author")
        .env("GIT_AUTHOR_EMAIL", "a@example.com")
        .env("GIT_COMMITTER_NAME", "Test Author")
        .env("GIT_COMMITTER_EMAIL", "a@example.com")
        .env_remove("ZAF_INSTANCE")
        .env_remove("ZAF_BROKERED");
    // A suite run inside an instance must not make a test's run one for the instance's release.
    for var in RELEASE_VARS {
        command.env_remove(var);
    }
    command
}

/// [`zaf_command`] with nothing else of the caller's environment: only the two homes are set, and
/// the test adds the rest (a `PATH` among them).
pub fn zaf_command_sealed(zaf_home: &Path, user_home: &Path) -> Command {
    let mut command = Command::new(zaf_binary());
    command
        .env_clear()
        .env("ZAF_HOME", zaf_home)
        .env("HOME", user_home);
    command
}

/// A script at `file` that runs the built `zaf` as [`zaf_command`] would, with `extra` variables
/// set too: for a test that hands the binary's path to code of zaf's that starts it itself.
pub fn zaf_wrapper(
    file: &Path,
    zaf_home: &Path,
    user_home: &Path,
    extra: &[(&str, &str)],
) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let quoted = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
    let mut script = String::from("#!/bin/sh\nunset ZAF_INSTANCE ZAF_ROOT\n");
    script.push_str(&format!("unset {}\n", RELEASE_VARS.join(" ")));
    for (key, value) in [
        ("ZAF_HOME", &*zaf_home.to_string_lossy()),
        ("HOME", &*user_home.to_string_lossy()),
    ]
    .into_iter()
    .chain(extra.iter().copied())
    {
        script.push_str(&format!("export {key}={}\n", quoted(value)));
    }
    script.push_str(&format!(
        "exec {} \"$@\"\n",
        quoted(&zaf_binary().to_string_lossy())
    ));
    fs::write(file, script).expect("the zaf wrapper");
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).expect("executable");
    file.to_owned()
}

/// A `PATH` of the built `zaf`'s folder, then `dirs` in order, then the one inherited: a body that
/// says `zaf …` runs the binary under test, and the fixtures and fakes in `dirs` stay reachable.
pub fn path_zaf_first(dirs: &[&Path]) -> String {
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let all = std::iter::once(zaf_folder())
        .chain(dirs.iter().map(|dir| dir.to_path_buf()))
        .chain(std::env::split_paths(&inherited));
    std::env::join_paths(all)
        .expect("search path")
        .to_string_lossy()
        .into_owned()
}

/// A `PATH` of `dirs` in order, then the built `zaf`'s folder, then the one inherited: an action
/// that says `zaf …` runs the binary under test, never one installed on the machine.
pub fn path_with_zaf(dirs: &[&Path]) -> String {
    let zaf = zaf_folder();
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let all = dirs
        .iter()
        .map(|dir| dir.to_path_buf())
        .chain(std::iter::once(zaf))
        .chain(std::env::split_paths(&inherited));
    std::env::join_paths(all)
        .expect("search path")
        .to_string_lossy()
        .into_owned()
}

/// A scene for the fake `curl` in `tests/fixtures/forgejo/`.
pub struct Curl {
    /// The scene's folder: `FAKE_CURL_DIR`.
    pub dir: PathBuf,
    count: usize,
}

impl Curl {
    /// A scene under `temp` whose instance pages 50 items at a time.
    pub fn new(temp: &Path) -> Self {
        let dir = temp.join("curl-scene");
        fs::create_dir_all(&dir).expect("scene");
        fs::write(dir.join("rules"), "").expect("rules");
        let mut curl = Self { dir, count: 0 };
        curl.on(
            "GET */api/v1/settings/api",
            200,
            r#"{"max_response_items":50}"#,
        );
        curl.on(
            "GET */api/v1/user",
            200,
            &format!(r#"{{"id":1,"login":"{OWN_LOGIN}"}}"#),
        );
        curl
    }

    /// Answers calls whose `METHOD URL` matches the glob `pattern` with `status` and `body`.
    pub fn on(&mut self, pattern: &str, status: u16, body: &str) -> &mut Self {
        let response = format!("response-{}", self.count);
        self.count += 1;
        fs::write(self.dir.join(&response), body).expect("response");
        let mut rules = OpenOptions::new()
            .append(true)
            .open(self.dir.join("rules"))
            .expect("rules");
        writeln!(rules, "{pattern}\t{status}\t{response}").expect("rule");
        self
    }

    /// Every call's `METHOD URL` but the page-size read, in order.
    pub fn asked(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.dir.join("calls")) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries
            .map(|entry| entry.expect("call").path())
            .filter(|path| path.extension().is_none())
            .collect();
        files.sort();
        files
            .iter()
            .map(|file| {
                let argv: Vec<String> = fs::read_to_string(file)
                    .expect("call")
                    .split_terminator('\0')
                    .map(str::to_owned)
                    .collect();
                let method = argv
                    .iter()
                    .position(|arg| arg == "--request")
                    .map_or("GET", |at| argv[at + 1].as_str());
                format!("{method} {}", argv.last().expect("a URL"))
            })
            .filter(|asked| !asked.ends_with("/settings/api"))
            .collect()
    }
}

/// How long a test waits for a long-lived process to say something before it fails.
pub const PATIENCE: Duration = Duration::from_secs(30);

/// A long-lived `zaf` (the scheduler) started by a test: its stdout and stderr gathered as they
/// come, and ended when dropped with everything its project's state folder records, so no test
/// leaves it, or what it started, running whatever path it takes.
pub struct Running {
    child: Child,
    out: Arc<Mutex<String>>,
    err: Arc<Mutex<String>>,
    /// The state folder of the project it runs in, `<its folder>/.zaf`; none when the command
    /// names no folder.
    state: Option<PathBuf>,
}

impl Running {
    /// Starts `command` with its output piped. A binary just written may be held open for writing
    /// by a child another test thread is forking (`ETXTBSY`) for an instant: the start is tried
    /// again then.
    pub fn start(mut command: Command) -> Self {
        let state = command.get_current_dir().map(|dir| dir.join(".zaf"));
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut child = loop {
            match command.spawn() {
                Ok(child) => break child,
                Err(error)
                    if error.raw_os_error() == Some(libc::ETXTBSY) && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(error) => panic!("cannot start zaf: {error}"),
            }
        };
        let out = gather(child.stdout.take().expect("stdout"));
        let err = gather(child.stderr.take().expect("stderr"));
        Self {
            child,
            out,
            err,
            state,
        }
    }

    /// Its process id.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// What it printed on stdout so far.
    pub fn stdout(&self) -> String {
        self.out.lock().expect("stdout").clone()
    }

    /// What it printed on stderr so far.
    pub fn stderr(&self) -> String {
        self.err.lock().expect("stderr").clone()
    }

    /// Waits up to [`PATIENCE`] for `done(stdout, stderr)`, failing the test with both and `what`
    /// past that.
    pub fn wait_for(&self, what: &str, done: impl Fn(&str, &str) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        loop {
            let (out, err) = (self.stdout(), self.stderr());
            if done(&out, &err) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "never {what}:\n--- stdout\n{out}\n--- stderr\n{err}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits for stdout to hold `count` lines that contain `text`.
    pub fn wait_for_lines(&self, text: &str, count: usize) {
        self.wait_for(&format!("{count} lines with {text:?}"), |out, _| {
            out.lines().filter(|line| line.contains(text)).count() >= count
        });
    }

    /// Sends it the signal `name` (`TERM`, `INT`).
    pub fn signal(&self, name: &str) {
        let status = Command::new("kill")
            .args([format!("-{name}"), self.pid().to_string()])
            .status()
            .expect("kill");
        assert!(status.success(), "kill -{name} failed");
    }

    /// Waits up to [`PATIENCE`] for it to end, and gives its exit code; none when a signal ended
    /// it. Past that it is killed and the test fails.
    pub fn wait_exit(&mut self) -> Option<i32> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(status) = self.child.try_wait().expect("try_wait") {
                // Let the readers take the last of the output.
                std::thread::sleep(Duration::from_millis(100));
                return status.code();
            }
            if Instant::now() > deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                panic!(
                    "it never ended:\n--- stdout\n{}\n--- stderr\n{}",
                    self.stdout(),
                    self.stderr()
                );
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Whether it still runs.
    pub fn runs(&mut self) -> bool {
        self.child.try_wait().expect("try_wait").is_none()
    }
}

impl Drop for Running {
    /// What it started may outlive it: a detached `spawn --once --no-wait`, a phase's launcher,
    /// the groups its runs record. So the build of its state folder is stopped first, as `zaf
    /// spawn stop` stops it: the mark, which a detached tick reads and starts nothing past, then
    /// every run the folder records, then its scheduler. Then the child itself is killed, and a
    /// mark the stop wrote is taken away again, so a test that goes on in the project finds it as
    /// it was.
    ///
    /// The stop waits for `spawn.lock`, which only a tick holds for long: the child in a tick, or
    /// the test itself, holding it on purpose. So while it is held the child is killed first, and
    /// the stop runs only once the lock is free; one the test still holds is left alone, and so
    /// is what the stop would have ended.
    fn drop(&mut self) {
        let state = self.state.clone().filter(|state| state.is_dir());
        let marked = state.as_deref().and_then(stopped).is_some();
        if let Some(state) = &state {
            let held = || zaf::app::spawn::lock_is_held(state).unwrap_or(true);
            if held() {
                self.kill();
                let deadline = Instant::now() + Duration::from_secs(2);
                while held() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            if !held() {
                stop_build(state);
            }
        }
        self.kill();
        if let Some(state) = state.filter(|_| !marked) {
            let _ = clear_stopped(&state);
        }
    }
}

impl Running {
    /// Kills the child and reaps it, unless it has ended.
    fn kill(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// Stops the build of the state folder `state` with the build stop of `zaf spawn stop`, over this
/// machine's processes, with short graces and a board that holds no claim, so the test's own
/// board sees no call. Best effort: what could not be done is left.
fn stop_build(state: &Path) {
    use zaf::app::spawn::stop::build::{Graces, stop_build};
    let at = zaf::app::spawn::stop::mark::Stopped {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        at: std::time::SystemTime::now(),
    };
    let graces = Graces {
        run: Duration::from_secs(2),
        scheduler: Duration::from_secs(5),
    };
    let board = zaf::fakes::FakeBoard::default();
    let _ = stop_build(
        state,
        &at,
        &board,
        &zaf::cli::spawn_stop::Machine,
        graces,
        None,
    );
}

/// Gathers what `stream` prints, line by line, as it comes.
fn gather(stream: impl Read + Send + 'static) -> Arc<Mutex<String>> {
    let text = Arc::new(Mutex::new(String::new()));
    let filled = Arc::clone(&text);
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        while matches!(reader.read_line(&mut line), Ok(read) if read > 0) {
            filled.lock().expect("output").push_str(&line);
            line.clear();
        }
    });
    text
}
