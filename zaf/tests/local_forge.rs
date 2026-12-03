//! The forge contract (`forge_contract/shared.rs`) on the local forge (0.6.1 D5): a bare store
//! made in a temporary folder, branches pushed to it from a working clone, and a check recorded as
//! the local CI records one, its run alive while the test runs.

#[path = "forge_contract/shared.rs"]
mod shared;

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::SystemTime;

use tempfile::TempDir;
use zaf::adapters::local_forge::LocalForge;
use zaf::adapters::local_forge::check_record::{CheckRecord, Timestamp, write_check};
use zaf::ports::{BranchName, CheckState, CommitId};

use shared::{ForgeFixture, forge_contract};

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

/// The local forge under the contract, with the folder it lives in: a store with `main` at one
/// commit; each new head a branch off `main` adding one file, pushed from a working clone; a
/// check written as the local CI writes one, at the branch's commit in the store.
fn local_fixture() -> (ForgeFixture<LocalForge>, TempDir) {
    let dir = tempfile::tempdir().expect("a folder");
    let work = dir.path().join("work");
    let store = dir.path().join("store.git");
    let state = dir.path().join("state");
    let records = state.join("forge");
    fs::create_dir(&work).expect("work");
    git(&work, &["init", "--quiet", "--initial-branch=main"]);
    fs::write(work.join("README.md"), "the contract\n").expect("file");
    git(&work, &["add", "."]);
    git(&work, &["commit", "--quiet", "-m", "first"]);
    git(
        dir.path(),
        &["clone", "--quiet", "--bare", "work", "store.git"],
    );
    git(&store, &["config", "user.name", "zaf test"]);
    git(&store, &["config", "user.email", "test@zaf.invalid"]);
    git(&work, &["remote", "add", "store", "../store.git"]);

    // A run is alive while a process group its folder records has a process: this test's own.
    let run = PathBuf::from("runs/ci-contract");
    fs::create_dir_all(state.join(&run)).expect("run folder");
    // SAFETY: `getpgrp` takes nothing and cannot fail.
    let group = unsafe { libc::getpgrp() };
    fs::write(state.join(&run).join("groups"), format!("{group}\n")).expect("groups");

    let new_head = {
        let work = work.clone();
        let made = Cell::new(0_u32);
        Box::new(move |word: &str| {
            made.set(made.get() + 1);
            let name = format!("zaf-forge-contract-{word}-{}", made.get());
            git(&work, &["checkout", "--quiet", "-B", &name, "main"]);
            let file = format!("zaf-forge-contract/{word}.txt");
            fs::create_dir_all(work.join("zaf-forge-contract")).expect("folder");
            fs::write(work.join(&file), format!("{name}\n")).expect("file");
            git(&work, &["add", "."]);
            git(&work, &["commit", "--quiet", "-m", &file]);
            git(&work, &["push", "--quiet", "store", &name]);
            BranchName::from(name.as_str())
        })
    };
    let record_check = {
        let store = store.clone();
        let records = records.clone();
        let run = Rc::new(run);
        Box::new(move |branch: &BranchName, state: CheckState| {
            let at = git(
                &store,
                &["rev-parse", &format!("refs/heads/{}", branch.as_str())],
            );
            let now = Timestamp::new(SystemTime::now());
            let record = CheckRecord {
                state,
                output: run.join("output"),
                started: now,
                ended: (state != CheckState::Pending).then_some(now),
                run: PathBuf::clone(&run),
            };
            write_check(&records, &CommitId::from(at.as_str()), &record).expect("recorded");
        })
    };
    let forge = LocalForge::open(&store, &records).expect("the forge opens");
    let fixture = ForgeFixture {
        forge,
        base: BranchName::from("main"),
        new_head,
        record_check,
    };
    (fixture, dir)
}

#[test]
fn local_forge_passes_the_forge_contract() {
    let (fixture, _dir) = local_fixture();
    forge_contract(&fixture);
}
