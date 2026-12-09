//! The pack's `login` action (release 0.6.3, E10, D56): the store of zaf's model token behind
//! `get` and `save`. It runs here as a script with the zaf home in its environment, as `zaf do`
//! passes it. Outside the ways repository, where the pack is not beside the crate, nothing runs.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const TOKEN: &str = "sk-ant-oat01-s3cr3t_t0ken-value";

fn action() -> Option<PathBuf> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/teams/actions/login");
    file.is_file().then_some(file)
}

/// One run of `action` with `args` and `input` on stdin, in an environment of `PATH` and `vars`.
/// A `umask` of `0` shows that the action's modes are its own, not the caller's.
fn login(action: &Path, vars: &[(&str, &Path)], args: &[&str], input: &str) -> Output {
    let mut child = Command::new("sh")
        .args(["-c", "umask 0; exec sh \"$@\"", "sh"])
        .arg(action)
        .args(args)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").expect("PATH"))
        .envs(vars.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the action starts");
    // A refusal may end the action before it reads: a broken pipe is no failure of the test.
    let _ = child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes());
    child.wait_with_output().expect("the action ends")
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("an exit code")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).expect("metadata").permissions().mode() & 0o7777
}

#[test]
fn pack_login_action_gets_and_saves() {
    let Some(action) = action() else { return };
    let temp = tempfile::tempdir().expect("tempdir");
    let home = temp.path().join("zaf");
    let vars = [("ZAF_HOME", home.as_path())];

    let none = login(&action, &vars, &["get"], "");
    assert_eq!((code(&none), stdout(&none)), (1, String::new()));

    let saved = login(&action, &vars, &["save"], &format!("{TOKEN}\n"));
    assert_eq!((code(&saved), stdout(&saved)), (0, String::new()));
    assert!(saved.stderr.is_empty());
    let got = login(&action, &vars, &["get"], "");
    assert_eq!((code(&got), stdout(&got)), (0, format!("{TOKEN}\n")));

    // A second save replaces the first; the newline is not needed.
    assert_eq!(code(&login(&action, &vars, &["save"], "next-token")), 0);
    assert_eq!(stdout(&login(&action, &vars, &["get"], "")), "next-token\n");

    // What is not one token is refused, said without the input, and the store stays.
    for input in [
        "",
        "\n",
        "two words\n",
        " padded\n",
        "crlf\r\n",
        "first\nsecond\n",
    ] {
        let refused = login(&action, &vars, &["save"], input);
        assert_eq!(code(&refused), 1, "{input:?}");
        let said = String::from_utf8_lossy(&refused.stderr);
        assert_eq!(said, "login: save reads one token on stdin\n", "{input:?}");
    }
    for args in [&[][..], &["show"], &["get", "extra"], &["save", TOKEN]] {
        let refused = login(&action, &vars, args, "unused\n");
        assert_eq!(
            (code(&refused), stdout(&refused)),
            (1, String::new()),
            "{args:?}"
        );
        assert!(!String::from_utf8_lossy(&refused.stderr).contains(TOKEN));
    }
    assert_eq!(stdout(&login(&action, &vars, &["get"], "")), "next-token\n");

    // Neither ZAF_HOME nor HOME: there is no store to reach.
    assert_eq!(code(&login(&action, &[], &["get"], "")), 2);
    assert_eq!(code(&login(&action, &[], &["save"], TOKEN)), 2);
}

#[test]
fn login_store_is_private() {
    let Some(action) = action() else { return };
    let temp = tempfile::tempdir().expect("tempdir");

    // Without ZAF_HOME the zaf home is ~/.zaf.
    let vars = [("HOME", temp.path())];
    assert_eq!(code(&login(&action, &vars, &["save"], TOKEN)), 0);
    let folder = temp.path().join(".zaf/login");
    let store = folder.join("token");
    assert_eq!(mode(&folder), 0o700);
    assert_eq!(mode(&store), 0o600);

    // A folder and a file left open are closed by the next save, and nothing else is left behind.
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).expect("chmod");
    fs::set_permissions(&store, fs::Permissions::from_mode(0o644)).expect("chmod");
    assert_eq!(code(&login(&action, &vars, &["save"], TOKEN)), 0);
    assert_eq!(mode(&folder), 0o700);
    assert_eq!(mode(&store), 0o600);

    // A link in the store's place is replaced, never written through.
    let elsewhere = temp.path().join("elsewhere");
    fs::write(&elsewhere, "untouched").expect("write");
    fs::remove_file(&store).expect("remove");
    std::os::unix::fs::symlink(&elsewhere, &store).expect("symlink");
    assert_eq!(code(&login(&action, &vars, &["save"], TOKEN)), 0);
    assert_eq!(fs::read_to_string(&elsewhere).expect("read"), "untouched");
    assert!(fs::symlink_metadata(&store).expect("metadata").is_file());

    let held: Vec<_> = fs::read_dir(&folder)
        .expect("the folder reads")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(held, ["token"]);
}
