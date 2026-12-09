//! The local CI (0.6.1 D6, D7 step 3, Q4): the tick's gate runs against zaf's own place, with
//! the real zaf binary as each detached run, a bare store, the local forge's records, and a gate
//! line that leaves what it saw in a file.
mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use tempfile::TempDir;
use zaf::adapters::local_forge::LocalForge;
use zaf::adapters::local_forge::check_record::{
    CheckRecord, Timestamp, read_check, recorded, write_check,
};
use zaf::app::local_ci::{CiStarted, ci_tick_with, gate_key, gate_tree_for, record_pass};
use zaf::composition::Composition;
use zaf::ports::{
    BranchName, CheckState, CommitId, Forge, MergeStrategy, NewPullRequest, PrNumber, TreeId,
};

const VERSION: &str = "0.6.1";
const INTEGRATION: &str = "feature/0.6.1";

/// Runs git in `dir` with no user config, failing the test when it fails; its stdout, trimmed.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=zaf test",
            "-c",
            "user.email=test@zaf.invalid",
        ])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// zaf's own place in a temporary folder: `store.git` with `main` and the integration branch,
/// a working clone that pushes branches to it, and `repo/` holding the manifest, whose state
/// folder keeps the forge's records and the CI checkouts.
struct Place {
    dir: TempDir,
    work: PathBuf,
    store: PathBuf,
    root: PathBuf,
}

