use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::*;
use crate::domain::{ArchivedBy, DocumentSignature, Label, ReleaseId, ReleaseNumber, TicketId};

const ID: &str = "01a3185c-5000-7bab-abab-abababababab";
const MANIFEST: &str = concat!(
    "[project]\nname = \"bookshelf\"\n\n",
    "[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n\n",
    "[release]\ntag = \"v{version}\"\n",
);

fn manifest() -> Manifest {
    MANIFEST.parse().expect("the manifest loads")
}

/// 2026-12-17 at noon, UTC.
fn december_17() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_797_508_800)
}

fn release(key: &str, state: VersionState) -> Release {
    Release {
        key: ReleaseVersion::from(key),
        id: ReleaseId::parse(key),
        label: None,
        number: ReleaseNumber::parse(key),
        made: None,
        released_at: None,
        state,
    }
}

/// The folder of `key` under `root`, holding each of `signed` signed, a second apart in order so
/// none is stale, and each of `unsigned` as plain text.
fn papers(root: &Path, key: &str, signed: &[&str], unsigned: &[&str]) {
    let folder = ReleaseFolder::of(root, &manifest(), key);
    folder.ensure().expect("its folder");
    for (name, at) in signed.iter().zip(1..) {
        let text = DocumentSignature::sign("# A paper\n", UNIX_EPOCH + Duration::from_secs(at));
        fs::write(folder.path().join(name), text).expect("a signed paper");
    }
    for name in unsigned {
        fs::write(folder.path().join(name), "# A paper\n").expect("a paper");
    }
}

const ALL_SIGNED: [&str; 3] = ["understanding.md", "objectives.md", "design.md"];

fn epic(number: u64, key: &str, stage: EpicStage) -> EpicView {
    EpicView {
        number: TicketId::from(number),
        title: format!("epic {number}"),
        stage,
        half_filed: false,
        release: Some(ReleaseVersion::from(key)),
        done: 0,
        total: 0,
        question: None,
        hold: None,
        hold_way_out: None,
        squares: Vec::new(),
        closed: false,
    }
}

fn standing_of<'a>(rows: &'a [ReleaseRow], key: &str) -> &'a ReleaseRow {
    rows.iter()
        .find(|row| row.key.as_str() == key)
        .unwrap_or_else(|| panic!("no row for {key}: {rows:?}"))
}

#[test]
fn release_rows_say_how_each_release_stands() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path();
    papers(root, "0.6.5", &ALL_SIGNED, &[]);
    papers(
        root,
        ID,
        &["understanding.md", "objectives.md"],
        &["design.md"],
    );
    for key in ["0.6.6", "0.6.7", "0.6.8"] {
        papers(root, key, &ALL_SIGNED, &[]);
    }
    let out = |key: &str, at: Option<SystemTime>| Release {
        released_at: at,
        ..release(key, VersionState::Archived(ArchivedBy::Release))
    };
    let releases = [
        out("0.6.5", Some(december_17())),
        out("0.6.4", None),
        Release {
            label: Some(Label::parse("Steadier build").expect("a label")),
            ..release(ID, VersionState::Active)
        },
        release("0.6.6", VersionState::Active),
        release("0.6.7", VersionState::Active),
        release("0.6.8", VersionState::Active),
        release(
            "0.6.3",
            VersionState::Archived(ArchivedBy::Engineer { at: december_17() }),
        ),
    ];
    let epics = [
        epic(1, "0.6.6", EpicStage::Unsigned),
        epic(2, "0.6.6", EpicStage::Challenged),
        epic(3, "0.6.7", EpicStage::Challenged),
        epic(4, "0.6.7", EpicStage::Done),
        epic(5, "0.6.8", EpicStage::Done),
        epic(6, "0.6.8", EpicStage::Done),
    ];
    let current = ReleaseVersion::from("0.6.7");

    let rows = release_rows(root, &manifest(), &releases, Some(&current), &epics);

    let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(
        keys,
        ["0.6.5", "0.6.4", ID, "0.6.6", "0.6.7", "0.6.8", "0.6.3"],
        "in the order given"
    );
    let standings: Vec<(&str, &str)> = rows
        .iter()
        .map(|row| (row.key.as_str(), row.standing.as_str()))
        .collect();
    assert_eq!(
        standings,
        [
            ("0.6.5", "released 2026-12-17"),
            ("0.6.4", "released"),
            (ID, "design due"),
            ("0.6.6", "epics"),
            ("0.6.7", "build"),
            ("0.6.8", "built"),
            ("0.6.3", "archived"),
        ]
    );
    // Names and labels as the Engineer reads them.
    let steadier = standing_of(&rows, ID);
    assert_eq!(steadier.name, "Steadier build");
    assert_eq!(steadier.label.as_deref(), Some("Steadier build"));
    assert_eq!(standing_of(&rows, "0.6.6").label, None);
    // A folder when its directory is there, none when it is not.
    assert_eq!(
        standing_of(&rows, "0.6.5").folder.as_deref(),
        Some(".teams/releases/0.6.5")
    );
    assert_eq!(
        steadier.folder.as_deref(),
        Some(format!(".teams/releases/{ID}").as_str())
    );
    assert_eq!(standing_of(&rows, "0.6.4").folder, None);
    assert_eq!(standing_of(&rows, "0.6.3").folder, None);
    // Out, active and current.
    let flags: Vec<(&str, bool, bool, bool)> = rows
        .iter()
        .map(|row| (row.key.as_str(), row.out, row.active, row.current))
        .collect();
    assert_eq!(
        flags,
        [
            ("0.6.5", true, false, false),
            ("0.6.4", true, false, false),
            (ID, false, true, false),
            ("0.6.6", false, true, false),
            ("0.6.7", false, true, true),
            ("0.6.8", false, true, false),
            ("0.6.3", false, false, false),
        ]
    );
    // No current release, no row is current.
    let none = release_rows(root, &manifest(), &releases, None, &epics);
    assert!(none.iter().all(|row| !row.current));
}

/// D22: a Selected release with no number builds nothing, so its row says its number is due, not
/// "build", and it is marked as having none; one numbered, before labels or after, is not.
#[test]
fn release_rows_say_a_selected_release_with_no_number_has_its_number_due() {
    const NUMBERED: &str = "01a3185c-5001-7bab-abab-abababababab";
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path();
    for key in [ID, NUMBERED, "0.6.7"] {
        papers(root, key, &ALL_SIGNED, &[]);
    }
    let labelled = |key: &str, number: Option<&str>| Release {
        label: Some(Label::parse("Steadier build").expect("a label")),
        number: number.and_then(ReleaseNumber::parse),
        ..release(key, VersionState::Active)
    };
    let releases = [
        labelled(ID, None),
        labelled(NUMBERED, Some("0.6.8")),
        release("0.6.7", VersionState::Active),
    ];
    let epics = [
        epic(1, ID, EpicStage::Challenged),
        epic(2, NUMBERED, EpicStage::Challenged),
        epic(3, "0.6.7", EpicStage::Challenged),
    ];

    let rows = release_rows(root, &manifest(), &releases, None, &epics);

    let standings: Vec<(&str, &str, bool)> = rows
        .iter()
        .map(|row| (row.key.as_str(), row.standing.as_str(), row.unnumbered))
        .collect();
    assert_eq!(
        standings,
        [
            (ID, "number due", true),
            (NUMBERED, "build", false),
            ("0.6.7", "build", false),
        ]
    );
    assert!(
        !standing_of(&rows, ID).phase_is_due(),
        "its number is no phase"
    );
}
