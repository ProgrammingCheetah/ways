//! The box through a real `bwrap`: each test starts a shell in the box and tries a write.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::Bubblewrap;
use crate::ports::{LockPlan, SessionLock};

/// A project, a release folder and a home laid out as D38 names them, in a folder of the build
/// (not `/tmp`, which the box replaces).
struct Layout {
    _base: tempfile::TempDir,
    root: PathBuf,
    release: PathBuf,
    home: PathBuf,
    plan: LockPlan,
}

fn layout() -> Layout {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&target).unwrap();
    let base = tempfile::tempdir_in(target).unwrap();
    let base_path = base.path().canonicalize().unwrap();
    let root = base_path.join("project");
    let release = root.join(".teams/releases/9.9.9");
    let home = base_path.join("home");
    for dir in [
        &release,
        &root.join(".git"),
        &home.join(".claude/plugins"),
        &home.join(".cargo/bin"),
    ] {
        fs::create_dir_all(dir).unwrap();
    }
    for file in [
        root.join("README.md"),
        home.join(".claude/settings.json"),
        home.join(".claude.json"),
        home.join(".cargo/bin/zaf"),
        home.join(".bashrc"),
    ] {
        fs::write(file, "x").unwrap();
    }
    let plan = LockPlan {
        root: root.clone(),
        writable: vec![
            release.clone(),
            home.join(".claude"),
            home.join(".claude.json"),
        ],
        read_only: vec![
            home.join(".claude/settings.json"),
            home.join(".claude/plugins"),
        ],
        hidden: vec![],
        unset: vec![],
    };
    Layout {
        _base: base,
        root,
        release,
        home,
        plan,
    }
}

/// Whether `bwrap` is installed. A missing one is out of this task's scope (D41); one that is
/// installed but cannot make a box fails the tests, which a refused write alone would not show.
fn can_box() -> bool {
    Command::new("bwrap")
        .arg("--version")
        .stdout(Stdio::null())
        .status()
        .is_ok()
}

/// Runs `script` in the box and says whether it exited 0.
fn runs(plan: &LockPlan, dir: &Path, script: &str) -> bool {
    let mut inner = Command::new("sh");
    inner.arg("-c").arg(script).current_dir(dir);
    let mut boxed = Bubblewrap.wrap(inner, plan).unwrap();
    boxed.stdout(Stdio::null()).stderr(Stdio::null());
    boxed.status().unwrap().success()
}

fn write_script(path: &Path) -> String {
    format!("echo boxed >> '{}'", path.display())
}

#[test]
fn box_refuses_a_write_in_the_project() {
    if !can_box() {
        return;
    }
    let l = layout();
    assert!(runs(&l.plan, &l.root, "true"), "bwrap makes no box here");
    for path in [l.root.join("README.md"), l.root.join("new.txt")] {
        assert!(!runs(&l.plan, &l.root, &write_script(&path)));
    }
    assert_eq!(fs::read_to_string(l.root.join("README.md")).unwrap(), "x");
    assert!(!l.root.join("new.txt").exists());
    // The control: the same shell does read the project.
    assert!(runs(&l.plan, &l.root, "test -f README.md"));
}

#[test]
fn box_takes_a_write_in_the_release_folder() {
    if !can_box() {
        return;
    }
    let l = layout();
    assert!(runs(&l.plan, &l.root, "true"), "bwrap makes no box here");
    let file = l.release.join("design.md");
    assert!(runs(&l.plan, &l.root, &write_script(&file)));
    assert_eq!(fs::read_to_string(file).unwrap(), "boxed\n");
}

#[test]
fn box_refuses_a_commit() {
    if !can_box() {
        return;
    }
    let l = layout();
    assert!(runs(&l.plan, &l.root, "true"), "bwrap makes no box here");
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(&l.root)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    fs::remove_dir_all(l.root.join(".git")).unwrap();
    git(&["init", "-q"]);
    git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@t",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "first",
    ]);
    let before = git(&["rev-parse", "HEAD"]);
    let committed = runs(
        &l.plan,
        &l.root,
        "git -c user.name=t -c user.email=t@t commit -q --allow-empty -m second",
    );
    assert!(!committed);
    assert_eq!(git(&["rev-parse", "HEAD"]), before);
    // The control: the log reads.
    assert!(runs(&l.plan, &l.root, "git log -1"));
}

#[test]
fn box_refuses_a_write_to_the_installed_zaf_and_the_shells_start_files() {
    if !can_box() {
        return;
    }
    let l = layout();
    assert!(runs(&l.plan, &l.root, "true"), "bwrap makes no box here");
    for path in [
        l.home.join(".cargo/bin/zaf"),
        l.home.join(".bashrc"),
        l.home.join(".zshrc"),
    ] {
        assert!(!runs(&l.plan, &l.root, &write_script(&path)), "{path:?}");
    }
    assert_eq!(fs::read_to_string(l.home.join(".bashrc")).unwrap(), "x");
    assert_eq!(
        fs::read_to_string(l.home.join(".cargo/bin/zaf")).unwrap(),
        "x"
    );
    assert!(!l.home.join(".zshrc").exists());
}

