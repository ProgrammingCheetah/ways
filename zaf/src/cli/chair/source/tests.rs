use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::{Bounded, bookkeeper_facts, bounded, fix_command, last_line, project_at};
use crate::app::chair::gatherer::GatherEvent;
use crate::app::chair::load::{Had, Load};
use crate::app::chair::{ChairState, EpicView, Fix, FixVerb, ReleaseVersion, Switches, snapshot};
use crate::app::hub::state::{WatchState, gather_project};
use crate::app::projects::ProjectEntry;
use crate::app::release::ReleaseFolder;
use crate::app::versions::active_versions;
use crate::cli::chair::build::versions as build_list;
use crate::cli::chair::draw::draw;
use crate::cli::chair::keys::Key;
use crate::cli::chair::model::{Chair, Project};
use crate::cli::chair::support::{root, ways};
use crate::cli::chair::theme::Theme;
use crate::composition::Composition;
use crate::domain::{DocumentSignature, EpicStage, NewEpic, TicketId, TicketTitle, WaitsOn};
use crate::manifest::ProjectName;
use crate::ports::NewQuestion;

/// Runs git in `root`, its commits and tags made at `seconds`.
fn git(root: &Path, seconds: u64, args: &[&str]) {
    let done = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(args)
        .current_dir(root)
        .env("GIT_COMMITTER_DATE", format!("@{seconds} +0000"))
        .output()
        .expect("git runs");
    assert!(done.status.success(), "{args:?}: {done:?}");
}

#[test]
fn chair_lists_follow_the_one_order() {
    const FIRST: &str = "01a3185c-5000-7bab-abab-abababababab";
    const SECOND: &str = "01a3185c-5001-7bab-abab-abababababab";
    let dir = tempfile::tempdir().expect("tempdir");
    let root = std::fs::canonicalize(dir.path()).expect("real path");
    std::fs::write(
        root.join(".zaf.toml"),
        "[project]\nname = \"ways\"\n[board]\nkind = \"local\"\nlogin = \"zuri\"\n\
         [vcs]\nkind = \"git\"\n[release]\ntag = \"v{version}\"\n",
    )
    .expect("manifest");
    // 0.10.0 went out before 0.9.0, so neither numbers nor text give the order.
    git(&root, 0, &["init", "-q"]);
    for (seconds, tag) in [(1_000, "v0.10.0"), (2_000, "v0.9.0")] {
        git(
            &root,
            seconds,
            &["commit", "-q", "--allow-empty", "-m", tag],
        );
        git(&root, seconds, &["tag", tag]);
    }
    let manifest = Composition::load_with_home(&root, None).expect("loads");
    for name in ["0.9.0", "0.10.0", SECOND, FIRST] {
        ReleaseFolder::of(&root, manifest.manifest(), name)
            .ensure()
            .expect("a release folder");
    }
    let entry = ProjectEntry {
        folder: root,
        name: "ways".to_owned(),
        missing: false,
        version: None,
    };
    let mut state = ways();
    let like = state.epics[1].clone();
    state.epics = [SECOND, "0.9.0", FIRST, "0.10.0"]
        .into_iter()
        .zip(1..)
        .map(|(release, number)| EpicView {
            number: TicketId::from(number),
            release: Some(ReleaseVersion::from(release)),
            stage: EpicStage::Signed,
            ..like.clone()
        })
        .collect();

    super::gather_versions(&entry, &mut state);

    let keys = |versions: &[ReleaseVersion]| -> Vec<String> {
        versions.iter().map(ToString::to_string).collect()
    };
    let grouped = |archived: bool| -> Vec<String> {
        let switches = Switches {
            archived,
            only_current: false,
        };
        let listed = state.listed(switches, &[]);
        let releases = listed.epics.iter().filter_map(|epic| epic.release.clone());
        keys(&releases.collect::<Vec<_>>())
    };
    assert_eq!(state.reason, None);
    assert_eq!(keys(&state.archived_versions()), ["0.10.0", "0.9.0"]);
    assert_eq!(grouped(true), ["0.10.0", "0.9.0", FIRST, SECOND]);
    assert_eq!(grouped(false), [FIRST, SECOND]);
    assert_eq!(keys(&active_versions(&state.versions)), [FIRST, SECOND]);
    assert_eq!(state.current(), Some(&ReleaseVersion::from(FIRST)));
    // The build list: the current one, then the rest in the order.
    assert_eq!(
        keys(&build_list(&state)),
        [FIRST, "0.10.0", "0.9.0", SECOND]
    );
}

