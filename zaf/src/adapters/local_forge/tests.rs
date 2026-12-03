use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use super::check_record::write_check;
use super::*;
use crate::ports::{PrBody, PrTitle};

/// A store with `main` at one commit, a working clone to make branches in, and the records.
struct Scene {
    _dir: TempDir,
    work: PathBuf,
    store: PathBuf,
    records: PathBuf,
}

/// Runs git in `dir` with no user config, failing the test when it fails; its stdout.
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

impl Scene {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let work = dir.path().join("work");
        let store = dir.path().join("store.git");
        fs::create_dir(&work).expect("work");
        git(&work, &["init", "--quiet", "--initial-branch=main"]);
        fs::write(work.join("README.md"), "one\n").expect("file");
        git(&work, &["add", "."]);
        git(&work, &["commit", "--quiet", "-m", "first"]);
        git(
            dir.path(),
            &["clone", "--quiet", "--bare", "work", "store.git"],
        );
        git(&store, &["config", "user.name", "zaf test"]);
        git(&store, &["config", "user.email", "test@zaf.invalid"]);
        git(&work, &["remote", "add", "store", "../store.git"]);
        Self {
            records: dir.path().join("state/forge"),
            _dir: dir,
            work,
            store,
        }
    }

    fn forge(&self) -> LocalForge {
        LocalForge::open(&self.store, &self.records).expect("the forge opens")
    }

    /// Commits `file` holding `text` on `branch`, cut from `from`, and pushes it to the store;
    /// the commit.
    fn commit(&self, branch: &str, from: &str, file: &str, text: &str) -> CommitId {
        git(&self.work, &["checkout", "--quiet", "-B", branch, from]);
        fs::write(self.work.join(file), text).expect("file");
        git(&self.work, &["add", "."]);
        git(&self.work, &["commit", "--quiet", "-m", file]);
        git(&self.work, &["push", "--quiet", "--force", "store", branch]);
        CommitId::from(git(&self.work, &["rev-parse", "HEAD"]))
    }

    fn open(&self, forge: &LocalForge, head: &str) -> PrNumber {
        let request = NewPullRequest {
            head: BranchName::from(head),
            base: BranchName::from("main"),
            title: PrTitle::from("The change"),
            body: PrBody::from("What it does."),
        };
        forge
            .open_pull_request(&request)
            .expect("it opens")
            .number()
    }

    fn main(&self) -> String {
        git(&self.store, &["rev-parse", "refs/heads/main"])
    }
}

#[test]
fn local_forge_merged_reads_the_record() {
    let scene = Scene::new();
    let forge = scene.forge();
    let head = scene.commit("feature/a", "main", "a.txt", "a\n");
    let pr = scene.open(&forge, "feature/a");
    // The base reaching the head by ancestry is not a merge: only the record says so.
    git(
        &scene.store,
        &["update-ref", "refs/heads/main", head.as_str()],
    );
    assert_eq!(forge.merged(pr), Ok(false));
    assert!(!forge.pull_request(pr).expect("reads").merged);

    pr_record::update(&scene.records, pr, |record| {
        record.merged = Some(head.clone());
        Ok(())
    })
    .expect("recorded");
    assert_eq!(forge.merged(pr), Ok(true));
    let read = forge.pull_request(pr).expect("reads");
    assert!(read.merged);
    assert!(read.merged_at.is_some());
    assert_eq!(
        forge.merge_pull_request(pr, MergeStrategy::Squash, None),
        Ok(MergeOutcome::AlreadyMerged)
    );
}

