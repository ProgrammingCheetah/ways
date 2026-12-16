use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, Stdio};

use super::*;
use crate::adapters::process::CleanSignals;

#[test]
fn a_stat_line_with_a_terminal_says_so() {
    let stat = "4242 (sleep (x)) S 1 4242 4242 34817 4242 4194304";
    assert!(terminal_of_stat(stat));
}

#[test]
fn a_stat_line_with_tty_zero_has_no_terminal() {
    let stat = "4242 (sleep) S 1 4242 4242 0 -1 4194304";
    assert!(!terminal_of_stat(stat));
}

#[test]
fn ps_question_marks_and_a_dash_are_no_terminal() {
    assert!(!terminal_of_ps("??\n"));
    assert!(!terminal_of_ps(" -\n"));
    assert!(!terminal_of_ps(""));
    assert!(terminal_of_ps("ttys003\n"));
}

#[test]
fn lsof_output_pairs_each_pid_with_its_folder() {
    let output = "p12\nfcwd\nn/tmp/a\np34\nfcwd\nn/Users/x/w\n";
    assert_eq!(
        folders_of_lsof(output),
        vec![
            (12, PathBuf::from("/tmp/a")),
            (34, PathBuf::from("/Users/x/w"))
        ]
    );
}

#[test]
fn a_cmdline_gives_its_absolute_arguments() {
    let cmdline = b"sh\0/w/task/run.sh\0-x\0relative/path\0/etc\0";
    assert_eq!(
        paths_of_cmdline(cmdline),
        vec![PathBuf::from("/w/task/run.sh"), PathBuf::from("/etc")]
    );
}

#[test]
fn ps_output_pairs_each_pid_with_its_absolute_words() {
    let output = "  12 /bin/sh /w/task/run.sh -x\n  34 sleep 30\nnot a pid\n";
    assert_eq!(
        paths_of_ps(output),
        vec![
            (
                12,
                vec![PathBuf::from("/bin/sh"), PathBuf::from("/w/task/run.sh")]
            ),
            (34, vec![])
        ]
    );
}

#[test]
fn inside_takes_only_paths_in_the_folder() {
    let dir = tempfile::tempdir().expect("a folder");
    let root = std::fs::canonicalize(dir.path()).expect("resolved");
    let task = root.join("task");
    std::fs::create_dir(&task).expect("the task folder");
    std::fs::create_dir(root.join("task-other")).expect("a sibling");
    std::fs::write(task.join("run.sh"), "").expect("a file inside");

    assert!(inside(&task.join("run.sh"), &task), "a file inside");
    assert!(inside(&task, &task), "the folder itself");
    assert!(
        inside(&task.join("gone/later"), &task),
        "a missing path inside"
    );
    assert!(
        !inside(&root.join("task-other"), &task),
        "a sibling sharing a prefix"
    );
    assert!(
        !inside(&task.join("../task-other"), &task),
        "a `..` out of it"
    );
    assert!(
        !inside(&task.join("gone/../../x"), &task),
        "a missing `..` out of it"
    );
    assert!(!inside(Path::new("task/run.sh"), &task), "a relative path");
}

#[test]
fn inside_reads_a_link_resolved() {
    let dir = tempfile::tempdir().expect("a folder");
    let root = std::fs::canonicalize(dir.path()).expect("resolved");
    let task = root.join("task");
    let outside = root.join("outside");
    std::fs::create_dir(&task).expect("the task folder");
    std::fs::create_dir(&outside).expect("a folder outside");
    std::os::unix::fs::symlink(&outside, task.join("out")).expect("a link out");
    std::os::unix::fs::symlink(&task, outside.join("in")).expect("a link in");

    assert!(
        !inside(&task.join("out"), &task),
        "a link inside leading out"
    );
    assert!(
        inside(&outside.join("in"), &task),
        "a link outside leading in"
    );
}

