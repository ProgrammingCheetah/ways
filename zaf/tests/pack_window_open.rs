//! The pack's `window-open` action (release 0.6.4, E4, D22): a command started in a new terminal
//! window. It runs here as a script, with stand-in terminals on its `PATH` that write down how they
//! were started. Outside the ways repository, where the pack is not beside the crate, nothing runs.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

fn action() -> Option<PathBuf> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/teams/actions/window-open");
    file.is_file().then_some(file)
}

/// Writes an executable script `name` into `bin` whose body is `body`.
fn script(bin: &Path, name: &str, body: &str) -> PathBuf {
    let file = bin.join(name);
    fs::write(&file, format!("#!/bin/sh\n{body}\n")).expect("write a stand-in");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("chmod");
    file
}

/// A stand-in terminal `name` in `bin` that writes its arguments, one per line, to `<out>/<name>`.
fn terminal(bin: &Path, out: &Path, name: &str) -> PathBuf {
    let record = out.join(name);
    script(
        bin,
        name,
        &format!("printf '%s\\n' \"$@\" > '{}'", record.display()),
    )
}

/// One run of `action` with `args`, in an environment of `PATH` (with `bin` first) and `vars`.
fn window_open(action: &Path, bin: &Path, vars: &[(&str, &str)], args: &[&str]) -> Output {
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").expect("PATH"));
    Command::new("sh")
        .arg(action)
        .args(args)
        .env_clear()
        .env("PATH", path)
        .envs(vars.iter().copied())
        .output()
        .expect("the action runs")
}

/// The file at `path` once it has appeared with content, within five seconds.
fn written(path: &Path) -> Option<String> {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(text) = fs::read_to_string(path)
            && !text.is_empty()
        {
            return Some(text);
        }
        if Instant::now() > until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn window_open_uses_the_terminal_variable_first() {
    let Some(action) = action() else { return };
    let temp = tempfile::tempdir().expect("tempdir");
    let (bin, out) = (temp.path().join("bin"), temp.path().join("out"));
    fs::create_dir_all(&bin).expect("bin");
    fs::create_dir_all(&out).expect("out");
    for name in ["mine", "xdg-terminal-exec", "ghostty", "kitty", "xterm"] {
        terminal(&bin, &out, name);
    }

    // $TERMINAL, with options of its own, comes before every terminal zaf knows.
    let ran = window_open(
        &action,
        &bin,
        &[("DISPLAY", ":0"), ("TERMINAL", "mine --own")],
        &["/bin/zaf", "begin", "window", "a record"],
    );
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    assert_eq!(
        written(&out.join("mine")).as_deref(),
        Some("--own\n-e\n/bin/zaf\nbegin\nwindow\na record\n")
    );
    for other in ["xdg-terminal-exec", "ghostty", "kitty", "xterm"] {
        assert!(!out.join(other).exists(), "{other} was started");
    }

    // A $TERMINAL that is not installed is passed over for xdg-terminal-exec.
    let ran = window_open(
        &action,
        &bin,
        &[
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("TERMINAL", "absent-term"),
        ],
        &["claude"],
    );
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    assert_eq!(
        written(&out.join("xdg-terminal-exec")).as_deref(),
        Some("claude\n")
    );

    // With neither, the first installed of the list, in its own form: Ghostty takes `-e`.
    fs::remove_file(bin.join("xdg-terminal-exec")).expect("rm");
    let ran = window_open(&action, &bin, &[("DISPLAY", ":0")], &["claude", "-x"]);
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    assert_eq!(
        written(&out.join("ghostty")).as_deref(),
        Some("-e\nclaude\n-x\n")
    );
    assert!(!out.join("kitty").exists());
}

/// `$TERMINAL` is started in the form the fallback list gives that terminal (0.6.5 D20): its own
/// options first, then the words that terminal wants before a command.
#[test]
fn window_open_gives_each_terminal_its_own_form() {
    let Some(action) = action() else { return };
    let temp = tempfile::tempdir().expect("tempdir");
    let (bin, out) = (temp.path().join("bin"), temp.path().join("out"));
    fs::create_dir_all(&bin).expect("bin");
    fs::create_dir_all(&out).expect("out");

    for (name, before) in [
        ("ghostty", "-e\n"),
        ("kitty", ""),
        ("alacritty", "-e\n"),
        ("foot", ""),
        ("wezterm", "start\n--\n"),
        ("konsole", "-e\n"),
        ("gnome-terminal", "--\n"),
        ("xterm", "-e\n"),
    ] {
        let file = terminal(&bin, &out, name);
        let path = file.to_str().expect("a UTF-8 path");
        // By name, and by path: both are the same terminal.
        for named in [name, path] {
            let variable = format!("{named} --own");
            let ran = window_open(
                &action,
                &bin,
                &[("DISPLAY", ":0"), ("TERMINAL", &variable)],
                &["claude", "a b"],
            );
            assert_eq!(ran.status.code(), Some(0), "{ran:?}");
            assert_eq!(
                written(&out.join(name)),
                Some(format!("--own\n{before}claude\na b\n")),
                "{variable}"
            );
            fs::remove_file(out.join(name)).expect("rm");
        }
    }
}

#[test]
fn window_open_exits_three_with_no_display() {
    let Some(action) = action() else { return };
    let temp = tempfile::tempdir().expect("tempdir");
    let (bin, out) = (temp.path().join("bin"), temp.path().join("out"));
    fs::create_dir_all(&bin).expect("bin");
    fs::create_dir_all(&out).expect("out");
    terminal(&bin, &out, "mine");
    terminal(&bin, &out, "ghostty");

    let ran = window_open(&action, &bin, &[("TERMINAL", "mine")], &["claude"]);
    assert_eq!(ran.status.code(), Some(3), "{ran:?}");
    assert!(ran.stdout.is_empty());
    let said = String::from_utf8_lossy(&ran.stderr);
    assert_eq!(said.lines().count(), 1, "one sentence: {said}");
    assert!(said.contains("DISPLAY"), "{said}");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!out.join("mine").exists() && !out.join("ghostty").exists());

    // A display and no terminal at all: also exit 3, in one sentence. The PATH holds only what
    // the action needs besides a terminal.
    let tools = temp.path().join("tools");
    fs::create_dir_all(&tools).expect("tools");
    for tool in ["uname", "setsid"] {
        let found = Command::new("sh")
            .args(["-c", &format!("command -v {tool}")])
            .output()
            .expect("command -v");
        let found = String::from_utf8_lossy(&found.stdout).trim().to_owned();
        std::os::unix::fs::symlink(found, tools.join(tool)).expect("link");
    }
    let bare = Command::new("/bin/sh")
        .arg(&action)
        .arg("claude")
        .env_clear()
        .env("PATH", &tools)
        .env("DISPLAY", ":0")
        .output()
        .expect("the action runs");
    assert_eq!(bare.status.code(), Some(3), "{bare:?}");
    let said = String::from_utf8_lossy(&bare.stderr);
    assert_eq!(said.lines().count(), 1, "one sentence: {said}");
    assert!(said.contains("no terminal"), "{said}");

    // No command at all is refused.
    let none = window_open(&action, &bin, &[("DISPLAY", ":0")], &[]);
    assert_eq!(none.status.code(), Some(1));
}

