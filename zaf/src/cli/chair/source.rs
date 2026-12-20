//! Where the chair's project, states and writes come from: the one project of the folder, a
//! gatherer thread over the hub's own read (`gather_one`, under machine.rs's guard against hung
//! reads), the reads a key asks for on that same thread ([`look`]), and the app paths of the verbs
//! that write. Names no terminal crate: the runtime hands what comes from here to the
//! [`Chair`](super::model::Chair).

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime};

use super::build::Control;
use super::build::machine::dropped;
use super::model::Project;
use crate::adapters::process;
use crate::app::chair::gatherer::{Cadence, GatherEvent, Gatherer, floor_of};
use crate::app::chair::look::{self, Look, Looked};
use crate::app::chair::snapshot;
use crate::app::chair::{
    BookkeeperFacts, BudgetView, ChairAction, ChairActions, ChairState, Fix, NumberGiving, Outcome,
    ReleaseRow, ReleaseVersion, Renaming, Ruling, Signing, VersionSigning, VersionView,
    archived_questions, build_with, release_rows, slots_source,
};
use crate::app::epic::sign_version::{VersionSigned, sign_version};
use crate::app::epic::{self, EpicError, SignGuard, SignOutcome};
use crate::app::hub::Mark;
use crate::app::hub::controls::Failure;
use crate::app::hub::next::next_for_project;
use crate::app::hub::state::machine::{READ_BOUND, Reader, budget_of};
use crate::app::hub::state::{ProjectState, WatchState, gather_one, gather_project};
use crate::app::projects::ProjectEntry;
use crate::app::release::{ReleaseFolder, phase_due, release_versions};
use crate::app::releases::{
    self, GiveError, NewRelease, Releases, RenameError, give_number, new_release, release_key,
};
use crate::app::schedule::request;
use crate::app::spawn::runs;
use crate::app::versions::{Versions, current_release};
use crate::cli::{BoardAction, Verb, board, hub};
use crate::composition::{Composition, ZAF_HOME_VAR, state_dir_of, zaf_home};
use crate::domain::{ClosedEpic, EpicStage, Release, TicketId, VersionState, printable};
use crate::manifest::{Manifest, ProjectName};
use crate::ports::live_use;

/// What the runtime hears from the threads.
#[derive(Debug)]
pub enum Update {
    /// The project's gatherer said this.
    Gathered(GatherEvent<ChairState>),
    /// The project's gatherer read what a key asked for.
    Looked(Looked),
    /// This was written, with this outcome.
    Written(ChairAction, Outcome),
    /// This control ran: what it did, or why it did not.
    Controlled(Control, Result<String, String>),
    /// A version's epics were signed, or why they were not.
    VersionSigned(
        crate::domain::ReleaseVersion,
        Result<crate::app::epic::sign_version::VersionSigned, String>,
    ),
    /// A release was given its number, as shown now, or why it was not.
    NumberGiven(crate::domain::ReleaseVersion, Result<String, String>),
    /// New Release made a release, or handed back the one not archived, or why it did not.
    ReleaseMade(Result<NewRelease, String>),
    /// A release was renamed, as shown now, or why it was not.
    Renamed(Result<String, String>),
}

/// The project the chair opens on, from the folder it was typed in: named by the folder, not
/// read yet. Nothing here consults the machine's list of projects.
pub fn project_at(folder: &Path) -> Project {
    let name = folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    Project::new(ProjectName::from(name.as_str()), folder.to_owned())
}

/// Shows on `project` the last-known screen of it, when one was kept (D24): the epics are on
/// screen before any read ends, with the age of the screen, until the first read replaces it.
/// With none it stays loading.
pub fn show_last_known(project: &mut Project) {
    show_last_known_in(project, state_dir_of);
}

/// [`show_last_known`] with `state_dir_of` naming the project's state folder.
fn show_last_known_in(project: &mut Project, state_dir_of: impl Fn(&Path) -> PathBuf) {
    let state_dir = state_dir_of(&project.root);
    if let Some((at, state)) = snapshot::load(&state_dir, &project.root) {
        project.show_last_known(at, state);
    }
}

