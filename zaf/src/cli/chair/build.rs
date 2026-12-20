//! Starting and stopping the build from the chair, and the controls beside it (F9, F15; D11).
//!
//! `b` starts the project's scheduler, `zaf spawn --watch --version <v>`, as a process of its own
//! that outlives the chair and the terminal (a new session, stdin from `/dev/null`, its output in a
//! log under `.zaf/logs/`); `<v>` is the version whose epics are signed and open, and the status
//! line asks which when there are several. It never goes through the hub's in-process watch
//! control, which ends with its process. Whether a scheduler runs is read from its lock
//! (`WatchState` in `ProjectState`, `NowView::watch` here). `B` stops it after its tick: SIGTERM
//! to the pid its lock names, which the scheduler takes as its stop. `x` stops the instance
//! running a ticket and frees its claim, as the hub's stop control does (`zaf spawn stop`); `t`
//! asks the running scheduler for a tick, as `zaf spawn --once` does while one runs. `q` stops
//! none of it. `V` opens the Releases box ([`super::releases`]), whose Enter runs
//! [`Control::KeepVersion`].
//! `S` sets this machine's `[spawn] slots`: the number typed is written to the local layer
//! through the settings writer ([`crate::app::settings::set_local`]), then a tick is asked for.
//!
//! Each control is asked about on the status line first ([`Ask`]), and runs only on a yes. What
//! is pure is here: which version, what is asked, what a key answers, the scheduler's command
//! line and log. What runs is behind [`Controls`], the port the runtime calls on a thread of its
//! own; [`machine::Machine`] is this machine's.

pub mod machine;

use std::collections::BTreeSet;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use ratatui::text::Span;

use super::keys::Key;
use super::modal::{AnswerKey, Came, Question};
use super::panes::{Hint, hint};
use super::theme::Theme;
use crate::app::chair::{ChairState, EpicView, ReleaseVersion, SquareState, WatchView};
use crate::app::hub::controls::{Failure, valid_version};
#[cfg(test)]
use crate::app::spawn::scheduler::{log_name, watch_args};
use crate::app::versions::archive::{ArchivePreview, preview};
use crate::domain::screen::{Line, Meaning};
use crate::domain::{EpicStage, TicketId};

/// The keys that ask for a control: start and stop the build, tick now, stop a task, switch the
/// Bookkeeper, set the slots.
pub const KEYS: [char; 6] = ['b', 'B', 't', 'x', 'K', 'S'];

/// A control the chair runs once the Engineer said yes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    /// Start the project's scheduler for `version`, detached.
    StartBuild {
        /// The project's root.
        root: PathBuf,
        /// The version it builds, as zaf is given it.
        version: ReleaseVersion,
        /// What the Engineer reads for it (0.6.6 D9).
        name: String,
    },
    /// Stop the scheduler whose lock names `pid`, after its tick.
    StopBuild {
        /// The project's root.
        root: PathBuf,
        /// The pid the lock named when the Engineer was asked.
        pid: u32,
    },
    /// End the instance running `task` and free its claim.
    StopTask {
        /// The project's root.
        root: PathBuf,
        /// The task.
        task: TicketId,
    },
    /// Ask the running scheduler for a tick now.
    Tick {
        /// The project's root.
        root: PathBuf,
    },
    /// Keep `version`, one of the active versions, as the current one; nothing is made and
    /// nothing that runs changes.
    KeepVersion {
        /// The project's root.
        root: PathBuf,
        /// The version picked.
        version: ReleaseVersion,
        /// What the Engineer reads for it.
        name: String,
    },
    /// Write `[bookkeeper] enabled = on` to the local layer.
    SwitchBookkeeper {
        /// The project's root.
        root: PathBuf,
        /// What `enabled` becomes.
        on: bool,
    },
    /// Write `[spawn] slots` to the local layer, then ask for a tick.
    SetSlots {
        /// The project's root.
        root: PathBuf,
        /// What `slots` becomes.
        slots: NonZeroU32,
    },
    /// Resume a Bookkeeper whose run failed.
    ResumeBookkeeper {
        /// The project's root.
        root: PathBuf,
    },
    /// Archive `version`, which stops what runs under it (D35).
    Archive {
        /// The project's root.
        root: PathBuf,
        /// The version, as zaf is given it.
        version: ReleaseVersion,
        /// What the Engineer reads for it (0.6.6 D9).
        name: String,
    },
}

