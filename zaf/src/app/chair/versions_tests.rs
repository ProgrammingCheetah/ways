//! What the Epics pane lists under a version's state and the two switches (design 0.6.5, D30).

use std::path::PathBuf;

use super::*;
use crate::app::hub::next::next_for_project;
use crate::app::hub::state::{ProjectState, StatusState};
use crate::domain::ArchivedBy;

fn quiet() -> ChairState {
    let project = ProjectState {
        project: "ways".to_owned(),
        root: PathBuf::from("/srv/ways"),
        missing: false,
        gathered_at: "2026-11-19T03:00:00Z".to_owned(),
        reason: None,
        epics: Vec::new(),
        queue: Vec::new(),
        questions: Vec::new(),
        escalations_unread: false,
        bookkeeper_failed: false,
        problems: Vec::new(),
        instances: Vec::new(),
        orphaned: Vec::new(),
        releases_due: Vec::new(),
        watch: None,
        start: None,
        last_tick: None,
        status: StatusState::default(),
    };
    build(&project, &next_for_project(&project))
}

fn version(name: &str, state: VersionState, current: bool) -> VersionView {
    VersionView {
        version: ReleaseVersion::from(name),
        state,
        phase: Phase::Nothing,
        current,
        unsigned: Vec::new(),
    }
}

fn open(number: u64, release: Option<&str>) -> EpicView {
    EpicView {
        number: TicketId::from(number),
        title: format!("Epic {number}"),
        stage: EpicStage::Challenged,
        half_filed: false,
        release: release.map(ReleaseVersion::from),
        done: 1,
        total: 2,
        question: None,
        hold: None,
        hold_way_out: None,
        squares: Vec::new(),
        closed: false,
    }
}

fn closed(id: u64, release: &str) -> ClosedEpic {
    ClosedEpic {
        id: TicketId::from(id),
        title: format!("Epic {id}"),
        version: ReleaseVersion::from(release),
    }
}

/// 0.6.5 is active and current, 0.6.4 is archived by its release.
fn versioned() -> ChairState {
    let mut state = quiet();
    state.epics = vec![
        open(300, Some("0.6.5")),
        open(200, Some("0.6.4")),
        open(400, None),
    ];
    state.versions = vec![
        version("0.6.4", VersionState::Archived(ArchivedBy::Release), false),
        version("0.6.5", VersionState::Active, true),
    ];
    state.closed = vec![closed(100, "0.6.5")];
    state
}

fn numbers(state: &ChairState) -> Vec<u64> {
    state.epics.iter().map(|epic| epic.number.get()).collect()
}

/// A Sign line of the hub's Next for you list, as the inbox holds it for each unsigned epic.
fn sign_line(number: u64) -> InboxItem {
    InboxItem {
        kind: NextKind::Sign,
        title: format!("Sign epic #{number}: Epic {number}"),
        blocks: 1,
        how: String::new(),
        command: Some(format!("zaf epic sign {number}")),
        link: None,
        number: Some(TicketId::from(number)),
        question: None,
        release: None,
    }
}

fn unsigned(number: u64, release: Option<&str>) -> EpicView {
    EpicView {
        stage: EpicStage::Unsigned,
        done: 0,
        total: 1,
        ..open(number, release)
    }
}

/// `epics` unsigned, each with its Sign line, under `versions`.
fn with_unsigned(epics: Vec<EpicView>, versions: Vec<VersionView>) -> ChairState {
    let mut state = quiet();
    state.inbox = epics
        .iter()
        .map(|epic| sign_line(epic.number.get()))
        .collect();
    state.epics = epics;
    state.versions = versions;
    state
}

fn titles(state: &ChairState) -> Vec<&str> {
    state.inbox.iter().map(|item| item.title.as_str()).collect()
}

#[test]
fn version_with_an_unsigned_epic_is_ready_to_sign() {
    let state = with_unsigned(
        vec![
            unsigned(10, Some("0.6.6")),
            unsigned(11, Some("0.6.6")),
            unsigned(12, None),
        ],
        vec![version("0.6.6", VersionState::Active, true)],
    );
    let shown = state.with_ready_to_sign();
    assert_eq!(
        titles(&shown),
        ["Ready to Sign: 0.6.6 (2 epics)", "Sign epic #12: Epic 12"],
        "one line for the version, its own for the epic of no version"
    );
}

#[test]
fn dismissed_version_stays_ready_to_sign() {
    // A dismissed question leaves the state as it was: the line is the state's, read again.
    let state = with_unsigned(
        vec![unsigned(10, Some("0.6.6"))],
        vec![version("0.6.6", VersionState::Active, true)],
    );
    let shown = state.with_ready_to_sign();
    assert_eq!(titles(&shown), ["Ready to Sign: 0.6.6 (1 epic)"]);
    assert_eq!(titles(&state.with_ready_to_sign()), titles(&shown));
}