#[test]
fn under_never_lists_zaf_itself() {
    let own = Pid::from(std::process::id());
    let here = std::env::current_dir().expect("a folder");
    let found = MachineProcesses.under(&here).expect("reads");
    assert!(found.iter().all(|found| found.pid != own), "{found:?}");
}

#[test]
fn end_refuses_pid_zero_one_and_its_own_without_signalling() {
    let processes = MachineProcesses;
    for pid in [0, 1, std::process::id()] {
        let refused = processes.end(&[Pid::from(pid)], Duration::ZERO);
        assert!(
            matches!(refused, Err(PortError::Rejected(_))),
            "pid {pid}: {refused:?}"
        );
    }
}

#[test]
fn end_stops_a_process_with_term() {
    let dir = tempfile::tempdir().expect("a folder");
    // Started from a thread that holds the stop signals, as the scheduler's are.
    let mut child = crate::adapters::process::with_stop_held(|| {
        let mut command = Command::new("sleep");
        command
            .arg("30")
            .current_dir(dir.path())
            .stdin(Stdio::null())
            .clean_signals();
        command.spawn().expect("sleep starts")
    })
    .expect("held");
    let pid = Pid::from(child.id());
    MachineProcesses
        .end(&[pid], Duration::from_millis(200))
        .expect("ends");
    let status = child.wait().expect("reaped");
    assert_eq!(status.signal(), Some(libc::SIGTERM));
}

#[test]
fn end_kills_a_process_that_ignores_term_after_the_grace() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut child = Command::new("sh")
        .args(["-c", "trap '' TERM; echo ready; while :; do sleep 1; done"])
        .current_dir(dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .process_group(0)
        .spawn()
        .expect("sh starts");
    let mut ready = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(child.stdout.take().expect("stdout")),
        &mut ready,
    )
    .expect("reads");
    let pid = Pid::from(child.id());
    MachineProcesses
        .end(&[pid], Duration::from_millis(200))
        .expect("ends");
    let status = child.wait().expect("reaped");
    assert_eq!(status.signal(), Some(libc::SIGKILL));
    // The trap's `sleep` is in the shell's own group: end it too.
    // SAFETY: `killpg` takes plain values; a gone group answers `ESRCH`.
    unsafe {
        libc::killpg(
            libc::pid_t::try_from(pid.get()).expect("pid"),
            libc::SIGKILL,
        )
    };
}

#[test]
fn end_of_a_gone_pid_is_quiet() {
    let mut child = Command::new("true").spawn().expect("true starts");
    let pid = Pid::from(child.id());
    child.wait().expect("reaped");
    MachineProcesses
        .end(&[pid], Duration::from_millis(50))
        .expect("quiet");
}

#[test]
fn run_of_reads_the_run_a_process_carries_on_linux_alone() {
    let start = |run: Option<&str>| {
        let mut command = Command::new("sleep");
        command.arg("30").env_remove("ZAF_RUN").stdin(Stdio::null());
        if let Some(run) = run {
            command.env("ZAF_RUN", run);
        }
        command.spawn().expect("sleep starts")
    };
    let mut carrying = start(Some("/state/phases/implement-instance-1-on-1-task-2"));
    let mut bare = start(None);
    // Its environment is there once it has started: give the exec a moment.
    std::thread::sleep(Duration::from_millis(100));

    let carried = MachineProcesses.run_of(Pid::from(carrying.id()));
    let none = MachineProcesses.run_of(Pid::from(bare.id()));

    for child in [&mut carrying, &mut bare] {
        let _ = child.kill();
        let _ = child.wait();
    }
    if cfg!(target_os = "linux") {
        assert_eq!(
            carried,
            Some(PathBuf::from(
                "/state/phases/implement-instance-1-on-1-task-2"
            ))
        );
    } else {
        assert_eq!(carried, None, "no process is told by its run off Linux");
    }
    assert_eq!(none, None);
}