impl Control {
    /// The project it acts on.
    pub fn root(&self) -> &Path {
        match self {
            Self::StartBuild { root, .. }
            | Self::StopBuild { root, .. }
            | Self::StopTask { root, .. }
            | Self::KeepVersion { root, .. }
            | Self::SwitchBookkeeper { root, .. }
            | Self::SetSlots { root, .. }
            | Self::ResumeBookkeeper { root }
            | Self::Archive { root, .. }
            | Self::Tick { root } => root,
        }
    }

    /// What is said while it runs.
    pub fn doing_words(&self) -> String {
        match self {
            Self::StartBuild { name, .. } => format!("starting the build of {name}…"),
            Self::StopBuild { pid, .. } => format!("stopping the scheduler (pid {pid})…"),
            Self::StopTask { task, .. } => format!("stopping {task}…"),
            Self::Tick { .. } => "asking the scheduler for a tick…".to_owned(),
            Self::KeepVersion { name, .. } => format!("making {name} current…"),
            Self::SwitchBookkeeper { on, .. } => {
                format!("switching the Bookkeeper {}…", on_off(*on))
            }
            Self::SetSlots { slots, .. } => format!("setting the slots to {slots}…"),
            Self::ResumeBookkeeper { .. } => "resuming the Bookkeeper…".to_owned(),
            Self::Archive { name, .. } => format!("archiving {name}…"),
        }
    }

