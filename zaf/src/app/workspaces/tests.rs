use std::fs;
use std::time::SystemTime;

use super::*;
use crate::app::actions::Ending;
use crate::domain::TicketId;

/// A project root with its workspaces folder made.
fn project() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = fs::canonicalize(dir.path()).expect("real path");
    let workspaces = root.join(".zaf/workspaces");
    fs::create_dir_all(&workspaces).expect("mkdir");
    (dir, root, workspaces)
}

/// A folder made under `workspaces`.
fn folder(workspaces: &Path, name: &str) -> PathBuf {
    let path = workspaces.join(name);
    fs::create_dir_all(&path).expect("mkdir");
    path
}

/// An open slice record for `task` naming `workspace`.
fn record(root: &Path, task: u64, workspace: &Path) {
    let file = root.join(format!(".zaf/slices/{task}"));
    fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
    fs::write(file, workspace.display().to_string()).expect("write");
}

#[test]
fn a_folder_no_record_names_is_unknown_and_named_ones_are_not() {
    let (_dir, root, workspaces) = project();
    let open = folder(&workspaces, "feature/0.6.1-1-2");
    record(&root, 2, &open);
    let ended = folder(&workspaces, "feature/0.6.1-1-3");
    record(&root, 3, &ended);
    SliceRecords::new(&root)
        .end(TicketId::from(3), Ending::Dropped(SystemTime::now()))
        .expect("end");
    let stray = folder(&workspaces, "feature/0.6.1-1-4");
    let elsewhere = folder(&workspaces, "chair-0.5.3");
    folder(&workspaces, ".cargo");
    fs::write(workspaces.join("notes.txt"), "a file").expect("write");

    let unknown = unknown(&workspaces, &SliceRecords::new(&root));

    let paths: Vec<&Path> = unknown.iter().map(|one| one.path.as_path()).collect();
    assert_eq!(paths, vec![elsewhere.as_path(), stray.as_path()]);
    assert_eq!(
        unknown[0].line(),
        format!(
            "unknown workspace {}: no slice record names it, and zaf leaves it",
            elsewhere.display()
        )
    );
    assert!(stray.is_dir() && elsewhere.is_dir(), "nothing is removed");
}

#[test]
fn a_folder_holding_no_named_workspace_is_one_unknown_folder() {
    let (_dir, root, workspaces) = project();
    let old = folder(&workspaces, "old");
    folder(&workspaces, "old/a");
    folder(&workspaces, "old/b");

    let unknown = unknown(&workspaces, &SliceRecords::new(&root));

    assert_eq!(unknown, vec![UnknownWorkspace { path: old }]);
}

#[test]
fn no_workspaces_folder_has_none() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert!(unknown(&dir.path().join("none"), &SliceRecords::new(dir.path())).is_empty());
}