impl Place {
    /// The place, with the gate line `gate` makes from the temporary folder, and the `[forge]`
    /// keys `forge` beside its kind.
    fn new(gate: impl FnOnce(&Path) -> String, forge: &str) -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let work = dir.path().join("work");
        let store = dir.path().join("store.git");
        let root = dir.path().join("repo");
        fs::create_dir(&work).expect("work");
        git(&work, &["init", "--quiet", "--initial-branch=main"]);
        fs::write(work.join(".gitignore"), "*.log\ntarget/\n").expect("ignore");
        fs::write(work.join("README.md"), "the place\n").expect("file");
        git(&work, &["add", "."]);
        git(&work, &["commit", "--quiet", "-m", "first"]);
        git(&work, &["branch", INTEGRATION]);
        git(
            dir.path(),
            &["clone", "--quiet", "--bare", "work", "store.git"],
        );
        git(&store, &["config", "user.name", "zaf test"]);
        git(&store, &["config", "user.email", "test@zaf.invalid"]);
        git(&work, &["remote", "add", "store", "../store.git"]);
        fs::create_dir(&root).expect("repo");
        let gate = toml::Value::String(gate(dir.path())).to_string();
        // Isolated mode, as setup writes it: the board on disk and the local forge, the working
        // clone standing for the team's checkout. An action's token is named, which the gate must
        // never see.
        let source = toml::Value::String(work.to_string_lossy().into_owned());
        fs::write(
            root.join(".zaf.toml"),
            format!(
                "[project]\nname = \"place\"\n\
                 [board]\nkind = \"local\"\nlogin = \"zuri\"\n\
                 [forge]\nkind = \"local\"\n{forge}\n\
                 [gate]\nfull = {gate}\n\
                 [isolated]\nsource = {source}\n\
                 [actions.bug-report]\ntoken_env = \"REPORT_TOKEN\"\n"
            ),
        )
        .expect("manifest");
        Self {
            dir,
            work,
            store,
            root,
        }
    }

    fn composition(&self) -> Composition {
        Composition::load_with_home(&self.root, None).expect("the manifest loads")
    }

    fn forge(&self) -> LocalForge {
        LocalForge::open(&self.store, &self.records()).expect("the local forge opens")
    }

    fn records(&self) -> PathBuf {
        self.root.join(".zaf/forge")
    }

    /// A file in the temporary folder, outside every checkout.
    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Commits `file` on `branch` (made off the integration branch when new) and pushes it to
    /// the store; the new head.
    fn push(&self, branch: &str, file: &str) -> CommitId {
        let exists = Command::new("git")
            .arg("-C")
            .arg(&self.work)
            .args(["rev-parse", "--verify", "--quiet", branch])
            .output()
            .expect("git runs")
            .status
            .success();
        if exists {
            git(&self.work, &["checkout", "--quiet", branch]);
        } else {
            git(
                &self.work,
                &["checkout", "--quiet", "-b", branch, INTEGRATION],
            );
        }
        fs::write(self.work.join(file), file).expect("file");
        git(&self.work, &["add", "."]);
        git(&self.work, &["commit", "--quiet", "-m", file]);
        git(&self.work, &["push", "--quiet", "--force", "store", branch]);
        CommitId::from(git(&self.work, &["rev-parse", "HEAD"]).as_str())
    }

    /// Opens a pull request of `branch` into the integration branch.
    fn open(&self, branch: &str) -> PrNumber {
        let opened = self
            .forge()
            .open_pull_request(&NewPullRequest {
                head: BranchName::from(branch),
                base: BranchName::from(INTEGRATION),
                title: "a task".into(),
                body: "its body".into(),
            })
            .expect("opens");
        opened.number()
    }

    /// One tick of the local CI with the real zaf as each run.
    fn tick(&self) -> Vec<CiStarted> {
        self.tick_with(&self.zaf("zaf", &[]))
    }

    /// The built zaf as a script `name` that runs with a zaf home and a `HOME` of the place's
    /// own, and `extra` set too. Written once: an earlier tick's run may still be reading it.
    fn zaf(&self, name: &str, extra: &[(&str, &str)]) -> PathBuf {
        let file = self.file(name);
        if file.exists() {
            return file;
        }
        let (zaf_home, user_home) = (self.file("zaf-home"), self.file("user-home"));
        common::zaf_wrapper(&file, &zaf_home, &user_home, extra)
    }

    /// One tick of the local CI with `zaf` as each run.
    fn tick_with(&self, zaf: &Path) -> Vec<CiStarted> {
        ci_tick_with(&self.composition(), VERSION, zaf).expect("the tick runs")
    }

    /// Waits for `commit`'s record to finish; its state.
    fn finished(&self, commit: &CommitId) -> CheckState {
        let limit = Instant::now() + Duration::from_secs(60);
        loop {
            let record = read_check(&self.records(), commit);
            if let Some(record) = &record
                && record.state != CheckState::Pending
            {
                assert!(record.ended.is_some(), "a finished run has an end");
                return record.state;
            }
            assert!(
                Instant::now() < limit,
                "the run of {commit} did not finish: {record:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The tree `rev` holds in the store.
    fn tree(&self, rev: &str) -> TreeId {
        TreeId::from(git(&self.store, &["rev-parse", &format!("{rev}^{{tree}}")]).as_str())
    }
}

/// Lines of a file, none when there is none.
fn lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

/// A gate line that appends the commit it ran on to `seen` under the temporary folder.
fn note_head(dir: &Path) -> String {
    format!("git rev-parse HEAD >> '{}'", dir.join("seen").display())
}

#[test]
fn local_ci_runs_the_gate_once_per_head() {
    let place = Place::new(note_head, "");
    let head = place.push("task-1", "one");
    place.open("task-1");

    let started = place.tick();
    assert_eq!(started.len(), 1, "{started:?}");
    assert_eq!(started[0].commit, head);
    assert_eq!(started[0].slot, 0);
    assert!(
        place.root.join(".zaf").join(&started[0].run).is_dir(),
        "its run folder"
    );
    assert!(
        place.tick().is_empty(),
        "a running or recorded head starts no second run"
    );
    assert_eq!(place.finished(&head), CheckState::Passed);
    assert!(place.tick().is_empty(), "a recorded head starts nothing");
    assert_eq!(lines(&place.file("seen")), [head.as_str()]);

    let next = place.push("task-1", "two");
    let started = place.tick();
    assert_eq!(started.len(), 1, "the new head starts: {started:?}");
    assert_eq!(started[0].commit, next);
    assert_eq!(place.finished(&next), CheckState::Passed);
    assert_eq!(lines(&place.file("seen")), [head.as_str(), next.as_str()]);
}

#[test]
fn local_ci_records_a_pass_at_once_for_a_passed_tree() {
    let place = Place::new(note_head, "");
    let head = place.push("task-1", "one");
    place.open("task-1");
    let composition = place.composition();
    let key = gate_key(&composition, VERSION, &place.tree(head.as_str())).expect("a key");
    record_pass(&composition.state_dir(), &key).expect("the pass is recorded");

    let started = place.tick();
    assert!(started.is_empty(), "no run starts: {started:?}");
    let record = read_check(&place.records(), &head).expect("its record");
    assert_eq!(record.state, CheckState::Passed);
    assert!(record.ended.is_some());
    assert!(lines(&place.file("seen")).is_empty(), "the gate never ran");

    // A head whose tree has not passed still runs.
    let next = place.push("task-1", "two");
    assert_eq!(place.tick().len(), 1);
    assert_eq!(place.finished(&next), CheckState::Passed);
    assert_eq!(lines(&place.file("seen")), [next.as_str()]);
}

#[test]
fn local_ci_records_a_failing_gate_with_its_output() {
    let place = Place::new(|_| "echo the gate broke; exit 3".to_owned(), "");
    let head = place.push("task-1", "one");
    place.open("task-1");

    place.tick();
    assert_eq!(place.finished(&head), CheckState::Failed);
    let record = read_check(&place.records(), &head).expect("its record");
    let output = place.root.join(".zaf").join(&record.output);
    assert_eq!(
        fs::read_to_string(&output).expect("the output"),
        "the gate broke\n"
    );
}

#[test]
fn local_ci_takes_one_checkout_per_run() {
    let place = Place::new(|_| "sleep 2".to_owned(), "");
    let first = place.push("task-1", "one");
    let second = place.push("task-2", "two");
    place.open("task-1");
    place.open("task-2");

    let started = place.tick();
    assert_eq!(started.len(), 1, "one checkout, one run: {started:?}");
    assert_eq!(started[0].commit, first);
    assert!(place.tick().is_empty(), "the checkout is busy");
    assert_eq!(place.finished(&first), CheckState::Passed);
    let started = place.tick();
    assert_eq!(started.len(), 1, "{started:?}");
    assert_eq!(started[0].commit, second);
    place.finished(&second);
}

#[test]
fn local_ci_gates_the_integration_head_after_a_merge() {
    let place = Place::new(note_head, "");
    let head = place.push("task-1", "one");
    let pr = place.open("task-1");
    place.tick();
    assert_eq!(place.finished(&head), CheckState::Passed);

    // The integration branch moved on, so the merge makes a tree no run has passed: a tree that
    // passed is recorded at once instead (D77).
    place.push(INTEGRATION, "two");
    place
        .forge()
        .merge_pull_request(pr, MergeStrategy::Squash, Some(&head))
        .expect("merges");
    let merged = CommitId::from(git(&place.store, &["rev-parse", INTEGRATION]).as_str());
    let started = place.tick();
    assert_eq!(started.len(), 1, "{started:?}");
    assert_eq!(
        started[0].commit, merged,
        "the integration branch's new head"
    );
    assert_eq!(place.finished(&merged), CheckState::Passed);
    let checks = place
        .forge()
        .branch_checks(&BranchName::from(INTEGRATION))
        .expect("the branch's checks");
    assert_eq!(checks.head, Some(merged));
    assert_eq!(checks.checks.len(), 1);
    assert_eq!(checks.checks[0].state, CheckState::Passed);
    assert!(place.tick().is_empty());
}

#[test]
fn local_ci_reruns_a_dead_pending_run() {
    let place = Place::new(note_head, "");
    let head = place.push("task-1", "one");
    place.open("task-1");
    // A run that crashed: its record pending, its one group gone.
    let mut gone = Command::new("true").spawn().expect("a process");
    let pid = gone.id();
    gone.wait().expect("it ends");
    let run = PathBuf::from("runs/ci-crashed");
    let run_dir = place.root.join(".zaf").join(&run);
    fs::create_dir_all(&run_dir).expect("run folder");
    fs::write(run_dir.join("groups"), format!("{pid}\n")).expect("groups");
    write_check(
        &place.records(),
        &head,
        &CheckRecord {
            state: CheckState::Pending,
            output: run.join("output"),
            started: Timestamp::new(SystemTime::now()),
            ended: None,
            run,
        },
    )
    .expect("the pending record");

    let started = place.tick();
    assert_eq!(started.len(), 1, "the dead run starts again: {started:?}");
    assert_eq!(started[0].commit, head);
    assert_eq!(place.finished(&head), CheckState::Passed);
}

#[test]
fn local_ci_clean_checkout_drops_untracked_files() {
    let place = Place::new(
        |_| "test ! -e junk && test ! -e notes.log".to_owned(),
        "keep = [\"target\"]",
    );
    let head = place.push("task-1", "one");
    place.open("task-1");
    place.tick();
    assert_eq!(place.finished(&head), CheckState::Passed);

    // What a run, or anything else, left in the checkout: an untracked file, an ignored one, and
    // a build cache under a kept folder.
    let checkout = place.root.join(".zaf/ci/0");
    fs::write(checkout.join("junk"), "left").expect("junk");
    fs::write(checkout.join("notes.log"), "ignored").expect("ignored");
    fs::create_dir_all(checkout.join("target")).expect("target");
    fs::write(checkout.join("target/cache"), "warm").expect("cache");
    fs::write(checkout.join("README.md"), "changed").expect("tracked");

    let next = place.push("task-1", "two");
    place.tick();
    assert_eq!(place.finished(&next), CheckState::Passed);
    assert!(
        !checkout.join("junk").exists(),
        "the untracked file is gone"
    );
    assert!(
        !checkout.join("notes.log").exists(),
        "the ignored file is gone"
    );
    assert!(
        checkout.join("target/cache").exists(),
        "the kept folder stays"
    );
    assert_eq!(
        fs::read_to_string(checkout.join("README.md")).expect("tracked"),
        "the place\n",
        "a tracked file is the head's"
    );
    assert_eq!(
        fs::read_to_string(checkout.join("two")).expect("the head's file"),
        "two"
    );
}

#[test]
fn local_ci_env_holds_no_token() {
    let place = Place::new(|dir| format!("env > '{}'", dir.join("env").display()), "");
    // zaf runs with an action's token in its environment, as a scheduler does.
    let zaf = place.zaf(
        "zaf-with-tokens",
        &[("REPORT_TOKEN", "report-secret"), ("KEPT", "yes")],
    );
    let head = place.push("task-1", "one");
    place.open("task-1");

    place.tick_with(&zaf);
    assert_eq!(place.finished(&head), CheckState::Passed);
    let env = lines(&place.file("env"));
    assert!(env.iter().any(|line| line == "KEPT=yes"), "{env:?}");
    assert!(
        !env.iter().any(|line| line.starts_with("REPORT_TOKEN=")),
        "the gate saw a token: {env:?}"
    );
    assert!(!env.iter().any(|line| line.contains("secret")), "{env:?}");
}

#[test]
fn local_ci_gate_tree_answers_the_gate_on_a_tree() {
    let place = Place::new(|_| "test -e ok".to_owned(), "");
    place.push("good", "ok");
    place.push("bad", "other");
    let composition = place.composition();

    assert_eq!(
        gate_tree_for(&composition, VERSION, &place.tree("good")).expect("the gate runs"),
        CheckState::Passed
    );
    assert_eq!(
        gate_tree_for(&composition, VERSION, &place.tree("bad")).expect("the gate runs"),
        CheckState::Failed
    );
    assert!(
        recorded(&place.records()).is_empty(),
        "no check record is written"
    );
}

#[test]
fn local_ci_starts_nothing_on_another_forge() {
    let place = Place::new(note_head, "");
    // A project that is not isolated, on GitHub: a local forge is isolated mode's alone.
    fs::write(
        place.root.join(".zaf.toml"),
        "[project]\nname = \"place\"\n\
         [board]\nkind = \"github-issues\"\nrepo = \"example/c\"\n\
         [forge]\nkind = \"github\"\nrepo = \"example/c\"\n\
         [gate]\nfull = \"true\"\n",
    )
    .expect("manifest");
    assert!(place.tick().is_empty());
}
