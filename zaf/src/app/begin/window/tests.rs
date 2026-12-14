use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::app::begin::ready_file;

const VERSION: &str = "0.6.4";

/// A handed objectives record of `VERSION`, its ready file under `state` with `token`.
fn handed(state: &Path, token: &str) -> WindowRecord {
    WindowRecord {
        root: PathBuf::from("/work/bookshelf"),
        version: VERSION.to_owned(),
        phase: Phase::Objectives,
        env: PhaseEnv {
            version: VERSION.to_owned(),
            phase: "objectives".to_owned(),
            release_dir: PathBuf::from("/work/bookshelf/.teams/releases/0.6.4"),
            input: Some(PathBuf::from(
                "/work/bookshelf/.teams/releases/0.6.4/understanding.md",
            )),
            ready: Some(ready_file(state, VERSION, Phase::Objectives, token)),
            deliverable: Some(DeliverableId::from("DL2")),
        },
        state: WindowState::Handed,
    }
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

    let at = UNIX_EPOCH + Duration::new(1_800_000_000, 5);
    let running = WindowState::Running { pid: 42, at };
    update(&path, running).unwrap();
    assert_eq!(read(&path).unwrap().state, running);
    let ended = WindowState::Ended {
        end: WindowEnd::HungUp,
        at,
    };
    update(&path, ended).unwrap();
    assert_eq!(read(&path).unwrap().state, ended);
    let exited = WindowState::Ended {
        end: WindowEnd::Code(3),
        at,
    };
    update(&path, exited).unwrap();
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

    let claimed = claim(&path).unwrap();
    assert!(matches!(
        claimed.state,
        WindowState::Running { pid, .. } if pid == std::process::id()
    ));
    assert_eq!(read(&path).unwrap(), claimed);

    assert_eq!(claim(&path), Err(WindowRefusal::Taken));
    assert!(!withdraw(&path), "a claimed record is not taken back");
    assert_eq!(read(&path).unwrap(), claimed);
    assert_eq!(claim(&path), Err(WindowRefusal::Taken));
    assert_eq!(mode(&path), 0o600);
    assert_eq!(records(state.path(), VERSION).len(), 1);
}

#[test]
fn withdrawn_window_record_cannot_be_claimed() {
    let state = tempfile::tempdir().unwrap();
    let path = hand(state.path(), &handed(state.path(), &session_token())).unwrap();

    assert!(withdraw(&path));
    assert_eq!(claim(&path), Err(WindowRefusal::Withdrawn));
    assert!(!withdraw(&path));
    assert!(records(state.path(), VERSION).is_empty());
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
