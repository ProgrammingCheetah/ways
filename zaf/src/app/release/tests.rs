use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::domain::plan::{Area, Name, Vocabulary};
use crate::domain::{Signature, Ticket, TicketId, TicketState, all_signed, with_release};
use crate::fakes::{FakeBoard, FakeVcs};
use crate::ports::Board;

use super::released::time::Seen;
use super::*;

const MINIMAL: &str =
    "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

fn manifest(extra: &str) -> Manifest {
    format!("{MINIMAL}\n{extra}")
        .parse()
        .expect("the manifest loads")
}

fn folder_in(root: &Path, extra: &str) -> ReleaseFolder {
    ReleaseFolder::of(root, &manifest(extra), "0.6.0")
}

#[test]
fn release_folder_defaults_to_teams_releases() {
    let root = Path::new("/project");
    let folder = folder_in(root, "");
    assert_eq!(folder.path(), root.join(".teams/releases/0.6.0"));
    assert_eq!(
        folder.design_document(),
        root.join(".teams/releases/0.6.0/design.md")
    );
}

#[test]
fn release_folder_reads_the_manifest_pattern() {
    let root = Path::new("/project");
    let folder = folder_in(root, "[release]\nfolder = \"papers/{version}\"\n");
    assert_eq!(folder.path(), root.join("papers/0.6.0"));
}

#[test]
fn a_release_folder_pattern_must_hold_the_version_and_stay_relative() {
    for folder in ["papers/next", "/papers/{version}"] {
        let text = format!("{MINIMAL}\n[release]\nfolder = \"{folder}\"\n");
        assert!(text.parse::<Manifest>().is_err(), "{folder} is refused");
    }
}

#[test]
fn objectives_md_wins_over_scope_md() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    folder.ensure().expect("ensure");
    std::fs::write(folder.path().join("scope.md"), "scope").expect("scope");
    std::fs::write(folder.path().join("objectives.md"), "objectives").expect("objectives");
    assert_eq!(
        folder.objectives_document(),
        Some(folder.path().join("objectives.md"))
    );
}

#[test]
fn scope_md_is_read_when_alone() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    folder.ensure().expect("ensure");
    assert_eq!(folder.objectives_document(), None, "an empty folder");
    std::fs::write(folder.path().join("scope.md"), "scope").expect("scope");
    assert_eq!(
        folder.objectives_document(),
        Some(folder.path().join("scope.md"))
    );
}

#[test]
fn a_missing_release_folder_names_no_objectives() {
    let temp = tempfile::tempdir().expect("temp dir");
    assert_eq!(folder_in(temp.path(), "").objectives_document(), None);
}

const SIGNED_AT: SystemTime = UNIX_EPOCH;

fn write(folder: &ReleaseFolder, name: &str, text: &str) {
    folder.ensure().expect("ensure");
    std::fs::write(folder.path().join(name), text).expect("write");
}

fn write_signed(folder: &ReleaseFolder, name: &str, body: &str) {
    write(folder, name, &DocumentSignature::sign(body, SIGNED_AT));
}

fn epic_of(version: &str) -> Epic {
    let body = with_release(version, "Goal: build it.");
    Epic {
        id: 7.into(),
        title: "release".into(),
        signature: Some(Signature::of(&body.as_str().into(), SIGNED_AT)),
        body: body.as_str().into(),
        tasks: Vec::new(),
        planned_at: None,
        plan_again: None,
        records: Vec::new(),
        challengers: Vec::new(),
    }
}

#[test]
fn understanding_is_due_first_in_a_new_folder() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    assert_eq!(
        phase_due(&folder, &[], "0.6.0"),
        PhaseDue {
            phase: Phase::Understanding,
            malformed: Vec::new()
        }
    );
    folder.ensure().expect("ensure");
    assert_eq!(phase_due(&folder, &[], "0.6.0").phase, Phase::Understanding);
    write(&folder, "objectives.md", "Objectives, not signed.\n");
    assert_eq!(phase_due(&folder, &[], "0.6.0").phase, Phase::Understanding);
}

#[test]
fn objectives_due_once_understanding_is_signed() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed(&folder, "understanding.md", "Understanding.\n");
    assert_eq!(
        phase_due(&folder, &[], "0.6.0"),
        PhaseDue {
            phase: Phase::Objectives,
            malformed: Vec::new()
        }
    );
    write_signed(&folder, "objectives.md", "Objectives.\n");
    assert_eq!(phase_due(&folder, &[], "0.6.0").phase, Phase::Design);
}

#[test]
fn folder_with_signed_objectives_and_no_understanding_reads_as_today() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed(&folder, "objectives.md", "Objectives.\n");
    assert_eq!(phase_due(&folder, &[], "0.6.0").phase, Phase::Design);
    write_signed(&folder, "design.md", "Design.\n");
    assert_eq!(phase_due(&folder, &[], "0.6.0").phase, Phase::Nothing);
}