    /// The title of the question box that asks for it.
    fn title(&self) -> &'static str {
        match self {
            Self::StartBuild { .. } => "Start the build",
            Self::StopBuild { .. } => "Stop the build",
            Self::StopTask { .. } => "Stop a task",
            Self::Tick { .. } => "Tick now",
            Self::KeepVersion { .. } => "Make the release current",
            Self::SwitchBookkeeper { .. } => "Switch the Bookkeeper",
            Self::SetSlots { .. } => "Set the slots",
            Self::ResumeBookkeeper { .. } => "Resume the Bookkeeper",
            Self::Archive { .. } => "Archive a version",
        }
    }

    /// What a yes does, for the question box.
    fn yes_does(&self) -> String {
        match self {
            Self::StartBuild { name, .. } => {
                format!("Starts the scheduler for {name}, detached from zaf.")
            }
            Self::StopBuild { pid, .. } => {
                format!("Sends SIGTERM to the scheduler (pid {pid}); it stops after its tick.")
            }
            Self::StopTask { task, .. } => {
                format!("Ends the instance running {task} and frees its claim.")
            }
            Self::Tick { .. } => "Asks the running scheduler for a tick.".to_owned(),
            Self::KeepVersion { name, .. } => format!("Makes {name} the current release."),
            Self::SwitchBookkeeper { on, .. } => {
                format!(
                    "Writes the Bookkeeper {} to this machine's settings.",
                    on_off(*on)
                )
            }
            Self::SetSlots { slots, .. } => format!("Sets this machine's slots to {slots}."),
            Self::ResumeBookkeeper { .. } => "Resumes the Bookkeeper's runs.".to_owned(),
            Self::Archive { name, .. } => format!("Archives {name}. This is final."),
        }
    }

    /// What is said when the Engineer says no.
    pub fn not_words(&self) -> String {
        match self {
            Self::StartBuild { .. } => "the build was not started".to_owned(),
            Self::StopBuild { .. } => "the scheduler was not stopped".to_owned(),
            Self::StopTask { task, .. } => format!("{task} was not stopped"),
            Self::Tick { .. } => "no tick was asked for".to_owned(),
            Self::KeepVersion { .. } => NOT_SELECTED.to_owned(),
            Self::SwitchBookkeeper { .. } => "the Bookkeeper was not switched".to_owned(),
            Self::SetSlots { .. } => SLOTS_NOT_SET.to_owned(),
            Self::ResumeBookkeeper { .. } => "the Bookkeeper was not resumed".to_owned(),
            Self::Archive { name, .. } => format!("{name} was not archived"),
        }
    }

    /// What is said, before the reason, when it failed.
    fn failed_words(&self) -> String {
        match self {
            Self::StartBuild { name, .. } => format!("the build of {name} did not start"),
            Self::StopBuild { .. } => "the scheduler was not stopped".to_owned(),
            Self::StopTask { task, .. } => format!("{task} was not stopped"),
            Self::Tick { .. } => "no tick was asked for".to_owned(),
            Self::KeepVersion { .. } => NOT_SELECTED.to_owned(),
            Self::SwitchBookkeeper { on, .. } => {
                format!("the Bookkeeper was not switched {}", on_off(*on))
            }
            Self::SetSlots { .. } => SLOTS_NOT_SET.to_owned(),
            Self::ResumeBookkeeper { .. } => "the Bookkeeper did not resume".to_owned(),
            Self::Archive { name, .. } => format!("{name} was not archived"),
        }
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// What the chair asks on the status line before a control runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// Yes or no on `control`.
    Confirm {
        /// The question.
        words: String,
        /// What a yes runs.
        control: Control,
        /// What Enter says: yes for a start or a tick, no for a stop.
        yes: bool,
    },
    /// Whether to archive a version, which is final; Enter says no (D35).
    Archive {
        /// The project's root.
        root: PathBuf,
        /// What archiving would end and what it would leave.
        preview: ArchivePreview,
    },
    /// Which version to build, a digit each, lowest first.
    Version {
        /// The project's root.
        root: PathBuf,
        /// The versions whose epics are signed and open.
        versions: Vec<ReleaseVersion>,
        /// Each of `versions` as the Engineer reads it (0.6.6 D9), in the same order.
        names: Vec<String>,
    },
    /// How many slots this machine runs, typed on the status line.
    Slots {
        /// The project's root.
        root: PathBuf,
        /// The digits typed so far.
        typed: String,
    },
}

/// What is said when the slots are not set.
const SLOTS_NOT_SET: &str = "the slots were not set";

/// The most digits the status line takes for the slots.
const SLOTS_DIGITS: usize = 3;

/// What is said when no release is made current.
const NOT_SELECTED: &str = "no release was made current";

/// What a key does while the chair asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answered {
    /// Yes: run it.
    Run(Control),
    /// Ask this next.
    Ask(Ask),
    /// No: say this.
    Cancelled(String),
    /// Close the chair.
    Quit,
    /// Not an answer: keep asking.
    Waiting,
}

