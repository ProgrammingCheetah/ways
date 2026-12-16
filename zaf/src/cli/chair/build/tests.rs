use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::{
    Answered, Ask, Control, Controls, answer, asked, carry_out, log_name, start, stop, stop_target,
    stop_task, tick, versions, watch_args,
};
use crate::app::chair::{ChairState, ReleaseVersion, WatchView};
use crate::app::hub::controls::Failure;
use crate::cli::chair::keys::Key;
use crate::cli::chair::support::{root, ways};
use crate::domain::{EpicStage, TicketId};

fn version(text: &str) -> ReleaseVersion {
    ReleaseVersion::from(text)
}

/// Ways with no scheduler running.
fn idle() -> ChairState {
    let mut state = ways();
    state.now.watch = Some(WatchView {
        end: None,
        running: false,
        pid: None,
        version: None,
    });
    state
}

#[test]
fn the_version_to_build_is_the_one_whose_epics_are_signed_and_open() {
    let mut state = idle();
    assert_eq!(
        versions(&state),
        [version("0.5.2")],
        "two epics, one version"
    );

    state.epics[1].release = Some(version("0.5.10"));
    state.epics[0].release = Some(version("0.5.9"));
    assert_eq!(
        versions(&state),
        [version("0.5.9"), version("0.5.10")],
        "by number, not by letters"
    );

    state.epics[1].stage = EpicStage::Unsigned;
    state.epics[0].stage = EpicStage::Done;
    assert!(
        versions(&state).is_empty(),
        "unsigned and done epics build nothing"
    );

    state.epics[0].stage = EpicStage::Signed;
    state.epics[0].release = Some(version("--help"));
    assert!(
        versions(&state).is_empty(),
        "a version no command line may take is never offered"
    );
}

#[test]
fn b_asks_to_start_the_one_version_and_enter_says_yes() {
    let state = idle();
    let ask = start(&state).expect("something to ask");
    let control = Control::StartBuild {
        root: root(),
        version: version("0.5.2"),
    };
    assert_eq!(
        ask,
        Ask::Confirm {
            words: "Start the build of 0.5.2? It runs on after zaf closes.".to_owned(),
            control: control.clone(),
            yes: true,
        }
    );
    assert_eq!(answer(&ask, Key::Enter), Answered::Run(control.clone()));
    assert_eq!(answer(&ask, Key::Char('y')), Answered::Run(control));
    assert_eq!(
        answer(&ask, Key::Char('n')),
        Answered::Cancelled("the build was not started".to_owned())
    );
    assert_eq!(answer(&ask, Key::Char('j')), Answered::Waiting);
    assert_eq!(answer(&ask, Key::CtrlC), Answered::Quit);
}

#[test]
fn b_asks_which_version_when_several_are_signed() {
    let mut state = idle();
    state.epics[1].release = Some(version("0.5.3"));

    let ask = start(&state).expect("something to ask");
    assert_eq!(
        ask,
        Ask::Version {
            root: root(),
            versions: vec![version("0.5.2"), version("0.5.3")],
        }
    );
    assert_eq!(
        answer(&ask, Key::Char('3')),
        Answered::Waiting,
        "no third one"
    );
    let Answered::Ask(Ask::Confirm { control, .. }) = answer(&ask, Key::Char('2')) else {
        panic!("the second version is asked about");
    };
    assert_eq!(
        control,
        Control::StartBuild {
            root: root(),
            version: version("0.5.3"),
        }
    );
    assert_eq!(
        answer(&ask, Key::Esc),
        Answered::Cancelled("the build was not started".to_owned())
    );
}

#[test]
fn b_says_why_when_there_is_nothing_to_start() {
    assert_eq!(
        start(&ways()),
        Err("a scheduler already builds 0.5.2; B stops it after its tick".to_owned())
    );
    let mut state = idle();
    for epic in &mut state.epics {
        epic.stage = EpicStage::Unsigned;
    }
    assert_eq!(
        start(&state),
        Err("no signed epic is open: sign one, then b builds its version".to_owned())
    );
    state.now.watch = None;
    assert_eq!(
        start(&state),
        Err("the scheduler could not be read; r reads again".to_owned())
    );
}

