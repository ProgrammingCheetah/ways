use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{Bounded, bookkeeper_facts, bounded, entries, fix_command, last_line, tabs};
use crate::app::chair::{Fix, FixVerb};
use crate::app::hub::state::{WatchState, gather_project};
use crate::app::projects::ProjectEntry;
use crate::composition::Composition;
use crate::domain::{NewEpic, TicketTitle, WaitsOn};
use crate::ports::NewQuestion;

#[test]
fn the_project_here_is_a_tab_even_when_the_machine_does_not_list_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("home");
    let project = dir.path().join("ways");

    let (found, active) = entries(Some(&project), Some(&home));

    assert_eq!(found.len(), 1);
    assert_eq!(active, 0);
    assert_eq!(found[0].folder, project);
    assert_eq!(found[0].name, "ways");
    assert_eq!(tabs(&found)[0].name.as_str(), "ways");
    assert!(tabs(&found)[0].state.is_none(), "not read yet");
}

#[test]
fn outside_a_project_the_machine_lists_the_tabs() {
    let (found, active) = entries(None, None);

    assert!(found.is_empty());
    assert_eq!(active, 0);
    let (found, _) = entries(None, Some(Path::new("/nowhere/at/all")));
    assert!(found.is_empty());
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

/// A registry that lists these folders, already pruned.
struct Listed(Vec<PathBuf>);

impl super::Registry for Listed {
    fn pruned(&self) -> Vec<ProjectEntry> {
        self.0
            .iter()
            .map(|folder| ProjectEntry {
                folder: folder.clone(),
                name: folder
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                missing: false,
                version: None,
            })
            .collect()
    }
}

#[test]
fn chair_draws_one_tab_per_registered_project() {
    let listed = Listed(vec![
        PathBuf::from("/srv/ways"),
        PathBuf::from("/srv/dapple"),
        PathBuf::from("/srv/quill"),
    ]);

    let (found, active) = super::entries_of(None, &listed);
    let names: Vec<_> = tabs(&found)
        .iter()
        .map(|tab| tab.name.as_str().to_owned())
        .collect();
    assert_eq!(names, ["ways", "dapple", "quill"]);
    assert_eq!(active, 0);

    // The project the chair runs in is one of them, not one more.
    let (found, active) = super::entries_of(Some(Path::new("/srv/dapple")), &listed);
    assert_eq!(tabs(&found).len(), 3);
    assert_eq!(active, 1);
}