#[test]
fn window_open_returns_at_once() {
    let Some(action) = action() else { return };
    let temp = tempfile::tempdir().expect("tempdir");
    let bin = temp.path().join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let pid = temp.path().join("pid");
    // A terminal that stays open, as a window does, and writes to the output it was given.
    script(
        &bin,
        "slow",
        &format!(
            "echo $$ > '{}.new' && mv '{0}.new' '{0}'\necho talking\necho talking >&2\nexec sleep 60",
            pid.display()
        ),
    );

    let started = Instant::now();
    let ran = window_open(
        &action,
        &bin,
        &[("DISPLAY", ":0"), ("TERMINAL", "slow")],
        &["claude"],
    );
    let took = started.elapsed();
    let window = written(&pid).map(|text| text.trim().to_owned());
    // The window leads a session of its own, so it outlives whoever opened it.
    let sid = window.as_ref().map(|window| {
        let ps = Command::new("ps")
            .args(["-o", "sid=", "-p", window])
            .output()
            .expect("ps");
        String::from_utf8_lossy(&ps.stdout).trim().to_owned()
    });
    if let Some(window) = &window {
        let _ = Command::new("kill").arg(window).status();
    }
    assert_eq!(ran.status.code(), Some(0), "{ran:?}");
    assert!(took < Duration::from_secs(5), "took {took:?}");
    assert!(ran.stdout.is_empty() && ran.stderr.is_empty(), "{ran:?}");
    let window = window.expect("the terminal was started");
    assert_eq!(sid.as_deref(), Some(window.as_str()), "its own session");
}