#[test]
fn the_sigterm_target_is_the_pid_the_lock_names_while_it_runs() {
    let running = WatchView {
        end: None,
        running: true,
        pid: Some(4242),
        version: Some(version("0.5.2")),
    };
    assert_eq!(stop_target(Some(&running)), Some(4242));
    let gone = WatchView {
        end: None,
        running: false,
        ..running.clone()
    };
    assert_eq!(stop_target(Some(&gone)), None, "a lock nobody holds");
    assert_eq!(stop_target(None), None);
}

#[test]
fn shift_b_asks_to_stop_with_no_as_the_default() {
    let ask = stop(&ways()).expect("something to ask");
    let control = Control::StopBuild {
        root: root(),
        pid: 4242,
    };
    assert_eq!(
        ask,
        Ask::Confirm {
            words: "Stop the scheduler of 0.5.2 (pid 4242) after its tick?".to_owned(),
            control: control.clone(),
            yes: false,
        }
    );
    assert_eq!(
        answer(&ask, Key::Enter),
        Answered::Cancelled("the scheduler was not stopped".to_owned()),
        "Enter keeps it running"
    );
    assert_eq!(answer(&ask, Key::Char('Y')), Answered::Run(control));
    assert_eq!(
        stop(&idle()),
        Err("no scheduler runs; b starts one".to_owned())
    );
}

#[test]
fn t_asks_the_running_scheduler_for_a_tick() {
    let ask = tick(&ways()).expect("something to ask");
    assert_eq!(
        ask,
        Ask::Confirm {
            words: "Ask the scheduler of 0.5.2 for a tick now?".to_owned(),
            control: Control::Tick { root: root() },
            yes: true,
        }
    );
    assert_eq!(
        tick(&idle()),
        Err("no scheduler runs to tick; b starts one, and it ticks at once".to_owned())
    );
}

#[test]
fn x_stops_only_a_ticket_that_runs() {
    let state = ways();
    let ask = stop_task(&state, Some(TicketId::from(243))).expect("#243 runs");
    assert_eq!(
        ask,
        Ask::Confirm {
            words: "Stop #243? Its instance ends and its claim is freed.".to_owned(),
            control: Control::StopTask {
                root: root(),
                task: TicketId::from(243),
            },
            yes: false,
        }
    );
    assert_eq!(
        stop_task(&state, Some(TicketId::from(233))),
        Err("#233 is not running (waiting): nothing to stop".to_owned())
    );
    assert_eq!(
        stop_task(&state, None),
        Err("no ticket is selected".to_owned())
    );
    assert_eq!(asked('x', &state, Some(TicketId::from(243))), Some(Ok(ask)));
    assert_eq!(asked('q', &state, None), None);
}

/// Controls that record what they ran.
#[derive(Default)]
struct Recorder {
    ran: Mutex<Vec<String>>,
}

impl Recorder {
    fn note(&self, what: String) {
        self.ran.lock().expect("not poisoned").push(what);
    }
}

impl Controls for Recorder {
    fn start(&self, root: &Path, version: &ReleaseVersion) -> Result<String, Failure> {
        self.note(format!("start {} {version}", root.display()));
        Ok("started".to_owned())
    }

    fn stop(&self, _root: &Path, pid: u32) -> Result<String, Failure> {
        self.note(format!("stop {pid}"));
        Err(Failure::Refused("no scheduler runs now".to_owned()))
    }

    fn stop_task(&self, _root: &Path, task: TicketId) -> Result<String, Failure> {
        self.note(format!("stop {task}"));
        Err(Failure::Failed("the board did not answer".to_owned()))
    }

    fn tick(&self, _root: &Path) -> Result<String, Failure> {
        self.note("tick".to_owned());
        Ok("asked".to_owned())
    }

    fn keep(&self, _root: &Path, version: &ReleaseVersion) -> Result<String, Failure> {
        self.note(format!("keep {version}"));
        Ok(format!("{version} is the current version"))
    }

    fn select(&self, _root: &Path, version: &str) -> Result<String, Failure> {
        Ok(format!("{version} is the current version"))
    }