#[test]
fn folder_with_signed_scope_and_no_understanding_reads_as_today() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed(&folder, "scope.md", "Scope.\n");
    assert_eq!(phase_due(&folder, &[], "0.6.0").phase, Phase::Design);
    write_signed(&folder, "design.md", "Design.\n");
    assert_eq!(phase_due(&folder, &[], "0.6.0").phase, Phase::Nothing);
}

#[test]
fn phase_name_of_understanding_is_understanding() {
    assert_eq!(Phase::Understanding.name(), "understanding");
    assert_eq!(
        crate::app::begin::phase_word(Phase::Understanding),
        "understanding"
    );
}

#[test]
fn signed_scope_without_design_is_design_due() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed(&folder, "scope.md", "Scope.\n");
    assert_eq!(phase_due(&folder, &[], "0.6.0").phase, Phase::Design);
}

#[test]
fn signed_design_without_an_epic_is_nothing_due() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed(&folder, "objectives.md", "Objectives.\n");
    write_signed(&folder, "design.md", "Design.\n");
    let other = [epic_of("0.7.0")];
    assert_eq!(phase_due(&folder, &[], "0.6.0").phase, Phase::Nothing);
    assert_eq!(phase_due(&folder, &other, "0.6.0").phase, Phase::Nothing);
}

const VERSION: &str = "0.6.0";

/// A folder under `root` with both documents signed.
fn signed_folder(root: &Path) {
    let folder = folder_in(root, "");
    write_signed(&folder, "objectives.md", "Objectives.\n");
    write_signed(&folder, "design.md", "Design.\n");
}

/// Puts an open epic of the version on the board, signed or not; `done` gives it a done task and
/// the challenger's report, so that it reads as done.
fn put_epic(board: &FakeBoard, id: u64, signed: bool, done: bool) {
    let id = TicketId::from(id);
    if done {
        board.add_challenged_epic(id, "epic");
    } else {
        board.add_epic(id, "epic");
    }
    let body = with_release(VERSION, "Goal: build it.");
    board.set_body(id, &body);
    if signed || done {
        board
            .sign(id, &Signature::of(&body.as_str().into(), SIGNED_AT))
            .expect("signs");
    }
    if done {
        board.add_ticket(Ticket {
            id: TicketId::from(id.get() + 100),
            epic: Some(id),
            title: "task".into(),
            body: "".into(),
            state: Some(TicketState::Done),
            url: "".into(),
            kind: None,
        });
    }
}

fn stage_at(root: &Path, board: &FakeBoard) -> Stage {
    stage(root, &manifest(""), board, VERSION).expect("the stage reads")
}

#[test]
fn stage_objectives_unsigned() {
    let temp = tempfile::tempdir().expect("temp dir");
    assert_eq!(
        stage_at(temp.path(), &FakeBoard::default()),
        Stage::Objectives
    );
}

#[test]
fn stage_design_unsigned() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed(&folder, "objectives.md", "Objectives.\n");
    assert_eq!(stage_at(temp.path(), &FakeBoard::default()), Stage::Design);
}

#[test]
fn stage_epics_while_one_unsigned() {
    let temp = tempfile::tempdir().expect("temp dir");
    signed_folder(temp.path());
    let board = FakeBoard::default();
    put_epic(&board, 7, false, false);
    let Stage::Epics(epics) = stage_at(temp.path(), &board) else {
        panic!("expected the epics stage");
    };
    assert_eq!(epics.len(), 1);
    assert!(epics[0].unsigned);
    assert_eq!(epics[0].epic.number, TicketId::from(7));
}

#[test]
fn stage_build_when_all_signed() {
    let temp = tempfile::tempdir().expect("temp dir");
    signed_folder(temp.path());
    let board = FakeBoard::default();
    put_epic(&board, 7, true, false);
    put_epic(&board, 8, true, true);
    assert_eq!(stage_at(temp.path(), &board), Stage::Build);
}

#[test]
fn stage_built_when_all_done() {
    let temp = tempfile::tempdir().expect("temp dir");
    signed_folder(temp.path());
    let board = FakeBoard::default();
    put_epic(&board, 7, true, true);
    assert_eq!(stage_at(temp.path(), &board), Stage::Built);
}

#[test]
fn stage_built_when_no_open_epic_after_design() {
    let temp = tempfile::tempdir().expect("temp dir");
    signed_folder(temp.path());
    assert_eq!(stage_at(temp.path(), &FakeBoard::default()), Stage::Built);
}

#[test]
fn due_releases_leaves_out_a_built_version() {
    let temp = tempfile::tempdir().expect("temp dir");
    signed_folder(temp.path());
    let due = due_releases(temp.path(), &manifest(""), &[], &|_| false);
    assert_eq!(due, Vec::new());
}