#[test]
fn chair_reads_only_the_project_it_was_opened_in() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("home");
    let project = dir.path().join("ways");
    // The machine lists two other projects; the chair is not told of them.
    for other in ["dapple", "quill"] {
        let folder = dir.path().join(other);
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(folder.join(".zaf.toml"), "[project]\nname = \"x\"\n").expect("manifest");
        let _ = crate::app::projects::Projects::add(&home, &folder);
    }
    let listed = crate::app::projects::Projects::read(&home);

    let opened = project_at(&project);

    assert_eq!(opened.root, project);
    assert_eq!(opened.name.as_str(), "ways");
    assert!(opened.state.is_none(), "not read yet");
    assert_eq!(
        crate::app::projects::Projects::read(&home),
        listed,
        "the machine's list is not touched"
    );
    let chair = Chair::new(opened, Theme::new(true), (80, 24));
    assert_eq!(chair.project.root, project, "the one project it holds");
}

#[test]
fn the_last_line_with_words_is_what_a_fix_said() {
    assert_eq!(last_line(b"one\ntwo\n\n  \n"), "two");
    assert_eq!(last_line(b""), "");
}

#[test]
fn a_fix_runs_its_verb_in_the_project_with_no_phase_variable() {
    let fix = Fix::new(
        PathBuf::from("/srv/ways"),
        FixVerb::ProfileInit,
        "cd /etc && zaf do ship",
    );
    let names: Vec<OsString> = ["PATH", "ZAF_PHASE", "ZAF_RUN", "ZAF_HOME", "ZAF_READY"]
        .into_iter()
        .map(OsString::from)
        .collect();

    let command = fix_command(
        Path::new("/usr/bin/zaf"),
        &fix,
        Some(Path::new("/home/z/.zaf")),
        &names,
    );

    assert_eq!(command.get_program(), "/usr/bin/zaf");
    let args: Vec<&OsStr> = command.get_args().collect();
    assert_eq!(args, ["profile", "init"]);
    assert_eq!(command.get_current_dir(), Some(Path::new("/srv/ways")));
    let envs: Vec<(&OsStr, Option<&OsStr>)> = command.get_envs().collect();
    for gone in ["ZAF_PHASE", "ZAF_READY", "ZAF_RUN"] {
        assert!(envs.contains(&(OsStr::new(gone), None)), "{gone}: {envs:?}");
    }
    assert!(
        envs.contains(&(OsStr::new("ZAF_HOME"), Some(OsStr::new("/home/z/.zaf")))),
        "{envs:?}"
    );
    assert!(!envs.iter().any(|(name, _)| *name == "PATH"), "{envs:?}");
}