/// Starts the gatherer of `project` at `cadence`, telling `updates` each read. It reads the
/// project as the hub's page does and builds the chair's state on its own thread; a change to
/// the project's `.zaf/hub/reports` starts a read soon after.
pub fn gatherer(
    project: &Project,
    cadence: Cadence,
    updates: Sender<Update>,
) -> std::io::Result<Gatherer> {
    // The hub's read takes its own record of a project; this one is built from the folder alone.
    let entry = ProjectEntry {
        folder: project.root.clone(),
        name: project.name.as_str().to_owned(),
        missing: false,
        version: None,
    };
    let reader: Arc<Reader> = Arc::new(|root: &Path, now: SystemTime| gather_project(root, now));
    let state_dir = state_dir_of(&entry.folder);
    let save_dir = state_dir.clone();
    let mut mark = Mark::read(&state_dir);
    let name = format!("chair-read-{}", entry.name);
    // A GitHub board is rationed: its project is read at most every 20 s, whatever asks. A
    // manifest that does not read leaves the cadence as it stands.
    let floor = Manifest::load_layers(&entry.folder, zaf_home().as_deref())
        .map_or(Duration::ZERO, |manifest| floor_of(manifest.board.kind));
    Gatherer::spawn(
        &name,
        cadence,
        floor,
        move |at| {
            let project = gather_one(&entry, at, READ_BOUND, &reader);
            // A project that could not be read says why; the chair keeps what it last knew.
            if let Some(why) = &project.reason {
                return Err(why.clone());
            }
            let facts = bookkeeper_facts(&entry, &project, at);
            let mut state = build_with(&project, &next_for_project(&project), &facts);
            state = state.without_archived(&archived_of(&entry, &project));
            state.now.budget = Some(budget());
            let unnumbered = gather_versions(&entry, &mut state);
            state = state.with_ready_to_sign().with_number_lines(&unnumbered);
            // Read again each time: a slots change in the local layer shows on the next read.
            state.now.slots_source = Manifest::load_layers(&entry.folder, zaf_home().as_deref())
                .ok()
                .map(|manifest| slots_source(&manifest, &entry.folder));
            save_after_read(&save_dir, &state);
            Ok(state)
        },
        move || {
            let now = Mark::read(&state_dir);
            let changed = now != mark;
            mark = now;
            changed
        },
        move |event| updates.send(Update::Gathered(event)).is_ok(),
    )
}

/// Saves `state` in `state_dir` as the last-known screen (D24) when the read ended well: a read
/// that left a reason saves nothing. Runs on the gatherer's thread, so the screen never waits for
/// the disk; a save that fails goes to stderr, which is the chair's log, and changes nothing shown.
fn save_after_read(state_dir: &Path, state: &ChairState) {
    if state.reason.is_some() {
        return;
    }
    if let Err(error) = snapshot::save(state_dir, state) {
        crate::eprintln_zaf!("zaf: the last-known screen was not saved: {error}");
    }
}

/// What [`gather_versions`] reads: the versions, the closed epics, the releases and those with
/// no number.
type VersionsRead = (
    Vec<VersionView>,
    Vec<ClosedEpic>,
    Vec<ReleaseRow>,
    Vec<(ReleaseVersion, String)>,
);