/// 0.6.6 D9: a due release carries its key and the name the Engineer reads, its label before it
/// has a number; one numbered before labels shows its number.
#[test]
fn due_releases_carry_the_release_as_shown() {
    use crate::app::releases::{ReleaseFile, write_release_file};
    const ID: &str = "01a3185c-5000-7bab-abab-abababababab";
    let temp = tempfile::tempdir().expect("temp dir");
    for key in [ID, "0.6.5"] {
        ReleaseFolder::of(temp.path(), &manifest(""), key)
            .ensure()
            .expect("its folder");
    }
    let file = ReleaseFile {
        label: Some(crate::domain::Label::parse("Steadier build").expect("a label")),
        ..ReleaseFile::default()
    };
    let folder = ReleaseFolder::of(temp.path(), &manifest(""), ID);
    write_release_file(folder.path(), &file).expect("its file");

    let due = due_releases(temp.path(), &manifest(""), &[], &|_| false);

    let named: Vec<(&str, &str)> = due
        .iter()
        .map(|due| (due.version.as_str(), due.shown.as_str()))
        .collect();
    // In the one order: the one with no paper after the one its ID dates (D14).
    assert_eq!(named, [(ID, "Steadier build"), ("0.6.5", "0.6.5")]);
    assert_eq!(due[0].command(), format!("zaf begin --version {ID}"));
}

#[test]
fn all_signed_false_without_epics() {
    assert!(!all_signed(&[], VERSION));
    assert!(!all_signed(&[epic_of("0.7.0")], VERSION));
}

#[test]
fn all_signed_false_with_one_unsigned() {
    let mut unsigned = epic_of(VERSION);
    unsigned.signature = None;
    assert!(!all_signed(&[epic_of(VERSION), unsigned], VERSION));
}

#[test]
fn all_signed_true_when_every_epic_signed() {
    assert!(all_signed(&[epic_of(VERSION), epic_of(VERSION)], VERSION));
}

#[test]
fn signed_design_with_an_epic_is_nothing_due() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed(&folder, "objectives.md", "Objectives.\n");
    write_signed(&folder, "design.md", "Design.\n");
    let due = phase_due(&folder, &[epic_of("0.6.0")], "0.6.0");
    assert_eq!(due.phase, Phase::Nothing);
    assert!(due.malformed.is_empty());
}

#[test]
fn edited_objectives_make_objectives_due_again() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed(&folder, "understanding.md", "Understanding.\n");
    write_signed(&folder, "objectives.md", "Objectives.\n");
    write_signed(&folder, "design.md", "Design.\n");
    let epics = [epic_of("0.6.0")];
    assert_eq!(phase_due(&folder, &epics, "0.6.0").phase, Phase::Nothing);
    let path = folder.path().join("objectives.md");
    let text = std::fs::read_to_string(&path).expect("read");
    std::fs::write(&path, format!("{text}One more objective.\n")).expect("edit");
    assert_eq!(phase_due(&folder, &epics, "0.6.0").phase, Phase::Objectives);
}

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + std::time::Duration::from_secs(seconds)
}

fn write_signed_at(folder: &ReleaseFolder, name: &str, seconds: u64) {
    write(
        folder,
        name,
        &DocumentSignature::sign("Body.\n", at(seconds)),
    );
}

#[test]
fn objectives_signed_before_the_understanding_are_due_again() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed_at(&folder, "objectives.md", 10);
    write_signed_at(&folder, "design.md", 20);
    write_signed_at(&folder, "understanding.md", 15);
    assert_eq!(phase_due(&folder, &[], VERSION).phase, Phase::Objectives);
    write_signed_at(&folder, "understanding.md", 10);
    assert_eq!(phase_due(&folder, &[], VERSION).phase, Phase::Nothing);
}

#[test]
fn design_signed_before_the_objectives_is_due_again() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed_at(&folder, "understanding.md", 5);
    write_signed_at(&folder, "objectives.md", 20);
    write_signed_at(&folder, "design.md", 15);
    assert_eq!(phase_due(&folder, &[], VERSION).phase, Phase::Design);
    write_signed_at(&folder, "design.md", 25);
    assert_eq!(phase_due(&folder, &[], VERSION).phase, Phase::Nothing);
}

#[test]
fn older_folder_with_a_design_older_than_its_objectives_reads_as_today() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed_at(&folder, "objectives.md", 20);
    write_signed_at(&folder, "design.md", 15);
    assert_eq!(phase_due(&folder, &[], VERSION).phase, Phase::Nothing);
}

#[test]
fn older_folder_with_edited_objectives_has_objectives_due() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed(&folder, "objectives.md", "Objectives.\n");
    let path = folder.path().join("objectives.md");
    let text = std::fs::read_to_string(&path).expect("read");
    std::fs::write(&path, format!("{text}One more objective.\n")).expect("edit");
    let due = phase_due(&folder, &[], VERSION);
    assert_eq!(due.phase, Phase::Objectives);
    assert!(due.malformed.is_empty());
}