#[test]
fn a_fix_past_its_limit_is_killed_with_what_it_started() {
    let mut command = std::process::Command::new("/bin/sh");
    // The background sleep keeps the pipes open after its parent: the group is killed with it.
    command.args(["-c", "sleep 30 & sleep 30"]);
    let started = std::time::Instant::now();

    let ran = bounded(command, std::time::Duration::from_millis(300)).expect("it starts");

    assert!(matches!(ran, Bounded::Killed), "{ran:?}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_fix_within_its_limit_says_what_it_printed() {
    let mut command = std::process::Command::new("/bin/sh");
    command.args(["-c", "echo out; echo err >&2; exit 3"]);

    let ran = bounded(command, std::time::Duration::from_secs(10)).expect("it starts");

    let Bounded::Ended {
        status,
        stdout,
        stderr,
    } = ran
    else {
        panic!("{ran:?}");
    };
    assert_eq!(status.code(), Some(3));
    assert_eq!(stdout, b"out\n");
    assert_eq!(stderr, b"err\n");
}

/// A project on a board on disk with the Bookkeeper on.
const BOOKKEEPER_ON: &str = "[project]\nname = \"ways\"\n[board]\nkind = \"local\"\nlogin = \"zuri\"\n\
     [bookkeeper]\nenabled = true\n\
     [roles.bookkeeper]\nmodel = \"fable\"\neffort = \"high\"\nprofile = \"build\"\nturns = 80\n";

/// The scheduler as the hub reads its lock: running for `version`.
fn running_for(version: &str) -> WatchState {
    WatchState {
        end: None,
        running: true,
        pid: Some(4242),
        since: None,
        zaf: None,
        version: Some(version.to_owned()),
        last_tick: None,
    }
}

#[test]
fn the_chair_gives_the_bookkeeper_only_the_questions_of_the_version_a_running_scheduler_builds() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = std::fs::canonicalize(dir.path())
        .expect("real path")
        .join("ways");
    std::fs::create_dir_all(&root).expect("project folder");
    std::fs::write(root.join(".zaf.toml"), BOOKKEEPER_ON).expect("manifest");
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let board = composition.board().expect("the board on disk");
    let epic = board
        .file_epic(&NewEpic {
            title: TicketTitle::from("an epic"),
            body: "Release: 0.6.2".into(),
        })
        .expect("the epic is filed");
    let question = board
        .open_question(&NewQuestion {
            on: epic,
            text: "Which way?".to_owned(),
            door: false,
        })
        .expect("the question");
    // The hub remembers 0.6.2 for the project, from a scheduler its controls once started.
    let entry = ProjectEntry {
        folder: root.clone(),
        name: "ways".to_owned(),
        missing: false,
        version: Some("0.6.2".to_owned()),
    };
    let now = SystemTime::now();
    let mut project = gather_project(&root, now);
    assert!(
        project.watch.as_ref().is_some_and(|watch| !watch.running),
        "no scheduler runs"
    );

    assert_eq!(
        bookkeeper_facts(&entry, &project, now).of(question),
        WaitsOn::Engineer,
        "with no scheduler running no Bookkeeper rules it, whatever the hub remembers"
    );
    project.watch = Some(running_for("0.6.3"));
    assert_eq!(
        bookkeeper_facts(&entry, &project, now).of(question),
        WaitsOn::Engineer,
        "a scheduler that builds another version leaves it with the Engineer"
    );
    project.watch = Some(running_for("0.6.2"));
    assert_eq!(
        bookkeeper_facts(&entry, &project, now).of(question),
        WaitsOn::Bookkeeper,
        "the running scheduler's version is the Bookkeeper's"
    );
}

/// A chair over the project at `support::root()`, its last-known screen, if any, saved in
/// `state_dir` before it starts; no read ever ends (a board that takes thirty seconds).
fn slow_board_chair(state_dir: &Path, saved: Option<&ChairState>) -> Chair {
    if let Some(state) = saved {
        snapshot::save(state_dir, state).expect("saved");
    }
    let mut project = Project::new(ProjectName::from("ways"), root());
    super::show_last_known_in(&mut project, |_| state_dir.to_path_buf());
    Chair::new(project, Theme::new(true), (80, 24))
}

fn drawn(chair: &Chair, wall: SystemTime) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("a test terminal");
    terminal
        .draw(|frame| draw(chair, frame, Instant::now(), wall))
        .expect("draws");
    let buffer = terminal.backend().buffer().clone();
    (0..24)
        .map(|y| (0..80).map(|x| buffer[(x, y)].symbol()).collect::<String>())
        .collect()
}