    fn switch_bookkeeper(&self, _root: &Path, on: bool) -> Result<String, Failure> {
        self.note(format!("settings.local bookkeeper.enabled={on}"));
        Ok("switched".to_owned())
    }

    fn set_slots(&self, _root: &Path, slots: std::num::NonZeroU32) -> Result<String, Failure> {
        self.note(format!("settings.local spawn.slots={slots}"));
        Ok("set".to_owned())
    }

    fn resume_bookkeeper(&self, _root: &Path) -> Result<String, Failure> {
        self.note("bookkeeper.resume".to_owned());
        Ok("resumed".to_owned())
    }

    fn archive(&self, _root: &Path, version: &ReleaseVersion) -> Result<String, Failure> {
        self.note(format!("archive {version}"));
        Ok("archived".to_owned())
    }
}

#[test]
fn chair_switches_the_bookkeeper_on() {
    let mut state = idle();
    state.bookkeeper.enabled = false;
    let Some(Ok(Ask::Confirm { control, .. })) = asked('K', &state, None) else {
        panic!("K asks to confirm");
    };
    assert_eq!(
        control,
        Control::SwitchBookkeeper {
            root: state.root.clone(),
            on: true
        }
    );

    let controls = Recorder::default();
    carry_out(&controls, &control).expect("the switch runs");
    assert_eq!(
        *controls.ran.lock().expect("not poisoned"),
        ["settings.local bookkeeper.enabled=true"],
        "the switch asks the settings port to write [bookkeeper] enabled"
    );
}

#[test]
fn chair_resumes_a_failed_bookkeeper() {
    let mut state = idle();
    state.bookkeeper.enabled = true;
    state.bookkeeper.failed = true;
    let Some(Ok(Ask::Confirm { control, .. })) = asked('K', &state, None) else {
        panic!("K asks to confirm");
    };
    assert_eq!(
        control,
        Control::ResumeBookkeeper {
            root: state.root.clone()
        }
    );

    let controls = Recorder::default();
    carry_out(&controls, &control).expect("the resume runs");
    assert_eq!(
        *controls.ran.lock().expect("not poisoned"),
        ["bookkeeper.resume"],
        "a failed Bookkeeper is resumed, not rewritten"
    );
}

#[test]
fn a_control_runs_through_the_port_and_says_why_it_did_not() {
    let controls = Recorder::default();
    let root = PathBuf::from("/srv/ways");

    let started = carry_out(
        &controls,
        &Control::StartBuild {
            root: root.clone(),
            version: version("0.5.2"),
        },
    );
    assert_eq!(started, Ok("started".to_owned()));
    let stopped = carry_out(
        &controls,
        &Control::StopBuild {
            root: root.clone(),
            pid: 7,
        },
    );
    assert_eq!(
        stopped,
        Err("the scheduler was not stopped: no scheduler runs now".to_owned())
    );
    let task = carry_out(
        &controls,
        &Control::StopTask {
            root: root.clone(),
            task: TicketId::from(243),
        },
    );
    assert_eq!(
        task,
        Err("#243 was not stopped: the board did not answer".to_owned())
    );
    assert_eq!(
        carry_out(&controls, &Control::Tick { root }),
        Ok("asked".to_owned())
    );
    assert_eq!(
        *controls.ran.lock().expect("not poisoned"),
        ["start /srv/ways 0.5.2", "stop 7", "stop #243", "tick"]
    );
}

#[test]
fn the_scheduler_runs_as_the_verb_and_logs_under_a_stamped_name() {
    assert_eq!(
        watch_args(&version("0.5.2")),
        ["spawn", "--watch", "--version", "0.5.2"]
    );
    let at = humantime::parse_rfc3339("2026-11-19T03:15:00Z").expect("time");
    assert_eq!(
        log_name(at, &version("0.5.2")),
        "20261119T031500Z_spawn-watch-0.5.2.log"
    );
}