#[test]
fn older_folder_with_a_malformed_block_names_its_line() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write(
        &folder,
        "objectives.md",
        "---\nsigned: yesterday\nhash: nope\n---\nBody.\n",
    );
    let due = phase_due(&folder, &[], VERSION);
    assert_eq!(due.phase, Phase::Objectives);
    assert_eq!(due.malformed.len(), 1);
    assert_eq!(due.malformed[0].line, 2);
}

#[test]
fn new_folder_with_a_draft_header_still_has_understanding_due() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write(&folder, "objectives.md", "---\nstatus: draft\n---\nBody.\n");
    assert_eq!(phase_due(&folder, &[], VERSION).phase, Phase::Understanding);
}

#[test]
fn signed_at_reads_a_documents_signed_time() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    let at = UNIX_EPOCH + std::time::Duration::from_secs(1_765_000_000);
    write(
        &folder,
        "design.md",
        &DocumentSignature::sign("Design.\n", at),
    );
    assert_eq!(signed_at(&folder.design_document()), Some(at));
}

#[test]
fn signed_at_is_none_for_an_unsigned_document() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    assert_eq!(signed_at(&folder.design_document()), None, "missing");
    write(&folder, "design.md", "Design, not signed.\n");
    assert_eq!(signed_at(&folder.design_document()), None, "no block");
    write_signed(&folder, "objectives.md", "Objectives.\n");
    let path = folder.path().join("objectives.md");
    let text = std::fs::read_to_string(&path).expect("read");
    std::fs::write(&path, format!("{text}An edit.\n")).expect("edit");
    assert_eq!(signed_at(&path), None, "edited since it was signed");
}

#[test]
fn malformed_block_is_objectives_due_with_its_line() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed(&folder, "understanding.md", "Understanding.\n");
    write(
        &folder,
        "objectives.md",
        "---\nsigned: yesterday\nhash: nope\n---\nBody.\n",
    );
    let due = phase_due(&folder, &[], "0.6.0");
    assert_eq!(due.phase, Phase::Objectives);
    assert_eq!(due.malformed.len(), 1);
    assert_eq!(due.malformed[0].path, folder.path().join("objectives.md"));
    assert_eq!(due.malformed[0].line, 2);
}

#[test]
fn ensure_creates_a_missing_release_folder() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    assert!(!folder.path().exists());
    folder.ensure().expect("ensure creates it");
    assert!(folder.path().is_dir());
    std::fs::write(folder.path().join("design.md"), "kept").expect("write");
    folder.ensure().expect("ensure leaves it");
    assert_eq!(
        std::fs::read_to_string(folder.design_document()).expect("read"),
        "kept"
    );
}

fn release_folders(root: &Path, names: &[&str]) {
    for name in names {
        std::fs::create_dir_all(root.join(".teams/releases").join(name)).expect("folder");
    }
}

fn next(root: &Path, extra: &str, vcs: &crate::fakes::FakeVcs) -> String {
    next_version(root, &manifest(extra), Some(vcs)).to_string()
}

const TAGGED: &str = "[release]\ntag = \"zaf-v{version}\"\n";

#[test]
fn next_version_with_nothing_is_0_1_0() {
    let temp = tempfile::tempdir().expect("temp dir");
    let vcs = crate::fakes::FakeVcs::default();
    assert_eq!(next(temp.path(), "", &vcs), "0.1.0");
    assert_eq!(next(temp.path(), TAGGED, &vcs), "0.1.0");
    assert_eq!(
        next_version(temp.path(), &manifest(""), None).to_string(),
        "0.1.0"
    );
}

#[test]
fn next_version_from_folders_alone() {
    let temp = tempfile::tempdir().expect("temp dir");
    release_folders(temp.path(), &["0.4.3", "0.5.2"]);
    let vcs = crate::fakes::FakeVcs::default();
    vcs.tag("zaf-v9.0.0");
    // No `[release] tag`: the tags are not read.
    assert_eq!(next(temp.path(), "", &vcs), "0.5.3");
    assert_eq!(
        next_version(temp.path(), &manifest(""), None).to_string(),
        "0.5.3"
    );
}

#[test]
fn next_version_takes_the_highest_of_tags_and_folders() {
    let temp = tempfile::tempdir().expect("temp dir");
    release_folders(temp.path(), &["0.5.2"]);
    let vcs = crate::fakes::FakeVcs::default();
    vcs.tag("zaf-v0.5.1");
    assert_eq!(next(temp.path(), TAGGED, &vcs), "0.5.3");
    vcs.tag("zaf-v0.7.0");
    assert_eq!(next(temp.path(), TAGGED, &vcs), "0.7.1");
    // A tag of another pattern is no release tag.
    vcs.tag("other-v3.0.0");
    assert_eq!(next(temp.path(), TAGGED, &vcs), "0.7.1");
}

#[test]
fn next_version_skips_names_that_are_not_versions() {
    let temp = tempfile::tempdir().expect("temp dir");
    release_folders(temp.path(), &["0.4.3", "0.5.2", "notes", "1.x"]);
    let vcs = crate::fakes::FakeVcs::default();
    vcs.tag("zaf-vnext");
    vcs.tag("zaf-v2");
    assert_eq!(next(temp.path(), TAGGED, &vcs), "0.5.3");
}