#[test]
fn epics_are_on_screen_within_two_seconds_of_a_slow_board() {
    let dir = tempfile::tempdir().expect("tempdir");
    let saved = ways();
    let started = Instant::now();

    let chair = slow_board_chair(dir.path(), Some(&saved));
    let shown = drawn(&chair, saved.gathered_at + Duration::from_secs(5));

    assert!(
        started.elapsed() < Duration::from_secs(2),
        "the screen is drawn before any read"
    );
    assert!(
        shown.iter().any(|row| row.contains("Epics of 0.5.2")),
        "{}",
        shown.join("\n")
    );
    assert!(matches!(chair.project.load, Load::LastKnown { .. }));
}

#[test]
fn last_known_screen_shows_its_age_then_refreshes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let saved = ways();
    let mut chair = slow_board_chair(dir.path(), Some(&saved));

    let shown = drawn(&chair, saved.gathered_at + Duration::from_secs(180));
    assert!(
        shown[22].contains("last known, 3m old"),
        "the age shows: {}",
        shown[22]
    );

    let mut fresh = ways();
    fresh.gathered_at += Duration::from_secs(200);
    let at = fresh.gathered_at;
    chair.gathered(GatherEvent::Gathered(Box::new(fresh)));

    let shown = drawn(&chair, at + Duration::from_secs(2));
    assert_eq!(chair.project.load, Load::Fresh { at });
    assert!(!shown[22].contains("last known"), "{}", shown[22]);
    assert!(shown[22].contains("read 2s ago"), "{}", shown[22]);
}

#[test]
fn last_known_screen_is_written_after_a_good_read() {
    let dir = tempfile::tempdir().expect("tempdir");
    let good = ways();

    super::save_after_read(dir.path(), &good);
    let (at, saved) = snapshot::load(dir.path(), &good.root).expect("saved after a good read");
    assert_eq!(at, good.gathered_at);
    assert_eq!(saved.epics.len(), good.epics.len());

    // A failed read saves nothing: the earlier screen stays.
    let mut failed = ways();
    failed.reason = Some("the board is slow".to_owned());
    failed.gathered_at += Duration::from_secs(60);
    super::save_after_read(dir.path(), &failed);
    let (at, _) = snapshot::load(dir.path(), &good.root).expect("still there");
    assert_eq!(at, good.gathered_at);

    // A save that fails changes nothing and does not panic.
    let file = dir.path().join("not-a-folder");
    std::fs::write(&file, "x").expect("written");
    super::save_after_read(&file, &good);
}

#[test]
fn with_no_last_known_screen_the_chair_is_loading() {
    let dir = tempfile::tempdir().expect("tempdir");

    let chair = slow_board_chair(dir.path(), None);

    assert!(chair.project.state.is_none());
    assert_eq!(chair.project.load, Load::Loading);
}

#[test]
fn failed_read_keeps_the_last_good_state() {
    let dir = tempfile::tempdir().expect("tempdir");
    let saved = ways();
    let mut chair = slow_board_chair(dir.path(), Some(&saved));
    let epics = saved.epics.len();

    // Last known, then a failed read: the screen stays, with what it had.
    chair.gathered(GatherEvent::Failed("the board is down".to_owned()));
    assert_eq!(
        chair.project.state.as_ref().map(|state| state.epics.len()),
        Some(epics)
    );
    assert_eq!(
        chair.project.load,
        Load::Failed {
            why: "the board is down".to_owned(),
            had: Had::LastKnown {
                at: saved.gathered_at
            },
        }
    );

    // A good read, then a failed one: the fresh state stays and may still act.
    let mut fresh = ways();
    fresh.gathered_at += Duration::from_secs(200);
    let at = fresh.gathered_at;
    chair.gathered(GatherEvent::Gathered(Box::new(fresh)));
    chair.gathered(GatherEvent::Failed("the board is slow".to_owned()));
    assert_eq!(
        chair.project.state.as_ref().map(|state| state.gathered_at),
        Some(at)
    );
    assert_eq!(
        chair.project.load,
        Load::Failed {
            why: "the board is slow".to_owned(),
            had: Had::Fresh { at },
        }
    );
    assert!(chair.project.load.may_act());
    assert!(chair.project.reading.is_none());
}

