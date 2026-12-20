use std::collections::BTreeMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::*;
use crate::app::guard::Level;
use crate::app::spawn::SpawnState;
use crate::app::spawn::tick::{EpicSkip, Settings, Snapshot, plan};
use crate::domain::{DocumentSignature, Epic, Signature, TicketBody, TicketId};
use crate::fakes::FakeVcs;

const VERSION: &str = "0.6.5";
const BRANCH: &str = "feature/0.6.5";
const HEAD: &str = "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/board\"\n\n[vcs]\nkind = \"git\"\n";

fn manifest(extra: &str) -> Manifest {
    format!("{HEAD}\n[release]\nfolder = \".teams/releases/{{version}}\"\n\n{extra}")
        .parse()
        .expect("manifest parses")
}

fn signed(text: &str) -> String {
    DocumentSignature::sign(text, UNIX_EPOCH)
}

/// A project root holding a release folder with a signed objectives and design.
fn project() -> (tempfile::TempDir, String, String) {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = temp.path().join(".teams/releases").join(VERSION);
    std::fs::create_dir_all(&folder).expect("folder");
    let objectives = signed("# Objectives\n");
    let design = signed("# Design\n");
    std::fs::write(folder.join("objectives.md"), &objectives).expect("objectives");
    std::fs::write(folder.join("design.md"), &design).expect("design");
    (temp, objectives, design)
}

const OBJECTIVES: &str = ".teams/releases/0.6.5/objectives.md";
const DESIGN: &str = ".teams/releases/0.6.5/design.md";

fn versions() -> Vec<ReleaseVersion> {
    vec![ReleaseVersion::from(VERSION)]
}

fn waits(root: &Path, manifest: &Manifest, vcs: &FakeVcs) -> BTreeMap<ReleaseVersion, String> {
    planning_waits(root, manifest, vcs, &versions())
}

/// A signed epic of the release, with no task: planning is what it calls for.
fn release_epic() -> Epic {
    let body = TicketBody::from(format!("Release: {VERSION}\n\nGoal: epic"));
    Epic {
        id: TicketId::from(7),
        title: "Epic 7".into(),
        signature: Some(Signature::of(&body, UNIX_EPOCH)),
        planned_at: None,
        plan_again: None,
        records: Vec::new(),
        body,
        tasks: Vec::new(),
        challengers: Vec::new(),
    }
}

/// What a tick that read `waiting` skips the epic as, or `None` when it launches planning on it.
fn tick_skip(waiting: BTreeMap<ReleaseVersion, String>) -> Option<EpicSkip> {
    let snapshot = Snapshot {
        epics: vec![release_epic()],
        papers_waiting: waiting,
        ..Snapshot::default()
    };
    let settings = Settings {
        slots: 2,
        merge_per_tick: 1,
    };
    let planned = plan(&snapshot, &SpawnState::default(), Level::Green, settings);
    planned
        .epics
        .iter()
        .find(|(id, _)| *id == TicketId::from(7))
        .map(|(_, skip)| *skip)
}

#[test]
fn planning_waits_while_the_branch_is_missing() {
    let (temp, _, _) = project();
    let vcs = FakeVcs::default();
    let waiting = waits(temp.path(), &manifest(""), &vcs);
    let why = waiting.get(&ReleaseVersion::from(VERSION)).expect("waits");
    assert!(why.contains(BRANCH) && why.contains("missing"), "{why}");
    assert!(why.contains(OBJECTIVES) && why.contains(DESIGN), "{why}");
    assert_eq!(tick_skip(waiting), Some(EpicSkip::PapersNotPlaced));
}

#[test]
fn planning_waits_while_the_papers_differ() {
    let (temp, objectives, _) = project();
    let vcs = FakeVcs::default();
    vcs.set_file(BRANCH, OBJECTIVES, objectives.as_bytes());
    vcs.set_file(BRANCH, DESIGN, b"an older design");
    let folder = ReleaseFolder::of(temp.path(), &manifest(""), VERSION);
    assert_eq!(
        papers_placed(temp.path(), &folder, BRANCH, &vcs),
        Ok(PapersPlaced::No {
            missing: Vec::new(),
            differ: vec![DESIGN.to_owned()],
        })
    );
    let waiting = waits(temp.path(), &manifest(""), &vcs);
    let why = waiting.get(&ReleaseVersion::from(VERSION)).expect("waits");
    assert!(why.contains("differ") && why.contains(DESIGN), "{why}");
    assert!(!why.contains("missing"), "{why}");
    assert_eq!(tick_skip(waiting), Some(EpicSkip::PapersNotPlaced));
}