const CONVERTED_ID: &str = "01a3185c-5000-7bab-abab-abababababab";

fn release_file(root: &Path, folder: &str, text: &str) {
    release_folders(root, &[folder]);
    let path = root.join(".teams/releases").join(folder);
    std::fs::write(path.join("release.toml"), text).expect("release.toml");
}

#[test]
fn next_number_counts_numbers_out_or_not() {
    let temp = tempfile::tempdir().expect("temp dir");
    let vcs = crate::fakes::FakeVcs::default();
    // Out: the tag alone holds 0.6.4. Not out: a folder's name, then a file's number.
    vcs.tag("zaf-v0.6.4");
    release_folders(temp.path(), &["0.6.5"]);
    assert_eq!(next(temp.path(), TAGGED, &vcs), "0.6.6");
    release_file(temp.path(), CONVERTED_ID, "number = \"0.6.8\"\n");
    assert_eq!(next(temp.path(), TAGGED, &vcs), "0.6.9");
    vcs.tag("zaf-v0.6.11");
    assert_eq!(next(temp.path(), TAGGED, &vcs), "0.6.12");
}

#[test]
fn next_number_skips_a_converted_releases_old_number() {
    let temp = tempfile::tempdir().expect("temp dir");
    let vcs = crate::fakes::FakeVcs::default();
    release_folders(temp.path(), &["0.6.6"]);
    let file = "label = \"zaf for work\"\nwas = \"0.7.0\"\n";
    release_file(temp.path(), CONVERTED_ID, file);
    assert_eq!(next(temp.path(), TAGGED, &vcs), "0.6.7");
}

/// `git hash-object` run on the file: the value the signoff row must hold.
fn git_hash_object(path: &Path) -> String {
    let output = std::process::Command::new("git")
        .arg("hash-object")
        .arg(path)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git hash-object failed");
    String::from_utf8(output.stdout)
        .expect("utf-8")
        .trim()
        .to_owned()
}

const DESIGN_BODY: &str = "# Design\n\nThe design, line by line.\n";

#[test]
fn design_signed_through_signoff_row() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write(&folder, "design.md", DESIGN_BODY);
    let hash = git_hash_object(&folder.design_document());
    let other = "0".repeat(40);
    write(
        &folder,
        "signoff.md",
        &format!(
            "| file | hash |\n|---|---|\n| `objectives.md` | `{other}` |\n| `design.md` | `{hash}` | note |\n"
        ),
    );
    assert!(document_signed(&folder, &folder.design_document()));
}

#[test]
fn design_with_stale_signoff_hash_is_unsigned() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write(&folder, "design.md", DESIGN_BODY);
    let stale = git_hash_object(&folder.design_document());
    write(
        &folder,
        "signoff.md",
        &format!("| `design.md` | `{stale}` |\n"),
    );
    assert!(document_signed(&folder, &folder.design_document()));
    write(&folder, "design.md", &format!("{DESIGN_BODY}An edit.\n"));
    assert!(!document_signed(&folder, &folder.design_document()));
}

#[test]
fn a_signoff_row_for_another_file_or_a_sha256_does_not_sign() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write(&folder, "design.md", DESIGN_BODY);
    let hash = git_hash_object(&folder.design_document());
    let sha256 = "a".repeat(64);
    write(
        &folder,
        "signoff.md",
        &format!("| `scope.md` | `{hash}` |\n| `design.md` | `{sha256}` |\n"),
    );
    assert!(!document_signed(&folder, &folder.design_document()));
}

#[test]
fn design_signed_through_zaf_block() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    write_signed(&folder, "design.md", DESIGN_BODY);
    assert!(document_signed(&folder, &folder.design_document()));
}

#[test]
fn design_signed_neither_way_is_unsigned() {
    let temp = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(temp.path(), "");
    assert!(
        !document_signed(&folder, &folder.design_document()),
        "missing"
    );
    write(&folder, "design.md", DESIGN_BODY);
    assert!(!document_signed(&folder, &folder.design_document()));
}

const VOCABULARY_DESIGN: &str = "# Design

```toml vocabulary
[areas]
\"prompts\" = \"the standing briefs\"

[names.\"mcp.catalog\"]
signature = \"fn catalog() -> Vec<Tool>\"
epic = 1157

[names.\"cli\"]
no_signature = true
existing = \"zaf/src/cli.rs\"
```
";

fn vocabulary_of(root: &Path, vcs: &FakeVcs) -> Result<Vocabulary, VocabularyLoadError> {
    release_vocabulary(root, &manifest(""), vcs, &epic_of("0.6.0"))
}

fn vcs_holding(paths: &[&str]) -> FakeVcs {
    let vcs = FakeVcs::default();
    vcs.set_paths("feature/0.6.0", paths);
    vcs
}