/// The versions of `entry`'s project, each with its state, and the closed epics of the active
/// ones, read with every refresh (D30): the archived versions' are read when `h` is first
/// pressed. A version is one with a release folder or an open epic. What cannot be read leaves
/// the lists as they were and says so in the state's reason; the open epics still show.
/// Hands back the releases with no number.
fn gather_versions(entry: &ProjectEntry, state: &mut ChairState) -> Vec<(ReleaseVersion, String)> {
    let read = || -> Result<VersionsRead, String> {
        let composition = Composition::discover_with_home(&entry.folder, zaf_home().as_deref())
            .map_err(|error| error.to_string())?;
        let manifest = composition.manifest();
        let vcs = composition.vcs().ok();
        let versions = Versions::read(&entry.folder, manifest, vcs.as_deref(), None);
        let releases = Releases::read(
            &entry.folder,
            manifest,
            &composition.state_dir(),
            vcs.as_deref(),
            None,
        );
        let folders: BTreeSet<String> = release_versions(&entry.folder, manifest)
            .into_iter()
            .collect();
        let named: Vec<&str> = state
            .epics
            .iter()
            .filter_map(|epic| epic.release.as_ref().map(|version| version.as_str()))
            .collect();
        // In the one order; a release only its epics name follows.
        let mut names: Vec<String> = releases
            .all()
            .iter()
            .map(|release| release.key.as_str())
            .filter(|key| folders.contains(*key) || named.contains(key))
            .map(str::to_owned)
            .collect();
        for name in named {
            if !names.iter().any(|one| one == name) {
                names.push(name.to_owned());
            }
        }
        let mut views: Vec<VersionView> = names
            .into_iter()
            .map(|name| {
                let folder = ReleaseFolder::of(&entry.folder, manifest, &name);
                let due = phase_due(&folder, &[], &name);
                let version = ReleaseVersion::from(printable(&name));
                VersionView {
                    state: versions.state(&version),
                    version,
                    phase: due.phase,
                    current: false,
                    unsigned: state
                        .epics
                        .iter()
                        .filter(|epic| {
                            epic.stage == EpicStage::Unsigned
                                && epic.release.as_ref().map(|r| r.as_str()) == Some(name.as_str())
                        })
                        .map(|epic| epic.number)
                        .collect(),
                }
            })
            .collect();
        // A release only its epics name may be current too.
        let unlisted = views.iter().filter(|view| {
            let mut all = releases.all().iter();
            !all.any(|release| release.key == view.version)
        });
        let mut listed = releases.all().to_vec();
        listed.extend(unlisted.map(|view| Release {
            key: view.version.clone(),
            id: None,
            label: None,
            number: None,
            made: None,
            released_at: None,
            state: view.state.clone(),
        }));
        let current = current_release(&composition.state_dir(), &listed);
        for view in &mut views {
            view.current = current.as_ref() == Some(&view.version);
        }
        let active: Vec<ReleaseVersion> = views
            .iter()
            .filter(|view| matches!(view.state, VersionState::Active))
            .map(|view| view.version.clone())
            .collect();
        let closed = if active.is_empty() {
            Vec::new()
        } else {
            look::read_closed_epics(&entry.folder, &active)?
        };
        let rows = release_rows(
            &entry.folder,
            manifest,
            &listed,
            current.as_ref(),
            &state.epics,
        );
        Ok((views, closed, rows, look::unnumbered(&releases)))
    };
    match read() {
        Ok((views, closed, rows, unnumbered)) => {
            state.releases = rows;
            state.versions = views;
            state.closed = closed;
            unnumbered
        }
        Err(why) => {
            state
                .reason
                .get_or_insert_with(|| printable(&format!("the versions cannot be read: {why}")));
            Vec::new()
        }
    }
}

/// The questions of the archived versions among the releases `project`'s epics name: Waiting on
/// You leaves them out (design D36). Whatever cannot be read leaves every question shown.
fn archived_of(entry: &ProjectEntry, project: &ProjectState) -> BTreeSet<TicketId> {
    let read = || -> Result<BTreeSet<TicketId>, String> {
        let composition = Composition::discover_with_home(&entry.folder, zaf_home().as_deref())
            .map_err(|error| error.to_string())?;
        let board = composition.board().map_err(|error| error.to_string())?;
        let vcs = composition.vcs().ok();
        let versions = Versions::read(
            composition.root(),
            composition.manifest(),
            vcs.as_deref(),
            None,
        );
        let mut releases: Vec<ReleaseVersion> = project
            .epics
            .iter()
            .filter_map(|epic| epic.release.as_deref())
            .map(ReleaseVersion::from)
            .collect();
        let mut seen = BTreeSet::new();
        releases.retain(|release| seen.insert(release.clone()));
        archived_questions(board.as_ref(), &releases, &|version| {
            versions.state(version)
        })
    };
    read().unwrap_or_default()
}