#[test]
fn box_refuses_a_write_to_claudes_settings_and_plugins() {
    if !can_box() {
        return;
    }
    let l = layout();
    assert!(runs(&l.plan, &l.root, "true"), "bwrap makes no box here");
    for path in [
        l.home.join(".claude/settings.json"),
        l.home.join(".claude/plugins/evil.sh"),
    ] {
        assert!(!runs(&l.plan, &l.root, &write_script(&path)), "{path:?}");
    }
    assert_eq!(
        fs::read_to_string(l.home.join(".claude/settings.json")).unwrap(),
        "x"
    );
    assert!(!l.home.join(".claude/plugins/evil.sh").exists());
}

#[test]
fn box_takes_a_write_in_claudes_own_folder() {
    if !can_box() {
        return;
    }
    let l = layout();
    assert!(runs(&l.plan, &l.root, "true"), "bwrap makes no box here");
    for path in [
        l.home.join(".claude/memory.md"),
        l.home.join(".claude.json"),
    ] {
        assert!(runs(&l.plan, &l.root, &write_script(&path)), "{path:?}");
    }
    assert_eq!(
        fs::read_to_string(l.home.join(".claude/memory.md")).unwrap(),
        "boxed\n"
    );
}

#[test]
fn box_has_a_tmp_of_its_own_and_sees_no_other_program() {
    if !can_box() {
        return;
    }
    let l = layout();
    assert!(runs(&l.plan, &l.root, "true"), "bwrap makes no box here");
    let marker = format!("/tmp/zaf-box-{}", std::process::id());
    fs::write(&marker, "outside").unwrap();
    // A write to /tmp works in the box, and neither it nor the host's file crosses.
    let script = format!("test ! -e '{marker}' && echo in > '{marker}.inside'");
    assert!(runs(&l.plan, &l.root, &script));
    assert!(!Path::new(&format!("{marker}.inside")).exists());
    fs::remove_file(&marker).unwrap();

    let mut other = Command::new("sleep").arg("30").spawn().unwrap();
    let seen = runs(&l.plan, &l.root, &format!("test -d /proc/{}", other.id()));
    other.kill().unwrap();
    other.wait().unwrap();
    assert!(!seen);
}

fn sees(plan: &LockPlan, dir: &Path, envs: &[(&str, &str)], script: &str) -> bool {
    let mut inner = Command::new("sh");
    inner.arg("-c").arg(script).current_dir(dir);
    for (k, v) in envs {
        inner.env(k, v);
    }
    let mut boxed = Bubblewrap.wrap(inner, plan).unwrap();
    boxed.stdout(Stdio::null()).stderr(Stdio::null());
    boxed.status().unwrap().success()
}

fn hides(names: &[&str]) {
    if !can_box() {
        return;
    }
    let l = layout();
    assert!(runs(&l.plan, &l.root, "true"), "bwrap makes no box here");
    let envs: Vec<(&str, &str)> = names.iter().map(|n| (*n, "secret")).collect();
    // The control: a variable the box does not name is seen.
    let with = [envs.as_slice(), &[("ZAF_BOX_CONTROL", "1")]].concat();
    assert!(sees(
        &l.plan,
        &l.root,
        &with,
        "test -n \"$ZAF_BOX_CONTROL\""
    ));
    for name in names {
        let script = ["test -z \"$", name, "\""].concat();
        assert!(sees(&l.plan, &l.root, &envs, &script), "{name}");
    }
}

#[test]
fn box_hides_the_push_and_board_keys() {
    hides(&[
        "GITHUB_TOKEN",
        "FORGE_TOKEN",
        "FORGEJO_TOKEN",
        "BOARD_TOKEN",
    ]);
}

#[test]
fn box_hides_the_hubs_link_and_the_launch_keys() {
    hides(&[
        "ZAF_BROKER",
        "ZAF_SESSION_BROKER",
        "ZAF_KEY",
        "ZAF_SESSION_KEY",
    ]);
}

#[test]
fn box_hides_the_session_bus() {
    if !can_box() {
        return;
    }
    let l = layout();
    assert!(runs(&l.plan, &l.root, "true"), "bwrap makes no box here");
    let runtime = l.home.join("run");
    fs::create_dir_all(&runtime).unwrap();
    fs::write(runtime.join("bus"), "socket").unwrap();
    let runtime = runtime.display().to_string();
    let envs = [
        ("XDG_RUNTIME_DIR", runtime.as_str()),
        ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/x/bus"),
    ];
    let script = "test -z \"$DBUS_SESSION_BUS_ADDRESS\" && test ! -s \"$XDG_RUNTIME_DIR/bus\"";
    assert!(sees(&l.plan, &l.root, &envs, script));
    // The control: the file is there outside.
    assert_eq!(
        fs::read_to_string(l.home.join("run/bus")).unwrap(),
        "socket"
    );
}