#[test]
fn release_vocabulary_loads_from_signed_design() {
    let temp = tempfile::tempdir().expect("temp dir");
    write_signed(&folder_in(temp.path(), ""), "design.md", VOCABULARY_DESIGN);
    let vcs = vcs_holding(&["zaf/src/cli.rs"]);
    let loaded = vocabulary_of(temp.path(), &vcs).expect("loads");
    assert!(loaded.areas.contains(&Area::from("prompts")));
    assert!(loaded.signature.contains(&Name::from("mcp.catalog")));
    assert!(loaded.existing.contains(&Name::from("cli")));
}

#[test]
fn release_vocabulary_refuses_unsigned_design() {
    let temp = tempfile::tempdir().expect("temp dir");
    write(&folder_in(temp.path(), ""), "design.md", VOCABULARY_DESIGN);
    let vcs = vcs_holding(&["zaf/src/cli.rs"]);
    let error = vocabulary_of(temp.path(), &vcs).expect_err("refused");
    assert!(matches!(error, VocabularyLoadError::Unsigned { .. }));
    assert!(error.to_string().contains("sign it"), "{error}");
}

#[test]
fn release_vocabulary_refuses_missing_existing_path() {
    let temp = tempfile::tempdir().expect("temp dir");
    write_signed(&folder_in(temp.path(), ""), "design.md", VOCABULARY_DESIGN);
    let vcs = vcs_holding(&["README.md"]);
    let error = vocabulary_of(temp.path(), &vcs).expect_err("refused");
    assert!(error.to_string().contains("zaf/src/cli.rs"), "{error}");
    assert!(error.to_string().contains("\"cli\""), "{error}");
}

#[test]
fn release_vocabulary_empty_without_block() {
    let temp = tempfile::tempdir().expect("temp dir");
    write_signed(&folder_in(temp.path(), ""), "design.md", DESIGN_BODY);
    let loaded = vocabulary_of(temp.path(), &FakeVcs::default()).expect("loads");
    assert_eq!(loaded, Vocabulary::default());
}

#[test]
fn release_vocabulary_passes_a_parse_refusal_on() {
    let temp = tempfile::tempdir().expect("temp dir");
    write_signed(
        &folder_in(temp.path(), ""),
        "design.md",
        "```toml vocabulary\n[names.\"a\"]\n```\n",
    );
    let error = vocabulary_of(temp.path(), &FakeVcs::default()).expect_err("refused");
    assert!(matches!(error, VocabularyLoadError::Block { .. }));
    assert!(error.to_string().contains("neither signature"), "{error}");
}

const TWO_MISSING_DESIGN: &str = "# Design

```toml vocabulary
[names.\"cli\"]
no_signature = true
existing = \"zaf/src/cli.rs\"

[names.\"app\"]
no_signature = true
existing = \"zaf/src/app.rs\"
```
";

#[test]
fn design_sign_refuses_a_missing_existing_path() {
    let temp = tempfile::tempdir().expect("temp dir");
    // Not signed yet: it is what the Engineer is about to sign.
    write(&folder_in(temp.path(), ""), "design.md", TWO_MISSING_DESIGN);
    // The integration branch is not cut: the default branch is read, and holds neither path.
    let vcs = FakeVcs::default();
    vcs.set_paths("main", &["README.md"]);
    let why = missing_paths_refusal(
        temp.path(),
        &manifest(""),
        &vcs,
        "0.6.0",
        Design::ToSign,
        Some("main"),
    )
    .expect("refused");
    assert!(why.contains("zaf/src/cli.rs"), "{why}");
    assert!(why.contains("zaf/src/app.rs"), "{why}");
    assert!(why.contains("main"), "{why}");
    vcs.set_paths("main", &["zaf/src/cli.rs", "zaf/src/app.rs"]);
    assert_eq!(
        missing_paths_refusal(
            temp.path(),
            &manifest(""),
            &vcs,
            "0.6.0",
            Design::ToSign,
            Some("main")
        ),
        None
    );
}

fn forge_with_release_pull(merged: bool, closed: bool) -> crate::fakes::FakeForge {
    let forge = crate::fakes::FakeForge::default();
    let pr = forge
        .open_pr(&crate::fakes::PrRequest {
            slice: "feature/0.6.0".into(),
            base: "main".into(),
            title: "Release 0.6.0".to_owned(),
            body: String::new(),
        })
        .expect("opens");
    if merged {
        forge.merge(pr).expect("merges");
    }
    if closed {
        forge.close(pr).expect("closes");
    }
    forge
}

struct Scene {
    dir: tempfile::TempDir,
    state: tempfile::TempDir,
}