#[test]
fn a_squash_merge_is_one_commit_over_the_base_with_the_title_and_body() {
    let scene = Scene::new();
    let forge = scene.forge();
    let old = scene.main();
    let head = scene.commit("feature/a", "main", "a.txt", "a\n");
    scene.commit("feature/a", "feature/a", "b.txt", "b\n");
    let pr = scene.open(&forge, "feature/a");
    let at = forge.head(pr).expect("reads").expect("a head");
    assert_ne!(at, head.as_str());

    let merged = forge.merge_pull_request(pr, MergeStrategy::Merge, Some(&CommitId::from(at)));
    assert_eq!(merged, Ok(MergeOutcome::Merged));
    let main = scene.main();
    assert_eq!(
        git(&scene.store, &["rev-parse", "main^@"]),
        old,
        "one parent: the base"
    );
    assert_eq!(
        git(&scene.store, &["log", "-1", "--format=%B", "main"]),
        "The change\n\nWhat it does."
    );
    assert_eq!(
        git(&scene.store, &["ls-tree", "--name-only", "main"]),
        "README.md\na.txt\nb.txt"
    );
    let record = pr_record::read(&scene.records, pr).expect("reads");
    assert_eq!(record.merged, Some(CommitId::from(main.as_str())));
    let files = forge.changed_files(pr).expect("reads");
    let names: Vec<&str> = files.paths.iter().map(|path| path.as_str()).collect();
    assert_eq!(
        names,
        ["a.txt", "b.txt"],
        "a merged one still lists its change"
    );
}

#[test]
fn local_forge_squash_merge_refuses_a_moved_base() {
    let scene = Scene::new();
    let forge = scene.forge();
    let old = CommitId::from(scene.main());
    let head = scene.commit("feature/a", "main", "a.txt", "a\n");
    // Someone moves the base after the merge read it and before it moves the base.
    let moved = scene.commit("main", "main", "other.txt", "other\n");
    let message = Message {
        title: "The change",
        body: "",
    };
    let refused = forge
        .store
        .squash(&BranchName::from("main"), &old, &head, &message);
    assert!(
        matches!(&refused, Err(PortError::Conflict(why)) if why.contains("not mergeable yet")),
        "{refused:?}"
    );
    assert_eq!(
        scene.main(),
        moved.as_str(),
        "the base stays where it moved"
    );

    // A merge read afresh lands on the moved base.
    let pr = scene.open(&forge, "feature/a");
    assert_eq!(
        forge.merge_pull_request(pr, MergeStrategy::Squash, Some(&head)),
        Ok(MergeOutcome::Merged)
    );
    assert_eq!(git(&scene.store, &["rev-parse", "main^"]), moved.as_str());
}

#[test]
fn a_conflict_is_the_ports_conflict_and_moves_nothing() {
    let scene = Scene::new();
    let forge = scene.forge();
    scene.commit("feature/a", "main", "README.md", "theirs\n");
    let pr = scene.open(&forge, "feature/a");
    let moved = scene.commit("main", "main", "README.md", "ours\n");
    let refused = forge.merge_pull_request(pr, MergeStrategy::Squash, None);
    assert!(
        matches!(&refused, Err(PortError::Conflict(why)) if why.contains("README.md")),
        "{refused:?}"
    );
    assert_eq!(scene.main(), moved.as_str());
    assert_eq!(forge.merged(pr), Ok(false));
}

#[test]
fn a_pull_request_opens_once_for_its_head_and_never_for_a_missing_branch() {
    let scene = Scene::new();
    let forge = scene.forge();
    scene.commit("feature/a", "main", "a.txt", "a\n");
    let first = scene.open(&forge, "feature/a");
    assert_eq!(first, PrNumber::from(1));
    let request = NewPullRequest {
        head: BranchName::from("feature/a"),
        base: BranchName::from("main"),
        title: PrTitle::from("again"),
        body: PrBody::from(""),
    };
    let again = forge.open_pull_request(&request).expect("answers");
    assert!(matches!(again, Opened::AlreadyOpen(ref pr) if pr.number == first));
    let missing = NewPullRequest {
        head: BranchName::from("feature/none"),
        ..request
    };
    assert!(matches!(
        forge.open_pull_request(&missing),
        Err(PortError::Backend(_))
    ));
    assert_eq!(forge.default_branch(), Ok(BranchName::from("main")));
}