/// Who each question of `entry`'s project waits on, whether a Bookkeeper runs and when the next
/// batch is due, read at `at` for the version the project's running scheduler builds, as
/// `project`'s read of its lock says ([`WatchState::building`]); with no scheduler running there
/// is none, and the Bookkeeper rules nothing. Whatever cannot be read leaves the Bookkeeper off
/// here, so every question shows as the Engineer's and none is hidden from them.
fn bookkeeper_facts(
    entry: &ProjectEntry,
    project: &ProjectState,
    at: SystemTime,
) -> BookkeeperFacts {
    let read = || -> Result<BookkeeperFacts, String> {
        let composition = Composition::discover_with_home(&entry.folder, zaf_home().as_deref())
            .map_err(|error| error.to_string())?;
        let board = composition.board().map_err(|error| error.to_string())?;
        let version = project
            .watch
            .as_ref()
            .and_then(WatchState::building)
            .map(|number| release_key(&composition, number));
        BookkeeperFacts::read(
            board.as_ref(),
            &composition.manifest().bookkeeper,
            version.as_ref(),
            &composition.state_dir(),
            &process::alive,
            at,
        )
    };
    read().unwrap_or_else(|_| BookkeeperFacts::off())
}

/// The machine's budget and the units its live instances use, as `zaf status` reads them: the
/// process table and the zaf home's `[spawn] budget`. The web page has these on its machine line.
fn budget() -> BudgetView {
    let budget = zaf_home().map(|home| budget_of(&home)).unwrap_or_default();
    BudgetView {
        in_use: live_use(&process::displayed()),
        units: budget.units,
    }
}

/// Reads `look` in the project at `root` off the draw loop, telling `updates` what it read: an
/// epic on the project's gatherer thread, as every board read is (D3), so it waits for the read
/// under way; a ticket's reports and log, which are the state folder's files only, on a thread of
/// its own, so Live does not wait the length of a board read for them.
pub fn look(gatherer: &Gatherer, root: PathBuf, look: Look, updates: Sender<Update>) {
    let on_gatherer = !matches!(look, Look::Ticket(_));
    let job = move || {
        let looked = look::read(&root, &state_dir_of(&root), look, &process::alive);
        let _ = updates.send(Update::Looked(looked));
    };
    if on_gatherer {
        gatherer.run(Box::new(job));
    } else {
        let _ = std::thread::Builder::new()
            .name("zaf chair look".to_owned())
            .spawn(job);
    }
}

/// The chair's writes, through the app paths of the verbs that make them.
#[derive(Debug, Clone)]
pub struct Writes {
    home: Option<PathBuf>,
}

impl Writes {
    /// The writes of the zaf home `home`.
    pub fn new(home: Option<PathBuf>) -> Self {
        Self { home }
    }
}

/// The command that runs `fix` as the binary `zaf`: its verb's own words (R3), in the project's
/// root, reading nothing. As `b` starts the scheduler, none of the variables of `names` that a
/// phase or an instance sets passes (every `ZAF_` one but `ZAF_HOME`); the zaf home `home`, when
/// the chair was given one, does.
fn fix_command(zaf: &Path, fix: &Fix, home: Option<&Path>, names: &[OsString]) -> Command {
    let mut command = Command::new(zaf);
    command
        .args(fix.args())
        .current_dir(&fix.root)
        .stdin(Stdio::null());
    for name in dropped(names.iter().map(OsString::as_os_str)) {
        command.env_remove(name);
    }
    if let Some(home) = home {
        command.env(ZAF_HOME_VAR, home);
    }
    command
}

/// How long a fix may run before it is killed with what it started.
pub const FIX_LIMIT: Duration = Duration::from_secs(60);

/// How often a running fix is looked at.
const FIX_LOOK: Duration = Duration::from_millis(50);

/// How a run with a time limit went.
#[derive(Debug)]
enum Bounded {
    /// It ended: how, and what it printed.
    Ended {
        status: ExitStatus,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    },
    /// It ran past the limit and was killed, with its process group.
    Killed,
}