/// What `key` answers to `ask`.
pub fn answer(ask: &Ask, key: Key) -> Answered {
    match (ask, key) {
        (_, Key::CtrlC) => Answered::Quit,
        (Ask::Confirm { control, .. }, Key::Char('y' | 'Y'))
        | (
            Ask::Confirm {
                control, yes: true, ..
            },
            Key::Enter,
        ) => Answered::Run(control.clone()),
        (Ask::Confirm { control, .. }, Key::Char('n' | 'N') | Key::Esc | Key::Enter) => {
            Answered::Cancelled(control.not_words())
        }
        (Ask::Archive { root, preview }, Key::Char('y' | 'Y')) => {
            Answered::Run(archive_control(root, preview))
        }
        (Ask::Archive { root, preview }, Key::Char('n' | 'N') | Key::Esc | Key::Enter) => {
            Answered::Cancelled(archive_control(root, preview).not_words())
        }
        (
            Ask::Version {
                root,
                versions,
                names,
            },
            Key::Char(digit @ '1'..='9'),
        ) => {
            let index = digit as usize - '1' as usize;
            versions.get(index).map_or(Answered::Waiting, |version| {
                let name = names
                    .get(index)
                    .map_or_else(|| version.to_string(), Clone::clone);
                Answered::Ask(confirm_start(root, version, &name))
            })
        }
        (Ask::Version { .. }, Key::Esc | Key::Char('n' | 'N')) => {
            Answered::Cancelled("the build was not started".to_owned())
        }
        (Ask::Slots { .. }, Key::Esc) => Answered::Cancelled(SLOTS_NOT_SET.to_owned()),
        (Ask::Slots { root, typed }, Key::Enter) => {
            typed.parse().map_or(Answered::Waiting, |slots| {
                Answered::Run(Control::SetSlots {
                    root: root.clone(),
                    slots,
                })
            })
        }
        (Ask::Slots { root, typed }, Key::Char(c))
            if c.is_ascii_digit() && typed.len() < SLOTS_DIGITS =>
        {
            Answered::Ask(slots_typed(root, format!("{typed}{c}")))
        }
        (Ask::Slots { root, typed }, Key::Backspace) => {
            let mut shorter = typed.clone();
            shorter.pop();
            Answered::Ask(slots_typed(root, shorter))
        }
        (Ask::Slots { root, .. }, Key::CtrlU) => Answered::Ask(slots_typed(root, String::new())),
        _ => Answered::Waiting,
    }
}

fn say(meaning: Meaning, words: impl AsRef<str>) -> Line {
    vec![(meaning, words.as_ref().into())]
}

/// The question box's form of `ask`, or none for a question typed on the status line (the
/// slots). A key the box hands back answers through [`answer`], so a
/// yes runs what the status line's yes ran.
pub fn question(ask: &Ask) -> Option<Question> {
    let key = |key: Key, words: &str| AnswerKey {
        key,
        words: words.into(),
    };
    match ask {
        Ask::Confirm {
            words,
            control,
            yes,
        } => {
            let mut keys = vec![key(Key::Char('y'), "yes"), key(Key::Char('n'), "no")];
            keys.insert(
                if *yes { 0 } else { 2 },
                key(Key::Enter, if *yes { "yes" } else { "no" }),
            );
            Some(Question {
                title: control.title().to_owned(),
                lines: vec![
                    say(Meaning::Bold, words),
                    say(Meaning::Dim, control.yes_does()),
                ],
                keys,
                came: Came::FromAKey,
            })
        }
        Ask::Archive { root, preview } => Some(Question {
            title: archive_control(root, preview).title().to_owned(),
            lines: archive_lines(preview),
            keys: vec![
                key(Key::Char('y'), "archive"),
                key(Key::Enter, "no"),
                key(Key::Char('n'), "no"),
            ],
            came: Came::FromAKey,
        }),
        Ask::Version { names, .. } => Some(Question {
            title: "Build which version?".to_owned(),
            lines: vec![
                say(Meaning::Bold, "Which version should the build be for?"),
                say(
                    Meaning::Dim,
                    "A digit starts the scheduler for that version.",
                ),
            ],
            keys: names
                .iter()
                .zip('1'..='9')
                .map(|(name, digit)| key(Key::Char(digit), name))
                .collect(),
            came: Came::FromAKey,
        }),
        Ask::Slots { .. } => None,
    }
}

/// A yes-or-no question about the release phase's session, in the box: `y` does it, Enter and
/// `n` leave things as they are.
pub fn session_question(title: &str, words: &str, does: &str, yes: &str, no: &str) -> Question {
    let key = |key: Key, words: &str| AnswerKey {
        key,
        words: words.into(),
    };
    Question {
        title: title.to_owned(),
        lines: vec![say(Meaning::Bold, words), say(Meaning::Dim, does)],
        keys: vec![
            key(Key::Char('y'), yes),
            key(Key::Enter, no),
            key(Key::Char('n'), no),
        ],
        came: Came::FromAKey,
    }
}

