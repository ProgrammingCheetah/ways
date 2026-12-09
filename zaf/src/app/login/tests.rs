use std::fs::{self, File, TryLockError};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use super::action::LOCK_FILE;
use super::*;

/// Says it has started, then waits to be let go, so the test looks at the lock mid-call.
const ACTION: &str = "#!/bin/sh\n\
     [ \"$1\" = save ] && cat > \"$ZAF_HOME/saved\"\n\
     : > \"$ZAF_HOME/started\"\n\
     while [ ! -e \"$ZAF_HOME/go\" ]; do sleep 0.01; done\n\
     [ \"$1\" = get ] && echo a-token\n\
     exit 0\n";

fn wait_for(path: &Path) {
    let end = Instant::now() + Duration::from_secs(10);
    while !path.exists() {
        assert!(Instant::now() < end, "the action never started");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Runs `call` and asserts the lock is held while the action runs and free after it.
fn held_during<T: Send>(home: &Path, call: impl FnOnce() -> T + Send) -> T {
    let _ = fs::remove_file(home.join("started"));
    let _ = fs::remove_file(home.join("go"));
    thread::scope(|scope| {
        let calling = scope.spawn(call);
        wait_for(&home.join("started"));
        let lock = File::open(home.join(LOCK_FILE)).expect("the lock file");
        let held = lock.try_lock();
        fs::write(home.join("go"), "").expect("go");
        assert!(matches!(held, Err(TryLockError::WouldBlock)), "{held:?}");
        let done = calling.join().expect("the call");
        // A child another test's thread forks holds every open file until it `exec`s, so a lock
        // just let go can read as held for that instant.
        let end = Instant::now() + Duration::from_secs(10);
        while lock.try_lock().is_err() {
            assert!(Instant::now() < end, "the lock is never let go");
            thread::sleep(Duration::from_millis(5));
        }
        // Dropped here, so the next call can take it.
        drop(lock);
        done
    })
}

/// A project and a machine home with no `login` action yet.
fn machine() -> (tempfile::TempDir, std::path::PathBuf, Composition) {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = fs::canonicalize(dir.path()).expect("real path");
    let (root, home) = (base.join("project"), base.join("home"));
    fs::create_dir_all(&root).expect("the project");
    fs::create_dir_all(home.join("actions")).expect("the actions folder");
    let manifest = "[project]\nname = \"p\"\n\
         [board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n\
         [forge]\nkind = \"github\"\nrepo = \"example/f\"\n";
    fs::write(root.join(".zaf.toml"), manifest).expect("manifest");
    let composition = Composition::discover_with_home(&root, Some(&home)).expect("composes");
    (dir, home, composition)
}

fn write_action(home: &Path, body: &str) {
    let action = home.join("actions/login");
    fs::write(&action, body).expect("the action");
    fs::set_permissions(&action, fs::Permissions::from_mode(0o755)).expect("executable");
}

#[test]
fn login_get_is_one_token_no_login_or_a_refusal() {
    let (_dir, home, composition) = machine();
    assert_eq!(token_for_launch(&composition).expect("no action"), None);

    write_action(&home, "#!/bin/sh\nexit 1\n");
    assert_eq!(token_for_launch(&composition).expect("no token"), None);

    for body in ["exit 0", "echo two words", "echo a-token; exit 1", "exit 2"] {
        write_action(&home, &format!("#!/bin/sh\n{body}\n"));
        let refused = token_for_launch(&composition);
        assert!(matches!(refused, Err(PortError::Backend(_))), "{body}");
    }
}

#[test]
fn login_calls_hold_the_lock() {
    let (_dir, home, composition) = machine();
    write_action(&home, ACTION);

    let token = held_during(&home, || token_for_launch(&composition));
    assert_eq!(token.expect("a token").as_deref(), Some("a-token"));

    held_during(&home, || save(&composition, "new-token")).expect("saves");
    assert_eq!(
        fs::read_to_string(home.join("saved")).expect("told on stdin"),
        "new-token\n"
    );

    let held = held_during(&home, || status(&composition));
    assert!(held.expect("a login").is_some());
}

/// The pack's own `login` action, as setup installs it in the machine's actions.
fn pack_action(home: &Path) {
    let pack = Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins/teams/actions/login");
    write_action(
        home,
        &fs::read_to_string(pack).expect("the pack's login action"),
    );
}

#[test]
fn login_status_says_when_the_token_was_saved() {
    let (_dir, home, composition) = machine();
    assert_eq!(status(&composition).expect("no action"), None);
    pack_action(&home);
    assert_eq!(status(&composition).expect("no token"), None);
    assert!(!crate::app::profile::zaf_has_login(&composition).expect("reads"));

    let before = SystemTime::now();
    let saved = save(&composition, "sk-ant-oat01-not-a-real-token").expect("saves");
    assert!(saved.saved_at >= before);
    assert_eq!(status(&composition).expect("a login"), Some(saved));
    assert!(crate::app::profile::zaf_has_login(&composition).expect("reads"));

    // A later save is a later login.
    let again = save(&composition, "sk-ant-oat01-not-a-real-token-2").expect("saves");
    assert!(again.saved_at >= saved.saved_at);
    assert_eq!(status(&composition).expect("a login"), Some(again));

    // What get prints is checked, never shown.
    write_action(&home, "#!/bin/sh\necho two words\n");
    let refused = status(&composition).expect_err("not one token");
    assert!(!refused.to_string().contains("two words"), "{refused}");
}

#[test]
fn a_login_with_no_kept_time_is_as_old_as_its_store() {
    let (_dir, home, composition) = machine();
    pack_action(&home);
    save(&composition, "sk-ant-oat01-not-a-real-token").expect("saves");
    fs::remove_file(home.join(SAVED_FILE)).expect("the kept time");
    let stored = fs::metadata(home.join(DEFAULT_STORE))
        .and_then(|store| store.modified())
        .expect("the store's time");
    let held = status(&composition).expect("a login").expect("held");
    assert_eq!(held.saved_at, stored);

    // A store zaf cannot see: a login of unknown age, ended.
    write_action(&home, "#!/bin/sh\necho a-token\n");
    fs::remove_file(home.join(DEFAULT_STORE)).expect("the store");
    let held = status(&composition).expect("a login").expect("held");
    assert_eq!(held.saved_at, SystemTime::UNIX_EPOCH);
}