#[test]
fn planning_starts_once_the_branch_holds_the_signed_papers() {
    let (temp, objectives, design) = project();
    let vcs = FakeVcs::default();
    vcs.set_file(BRANCH, OBJECTIVES, objectives.as_bytes());
    vcs.set_file(BRANCH, DESIGN, design.as_bytes());
    let folder = ReleaseFolder::of(temp.path(), &manifest(""), VERSION);
    assert_eq!(
        papers_placed(temp.path(), &folder, BRANCH, &vcs),
        Ok(PapersPlaced::Yes)
    );
    let waiting = waits(temp.path(), &manifest(""), &vcs);
    assert!(waiting.is_empty(), "{waiting:?}");
    assert_eq!(tick_skip(waiting), None);
}

#[test]
fn isolated_project_plans_without_papers_on_the_branch() {
    let (temp, _, _) = project();
    let source = temp.path().join("source");
    std::fs::create_dir_all(source.join(".git")).expect("source");
    let isolated: Manifest = format!(
        "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"local\"\n\n[forge]\nkind = \"local\"\n\n[vcs]\nkind = \"git\"\n\n[release]\nfolder = \".teams/releases/{{version}}\"\n\n[isolated]\nsource = {}\n",
        toml::Value::String(source.to_string_lossy().into_owned())
    )
    .parse()
    .expect("isolated manifest parses");
    let vcs = FakeVcs::default();
    assert!(waits(temp.path(), &isolated, &vcs).is_empty());
}

#[test]
fn papers_are_placed_only_for_a_numbered_release() {
    const KEY: &str = "019b2f3e-7c1a-7d4e-9a2b-3c4d5e6f7a8b";
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = temp.path().join(".teams/releases").join(KEY);
    std::fs::create_dir_all(&folder).expect("folder");
    let release_toml = |text: &str| {
        std::fs::write(folder.join("release.toml"), text).expect("release.toml");
    };
    let design = signed("# Design\n");
    std::fs::write(folder.join("design.md"), &design).expect("design");
    let toml = format!("{HEAD}\n[release]\nfolder = \".teams/releases/{{version}}\"\n");
    std::fs::write(temp.path().join(".zaf.toml"), toml).expect("manifest");
    let composition = Composition::load_with_home(temp.path(), Some(&temp.path().join("home")))
        .expect("composition");
    let manifest = manifest("");
    let vcs = FakeVcs::default();
    let keys = [ReleaseVersion::from(KEY)];
    let why = || planning_waits(temp.path(), &manifest, &vcs, &keys).remove(&keys[0]);

    release_toml("");
    assert_eq!(why(), None);
    assert_eq!(place_missing(&composition, &keys), Vec::<String>::new());

    release_toml("number = \"0.6.7\"\n");
    let path = format!(".teams/releases/{KEY}/design.md");
    let waits = why().expect("waits");
    assert!(
        waits.contains("feature/0.6.7 ") && waits.contains(&path),
        "{waits}"
    );
    let failed = place_missing(&composition, &keys);
    assert!(
        matches!(failed.as_slice(), [line] if line.contains("feature/0.6.7:")),
        "{failed:?}"
    );
    vcs.set_file("feature/0.6.7", &path, design.as_bytes());
    assert_eq!(why(), None);

    release_toml("number = \"soon\"\n");
    let waits = why().expect("waits");
    assert!(waits.contains("release.toml"), "{waits}");
}

#[test]
fn project_with_the_old_isolation_section_still_waits_for_its_papers() {
    let (temp, _, _) = project();
    let old = manifest("[isolation]\nkind = \"process\"\n");
    let vcs = FakeVcs::default();
    let waiting = waits(temp.path(), &old, &vcs);
    assert!(waiting.contains_key(&ReleaseVersion::from(VERSION)));
}