#[test]
fn chair_says_why_it_could_not_load() {
    let dir = tempfile::tempdir().expect("tempdir");
    let saved = ways();
    let mut chair = slow_board_chair(dir.path(), Some(&saved));

    chair.gathered(GatherEvent::Failed("the board is down".to_owned()));

    let shown = drawn(&chair, saved.gathered_at + Duration::from_secs(5));
    assert!(
        shown[22].contains("could not load: the board is down"),
        "{}",
        shown[22]
    );
    assert!(
        shown.iter().any(|row| row.contains("Epics of 0.5.2")),
        "the last good screen stays: {}",
        shown.join("\n")
    );
}

#[test]
fn the_releases_box_shows_the_rows_the_project_gives() {
    const ID: &str = "01a3185c-5000-7bab-abab-abababababab";
    let dir = tempfile::tempdir().expect("tempdir");
    let root = std::fs::canonicalize(dir.path()).expect("real path");
    std::fs::write(
        root.join(".zaf.toml"),
        "[project]\nname = \"ways\"\n[board]\nkind = \"local\"\nlogin = \"zuri\"\n\
         [vcs]\nkind = \"git\"\n[release]\ntag = \"v{version}\"\n",
    )
    .expect("manifest");
    // 0.6.5 went out on 2026-12-17, at noon.
    git(&root, 0, &["init", "-q"]);
    git(
        &root,
        1_797_508_800,
        &["commit", "-q", "--allow-empty", "-m", "0.6.5"],
    );
    git(&root, 1_797_508_800, &["tag", "v0.6.5"]);
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let manifest = composition.manifest();
    ReleaseFolder::of(&root, manifest, "0.6.5")
        .ensure()
        .expect("its folder");
    // The ID's Understanding and objectives are signed, its design is not.
    let folder = ReleaseFolder::of(&root, manifest, ID);
    folder.ensure().expect("its folder");
    for (name, at) in [("understanding.md", 1), ("objectives.md", 2)] {
        let signed = DocumentSignature::sign(
            "# A paper\n",
            SystemTime::UNIX_EPOCH + Duration::from_secs(at),
        );
        std::fs::write(folder.path().join(name), signed).expect("a signed paper");
    }
    std::fs::write(folder.path().join("design.md"), "# The design\n").expect("a design");
    let entry = ProjectEntry {
        folder: root.clone(),
        name: "ways".to_owned(),
        missing: false,
        version: None,
    };
    let mut state = ways();
    state.root = root.clone();
    state.epics.clear();

    super::gather_versions(&entry, &mut state);

    let rows: Vec<(&str, &str)> = state
        .releases
        .iter()
        .map(|row| (row.key.as_str(), row.standing.as_str()))
        .collect();
    assert_eq!(rows, [("0.6.5", "released 2026-12-17"), (ID, "design due")]);
    let project = Project::new(ProjectName::from("ways"), root);
    let mut chair = Chair::new(project, Theme::new(true), (80, 24));
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    chair.key(Key::Char('V'), Instant::now());
    let shown = drawn(&chair, SystemTime::now()).join("\n");
    assert!(shown.contains("released 2026-12-17"), "{shown}");
    assert!(shown.contains("design due"), "{shown}");
    assert!(
        shown.contains(&format!("folder: .teams/releases/{ID}")),
        "{shown}"
    );
}
