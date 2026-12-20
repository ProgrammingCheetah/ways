use super::*;
use crate::app::begin::ready_file;
use std::os::unix::fs::PermissionsExt;

const VERSION: &str = "0.6.4";

/// A handed objectives record of `VERSION`, its ready file under `state` with `token`.
fn handed(state: &Path, token: &str) -> WindowRecord {
    WindowRecord {
        root: PathBuf::from("/work/bookshelf"),
        version: VERSION.to_owned(),
        phase: Phase::Objectives,
        env: PhaseEnv {
            release: crate::app::actions::RunRelease::bare(
                VERSION,
                "/work/bookshelf/.teams/releases/0.6.4",
            ),
            phase: "objectives".to_owned(),
            input: Some(PathBuf::from(
                "/work/bookshelf/.teams/releases/0.6.4/understanding.md",
            )),
            ready: Some(ready_file(state, VERSION, Phase::Objectives, token)),
            deliverable: Some(DeliverableId::from("DL2")),
            lock: None,
            header: None,
        },
        state: WindowState::Handed,
    }
}

/// The claiming process, with the start time of the OS.
fn this() -> Holder {
    Holder {
        pid: std::process::id(),
        start: "2027-01-15 08:00:00".to_owned(),
    }
}

#[test]
fn begin_window_uses_the_project_of_its_record() {
    let state = tempfile::tempdir().unwrap();
    let path = hand(state.path(), &handed(state.path(), "aa")).unwrap();
    assert_eq!(project_of(&path).unwrap(), PathBuf::from("/work/bookshelf"));
    // A record a window is claiming at that moment names it too.
    let aside = beside(&path, CLAIMING);
    std::fs::rename(&path, &aside).unwrap();
    assert_eq!(project_of(&path).unwrap(), PathBuf::from("/work/bookshelf"));
    assert!(project_of(&state.path().join("none.window")).is_err());
}

#[test]
fn window_record_holds_the_start_time_of_its_process() {
    let state = tempfile::tempdir().unwrap();
    let path = hand(state.path(), &handed(state.path(), &session_token())).unwrap();

    claim(&path, this()).unwrap();

    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(json["state"]["is"], "running");
    assert_eq!(json["state"]["pid"], std::process::id());
    assert_eq!(json["state"]["at"], "2027-01-15 08:00:00");
    assert!(
        matches!(read(&path).unwrap().state, WindowState::Running { process } if process == this())
    );
}