/// Runs `command` in a process group of its own, its output read on threads of their own, for at
/// most `limit`: past it the whole group is killed, so a child it started cannot keep its pipes
/// open, and nothing waits for the readers any longer.
fn bounded(mut command: Command, limit: Duration) -> io::Result<Bounded> {
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().map(read_on_a_thread);
    let stderr = child.stderr.take().map(read_on_a_thread);
    let until = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= until {
            if let Ok(group) = libc::pid_t::try_from(child.id()) {
                // SAFETY: kill takes plain numbers; the group is the child's own, made for it by
                // `process_group(0)`, never zaf's.
                unsafe { libc::kill(-group, libc::SIGKILL) };
            }
            let _ = child.kill();
            let _ = child.wait();
            return Ok(Bounded::Killed);
        }
        std::thread::sleep(FIX_LOOK);
    };
    // A grandchild may hold a pipe open after its parent ended: what came by then is kept.
    let read = |pipe: Option<Receiver<Vec<u8>>>| {
        pipe.and_then(|pipe| pipe.recv_timeout(Duration::from_secs(1)).ok())
            .unwrap_or_default()
    };
    Ok(Bounded::Ended {
        status,
        stdout: read(stdout),
        stderr: read(stderr),
    })
}

/// Reads `pipe` to its end on a thread of its own; what it read comes on the channel.
fn read_on_a_thread(mut pipe: impl io::Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (said, read) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("chair-fix-read".to_owned())
        .spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            let _ = said.send(bytes);
        });
    read
}

/// The last line of `bytes` that holds words.
fn last_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or_default()
        .to_owned()
}

impl ChairActions for Writes {
    fn rule(&self, ruling: &Ruling) -> Result<Option<TicketId>, Failure> {
        let ready = board::rule_in(
            &ruling.root,
            self.home.as_deref(),
            ruling.question,
            ruling.answer.as_str(),
        )?;
        // As `zaf board ruling` does once it has written: the hub's report, and a tick asked of
        // the project's scheduler so the task the ruling frees starts at once.
        let verb = Verb::Board {
            action: BoardAction::Ruling {
                question: ruling.question,
                text: ruling.answer.to_string(),
                as_written: true,
            },
        };
        hub::leave_report_in(
            &state_dir_of(&ruling.root),
            &verb,
            0,
            None,
            SystemTime::now(),
        );
        Ok(ready)
    }

    fn fix(&self, fix: &Fix) -> Result<String, Failure> {
        let zaf = std::env::current_exe()
            .map_err(|error| Failure::Failed(format!("zaf's own path is unknown: {error}")))?;
        let names: Vec<OsString> = std::env::vars_os().map(|(name, _)| name).collect();
        let command = fix_command(&zaf, fix, self.home.as_deref(), &names);
        let ran = bounded(command, FIX_LIMIT)
            .map_err(|error| Failure::Failed(format!("it did not start: {error}")))?;
        let Bounded::Ended {
            status,
            stdout,
            stderr,
        } = ran
        else {
            return Err(Failure::Failed(format!(
                "it ran past {} s and was killed",
                FIX_LIMIT.as_secs()
            )));
        };
        if status.success() {
            let said = last_line(&stdout);
            return Ok(if said.is_empty() {
                last_line(&stderr)
            } else {
                said
            });
        }
        let why = last_line(&stderr);
        Err(Failure::Failed(if why.is_empty() {
            format!("it exited {}", status.code().unwrap_or(-1))
        } else {
            why
        }))
    }

    fn sign(&self, signing: &Signing) -> Result<bool, Failure> {
        let composition = Composition::discover_with_home(&signing.root, self.home.as_deref())
            .map_err(|error| Failure::Failed(error.to_string()))?;
        let board = composition
            .board()
            .map_err(|error| Failure::Failed(error.to_string()))?;
        let state_dir = composition.state_dir();
        // Only the Engineer signs: refused when an instance runs above the chair's process.
        let ancestors = process::ancestors();
        let guard = SignGuard {
            state_dir: &state_dir,
            ancestors: &ancestors,
            alive: &process::alive,
        };
        match epic::sign(board.as_ref(), signing.epic, &guard, SystemTime::now()) {
            Ok(SignOutcome::Signed(_)) => {
                // As `zaf epic sign` does: the running scheduler is asked for a tick, so the
                // epic is planned at once; one that cannot be asked leaves it to its timer.
                let who = format!("sign {}", signing.epic);
                let _ = request::ask(&state_dir, &who, SystemTime::now(), &process::alive);
                Ok(true)
            }
            Ok(SignOutcome::AlreadySigned(_)) => Ok(false),
            Err(error @ (EpicError::NotAnEpic(_) | EpicError::InsideInstance { .. })) => {
                Err(Failure::Refused(error.to_string()))
            }
            Err(error) => Err(Failure::Failed(error.to_string())),
        }
    }