impl Scene {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("dir"),
            state: tempfile::tempdir().expect("state"),
        }
    }

    fn released(
        &self,
        manifest: &Manifest,
        vcs: Option<&dyn Vcs>,
        forge: &crate::fakes::FakeForge,
        version: &str,
    ) -> bool {
        let (root, state) = (self.dir.path(), self.state.path());
        is_released_by(state, root, manifest, vcs, Some(forge), version)
    }

    fn seen(&self, version: &str) -> bool {
        self.kept(version) != Seen::No
    }

    fn kept(&self, version: &str) -> Seen {
        released::time::seen(self.state.path(), &ReleaseVersion::from(version))
    }

    /// Writes the release's file as `text`, as an older zaf or a broken write left it.
    fn kept_as(&self, version: &str, text: &str) {
        let folder = self.state.path().join("cache/released");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(folder.join(version), text).expect("file");
    }
}

/// A time with a fraction of a second, which the cache must keep.
fn merge_time() -> SystemTime {
    UNIX_EPOCH + std::time::Duration::new(1_800_000_000, 5)
}

fn forge_merged_at(at: SystemTime) -> crate::fakes::FakeForge {
    let forge = forge_with_release_pull(true, false);
    let pull = forge
        .merged_from(&"feature/0.6.0".into(), &"main".into())
        .expect("answers")
        .expect("merged");
    forge.set_merged_at(pull.number, at).expect("arranged");
    forge
}

#[test]
fn untagged_release_date_is_its_pull_requests_merge() {
    let (scene, manifest) = (Scene::new(), manifest(""));
    let forge = forge_merged_at(merge_time());
    assert!(scene.released(&manifest, None, &forge, "0.6.0"));
    assert_eq!(scene.kept("0.6.0"), Seen::At(merge_time()));
}

#[test]
fn released_cache_keeps_the_time() {
    let scene = Scene::new();
    let (state, key) = (scene.state.path(), ReleaseVersion::from("0.6.0"));
    assert_eq!(scene.kept("0.6.0"), Seen::No);
    released::time::keep(state, &key, merge_time()).expect("kept");
    assert_eq!(scene.kept("0.6.0"), Seen::At(merge_time()));
    for text in ["released\n", "released", "", "2027-01"] {
        scene.kept_as("0.6.0", text);
        assert_eq!(scene.kept("0.6.0"), Seen::TimeUnknown, "{text:?}");
    }
    let before_1970 = UNIX_EPOCH - std::time::Duration::from_secs(1);
    assert!(released::time::keep(state, &key, before_1970).is_err());
}

#[test]
fn released_cache_without_a_time_asks_the_forge_again() {
    let (scene, manifest) = (Scene::new(), manifest(""));
    scene.kept_as("0.6.0", "released\n");
    // A forge with no such merge takes nothing back.
    let silent = crate::fakes::FakeForge::default();
    assert!(scene.released(&manifest, None, &silent, "0.6.0"));
    assert_eq!(scene.kept("0.6.0"), Seen::TimeUnknown);
    // Nor does a key with no number, so with no branch to ask about.
    scene.kept_as("unnumbered", "released\n");
    assert!(scene.released(&manifest, None, &silent, "unnumbered"));

    let forge = forge_merged_at(merge_time());
    let asked = forge.calls("merged_from");
    for _ in 0..2 {
        assert!(scene.released(&manifest, None, &forge, "0.6.0"));
    }
    assert_eq!(forge.calls("merged_from"), asked + 1);
    assert_eq!(scene.kept("0.6.0"), Seen::At(merge_time()));
}

#[test]
fn merged_release_pull_request_means_released_without_a_tag_pattern() {
    let (scene, manifest) = (Scene::new(), manifest(""));
    let forge = forge_with_release_pull(true, false);
    assert!(scene.released(&manifest, None, &forge, "0.6.0"));
    assert!(!scene.released(&manifest, None, &forge, "0.7.0"));
}

#[test]
fn closed_unmerged_pull_request_is_no_release() {
    let (scene, manifest) = (Scene::new(), manifest(""));
    let forge = forge_with_release_pull(false, true);
    assert!(!scene.released(&manifest, None, &forge, "0.6.0"));
    assert!(!scene.seen("0.6.0"));
}

#[test]
fn tag_pattern_is_the_only_answer_when_there_is_one() {
    let scene = Scene::new();
    let manifest = manifest("[release]\ntag = \"v{version}\"\n");
    let forge = forge_with_release_pull(true, false);
    let vcs = FakeVcs::default();
    assert!(!scene.released(&manifest, Some(&vcs), &forge, "0.6.0"));
    assert_eq!(forge.calls("merged_from"), 0, "the forge is not asked");
    vcs.tag("v0.6.0");
    assert!(scene.released(&manifest, Some(&vcs), &forge, "0.6.0"));
}

const LABELLED: &str = "019b0000-0000-7000-8000-000000000001";

/// The folder of a labelled release, with the number its `release.toml` gives, if any.
fn labelled(scene: &Scene, manifest: &Manifest, number: Option<&str>) {
    let folder = ReleaseFolder::of(scene.dir.path(), manifest, LABELLED);
    std::fs::create_dir_all(folder.path()).expect("folder");
    let number = number.map_or_else(String::new, |number| format!("number = \"{number}\"\n"));
    let text = format!("label = \"Steadier build\"\n{number}");
    std::fs::write(folder.path().join("release.toml"), text).expect("release.toml");
}