#[test]
fn old_record_without_a_start_time_reads_with_an_empty_start() {
    let state = tempfile::tempdir().unwrap();
    let path = hand(state.path(), &handed(state.path(), &session_token())).unwrap();
    let text = std::fs::read_to_string(&path).unwrap().replace(
        r#""is": "handed""#,
        &format!(r#""is": "running", "pid": {}"#, std::process::id()),
    );
    std::fs::write(&path, text).unwrap();

    assert!(matches!(
        read(&path).unwrap().state,
        WindowState::Running { process } if process.start.is_empty()
    ));
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn window_record_is_written_private_and_whole() {
    let state = tempfile::tempdir().unwrap();
    let token = session_token();
    let record = handed(state.path(), &token);

    let path = hand(state.path(), &record).unwrap();

    let folder = state.path().join("begin").join(VERSION);
    assert_eq!(path.parent(), Some(folder.as_path()));
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let handle = name
        .strip_prefix("objectives.")
        .and_then(|rest| rest.strip_suffix(".window"))
        .unwrap();
    assert_eq!(handle.len(), 16);
    assert!(handle.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(handle, token, "the handle is not the ready token");
    assert_eq!(mode(&folder), 0o700);
    assert_eq!(mode(&path), 0o600);

    let entries: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries.len(), 1, "no temporary file is left: {entries:?}");

    let text = std::fs::read_to_string(&path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json["phase"], "objectives");
    assert_eq!(json["state"]["is"], "handed");
    assert!(text.contains(&token), "the ready token is in the record");

    assert_eq!(read(&path).unwrap(), record);
    assert_eq!(
        records(state.path(), VERSION),
        vec![(path.clone(), record.clone())]
    );

    let running = WindowState::Running {
        process: Holder {
            pid: 42,
            start: "2027-01-15T08:00:00.000000005Z".to_owned(),
        },
    };
    update(&path, running.clone()).unwrap();
    assert_eq!(read(&path).unwrap().state, running);
    let ended = WindowState::Ended {
        end: WindowEnd::HungUp,
    };
    update(&path, ended.clone()).unwrap();
    assert_eq!(read(&path).unwrap().state, ended);
    let exited = WindowState::Ended {
        end: WindowEnd::Code(3),
    };
    update(&path, exited.clone()).unwrap();
    assert_eq!(read(&path).unwrap().state, exited);
    assert_eq!(mode(&path), 0o600);

    remove(&path).unwrap();
    assert!(records(state.path(), VERSION).is_empty());

    let mut escaping = record;
    escaping.version = "../x".to_owned();
    assert!(hand(state.path(), &escaping).is_err());
}

#[test]
fn window_record_is_claimed_once() {
    let state = tempfile::tempdir().unwrap();
    let path = hand(state.path(), &handed(state.path(), &session_token())).unwrap();

    let claimed = claim(&path, this()).unwrap();
    assert!(matches!(
        claimed.state,
        WindowState::Running { ref process } if process.pid == std::process::id()
    ));
    assert_eq!(read(&path).unwrap(), claimed);

    assert_eq!(claim(&path, this()), Err(WindowRefusal::Taken));
    assert!(!withdraw(&path), "a claimed record is not taken back");
    assert_eq!(read(&path).unwrap(), claimed);
    assert_eq!(claim(&path, this()), Err(WindowRefusal::Taken));
    assert_eq!(mode(&path), 0o600);
    assert_eq!(records(state.path(), VERSION).len(), 1);
}

#[test]
fn withdrawn_window_record_cannot_be_claimed() {
    let state = tempfile::tempdir().unwrap();
    let path = hand(state.path(), &handed(state.path(), &session_token())).unwrap();

    assert!(withdraw(&path));
    assert_eq!(claim(&path, this()), Err(WindowRefusal::Withdrawn));
    assert!(!withdraw(&path));
    assert!(records(state.path(), VERSION).is_empty());
}

#[test]
fn handed_record_older_than_a_day_is_removed() {
    let state = tempfile::tempdir().unwrap();
    let old = hand(state.path(), &handed(state.path(), "aa")).unwrap();
    let claimed = hand(state.path(), &handed(state.path(), "cc")).unwrap();
    claim(&claimed, this()).unwrap();
    let now = std::time::SystemTime::now();
    let later = now + HANDED_FOR + std::time::Duration::from_secs(60);

    assert_eq!(sweep(state.path(), now), 0, "a young record stays");
    assert!(old.exists());

    assert_eq!(sweep(state.path(), later), 1);
    assert!(!old.exists(), "a handed record never taken is removed");
    assert!(claimed.exists(), "a claimed record is never swept");
}

#[test]
fn ready_file_is_removed_with_its_record() {
    let state = tempfile::tempdir().unwrap();
    let record = handed(state.path(), "dd");
    let ready = record.env.ready.clone().unwrap();

    let path = hand(state.path(), &record).unwrap();
    std::fs::write(&ready, "").unwrap();
    remove(&path).unwrap();
    assert!(!ready.exists(), "removed with the answered record");

    let path = hand(state.path(), &record).unwrap();
    std::fs::write(&ready, "").unwrap();
    assert!(withdraw(&path));
    assert!(!ready.exists(), "removed with the withdrawn record");

    let path = hand(state.path(), &record).unwrap();
    std::fs::write(&ready, "").unwrap();
    let later = std::time::SystemTime::now() + HANDED_FOR + std::time::Duration::from_secs(60);
    assert_eq!(sweep(state.path(), later), 1);
    assert!(
        !path.exists() && !ready.exists(),
        "removed with the old record"
    );
}

#[test]
fn window_command_line_holds_no_ready_token() {
    let state = tempfile::tempdir().unwrap();
    let token = session_token();
    let path = hand(state.path(), &handed(state.path(), &token)).unwrap();
    let zaf = Path::new("/usr/local/bin/zaf");

    let line = command_line(zaf, &path);

    assert_eq!(
        line,
        vec![
            OsString::from("/usr/local/bin/zaf"),
            OsString::from("begin"),
            OsString::from("window"),
            path.clone().into_os_string(),
        ]
    );
    for word in &line {
        assert!(
            !word.to_string_lossy().contains(&token),
            "{word:?} holds the ready token"
        );
    }
}