    fn sign_version(&self, signing: &VersionSigning) -> Result<VersionSigned, Failure> {
        let composition = Composition::discover_with_home(&signing.root, self.home.as_deref())
            .map_err(|error| Failure::Failed(error.to_string()))?;
        let board = composition
            .board()
            .map_err(|error| Failure::Failed(error.to_string()))?;
        let state_dir = composition.state_dir();
        // Only the Engineer signs: each epic is refused when an instance runs above the chair.
        let ancestors = process::ancestors();
        let guard = SignGuard {
            state_dir: &state_dir,
            ancestors: &ancestors,
            alive: &process::alive,
        };
        let result = sign_version(board.as_ref(), &signing.shown, &guard, SystemTime::now());
        if !result.signed.is_empty() {
            // As a single signature does: the running scheduler is asked for a tick at once.
            let who = format!("sign {}", signing.version);
            let _ = request::ask(&state_dir, &who, SystemTime::now(), &process::alive);
        }
        Ok(result)
    }

    fn give_number(&self, giving: &NumberGiving) -> Result<String, Failure> {
        let composition = Composition::discover_with_home(&giving.root, self.home.as_deref())
            .map_err(|error| Failure::Failed(error.to_string()))?;
        let state_dir = composition.state_dir();
        // Only the Engineer gives a number: refused when an instance runs above the chair.
        let ancestors = process::ancestors();
        let guard = SignGuard {
            state_dir: &state_dir,
            ancestors: &ancestors,
            alive: &process::alive,
        };
        // No tick is asked of the scheduler: giving a number starts nothing (D20).
        let typed = Some(giving.number.as_str());
        match give_number(&composition, giving.version.as_str(), typed, &guard) {
            Ok(release) => Ok(release.shown()),
            Err(GiveError::Refused(why)) => Err(Failure::Refused(why.to_string())),
            Err(GiveError::NoSuchRelease(name)) => {
                Err(Failure::Refused(format!("no release is called {name}")))
            }
            Err(GiveError::InsideInstance(instance)) => Err(Failure::Refused(format!(
                "giving a number is yours, and this runs inside {instance}"
            ))),
            Err(GiveError::Io(why)) => Err(Failure::Failed(why)),
        }
    }

    fn new_release(&self, root: &Path) -> Result<NewRelease, Failure> {
        let composition = Composition::discover_with_home(root, self.home.as_deref())
            .map_err(|error| Failure::Failed(error.to_string()))?;
        engineers_only(&composition, "making a release")?;
        let mut random = [0; 10];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut source| io::Read::read_exact(&mut source, &mut random))
            .map_err(|error| Failure::Failed(format!("no random bytes for the ID: {error}")))?;
        new_release(
            composition.root(),
            composition.manifest(),
            &crate::cli::release::releases(&composition),
            SystemTime::now(),
            random,
        )
        .map_err(|error| Failure::Failed(error.to_string()))
    }

    fn rename(&self, renaming: &Renaming) -> Result<String, Failure> {
        let composition = Composition::discover_with_home(&renaming.root, self.home.as_deref())
            .map_err(|error| Failure::Failed(error.to_string()))?;
        engineers_only(&composition, "renaming a release")?;
        releases::rename(
            composition.root(),
            composition.manifest(),
            &crate::cli::release::releases(&composition),
            renaming.version.as_str(),
            &renaming.label,
        )
        .map(|release| release.shown())
        .map_err(|error| match error {
            RenameError::Io(why) => Failure::Failed(why),
            refused => Failure::Refused(refused.to_string()),
        })
    }
}

/// Refuses `doing` when an instance runs above the chair's process: the release verbs are the
/// Engineer's (0.6.6 D36), with the check signing uses.
fn engineers_only(composition: &Composition, doing: &str) -> Result<(), Failure> {
    let runs = runs::read_all(&composition.state_dir())
        .map_err(|error| Failure::Failed(error.to_string()))?;
    match epic::instance_above(&process::ancestors(), &runs, &process::alive) {
        Some(instance) => Err(Failure::Refused(format!(
            "{doing} is yours, and this runs inside {instance}"
        ))),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests;