/// A row of Releases for `key`, read as `name`.
fn row(key: &str, name: &str) -> ReleaseRow {
    ReleaseRow {
        key: ReleaseVersion::from(key),
        name: name.to_owned(),
        label: None,
        out: false,
        active: true,
        standing: "epics".to_owned(),
        folder: Some(format!(".teams/releases/{key}")),
        current: false,
        unnumbered: false,
        number: None,
    }
}

/// 0.6.6 D9, D35: a labelled release's Ready to Sign and number lines name it as shown, never its
/// UUID key, which each carries in a field of its own; one numbered before labels reads as
/// before.
#[test]
fn a_labelled_release_is_ready_to_sign_and_numbered_by_its_label() {
    const ID: &str = "01a3185c-5000-7bab-abab-abababababab";
    let mut state = with_unsigned(
        vec![
            unsigned(10, Some(ID)),
            unsigned(11, Some(ID)),
            unsigned(12, Some("0.6.5")),
        ],
        vec![
            version(ID, VersionState::Active, true),
            version("0.6.5", VersionState::Active, false),
        ],
    );
    state.releases = vec![row(ID, "Steadier build"), row("0.6.5", "0.6.5")];

    let shown = state.with_ready_to_sign();
    assert_eq!(
        titles(&shown),
        [
            "Ready to Sign: Steadier build (2 epics)",
            "Ready to Sign: 0.6.5 (1 epic)"
        ]
    );
    assert_eq!(
        shown.inbox[0].how,
        "Read the 2 unsigned epics of Steadier build, then sign them."
    );
    let keys: Vec<Option<ReleaseVersion>> = shown
        .inbox
        .iter()
        .map(|item| item.release.clone())
        .collect();
    assert_eq!(
        keys,
        [
            Some(ReleaseVersion::from(ID)),
            Some(ReleaseVersion::from("0.6.5"))
        ]
    );

    let mut signed = state.clone();
    signed.inbox.clear();
    for epic in &mut signed.epics {
        epic.stage = EpicStage::Planned;
    }
    let numbered =
        signed.with_number_lines(&[(ReleaseVersion::from(ID), "Steadier build".to_owned())]);
    let line = &numbered.inbox[0];
    assert_eq!(
        line.title,
        "Number for Steadier build: its epics are signed"
    );
    assert_eq!(line.release, Some(ReleaseVersion::from(ID)));
    assert_eq!(line.command, Some(format!("{NUMBER_COMMAND}{ID}")));
}

#[test]
fn version_with_every_epic_signed_is_not_ready_to_sign() {
    let mut state = with_unsigned(
        Vec::new(),
        vec![version("0.6.6", VersionState::Active, true)],
    );
    state.epics = vec![open(10, Some("0.6.6"))];
    assert!(titles(&state.with_ready_to_sign()).is_empty());
}

#[test]
fn archived_version_is_never_ready_to_sign() {
    let state = with_unsigned(
        vec![unsigned(10, Some("0.6.4"))],
        vec![version(
            "0.6.4",
            VersionState::Archived(ArchivedBy::Release),
            false,
        )],
    );
    assert!(titles(&state.with_ready_to_sign()).is_empty());
}

#[test]
fn completed_epics_of_an_active_version_show() {
    let shown = versioned().listed(Switches::default(), &[]);
    assert_eq!(numbers(&shown), vec![100, 300, 400]);
    let done = shown.epic(TicketId::from(100)).expect("the closed epic");
    assert!(done.closed);
    assert_eq!(done.stage, EpicStage::Done);
    assert_eq!(done.version_text(), "0.6.5");
}

#[test]
fn epics_of_an_archived_version_show_only_with_the_switch() {
    let archived = [closed(90, "0.6.4")];
    let off = versioned().listed(Switches::default(), &archived);
    assert!(!numbers(&off).contains(&200) && !numbers(&off).contains(&90));
    let on = versioned().listed(
        Switches {
            archived: true,
            only_current: false,
        },
        &archived,
    );
    // 0.6.4's before 0.6.5's, as the versions stand; the epic of no version last.
    assert_eq!(numbers(&on), vec![90, 200, 100, 300, 400]);
}

#[test]
fn only_current_version_leaves_that_versions_epics() {
    let switches = Switches {
        archived: true,
        only_current: true,
    };
    let shown = versioned().listed(switches, &[closed(90, "0.6.4")]);
    assert_eq!(numbers(&shown), vec![100, 300]);
}

#[test]
fn epic_without_a_version_is_marked() {
    let shown = versioned().listed(Switches::default(), &[]);
    let epic = shown.epic(TicketId::from(400)).expect("shown");
    assert_eq!(epic.version_text(), "no version");
}

#[test]
fn epic_without_a_version_hides_under_only_current() {
    let switches = Switches {
        archived: false,
        only_current: true,
    };
    let shown = versioned().listed(switches, &[]);
    assert!(shown.epic(TicketId::from(400)).is_none());
}