/// A yes-or-no question about signing, in the box: Enter and `y` sign, `n` leaves it unsigned.
pub fn sign_question(title: String, words: String, does: &str, came: Came) -> Question {
    let key = |key: Key, words: &str| AnswerKey {
        key,
        words: words.into(),
    };
    Question {
        title,
        lines: vec![say(Meaning::Bold, words), say(Meaning::Dim, does)],
        keys: vec![
            key(Key::Enter, "sign"),
            key(Key::Char('y'), "sign"),
            key(Key::Char('n'), "leave it unsigned"),
        ],
        came,
    }
}

fn archive_control(root: &Path, preview: &ArchivePreview) -> Control {
    Control::Archive {
        root: root.to_owned(),
        version: preview.version.clone(),
        name: preview.name.clone(),
    }
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

/// What the archive question says: the version, what stops, what stays, and that it is final.
fn archive_lines(preview: &ArchivePreview) -> Vec<Line> {
    let ArchivePreview {
        name,
        epics,
        done,
        running,
        pull_requests,
        questions,
        ..
    } = preview;
    let stops = if running.is_empty() {
        "Stops: no task runs under it.".to_owned()
    } else {
        let tasks: Vec<String> = running.iter().map(ToString::to_string).collect();
        format!(
            "Stops: {} running: {}.",
            plural(running.len(), "task", "tasks"),
            tasks.join(", ")
        )
    };
    vec![
        say(Meaning::Bold, format!("Archive {name}?")),
        say(
            Meaning::Dim,
            format!("{}, {done} done.", plural(*epics, "epic", "epics")),
        ),
        say(Meaning::Dim, stops),
        say(
            Meaning::Dim,
            format!(
                "Stays: {} stay open; the epics stay on the board.",
                plural(*pull_requests, "pull request", "pull requests")
            ),
        ),
        say(
            Meaning::Dim,
            format!(
                "{} leave Waiting on You and stay open on the board.",
                plural(*questions, "question", "questions")
            ),
        ),
        say(Meaning::Bold, "This is final. Enter means no; y archives."),
    ]
}

fn slots_typed(root: &Path, typed: String) -> Ask {
    Ask::Slots {
        root: root.to_owned(),
        typed,
    }
}

/// What `S` asks on `state`: this machine's slots, typed.
pub fn slots(state: &ChairState) -> Ask {
    slots_typed(&state.root, String::new())
}

/// The versions whose epics are signed and open (signed, planned or challenged, a `Release:`
/// line naming a version a command line may take), in the one order, the current one before them.
pub fn versions(state: &ChairState) -> Vec<ReleaseVersion> {
    let mut versions: Vec<ReleaseVersion> = state
        .epics
        .iter()
        .filter(|epic| {
            matches!(
                epic.stage,
                EpicStage::Signed | EpicStage::Planned | EpicStage::Challenged
            )
        })
        .filter_map(|epic| epic.release.clone())
        .filter(|version| valid_version(version.as_str()))
        .collect();
    let mut seen = BTreeSet::new();
    versions.retain(|version| seen.insert(version.clone()));
    versions.sort_by_key(|version| state.place(Some(version)));
    if let Some(at) = state
        .current()
        .and_then(|current| versions.iter().position(|version| version == current))
    {
        let current = versions.remove(at);
        versions.insert(0, current);
    }
    versions
}

/// The pid `B` sends SIGTERM to: the one the scheduler's lock names, while one runs.
pub fn stop_target(watch: Option<&WatchView>) -> Option<u32> {
    watch
        .filter(|watch| watch.running)
        .and_then(|watch| watch.pid)
}

const UNREAD: &str = "the scheduler could not be read; r reads again";

/// What `b` asks before it starts the build of `version`, which the Engineer reads as `name`
/// (0.6.6 D9).
fn confirm_start(root: &Path, version: &ReleaseVersion, name: &str) -> Ask {
    let control = Control::StartBuild {
        root: root.to_owned(),
        version: version.clone(),
        name: name.to_owned(),
    };
    // A build stopped by hand starts nothing until its mark is lifted (0.6.5 design D4): the
    // question says when it was stopped, and a yes lifts the mark as `zaf spawn start` does
    // (`Machine::start`). Enter says no, since the stop was deliberate.
    match crate::app::spawn::stop::mark::stopped(&crate::composition::state_dir_of(root)) {
        Some(mark) => Ask::Confirm {
            words: format!(
                "The build was stopped by hand at {}. Lift the stop and start the build of \
                 {name}? It runs on after zaf closes.",
                humantime::format_rfc3339_seconds(mark.at)
            ),
            control,
            yes: false,
        },
        None => Ask::Confirm {
            words: format!("Start the build of {name}? It runs on after zaf closes."),
            control,
            yes: true,
        },
    }
}

/// What `A` asks about `epic`, the selected one, on `state`, or why there is nothing to ask: an
/// epic with no version has nothing to archive (D35).
pub fn archive(state: &ChairState, epic: Option<&EpicView>) -> Result<Ask, String> {
    let epic = epic.ok_or_else(|| "no epic is selected".to_owned())?;
    let version = epic.release.as_ref().ok_or_else(|| {
        format!(
            "epic {} has no version: there is nothing to archive",
            epic.number
        )
    })?;
    Ok(Ask::Archive {
        root: state.root.clone(),
        preview: preview(state, version),
    })
}

/// What `b` asks on `state`, or why there is nothing to ask.
pub fn start(state: &ChairState) -> Result<Ask, String> {
    let watch = state.now.watch.as_ref().ok_or_else(|| UNREAD.to_owned())?;
    if watch.running {
        let version = watch
            .version
            .as_ref()
            .map_or_else(|| "a version".to_owned(), |key| state.release_name(key));
        return Err(format!(
            "a scheduler already builds {version}; B stops it after its tick"
        ));
    }
    let versions = versions(state);
    match versions.as_slice() {
        [] => Err("no signed epic is open: sign one, then b builds its version".to_owned()),
        [version] => Ok(confirm_start(
            &state.root,
            version,
            &state.release_name(version),
        )),
        _ => Ok(Ask::Version {
            root: state.root.clone(),
            names: versions
                .iter()
                .map(|version| state.release_name(version))
                .collect(),
            versions,
        }),
    }
}

/// What `B` asks on `state`, or why there is nothing to ask.
pub fn stop(state: &ChairState) -> Result<Ask, String> {
    let watch = state.now.watch.as_ref().ok_or_else(|| UNREAD.to_owned())?;
    if !watch.running {
        return Err("no scheduler runs; b starts one".to_owned());
    }
    let pid = stop_target(Some(watch))
        .ok_or_else(|| "the scheduler's lock names no process; r reads again".to_owned())?;
    let version = watch.version.as_ref().map_or_else(String::new, |key| {
        format!(" of {}", state.release_name(key))
    });
    Ok(Ask::Confirm {
        words: format!("Stop the scheduler{version} (pid {pid}) after its tick?"),
        control: Control::StopBuild {
            root: state.root.clone(),
            pid,
        },
        yes: false,
    })
}

/// What `t` asks on `state`, or why there is nothing to ask.
pub fn tick(state: &ChairState) -> Result<Ask, String> {
    let watch = state.now.watch.as_ref().ok_or_else(|| UNREAD.to_owned())?;
    if !watch.running {
        return Err("no scheduler runs to tick; b starts one, and it ticks at once".to_owned());
    }
    let version = watch.version.as_ref().map_or_else(String::new, |key| {
        format!(" of {}", state.release_name(key))
    });
    Ok(Ask::Confirm {
        words: format!("Ask the scheduler{version} for a tick now?"),
        control: Control::Tick {
            root: state.root.clone(),
        },
        yes: true,
    })
}

/// What `x` asks about `ticket` on `state`, or why there is nothing to ask: only a ticket an
/// instance runs can be stopped.
pub fn stop_task(state: &ChairState, ticket: Option<TicketId>) -> Result<Ask, String> {
    let task = ticket.ok_or_else(|| "no ticket is selected".to_owned())?;
    let listed = state
        .now
        .running
        .iter()
        .any(|line| line.ticket == Some(task));
    let square = state
        .epics
        .iter()
        .flat_map(|epic| &epic.squares)
        .find(|square| square.ticket == task);
    if !listed && square.is_none_or(|square| square.state != SquareState::Running) {
        let word = square.map_or("not on an open epic", |square| square.state.word());
        return Err(format!("{task} is not running ({word}): nothing to stop"));
    }
    Ok(Ask::Confirm {
        words: format!("Stop {task}? Its instance ends and its claim is freed."),
        control: Control::StopTask {
            root: state.root.clone(),
            task,
        },
        yes: false,
    })
}

/// What `K` asks on `state`: after a failed run the switch resumes the Bookkeeper (it calls
/// `bookkeeper.resume`); otherwise it writes `[bookkeeper] enabled` to the local layer
/// (`settings.local`), on when it is off and off when it is on.
pub fn bookkeeper(state: &ChairState) -> Ask {
    let view = &state.bookkeeper;
    if view.failed {
        return Ask::Confirm {
            words: "The Bookkeeper's run failed. Resume it?".to_owned(),
            control: Control::ResumeBookkeeper {
                root: state.root.clone(),
            },
            yes: true,
        };
    }
    let on = !view.enabled;
    Ask::Confirm {
        words: format!("Switch the Bookkeeper {} for this machine?", on_off(on)),
        control: Control::SwitchBookkeeper {
            root: state.root.clone(),
            on,
        },
        yes: true,
    }
}

/// What `key`, one of [`KEYS`], asks on `state`, `ticket` being the one selected; none for
/// another key.
pub fn asked(
    key: char,
    state: &ChairState,
    ticket: Option<TicketId>,
) -> Option<Result<Ask, String>> {
    Some(match key {
        'b' => start(state),
        'B' => stop(state),
        't' => tick(state),
        'x' => stop_task(state, ticket),
        'K' => Ok(bookkeeper(state)),
        'S' => Ok(slots(state)),
        _ => return None,
    })
}

/// The keys the key bar shows while the chair asks.
pub fn hints(ask: &Ask) -> Vec<Hint> {
    match ask {
        Ask::Confirm { yes: true, .. } => vec![hint("Enter/y", "yes"), hint("n/Esc", "no")],
        Ask::Confirm { yes: false, .. } => vec![hint("y", "yes"), hint("Enter/n/Esc", "no")],
        Ask::Archive { .. } => vec![hint("y", "archive"), hint("Enter/n/Esc", "no")],
        Ask::Version { .. } => vec![hint("1-9", "build that version"), hint("Esc", "cancel")],
        Ask::Slots { .. } => vec![hint("Enter", "set"), hint("Esc", "cancel")],
    }
}

/// The status line while the chair asks: the question, then `[Y/n]` with the answer Enter gives
/// in capitals and colour, or the versions to build.
pub fn spans(ask: &Ask, theme: Theme) -> Vec<Span<'static>> {
    let paint = |meaning: Meaning, text: String| Span::styled(text, theme.style(meaning));
    let mut spans = vec![paint(Meaning::Waiting, "? ".to_owned())];
    match ask {
        Ask::Confirm { words, yes, .. } => {
            spans.push(Span::styled(words.clone(), theme.bold()));
            spans.push(Span::raw(" ["));
            if *yes {
                spans.push(paint(Meaning::Done, "Y".to_owned()));
                spans.push(Span::raw("/n]"));
            } else {
                spans.push(Span::raw("y/"));
                spans.push(paint(Meaning::Done, "N".to_owned()));
                spans.push(Span::raw("]"));
            }
        }
        Ask::Archive { preview, .. } => {
            spans.push(Span::styled(
                format!("Archive {}? This is final. [y/", preview.name),
                theme.bold(),
            ));
            spans.push(paint(Meaning::Done, "N".to_owned()));
            spans.push(Span::raw("]"));
        }
        Ask::Version { names, .. } => {
            spans.push(Span::styled(
                "Build which version?".to_owned(),
                theme.bold(),
            ));
            for (index, name) in names.iter().take(9).enumerate() {
                spans.push(Span::raw("  "));
                spans.push(paint(Meaning::Verb, (index + 1).to_string()));
                spans.push(Span::raw(" "));
                spans.push(paint(Meaning::Noun, name.clone()));
            }
            spans.push(paint(Meaning::Dim, "  · Esc cancels".to_owned()));
        }
        Ask::Slots { typed, .. } => {
            spans.push(Span::styled(
                "Slots on this machine: ".to_owned(),
                theme.bold(),
            ));
            spans.push(paint(Meaning::Noun, format!("{typed}▏")));
            spans.push(paint(
                Meaning::Dim,
                "  · 1 or more · Enter sets · Esc cancels".to_owned(),
            ));
        }
    }
    spans
}

