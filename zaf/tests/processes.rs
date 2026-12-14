//! The Processes port over this machine: a process started in a folder is found under it, and
//! one that holds a terminal is told from one that does not.

use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use zaf::adapters::processes::MachineProcesses;
use zaf::domain::Pid;
use zaf::ports::{Found, Processes};

/// `sleep 30` in `dir`, in a session of its own, so it holds no terminal whatever the test's.
fn detached_sleep(dir: &std::path::Path) -> Child {
    let mut command = Command::new("sleep");
    command
        .arg("30")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: `setsid` is async-signal-safe and touches no memory of the parent.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    command.spawn().expect("sleep starts")
}

#[test]
fn processes_under_finds_a_child_started_in_the_folder() {
    let dir = tempfile::tempdir().expect("a folder");
    let inner = dir.path().join("deeper");
    std::fs::create_dir(&inner).expect("a folder inside");
    let other = tempfile::tempdir().expect("another folder");
    let mut inside = detached_sleep(&inner);
    let mut outside = detached_sleep(other.path());

    let found = MachineProcesses.under(dir.path()).expect("reads");

    let _ = inside.kill();
    let _ = inside.wait();
    let _ = outside.kill();
    let _ = outside.wait();
    assert_eq!(
        found,
        vec![Found {
            pid: Pid::from(inside.id()),
            terminal: false
        }]
    );
}

#[test]
fn processes_under_finds_a_process_named_by_its_command_line() {
    let dir = tempfile::tempdir().expect("a folder");
    let script = dir.path().join("wait.sh");
    std::fs::write(&script, "sleep 30\n").expect("a script in the folder");
    let elsewhere = tempfile::tempdir().expect("another folder");
    let mut command = Command::new("sh");
    command
        .arg(&script)
        .current_dir(elsewhere.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // A session of its own, so it holds no terminal whatever the test's, and a group of its own
    // (a session's first process leads one), which the kill below ends.
    // SAFETY: `setsid` is async-signal-safe and touches no memory of the parent.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut running = command.spawn().expect("sh starts");
    let pid = Pid::from(running.id());

    let found = MachineProcesses.under(dir.path()).expect("reads");

    // The script's `sleep` is in the shell's own group: end the group.
    // SAFETY: `killpg` takes plain values; a gone group answers `ESRCH`.
    unsafe {
        libc::killpg(
            libc::pid_t::try_from(pid.get()).expect("pid"),
            libc::SIGKILL,
        )
    };
    let _ = running.wait();
    assert_eq!(
        found,
        vec![Found {
            pid,
            terminal: false
        }]
    );
}

#[test]
fn processes_under_tells_a_terminal() {
    let dir = tempfile::tempdir().expect("a folder");
    let pair = native_pty_system()
        .openpty(PtySize::default())
        .expect("a pseudo-terminal");
    let mut at_terminal = CommandBuilder::new("sleep");
    at_terminal.arg("30");
    at_terminal.cwd(dir.path());
    let mut held = pair
        .slave
        .spawn_command(at_terminal)
        .expect("sleep starts at the terminal");
    let held_pid = Pid::from(held.process_id().expect("its pid"));
    let mut free = detached_sleep(dir.path());
    let free_pid = Pid::from(free.id());

    let found = MachineProcesses.under(dir.path()).expect("reads");

    let _ = held.kill();
    let _ = held.wait();
    let _ = free.kill();
    let _ = free.wait();
    let terminal_of = |pid: Pid| {
        found
            .iter()
            .find(|found| found.pid == pid)
            .map(|found| found.terminal)
    };
    assert_eq!(terminal_of(held_pid), Some(true), "{found:?}");
    assert_eq!(terminal_of(free_pid), Some(false), "{found:?}");
}