#[test]
fn integration_branch_of_a_labelled_release_is_made_from_its_number() {
    let (scene, manifest) = (Scene::new(), manifest(""));
    labelled(&scene, &manifest, Some("0.6.0"));
    assert_eq!(
        release_branch(scene.dir.path(), &manifest, LABELLED),
        Some(BranchName::from("feature/0.6.0"))
    );
    let forge = forge_with_release_pull(true, false);
    assert!(scene.released(&manifest, None, &forge, LABELLED));
}

#[test]
fn labelled_release_with_no_number_has_no_integration_branch() {
    let (scene, manifest) = (Scene::new(), manifest(""));
    labelled(&scene, &manifest, None);
    assert_eq!(release_branch(scene.dir.path(), &manifest, LABELLED), None);
    let forge = forge_with_release_pull(true, false);
    assert!(!scene.released(&manifest, None, &forge, LABELLED));
    assert_eq!(forge.calls("merged_from"), 0, "the forge is not asked");
}

#[test]
fn labelled_release_is_out_when_its_numbers_tag_exists() {
    let scene = Scene::new();
    let manifest = manifest("[release]\ntag = \"v{version}\"\n");
    let vcs = FakeVcs::default();
    let out = || is_released(scene.dir.path(), &manifest, Some(&vcs), LABELLED);
    labelled(&scene, &manifest, None);
    vcs.tag(&format!("v{LABELLED}"));
    assert!(!out(), "no number, so no tag is its own");
    labelled(&scene, &manifest, Some("0.6.7"));
    assert!(!out());
    vcs.tag("v0.6.7");
    assert!(out());
}

#[test]
fn labelled_release_vocabulary_reads_existing_paths_at_its_numbers_branch() {
    let (scene, manifest) = (Scene::new(), manifest(""));
    let root = scene.dir.path();
    labelled(&scene, &manifest, Some("0.6.0"));
    let folder = ReleaseFolder::of(root, &manifest, LABELLED);
    write_signed(&folder, "design.md", VOCABULARY_DESIGN);
    let vcs = vcs_holding(&["zaf/src/cli.rs"]);
    let loaded = release_vocabulary(root, &manifest, &vcs, &epic_of(LABELLED)).expect("loads");
    assert!(loaded.existing.contains(&Name::from("cli")));

    // With no number there is no integration branch: the base branch is read.
    labelled(&scene, &manifest, None);
    vcs.set_paths("main", &["zaf/src/cli.rs"]);
    let read = |base| release_vocabulary_of(root, &manifest, &vcs, LABELLED, Design::Signed, base);
    assert!(read(Some("main")).is_ok());
    assert!(matches!(read(None), Err(VocabularyLoadError::NoBase(_))));
}

#[test]
fn merge_once_seen_is_not_asked_again() {
    let (scene, manifest) = (Scene::new(), manifest(""));
    let forge = forge_with_release_pull(true, false);
    for _ in 0..3 {
        assert!(scene.released(&manifest, None, &forge, "0.6.0"));
    }
    assert_eq!(forge.calls("merged_from"), 1);
    assert!(scene.seen("0.6.0"));
    assert!(!scene.seen("0.7.0"));
}

#[test]
fn released_version_is_archived_by_its_release() {
    assert_eq!(
        version_state(true, None),
        VersionState::Archived(ArchivedBy::Release)
    );
    assert_eq!(
        version_state(true, Some(UNIX_EPOCH)),
        VersionState::Archived(ArchivedBy::Release)
    );
}

#[test]
fn version_in_the_file_is_archived_by_the_engineer() {
    assert_eq!(
        version_state(false, Some(UNIX_EPOCH)),
        VersionState::Archived(ArchivedBy::Engineer { at: UNIX_EPOCH })
    );
}

#[test]
fn version_with_neither_is_active() {
    assert_eq!(version_state(false, None), VersionState::Active);
}

#[test]
fn each_state_answers_every_question() {
    use crate::domain::Shown;
    let active = VersionState::Active.answers();
    assert_eq!(active.shown, Shown::Always);
    assert!(active.may_start_work && active.may_ask && !active.is_final);
    for state in [
        VersionState::Archived(ArchivedBy::Release),
        VersionState::Archived(ArchivedBy::Engineer { at: UNIX_EPOCH }),
    ] {
        let answers = state.answers();
        assert_eq!(answers.shown, Shown::WithSwitch);
        assert!(!answers.may_start_work && !answers.may_ask && answers.is_final);
    }
    let unknown = VersionState::Unknown("unread".to_owned()).answers();
    assert_eq!(unknown.shown, Shown::Always);
    assert!(!unknown.may_start_work && !unknown.may_ask && !unknown.is_final);
}