#[test]
fn v_takes_the_version_typed_and_selects_it_on_enter() {
    let state = idle();
    let mut ask = asked('V', &state, None)
        .expect("V is a control key")
        .expect("something to ask");
    assert_eq!(answer(&ask, Key::Enter), Answered::Waiting, "nothing typed");

    for key in [
        Key::Char('0'),
        Key::Char('.'),
        Key::Char('n'),
        Key::Backspace,
        Key::Char('7'),
        Key::Char('.'),
        Key::Char('0'),
    ] {
        let Answered::Ask(next) = answer(&ask, key) else {
            panic!("{key:?} is typed, never an answer");
        };
        ask = next;
    }
    assert_eq!(
        answer(&ask, Key::Enter),
        Answered::Run(Control::SelectVersion {
            root: root(),
            version: "0.7.0".to_owned(),
        })
    );
    assert_eq!(
        answer(&ask, Key::Esc),
        Answered::Cancelled("no version was selected".to_owned())
    );
    assert_eq!(
        answer(&ask, Key::CtrlU),
        Answered::Ask(Ask::Select {
            root: root(),
            typed: String::new(),
        })
    );
}

fn active(name: &str, current: bool) -> crate::app::chair::VersionView {
    crate::app::chair::VersionView {
        version: version(name),
        state: crate::domain::VersionState::Active,
        phase: crate::app::release::Phase::Nothing,
        current,
        unsigned: Vec::new(),
    }
}

#[test]
fn select_lists_the_active_versions() {
    let mut state = idle();
    state.versions = vec![active("0.5.10", false), active("0.5.9", true)];
    let ask = asked('V', &state, None)
        .expect("V is a control key")
        .expect("something to ask");
    assert_eq!(
        ask,
        Ask::Pick {
            root: root(),
            versions: vec![version("0.5.9"), version("0.5.10")],
        },
        "lowest first, by number"
    );
    assert_eq!(
        answer(&ask, Key::Char('2')),
        Answered::Run(Control::KeepVersion {
            root: root(),
            version: version("0.5.10"),
        })
    );
    assert_eq!(answer(&ask, Key::Char('3')), Answered::Waiting);
    assert_eq!(
        answer(&ask, Key::Char('+')),
        Answered::Ask(Ask::Select {
            root: root(),
            typed: String::new(),
        }),
        "a new number is still typed"
    );
}

#[test]
fn chair_start_says_the_build_was_stopped_by_hand() {
    use crate::app::spawn::stop::mark::{Stopped, mark_stopped};
    let dir = tempfile::tempdir().expect("root");
    let mut state = idle();
    state.root = dir.path().to_owned();
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_800_000_000);
    let marked = Stopped {
        version: "0.6.5".to_owned(),
        at,
    };
    mark_stopped(&crate::composition::state_dir_of(dir.path()), &marked).expect("marked");

    let ask = start(&state).expect("something to ask");
    let Ask::Confirm { words, yes, .. } = &ask else {
        panic!("a confirmation: {ask:?}");
    };
    let when = humantime::format_rfc3339_seconds(at).to_string();
    assert!(
        words.contains(&format!("stopped by hand at {when}")),
        "{words}"
    );
    assert!(!yes, "Enter does not lift a stop");
    assert!(matches!(answer(&ask, Key::Enter), Answered::Cancelled(_)));
    assert!(matches!(answer(&ask, Key::Char('y')), Answered::Run(_)));
}

#[test]
fn b_and_o_offer_the_current_version_first() {
    let mut state = idle();
    state.epics[1].release = Some(version("0.5.3"));
    state.versions = vec![active("0.5.2", false), active("0.5.3", true)];
    assert_eq!(versions(&state), [version("0.5.3"), version("0.5.2")]);

    let mut due = state
        .inbox
        .iter()
        .find(|item| item.title.starts_with("Release "))
        .expect("a phase item")
        .clone();
    due.title = "Release 0.5.2: its design is due".to_owned();
    state.inbox.insert(0, due);
    assert_eq!(
        crate::cli::chair::panes::phase::first_due(&state),
        Some(version("0.5.3"))
    );
    state.versions = vec![active("0.5.2", true), active("0.5.3", false)];
    assert_eq!(
        crate::cli::chair::panes::phase::first_due(&state),
        Some(version("0.5.2"))
    );
}