/// What runs the controls: this machine's processes, or a fake in a test. A refusal of the state
/// and a failure of the machine are told apart, as for the hub's controls.
pub trait Controls: Send + Sync {
    /// Starts the scheduler of the project at `root` for `version`, detached; what it says, the
    /// release named `name` (0.6.6 D9).
    fn start(&self, root: &Path, version: &ReleaseVersion, name: &str) -> Result<String, Failure>;
    /// Sends SIGTERM to the scheduler of the project at `root` when its lock still names `pid`.
    fn stop(&self, root: &Path, pid: u32) -> Result<String, Failure>;
    /// Ends the instance running `task` in the project at `root` and frees its claim.
    fn stop_task(&self, root: &Path, task: TicketId) -> Result<String, Failure>;
    /// Asks the running scheduler of the project at `root` for a tick.
    fn tick(&self, root: &Path) -> Result<String, Failure>;
    /// Keeps `version`, an active one read as `name`, as the current one of the project at
    /// `root`.
    fn keep(&self, root: &Path, version: &ReleaseVersion, name: &str) -> Result<String, Failure>;
    /// Writes `[bookkeeper] enabled = on` to the local layer of the project at `root`.
    fn switch_bookkeeper(&self, root: &Path, on: bool) -> Result<String, Failure>;
    /// Writes `[spawn] slots` to the local layer of the project at `root`, then asks for a tick.
    fn set_slots(&self, root: &Path, slots: NonZeroU32) -> Result<String, Failure>;
    /// Resumes the failed Bookkeeper of the project at `root`.
    fn resume_bookkeeper(&self, root: &Path) -> Result<String, Failure>;
    /// Archives `version` of the project at `root`, stopping what runs under it; what it says,
    /// the release named `name` (0.6.6 D9).
    fn archive(&self, root: &Path, version: &ReleaseVersion, name: &str)
    -> Result<String, Failure>;
}

/// Runs `control` through `controls`: what it did, or why it did not, in a line.
pub fn carry_out(controls: &dyn Controls, control: &Control) -> Result<String, String> {
    let done = match control {
        Control::StartBuild {
            root,
            version,
            name,
        } => controls.start(root, version, name),
        Control::StopBuild { root, pid } => controls.stop(root, *pid),
        Control::StopTask { root, task } => controls.stop_task(root, *task),
        Control::Tick { root } => controls.tick(root),
        Control::KeepVersion {
            root,
            version,
            name,
        } => controls.keep(root, version, name),
        Control::SwitchBookkeeper { root, on } => controls.switch_bookkeeper(root, *on),
        Control::SetSlots { root, slots } => controls.set_slots(root, *slots),
        Control::ResumeBookkeeper { root } => controls.resume_bookkeeper(root),
        Control::Archive {
            root,
            version,
            name,
        } => controls.archive(root, version, name),
    };
    done.map_err(|(Failure::Refused(why) | Failure::Failed(why))| {
        format!("{}: {why}", control.failed_words())
    })
}

#[cfg(test)]
mod tests;
