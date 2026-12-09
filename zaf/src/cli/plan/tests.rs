use std::ffi::OsString;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use super::{moved_lines, planning_folder};
use crate::app::actions::Caller;
use crate::app::plan::file::file;
use crate::app::plan::show::moved_waits;
use crate::domain::{DocumentSignature, TicketId};
use crate::fakes::{FakeBoard, FakeVcs};
use crate::manifest::Manifest;

const EPIC: u64 = 7;

/// A signed design whose vocabulary has `a.api` with a signature, `x` and `y` with none, and
/// `cli`, which the code holds at `src/cli.rs`.
const DESIGN: &str = "```toml vocabulary\n[areas]\n\"a\" = \"a\"\n\"b\" = \"b\"\n\"c\" = \"c\"\n\
    \"d\" = \"d\"\n[names.\"a.api\"]\nsignature = \"fn a()\"\n[names.\"x\"]\nno_signature = true\n\
    [names.\"y\"]\nno_signature = true\n[names.\"cli\"]\nno_signature = true\n\
    existing = \"src/cli.rs\"\n```\n";

fn manifest() -> Manifest {
    "[project]\nname = \"example\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n"
        .parse()
        .expect("manifest")
}

fn section(node: &str, writes: &str, provides: &str, needs: &str) -> String {
    format!(
        "Task: Build {node}\nNode: {node}\nGoal: {node} works\nScope: the part\n\
         Out of scope: the rest\nInterfaces: none\nDesign pages: D18\nAcceptance:\n- it works\n\
         Tests: it_works\nSecurity trigger: no\nModel: sonnet\nSize: S\n\
         Writes: {writes}\nProvides: {provides}\nNeeds: {needs}\n\n"
    )
}

#[test]
fn only_a_planning_caller_has_a_planning_folder() {
    let role = |name: &str| Caller::Role(name.into());
    let run = || Some(OsString::from("/state/runs/p"));
    assert_eq!(
        planning_folder(role("planning"), run()),
        Some(PathBuf::from("/state/runs/p"))
    );
    for (caller, run) in [
        (role("implement"), run()),
        (Caller::Engineer, run()),
        (role("planning"), None),
        (role("planning"), Some(OsString::new())),
    ] {
        assert_eq!(planning_folder(caller, run), None);
    }
}

#[test]
fn plan_show_names_each_moved_wait() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path();
    let folder = root.join(".teams/releases/0.6.0");
    std::fs::create_dir_all(&folder).expect("folder");
    std::fs::write(
        folder.join("design.md"),
        DocumentSignature::sign(DESIGN, UNIX_EPOCH),
    )
    .expect("design");
    let manifest = manifest();
    let vcs = FakeVcs::default();
    let head = manifest
        .branches
        .integration
        .as_ref()
        .replace("{version}", "0.6.0");
    vcs.set_paths(&head, &["src/cli.rs"]);
    let board = FakeBoard::default();
    board.add_epic(EPIC.into(), "release");
    board.set_body(EPIC.into(), "Release: 0.6.0\n\nThe epic.");

    // A's need on cli is met by the code; D's on a.api is lifted to the interface; C's on x is
    // implied by A, then B, then C.
    let plan = [
        section("A", "a", "a.api, x", "cli"),
        section("B", "b", "y", "x"),
        section("C", "c", "none", "x, y"),
        section("D", "d", "none", "a.api"),
    ]
    .concat();
    let epic = TicketId::from(EPIC);
    let filed = file(root, &manifest, &board, &vcs, epic, plan.as_bytes(), None).expect("filed");
    let expected = "wait A on cli: dropped, met by existing code\n\
                    wait C on x: dropped, implied by another path\n\
                    wait D on a.api: moved, lifted to the interface\n";
    // `plan file` prints them after its summary.
    assert_eq!(moved_lines(&filed.moved), expected);

    // `plan show` derives the same from the plan record, the optimiser run again.
    let shown = moved_waits(root, &manifest, &board, &vcs, epic).expect("the moved waits");
    assert_eq!(moved_lines(&shown), expected);
}