#[test]
fn local_ci_log_holds_the_failing_lines() {
    let scene = Scene::new();
    let forge = scene.forge();
    let head = scene.commit("feature/a", "main", "a.txt", "a\n");
    let pr = scene.open(&forge, "feature/a");
    let output = scene
        .records
        .parent()
        .expect("state")
        .join("runs/ci-1/output");
    fs::create_dir_all(output.parent().expect("run folder")).expect("folder");
    let failing = "test a ... FAILED\nerror: test failed, to rerun pass `--lib`\n";
    fs::write(&output, format!("   Compiling zaf\n{failing}")).expect("output");
    let at = Timestamp::new(whole_seconds(SystemTime::now()));
    let record = CheckRecord {
        state: CheckState::Failed,
        output: PathBuf::from("runs/ci-1/output"),
        started: at,
        ended: Some(at),
        run: PathBuf::from("runs/ci-1"),
    };
    write_check(&scene.records, &head, &record).expect("recorded");

    let runs = forge.check_runs(pr).expect("the runs read");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].bucket, CheckBucket::Fail);
    let link = runs[0].link.clone().expect("a link");
    assert_eq!(Path::new(link.as_str()), output);
    match forge.check_log(&link).expect("the log reads") {
        CheckLog::Failed { job, lines } => {
            assert_eq!(job.as_str(), head.as_str());
            assert!(lines.ends_with(failing), "{lines}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        forge.check_log(&CheckLink::from("/elsewhere/output")),
        Ok(CheckLog::NoJob)
    );

    // A passed run has no failing lines.
    let passed = CheckRecord {
        state: CheckState::Passed,
        ..record
    };
    write_check(&scene.records, &head, &passed).expect("recorded");
    assert!(matches!(
        forge.check_log(&link),
        Ok(CheckLog::Failed { lines, .. }) if lines.is_empty()
    ));
}

#[test]
fn a_store_that_is_no_bare_repository_does_not_open() {
    let scene = Scene::new();
    for store in [scene.work.clone(), scene.work.join("missing")] {
        let opened = LocalForge::open(&store, &scene.records);
        assert!(matches!(opened, Err(PortError::NotFound(_))), "{store:?}");
    }
}

/// An open pull request's head with no record waits for a free CI checkout: the local CI runs the
/// gate on every open head (D6), so it reads as the gate pending, never as no check, and the
/// scheduler waits on it rather than asking "No check" after ten minutes. A head the pull request
/// has left, and a merged pull request, read as recorded.
#[test]
fn a_queued_head_reads_as_the_gate_pending() {
    let scene = Scene::new();
    let forge = scene.forge();
    let first = scene.commit("feature/a", "main", "a.txt", "a\n");
    let pr = scene.open(&forge, "feature/a");

    let pending = vec![Check {
        name: CheckName::from(CHECK_NAME),
        state: CheckState::Pending,
        finished_at: None,
    }];
    assert_eq!(forge.checks(pr), Ok(pending.clone()));
    assert_eq!(
        forge.checks_at(pr, Some(first.as_str())),
        Ok(pending.clone())
    );
    let runs = forge.check_runs(pr).expect("the runs read");
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0].bucket, CheckBucket::Pending);
    assert_eq!(runs[0].link, None, "a queued run has no output yet");

    // A head the pull request has left will never be run: no check.
    scene.commit("feature/a", "feature/a", "b.txt", "b\n");
    assert_eq!(forge.checks_at(pr, Some(first.as_str())), Ok(Vec::new()));
    assert_eq!(forge.checks(pr), Ok(pending));

    // A merged pull request's head is not queued either.
    forge
        .merge_pull_request(pr, MergeStrategy::Squash, None)
        .expect("merged");
    assert_eq!(forge.checks(pr), Ok(Vec::new()));
    assert_eq!(forge.check_runs(pr), Ok(Vec::new()));
}
