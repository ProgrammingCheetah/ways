//! The last-known screen on disk, `<state>/cache/chair.json` (0.6.5 design D24, I8).
//!
//! The file is zaf's own state: deletable, never a contract. It is written whole (a temporary
//! file, then a rename) readable by its owner only, marked with its format, the project's root and
//! the time; a file that cannot be read back as this format and this project is removed, so the
//! next save writes it again.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use super::ChairState;

/// The format's mark: a file of any other mark is not read.
const FORMAT: &str = "zaf-chair-1";

/// The folder under the state folder, and the file in it.
const FOLDER: &str = "cache";
const FILE: &str = "chair.json";

/// What the file says before its screen: enough to tell whether the screen is this one's.
#[derive(Deserialize)]
struct Marks {
    format: String,
    root: PathBuf,
}

/// The file as it is written.
#[derive(Serialize)]
struct Written<'a> {
    format: &'static str,
    root: &'a Path,
    at: SystemTime,
    state: &'a ChairState,
}

/// The file as it is read, once its marks held.
#[derive(Deserialize)]
struct Read {
    at: SystemTime,
    state: ChairState,
}

fn path(state_dir: &Path) -> PathBuf {
    state_dir.join(FOLDER).join(FILE)
}

/// Writes `state` whole in `state_dir`, readable by its owner only, marked with its format and
/// `state.root`.
pub fn save(state_dir: &Path, state: &ChairState) -> io::Result<()> {
    let target = path(state_dir);
    let folder = state_dir.join(FOLDER);
    fs::create_dir_all(&folder)?;
    let text = serde_json::to_vec(&Written {
        format: FORMAT,
        root: &state.root,
        at: state.gathered_at,
        state,
    })
    .map_err(io::Error::other)?;
    let temporary = folder.join(format!("{FILE}.{}.tmp", std::process::id()));
    let written = write_private(&temporary, &text).and_then(|()| fs::rename(&temporary, &target));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

fn write_private(file: &Path, text: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut open = options.open(file)?;
    open.write_all(text)?;
    open.sync_all()
}

/// The screen in `state_dir` of the project at `root`, with the time it is of; none when there is
/// none to read, or it is of another format or project. A file that cannot be read back is
/// removed.
pub fn load(state_dir: &Path, root: &Path) -> Option<(SystemTime, ChairState)> {
    let file = path(state_dir);
    let text = match fs::read(&file) {
        Ok(text) => text,
        Err(_) => return None,
    };
    let read = serde_json::from_slice::<Marks>(&text)
        .ok()
        .filter(|marks| marks.format == FORMAT && marks.root == root)
        .and_then(|_| serde_json::from_slice::<Read>(&text).ok());
    match read {
        Some(Read { at, state }) => Some((at, state)),
        None => {
            let _ = fs::remove_file(&file);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::app::chair::{BookkeeperView, NowView};
    use crate::domain::BatchDue;
    use crate::manifest::ProjectName;

    fn state(root: &str) -> ChairState {
        ChairState {
            project: ProjectName::from("ways"),
            root: PathBuf::from(root),
            gathered_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
            reason: Some("the board is slow".to_owned()),
            inbox: Vec::new(),
            problems: Vec::new(),
            now: NowView::default(),
            epics: Vec::new(),
            versions: Vec::new(),
            releases: Vec::new(),
            closed: Vec::new(),
            bookkeeper: BookkeeperView {
                due: BatchDue::Now,
                ..BookkeeperView::default()
            },
        }
    }

    #[test]
    fn last_known_screen_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let screen = state("/srv/ways");
        save(dir.path(), &screen).unwrap();
        let file = dir.path().join("cache").join("chair.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let names: Vec<_> = fs::read_dir(dir.path().join("cache"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("chair.json")]);
        let (at, loaded) = load(dir.path(), Path::new("/srv/ways")).unwrap();
        assert_eq!(at, screen.gathered_at);
        assert_eq!(loaded, screen);
    }

    #[test]
    fn unreadable_last_known_screen_is_dropped_and_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("cache").join("chair.json");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        for bad in [
            "not json".to_owned(),
            r#"{"format":"zaf-chair-1","root":"/srv/ways"}"#.to_owned(),
            r#"{"format":"zaf-chair-0","root":"/srv/ways","at":0,"state":{}}"#.to_owned(),
        ] {
            fs::write(&file, bad).unwrap();
            assert!(load(dir.path(), Path::new("/srv/ways")).is_none());
            assert!(!file.exists());
        }
        let screen = state("/srv/ways");
        save(dir.path(), &screen).unwrap();
        assert_eq!(
            load(dir.path(), Path::new("/srv/ways")).map(|(_, s)| s),
            Some(screen)
        );
    }

    #[test]
    fn last_known_screen_of_another_project_is_not_shown() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), &state("/srv/other")).unwrap();
        assert!(load(dir.path(), Path::new("/srv/ways")).is_none());
        assert!(!dir.path().join("cache").join("chair.json").exists());
    }
}
