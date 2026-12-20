//! The captain's chair's read model (release 0.5.3, D2 and D3): what `zaf` alone shows for one
//! project, built from the read the hub's page is served from, and nothing that knows a terminal.
//!
//! [`ChairState`] is one project as the chair draws it: what waits on the Engineer, most blocking
//! first ([`InboxItem`], the hub's Next for you list for the project); what is wrong
//! ([`ProblemItem`]); what runs now and what is due ([`NowView`]); and each open epic with a
//! square per ticket ([`EpicView`]). [`build`] makes it from the hub's [`ProjectState`] and that
//! project's [`NextItem`]s, and every string a board, a file or a process gave is made
//! [`printable`](crate::domain::printable) on the way in, so nothing read can drive the terminal.
//!
//! [`gatherer::Gatherer`] reads a project again on a thread of its own and hands each state to
//! whoever draws, so the screen never waits on a read; what a key asks to read besides (an epic's
//! body and its release's documents, a ticket's reports and log) is a [`look::Look`], read on that
//! same thread. [`pending::PendingQueue`] holds what the chair is about to write for a few
//! seconds, so it can be taken back; [`ChairAction`] is what it holds (a ruling, a signature) and
//! [`commit`] writes one through [`ChairActions`].
//!
//! [`ProjectState`]: crate::app::hub::state::ProjectState
//! [`NextItem`]: crate::app::hub::next::NextItem

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::app::epic::sign_version::{ShownEpic, VersionSigned};
use crate::app::hub::controls::Failure;
use crate::app::hub::next::NextKind;
pub use crate::app::hub::state::FixVerb;
use crate::app::hub::state::{ProblemKind, TicketCost, WaitState};
use crate::app::release::Phase;
use crate::app::releases::NewRelease;
use crate::domain::{
    BatchDue, ClosedEpic, EpicStage, RulingText, TicketId, TypedRulingError, VersionState,
    check_typed_ruling, printable,
};
use crate::manifest::ProjectName;
use crate::newtype::text_newtype;

mod build;
pub mod facts;
pub mod gatherer;
pub mod load;
pub mod look;
pub mod pending;
mod releases;
pub mod snapshot;
#[cfg(test)]
mod versions_tests;

pub use build::{SettingSource, build, build_with, slots_source, start_view};
pub use facts::{BookkeeperFacts, archived_questions};
pub use releases::{ReleaseRow, release_rows};

pub use crate::domain::ReleaseVersion;

text_newtype! {
    /// A problem's fix as it reads: `cd /srv/ways && zaf profile init`.
    FixCommand
}

/// The command of a number line, before the release's key.
pub const NUMBER_COMMAND: &str = "zaf release number ";

/// The command New Release runs by hand.
pub const NEW_RELEASE_COMMAND: &str = "zaf release new";

/// The title of a Ready to Sign line, before its release as shown.
const READY_TO_SIGN: &str = "Ready to Sign: ";

/// What follows the last signature of a release with no number (0.6.6 D22).
const NUMBER_NEXT: &str = "its number is due";

/// What follows the last signature of a numbered release.
const BUILD_NEXT: &str = "b starts the build";

/// The release `key` as `state` names it (0.6.6 D9), and what follows its last signature; its key
/// and the build before a read.
fn signed_release(state: Option<&ChairState>, key: &ReleaseVersion) -> (String, &'static str) {
    state.map_or_else(
        || (key.to_string(), BUILD_NEXT),
        |state| (state.release_name(key), state.after_signing(key)),
    )
}

/// One version as the chair shows it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct VersionView {
    /// The version.
    pub version: ReleaseVersion,
    /// Its state.
    pub state: VersionState,
    /// The phase it is due for.
    pub phase: Phase,
    /// Whether it is the current version.
    pub current: bool,
    /// Its unsigned epics.
    pub unsigned: Vec<TicketId>,
}

/// What the Epics pane's two switches ask for (design D30); both are off when the chair opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Switches {
    /// `h`: the archived versions' epics show.
    pub archived: bool,
    /// `c`: only the current version's epics show; it wins over `archived`.
    pub only_current: bool,
}

/// One project as the chair draws it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChairState {
    /// The project's name, from its manifest; its folder's name when the manifest cannot be read.
    pub project: ProjectName,
    /// The project's root.
    pub root: PathBuf,
    /// When the read began: the time everything on it is of.
    pub gathered_at: SystemTime,
    /// Why part of it could not be read, in plain words; none when everything was.
    pub reason: Option<String>,
    /// What waits on the Engineer, most blocking first.
    pub inbox: Vec<InboxItem>,
    /// What is wrong: what keeps the project from running first.
    pub problems: Vec<ProblemItem>,
    /// What runs now and what is due.
    pub now: NowView,
    /// The open epics, in issue order.
    pub epics: Vec<EpicView>,
    /// The versions the epics are of, with each one's state (design 0.6.5, D30), in the one
    /// order of releases (0.6.6 design D10).
    pub versions: Vec<VersionView>,
    /// Every release, in the one order, as the Releases box lists them (0.6.6 design D15).
    #[serde(default)]
    pub releases: Vec<ReleaseRow>,
    /// The closed epics of the active versions, read with every refresh: number, title and
    /// version only.
    pub closed: Vec<ClosedEpic>,
    /// The questions that wait for a batch and are the Bookkeeper's, not the Engineer's (design
    /// 0.6.2, D19).
    pub bookkeeper: BookkeeperView,
}

impl ChairState {
    /// The question `question` in the inbox, when it is open.
    pub fn question(&self, question: TicketId) -> Option<&InboxItem> {
        self.inbox
            .iter()
            .find(|item| item.question.is_some() && item.number == Some(question))
    }

    /// The epic `epic`, when it is open.
    pub fn epic(&self, epic: TicketId) -> Option<&EpicView> {
        self.epics.iter().find(|view| view.number == epic)
    }

    /// What `stuck.why` reads, from what the chair already holds. What the chair does not read
    /// (a wait on CI, the papers, a failed login, the tasks that wait) is left as nothing in the
    /// way; a scheduler it could not be told of counts as running.
    pub fn stuck_facts(&self) -> crate::app::status::stuck::StuckFacts {
        use crate::domain::spawn::hold::EpicHold;
        let open: Vec<&EpicView> = self
            .epics
            .iter()
            .filter(|epic| !epic.closed && epic.stage != EpicStage::Done)
            .collect();
        crate::app::status::stuck::StuckFacts {
            running: self.now.running.len(),
            ready: self.now.ready,
            waiting_on_outside: 0,
            open_epics: open.len(),
            version_built: false,
            open_questions: self
                .inbox
                .iter()
                .filter(|item| item.question.is_some())
                .filter_map(|item| item.number)
                .collect(),
            held_epics: open
                .iter()
                .filter_map(|epic| {
                    let reason = epic.hold.clone()?;
                    Some((
                        epic.number,
                        EpicHold::Stated {
                            reason,
                            way_out: epic.hold_way_out.clone().unwrap_or_default(),
                        },
                    ))
                })
                .collect(),
            waiting_tasks: Vec::new(),
            login_failed: false,
            budget_stopped: self.now.guard.as_ref().is_some_and(|guard| guard.tight),
            papers: None,
            scheduler_runs: self.now.watch.as_ref().is_none_or(|watch| watch.running),
        }
    }

    /// The inbox items that wait on the Engineer: all but New Release, which waits on nobody.
    pub fn waiting(&self) -> usize {
        self.inbox
            .iter()
            .filter(|item| item.kind != NextKind::NewRelease)
            .count()
    }

    /// The open epics of `version` that are not signed, `except` those left out.
    pub fn unsigned_of(
        &self,
        version: Option<&ReleaseVersion>,
        except: &BTreeSet<TicketId>,
    ) -> usize {
        self.unsigned_epics(version, except).count()
    }

    /// The open epics of `version` that are not signed, `except` those left out: the one count
    /// the Ready to Sign line and the version's question share.
    pub fn unsigned_epics<'a>(
        &'a self,
        version: Option<&'a ReleaseVersion>,
        except: &'a BTreeSet<TicketId>,
    ) -> impl Iterator<Item = &'a EpicView> + 'a {
        self.epics
            .iter()
            .filter(move |epic| epic.release.as_ref() == version)
            .filter(move |epic| epic.stage == EpicStage::Unsigned && !except.contains(&epic.number))
    }

    /// The state with Waiting on You's Sign lines rolled up per version (design 0.6.5, D49): one
    /// `Ready to Sign: <version> (n epics)` for each version whose state may ask and that has an
    /// unsigned epic, in the place of its epics' own lines; an epic with no version, or of a
    /// version not listed, keeps its own; an epic of a version that may not ask has none. Only the
    /// chair's view is rolled up: the browser page keeps its line per epic (D32).
    #[must_use]
    pub fn with_ready_to_sign(&self) -> Self {
        let mut shown = self.clone();
        let mut lines: BTreeSet<&ReleaseVersion> = BTreeSet::new();
        shown.inbox = Vec::with_capacity(self.inbox.len());
        for item in &self.inbox {
            let epic = match (item.kind, item.number) {
                (NextKind::Sign, Some(number)) => self.epic(number),
                _ => None,
            };
            let Some(version) = epic.and_then(|epic| epic.release.as_ref()) else {
                shown.inbox.push(item.clone());
                continue;
            };
            let Some(view) = self.versions.iter().find(|view| &view.version == version) else {
                shown.inbox.push(item.clone());
                continue;
            };
            if view.state.answers().may_ask && lines.insert(&view.version) {
                shown.inbox.push(self.ready_to_sign(&view.version, item));
            }
        }
        shown
    }

    /// The Ready to Sign line of `version`, in the place of `first`, its first epic's line: the
    /// release named as shown (0.6.6 D9), its key in [`InboxItem::release`].
    fn ready_to_sign(&self, version: &ReleaseVersion, first: &InboxItem) -> InboxItem {
        let none = BTreeSet::new();
        let epics: Vec<&EpicView> = self.unsigned_epics(Some(version), &none).collect();
        let n = epics.len();
        let word = if n == 1 { "epic" } else { "epics" };
        let name = self.release_name(version);
        InboxItem {
            kind: NextKind::Sign,
            title: format!("{READY_TO_SIGN}{name} ({n} {word})"),
            blocks: epics
                .iter()
                .map(|epic| epic.total.saturating_sub(epic.done))
                .sum(),
            how: format!("Read the {n} unsigned {word} of {name}, then sign them."),
            command: None,
            link: first.link.clone().filter(|_| n == 1),
            number: None,
            question: None,
            release: Some(version.clone()),
        }
    }

    /// What the Engineer reads for the release `key` (0.6.6 D9): its name as Releases lists it,
    /// else `key` itself.
    pub fn release_name(&self, key: &ReleaseVersion) -> String {
        self.release_row(key)
            .map_or_else(|| key.to_string(), |row| row.name.clone())
    }

    /// The row of the release `key` in Releases, when it is listed: by its key, else by its
    /// number, which a build started by its number holds (D8).
    pub fn release_row(&self, key: &ReleaseVersion) -> Option<&ReleaseRow> {
        self.releases
            .iter()
            .find(|row| &row.key == key)
            .or_else(|| {
                self.releases
                    .iter()
                    .find(|row| row.number.as_deref() == Some(key.as_ref()))
            })
    }

    /// What follows once every epic of the release `key` is signed: its number when it has none,
    /// since nothing of it builds without one (0.6.6 D22), else the build. The one place the
    /// chair makes that choice: the epic's page, the status line while the signature waits and
    /// what it says once written all read it.
    pub fn after_signing(&self, key: &ReleaseVersion) -> &'static str {
        if self.release_row(key).is_some_and(|row| row.unnumbered) {
            NUMBER_NEXT
        } else {
            BUILD_NEXT
        }
    }

    /// The state with a line in Waiting on You for each release of `unnumbered`, its key and
    /// its shown name, that is Selected: it has an open epic and each one is signed (0.6.6 D21).
    /// The lines stand before New Release, which ends the list (D33).
    #[must_use]
    pub fn with_number_lines(&self, unnumbered: &[(ReleaseVersion, String)]) -> Self {
        let mut shown = self.clone();
        let lines = unnumbered.iter().filter_map(|(key, name)| {
            let epics: Vec<&EpicView> = self
                .epics
                .iter()
                .filter(|epic| !epic.closed && epic.release.as_ref() == Some(key))
                .collect();
            let selected =
                !epics.is_empty() && epics.iter().all(|epic| epic.stage != EpicStage::Unsigned);
            selected.then(|| InboxItem {
                kind: NextKind::Number,
                title: format!("Number for {name}: its epics are signed"),
                blocks: epics
                    .iter()
                    .map(|epic| epic.total.saturating_sub(epic.done))
                    .sum(),
                how: format!("Give {name} its number: nothing of it builds without one."),
                command: Some(format!("{NUMBER_COMMAND}{key}")),
                link: None,
                number: None,
                question: None,
                release: Some(key.clone()),
            })
        });
        let at = shown
            .inbox
            .iter()
            .position(|item| item.kind == NextKind::NewRelease)
            .unwrap_or(shown.inbox.len());
        shown.inbox.splice(at..at, lines);
        shown
    }

    /// The current version, when one is marked.
    pub fn current(&self) -> Option<&ReleaseVersion> {
        self.versions
            .iter()
            .find(|view| view.current)
            .map(|view| &view.version)
    }

    /// Whether `version` is one the chair shows only with its switch: an archived one. A version
    /// that is not among [`versions`](Self::versions), or whose state cannot be read, is shown.
    fn withheld(&self, version: &ReleaseVersion) -> bool {
        self.versions
            .iter()
            .find(|view| &view.version == version)
            .is_some_and(|view| matches!(view.state, VersionState::Archived(_)))
    }

    /// Where `release` stands among [`versions`](Self::versions), which are in the one order;
    /// no release, or one not among them, stands after them all.
    #[must_use]
    pub fn place(&self, release: Option<&ReleaseVersion>) -> usize {
        self.versions
            .iter()
            .position(|view| Some(&view.version) == release)
            .unwrap_or(usize::MAX)
    }

    /// The archived versions among [`versions`](Self::versions).
    pub fn archived_versions(&self) -> Vec<ReleaseVersion> {
        self.versions
            .iter()
            .filter(|view| matches!(view.state, VersionState::Archived(_)))
            .map(|view| view.version.clone())
            .collect()
    }

    /// The state as the Epics pane lists it under `switches` (design D30): every open epic and
    /// every closed one of the active versions, each epic of an archived version only with
    /// `switches.archived` (its closed epics being `archived_closed`, read when that was first
    /// asked), and with `switches.only_current` only the current version's, which wins over the
    /// other. An epic of no version shows, marked, unless only the current version does. They are
    /// grouped by release, in the one order, and by issue within one.
    #[must_use]
    pub fn listed(&self, switches: Switches, archived_closed: &[ClosedEpic]) -> Self {
        let mut shown = self.clone();
        let archived = if switches.archived {
            archived_closed
        } else {
            &[]
        };
        let mut epics: Vec<EpicView> = self.epics.clone();
        for closed in self.closed.iter().chain(archived) {
            if epics.iter().all(|epic| epic.number != closed.id) {
                epics.push(EpicView::closed(closed));
            }
        }
        epics.retain(|epic| {
            if switches.only_current {
                self.current().is_some() && epic.release.as_ref() == self.current()
            } else {
                switches.archived || epic.release.as_ref().is_none_or(|v| !self.withheld(v))
            }
        });
        epics.sort_by_key(|epic| (self.place(epic.release.as_ref()), epic.number));
        shown.epics = epics;
        shown
    }

    /// The questions in the inbox: what the tab bar counts beside the project's name.
    pub fn questions(&self) -> usize {
        self.inbox
            .iter()
            .filter(|item| item.question.is_some())
            .count()
    }

    /// The state with the questions of archived versions, `archived`, left out of Waiting on You
    /// and of the Bookkeeper's waiting list (design D36). They stay open on the board.
    #[must_use]
    pub fn without_archived(&self, archived: &BTreeSet<TicketId>) -> Self {
        let mut shown = self.without(archived);
        shown
            .bookkeeper
            .questions
            .retain(|question| !archived.contains(&question.number));
        shown
    }

    /// The state with the questions of `hidden` taken out of the inbox: the ones whose ruling is
    /// waiting to be written, or was written since this was read.
    #[must_use]
    pub fn without(&self, hidden: &BTreeSet<TicketId>) -> Self {
        let mut shown = self.clone();
        shown.inbox.retain(|item| {
            item.question.is_none() || item.number.is_none_or(|number| !hidden.contains(&number))
        });
        shown
    }
}

/// One thing that waits on the Engineer: an item of the hub's Next for you list.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InboxItem {
    /// What it is.
    pub kind: NextKind,
    /// What it is, in a line: `Question #285: …`, `Sign epic #224: …`.
    pub title: String,
    /// The tasks it holds back.
    pub blocks: u32,
    /// How to do it, in a sentence or two.
    pub how: String,
    /// The command that does it by hand, run as written; none when no command does.
    pub command: Option<String>,
    /// Where a person opens it; none when the board gave no link.
    pub link: Option<String>,
    /// The issue it is about: the question to rule or the epic to sign.
    pub number: Option<TicketId>,
    /// The question in full, for a question, a door or a failed phase's question.
    pub question: Option<QuestionView>,
    /// The key of the release the line is about (0.6.6 D35), which its title names as shown
    /// (D9): a release's phase due, its Ready to Sign line and its number line; none for any
    /// other. What needs the key (`R`, Enter, the cursor's wait after New Release) reads it here,
    /// never from the title.
    #[serde(default)]
    pub release: Option<ReleaseVersion>,
}

impl InboxItem {
    /// New Release, the last line of Waiting on You (0.6.6 D33): Enter on it, or `N`, makes a
    /// release labelled New Release, its Understanding due. It waits on no one.
    pub fn new_release() -> Self {
        Self {
            kind: NextKind::NewRelease,
            title: "New Release".to_owned(),
            blocks: 0,
            how: "Makes a release labelled New Release, its Understanding due, or hands back the \
                  one not archived; then Enter on its Understanding line opens it."
                .to_owned(),
            command: Some(NEW_RELEASE_COMMAND.to_owned()),
            link: None,
            number: None,
            question: None,
            release: None,
        }
    }

    /// Whether the answer box can rule it: it is a question.
    pub fn answerable(&self) -> bool {
        self.question.is_some() && self.number.is_some()
    }
}

/// A question in full.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QuestionView {
    /// The whole question, without the `Raised on` line.
    pub text: String,
    /// The issue it was raised on, when its body says.
    pub raised_on: Option<TicketId>,
    /// Whether it was raised as a door, a one-way decision.
    pub door: bool,
    /// The answer it proposes, which the answer box starts with; none when it proposes none. An
    /// escalated question proposes the escalation's recommended answer (design 0.6.2, D19).
    pub proposal: Option<String>,
    /// Its escalation to the Engineer, when it was escalated (design 0.6.2, D13 and D19).
    pub escalation: Option<EscalationView>,
    /// The waiting tickets that name it among what they wait on, lowest first.
    pub holds: Vec<TicketId>,
}

/// Who escalated a question to the Engineer and why, as the chair shows it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EscalationView {
    /// Who escalated it: a Bookkeeper's instance, or `zaf`.
    pub by: String,
    /// Why it was escalated.
    pub reason: String,
}

/// The questions that wait on the Bookkeeper while it is on, and when its next batch is due
/// (design 0.6.2, D19): what [`ChairState`] shows apart from what waits on the Engineer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BookkeeperView {
    /// The questions that wait on the Bookkeeper, lowest first.
    pub questions: Vec<WaitingQuestion>,
    /// What the batch rule says about the next batch.
    pub due: BatchDue,
    /// Whether a Bookkeeper runs now, with the batch it holds.
    pub running: bool,
    /// Whether `[bookkeeper] enabled` is on for this project.
    pub enabled: bool,
    /// Whether the Bookkeeper's last run failed.
    pub failed: bool,
}

impl Default for BookkeeperView {
    /// The Bookkeeper off, or nothing known of it: nothing waits on it.
    fn default() -> Self {
        Self {
            questions: Vec::new(),
            due: BatchDue::Nothing,
            running: false,
            enabled: false,
            failed: false,
        }
    }
}

/// A question that waits on the Bookkeeper.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WaitingQuestion {
    /// Its issue number.
    pub number: TicketId,
    /// Its first line that holds words.
    pub headline: String,
}

impl QuestionView {
    /// Its first line that holds words.
    pub fn headline(&self) -> &str {
        self.text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default()
    }
}

/// What kind of trouble a problem is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TroubleKind {
    /// The project cannot run: a manifest, a token, a board, stale profiles, a folder gone.
    Project(ProblemKind),
    /// A claim held by an instance that has ended.
    Orphaned,
    /// A phase that got nowhere, waiting on its question.
    FailedPhase,
    /// A task the spawner skips or can never start.
    Task(TaskTrouble),
}

/// Why the spawner skips a task, or can never start it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TaskTrouble {
    /// The board lists it ready, but its body does not follow the task template.
    Unparsed,
    /// It is on a blocker cycle: it waits, through its blockers, on itself.
    Cycle,
    /// It names a blocker that never closes: not an issue, or closed as not planned.
    DeadBlocker,
}

/// One thing that is wrong.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProblemItem {
    /// What kind it is.
    pub kind: TroubleKind,
    /// The ticket it is about, when it is about one.
    pub ticket: Option<TicketId>,
    /// The question to rule, for a failed phase.
    pub question: Option<TicketId>,
    /// What is wrong, in one line.
    pub headline: String,
    /// What is wrong and what happens next, in plain words.
    pub detail: String,
    /// The command that fixes it, as a person runs it; none when no command does.
    pub fix: Option<String>,
    /// The zaf verb the chair runs to fix it, when one does (R3): never parsed from `fix`.
    pub verb: Option<FixVerb>,
    /// The waiting tickets it holds back.
    pub holds: usize,
}

/// What runs now and what is due.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NowView {
    /// The instances running now.
    pub running: Vec<RunningLine>,
    /// The tasks that may start, where the core places them when it does.
    pub ready: usize,
    /// The tasks that wait on a ticket or a question.
    pub waiting: usize,
    /// The releases whose objectives or design are due, oldest first.
    pub due: Vec<ReleaseDue>,
    /// Whether the project's scheduler runs; none when it could not be told.
    pub watch: Option<WatchView>,
    /// The build's last start, from its record; none when no start wrote one.
    #[serde(default)]
    pub start: Option<StartView>,
    /// The slots and how many are in use; none when they could not be told.
    pub slots: Option<SlotsView>,
    /// Where the slots value comes from, as `default` or the layer file's path relative to the
    /// project (release 0.6.3, D50); none until read.
    pub slots_source: Option<String>,
    /// The guard as `zaf guard` last wrote it; none when it never ran.
    pub guard: Option<GuardView>,
    /// The machine's budget and its use, read by the chair beside the project; none until read.
    pub budget: Option<BudgetView>,
}

/// The slots: `[spawn] slots` and how many are in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SlotsView {
    /// The manifest's `[spawn] slots`.
    pub total: u32,
    /// How many hold an instance or a live model run.
    pub in_use: u32,
}

/// The guard as `zaf guard` last wrote it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GuardView {
    /// Its line as `zaf status` prints it: `green 12% ($30 of $250)`, `no budget set`.
    pub line: String,
    /// Whether it holds the spawner back: past its first threshold.
    pub tight: bool,
}

/// The machine's budget and the units its live instances use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BudgetView {
    /// The units in use: every live instance's memory, summed.
    pub in_use: crate::domain::Units,
    /// The zaf home's `[spawn] budget`; none is no machine cap.
    pub units: Option<u32>,
}

/// An instance that runs now.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunningLine {
    /// The ticket it is named by: its task, else its epic; none when neither could be told.
    pub ticket: Option<TicketId>,
    /// That ticket's title, when the board holds it.
    pub title: Option<String>,
    /// The instance, as `<role> instance <n> on #<epic>`.
    pub instance: String,
    /// Its task's Team Phase, when it could be read.
    pub phase: Option<String>,
    /// Seconds since it started.
    pub run_seconds: Option<u64>,
    /// The word of its last reported tool call.
    pub doing: Option<String>,
}

/// A release whose objectives or design are due.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReleaseDue {
    /// The release's key.
    pub version: ReleaseVersion,
    /// What the Engineer reads (0.6.6 D9).
    #[serde(default)]
    pub shown: String,
    /// The phase due: `objectives` or `design`.
    pub phase: String,
    /// The command that runs it by hand.
    pub command: String,
}

/// Where a build's start is, or how it ended (0.6.5 design D2).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StartView {
    /// The step it is at, or was at when it ended, as the start says it.
    pub step: String,
    /// How it stands.
    pub outcome: StartOutcome,
}

/// How a start stands.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum StartOutcome {
    /// It runs at its step.
    Running,
    /// The build is up.
    Up,
    /// It was refused, or died, and says why.
    Refused {
        /// Why, in the start's words.
        why: String,
        /// The failing tests it names.
        failing: Vec<String>,
    },
}

/// Whether the project's scheduler (`zaf spawn --watch`) runs.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WatchView {
    /// Whether it runs now.
    pub running: bool,
    /// The process its lock names, while it runs: what the chair's `B` sends SIGTERM to.
    pub pid: Option<u32>,
    /// The version it builds, while it runs.
    pub version: Option<ReleaseVersion>,
    /// How the scheduler that no longer runs ended; none while one runs, and when none has run.
    #[serde(default)]
    pub end: Option<crate::app::hub::state::WatchEnd>,
}

/// An open epic and a square for each of its tickets.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EpicView {
    /// Its issue.
    pub number: TicketId,
    /// Its title, whole.
    pub title: String,
    /// Where it stands.
    pub stage: EpicStage,
    /// Whether its plan was posted and its filing mark was not: the filing stopped part way.
    pub half_filed: bool,
    /// The version its body's `Release:` line names.
    pub release: Option<ReleaseVersion>,
    /// Its tickets done.
    pub done: u32,
    /// Its tickets that count, done ones included.
    pub total: u32,
    /// The first question open on the epic itself.
    pub question: Option<TicketId>,
    /// Why its planning is held, in the hold's own words; none when it is not held.
    pub hold: Option<String>,
    /// What clears that hold; none when it is not held.
    pub hold_way_out: Option<String>,
    /// One square per ticket that counts, in id order.
    pub squares: Vec<Square>,
    /// Whether it is closed on the board: only its number, title and version were read.
    pub closed: bool,
}

impl EpicView {
    /// The row of a closed epic: finished, with no ticket read.
    pub fn closed(epic: &ClosedEpic) -> Self {
        Self {
            number: epic.id,
            title: printable(&epic.title),
            stage: EpicStage::Done,
            half_filed: false,
            release: Some(ReleaseVersion::from(printable(epic.version.as_str()))),
            done: 0,
            total: 0,
            question: None,
            hold: None,
            hold_way_out: None,
            squares: Vec::new(),
            closed: true,
        }
    }

    /// The version it is of as the pane words it: the version, or `no version`.
    pub fn version_text(&self) -> String {
        self.release
            .as_ref()
            .map_or_else(|| "no version".to_owned(), ToString::to_string)
    }

    /// The stage as the chair words it: `half filed` while the filing is unfinished, else the
    /// epic's stage.
    pub fn stage_text(&self) -> String {
        if self.half_filed {
            "half filed".to_owned()
        } else {
            self.stage.to_string()
        }
    }

    /// The way on for a half-filed epic; none for any other.
    pub fn way_on(&self) -> Option<String> {
        self.half_filed.then(|| {
            format!(
                "the tick finishes it, or `zaf plan file {}` with empty stdin",
                self.number.get()
            )
        })
    }
}

/// A ticket as its square shows it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Square {
    /// The ticket.
    pub ticket: TicketId,
    /// Its title.
    pub title: String,
    /// Its state.
    pub state: SquareState,
    /// The phase it is in, by name; none when done, not placed, or every phase has ended.
    pub phase: Option<String>,
    /// The tickets its `Blocked by:` line names.
    pub blocked_by: Vec<TicketId>,
    /// The first question open on it.
    pub question: Option<TicketId>,
    /// What the core says it waits on; empty when it does not wait or is not placed.
    pub waits: Vec<WaitState>,
    /// The phases of its type that have ended.
    pub phases_done: u32,
    /// All the phases of its type; `0` for a ticket the core does not place.
    pub phases_total: u32,
    /// Its pull request, once one is recorded, and where a person opens it.
    pub pull_request: Option<(u64, Option<String>)>,
    /// What its runs cost, as the ledger held them at the read; none when no run named it.
    pub cost: Option<TicketCost>,
}

/// The state a square shows: each has a symbol as well as a colour where it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SquareState {
    /// Done.
    Done,
    /// A phase run of it is live.
    Running,
    /// A question open on it waits on the Engineer.
    Question,
    /// It is claimed by an instance that has ended.
    Failed,
    /// Nothing holds it: it starts when a slot frees, or at the next tick.
    Ready,
    /// It waits on another ticket, its epic or a check.
    Waiting,
}

impl SquareState {
    /// The state in plain words.
    pub fn word(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Running => "running",
            Self::Question => "waits on you",
            Self::Failed => "orphaned",
            Self::Ready => "ready",
            Self::Waiting => "waiting",
        }
    }
}

/// What the chair writes: a ruling once its time to be taken back has passed, a fix at once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChairAction {
    /// A ruling on a question.
    Rule(Ruling),
    /// A problem's fix: a zaf verb run in the project.
    Fix(Fix),
    /// The Engineer's signature on an epic, once its time to be taken back has passed.
    Sign(Signing),
}

impl ChairAction {
    /// The question it rules, for the inbox to hide while it waits.
    pub fn question(&self) -> Option<TicketId> {
        match self {
            Self::Rule(ruling) => Some(ruling.question),
            Self::Fix(_) | Self::Sign(_) => None,
        }
    }

    /// The epic it signs, for the chair to show as signing while it waits.
    pub fn signs(&self) -> Option<TicketId> {
        match self {
            Self::Sign(signing) => Some(signing.epic),
            Self::Rule(_) | Self::Fix(_) => None,
        }
    }

    /// The project it changes.
    pub fn root(&self) -> &Path {
        match self {
            Self::Rule(ruling) => &ruling.root,
            Self::Fix(fix) => &fix.root,
            Self::Sign(signing) => &signing.root,
        }
    }

    /// What it does, in a few words: `#285 ruled`; the last signature of a release names it as
    /// `state` shows it (0.6.6 D9) and what follows ([`ChairState::after_signing`]).
    pub fn done_words(&self, state: Option<&ChairState>) -> String {
        match self {
            Self::Rule(ruling) => format!("{} ruled", ruling.question),
            Self::Fix(fix) => format!("zaf {} runs", fix.args().join(" ")),
            Self::Sign(Signing {
                epic,
                version: Some(version),
                last: true,
                ..
            }) => {
                let (name, next) = signed_release(state, version);
                format!("epic {epic} signed, the last of {name}: then {next}")
            }
            Self::Sign(signing) => format!("epic {} signed", signing.epic),
        }
    }

    /// What taking it back did, in a few words: `#285 is back in your inbox`.
    pub fn undone_words(&self) -> String {
        match self {
            Self::Rule(ruling) => format!("{} is back in your inbox", ruling.question),
            Self::Fix(fix) => format!("zaf {} taken back", fix.args().join(" ")),
            Self::Sign(signing) => format!("epic {} not signed", signing.epic),
        }
    }
}

/// The Engineer's signature on an epic of a project, as `zaf epic sign` writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signing {
    /// The project's root.
    pub root: PathBuf,
    /// The epic.
    pub epic: TicketId,
    /// The version its `Release:` line names.
    pub version: Option<ReleaseVersion>,
    /// Whether it is the last unsigned epic of that version, so the build may start once it is
    /// signed.
    pub last: bool,
}

/// A problem's fix the chair runs itself (R3): a [`FixVerb`] the hub named, whose arguments are
/// fixed in zaf, run in the project's root. Nothing a board or a file wrote is ever run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    /// The project's root: the folder it runs in.
    pub root: PathBuf,
    /// The verb.
    pub verb: FixVerb,
    /// The fix as the problem shows it, for what the chair says.
    pub command: FixCommand,
}

impl Fix {
    /// `verb` for the project at `root`, said as `command`.
    pub fn new(root: PathBuf, verb: FixVerb, command: &str) -> Self {
        Self {
            root,
            verb,
            command: FixCommand::from(command),
        }
    }

    /// Its arguments after `zaf`.
    pub fn args(&self) -> &'static [&'static str] {
        self.verb.args()
    }
}

/// The Engineer's ruling on a question of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ruling {
    /// The project's root.
    pub root: PathBuf,
    /// The question.
    pub question: TicketId,
    /// The ruling.
    pub answer: RulingText,
}

impl Ruling {
    /// A ruling on `question` of the project at `root`; one with no words is refused with the
    /// refusal `zaf board ruling` gives. The text is sent as written: it never passed a shell.
    pub fn new(root: PathBuf, question: TicketId, answer: &str) -> Result<Self, TypedRulingError> {
        check_typed_ruling(answer, true)?;
        Ok(Self {
            root,
            question,
            answer: RulingText::from(answer.trim()),
        })
    }
}

/// What writes the chair's actions: the app paths of the verbs that make them.
pub trait ChairActions: Send + Sync {
    /// Records `ruling` as `zaf board ruling` does: the question closes and the task it held is
    /// handed back, now ready, when there was one. A question that is no longer open is refused.
    fn rule(&self, ruling: &Ruling) -> Result<Option<TicketId>, Failure>;

    /// Runs `fix` as the Engineer would at a shell, with nothing to read from; what it printed
    /// last when it ran, or why it did not.
    fn fix(&self, fix: &Fix) -> Result<String, Failure>;

    /// Signs the epic as `zaf epic sign` does, refused inside an instance: true when it is signed
    /// now, false when its signature already held its body.
    fn sign(&self, signing: &Signing) -> Result<bool, Failure>;

    /// Signs a version's epics as they read when the box asked (`version.sign`), refused inside an
    /// instance. The default says it cannot, an answer every caller can live with.
    fn sign_version(&self, signing: &VersionSigning) -> Result<VersionSigned, Failure> {
        let _ = signing;
        Err(Failure::Failed(
            "this chair cannot sign a version".to_owned(),
        ))
    }

    /// Gives a release its number as `give_number` does, refused inside an instance: the release
    /// as shown. The default says it cannot.
    fn give_number(&self, giving: &NumberGiving) -> Result<String, Failure> {
        let _ = giving;
        Err(Failure::Failed(
            "this chair cannot give a number".to_owned(),
        ))
    }

    /// Gives a release the label typed as `rename` does (0.6.6 D35), refused inside an instance:
    /// the release as shown now (D9). The default says it cannot.
    fn rename(&self, renaming: &Renaming) -> Result<String, Failure> {
        let _ = renaming;
        Err(Failure::Failed(
            "this chair cannot rename a release".to_owned(),
        ))
    }

    /// Makes a New Release in the project at `root` as `new_release` does (0.6.6 D32, D33),
    /// refused inside an instance: its key, or the key of the one not archived. The default says
    /// it cannot.
    fn new_release(&self, root: &Path) -> Result<NewRelease, Failure> {
        let _ = root;
        Err(Failure::Failed(
            "this chair cannot make a release".to_owned(),
        ))
    }
}

/// The Engineer's yes to signing a version: each epic with the hash of the text the box asked on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionSigning {
    /// The project's root.
    pub root: PathBuf,
    /// The version.
    pub version: ReleaseVersion,
    /// Each epic as it read when the box asked.
    pub shown: Vec<ShownEpic>,
}

/// The number typed into the number box for a release whose epics are all signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberGiving {
    /// The project's root.
    pub root: PathBuf,
    /// The release's key.
    pub version: ReleaseVersion,
    /// The number as typed.
    pub number: String,
}

/// The label typed into the rename box for a release (0.6.6 D35).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Renaming {
    /// The project's root.
    pub root: PathBuf,
    /// The release's key.
    pub version: ReleaseVersion,
    /// The label as typed.
    pub label: String,
}

/// How writing an action went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The question is ruled; `ready` is the task it held, now ready.
    Ruled {
        /// The question.
        question: TicketId,
        /// The task it held, now ready.
        ready: Option<TicketId>,
    },
    /// The board refused it and nothing changed.
    Refused {
        /// The question.
        question: TicketId,
        /// Why, in plain words.
        why: String,
    },
    /// A backend failed.
    Failed {
        /// The question.
        question: TicketId,
        /// Why, in plain words.
        why: String,
    },
    /// A fix ran and exited 0.
    Fixed {
        /// The fix.
        command: FixCommand,
        /// Its last line of output, when it printed one.
        said: String,
    },
    /// A fix did not run, or exited with an error.
    NotFixed {
        /// The fix.
        command: FixCommand,
        /// Why, in plain words.
        why: String,
    },
    /// The epic is signed, now or before.
    Signed {
        /// The epic.
        epic: TicketId,
        /// Whether its signature already held its body, so nothing was written.
        already: bool,
        /// The version whose last unsigned epic it was: its build may start.
        builds: Option<ReleaseVersion>,
    },
    /// The epic was not signed: refused inside an instance, not an open epic, or a backend.
    NotSigned {
        /// The epic.
        epic: TicketId,
        /// Why, in plain words.
        why: String,
    },
}

impl Outcome {
    /// `action` was not written, for `why`: a ruling failed, a fix not run, an epic not signed.
    pub fn failed(action: &ChairAction, why: String) -> Self {
        match action {
            ChairAction::Rule(ruling) => Self::Failed {
                question: ruling.question,
                why,
            },
            ChairAction::Fix(fix) => Self::NotFixed {
                command: fix.command.clone(),
                why,
            },
            ChairAction::Sign(signing) => Self::NotSigned {
                epic: signing.epic,
                why,
            },
        }
    }

    /// Whether the action was written.
    pub fn written(&self) -> bool {
        matches!(
            self,
            Self::Ruled { .. } | Self::Fixed { .. } | Self::Signed { .. }
        )
    }

    /// The question it was about, for a ruling.
    pub fn question(&self) -> Option<TicketId> {
        match self {
            Self::Ruled { question, .. }
            | Self::Refused { question, .. }
            | Self::Failed { question, .. } => Some(*question),
            Self::Fixed { .. }
            | Self::NotFixed { .. }
            | Self::Signed { .. }
            | Self::NotSigned { .. } => None,
        }
    }

    /// What happened, in one line: `#285 ruled; #273 ready`, or why it was not.
    pub fn line(&self) -> String {
        self.line_in(None)
    }

    /// [`line`](Self::line), a release named as `state` shows it (0.6.6 D9): the last epic of a
    /// release signed says what follows ([`ChairState::after_signing`]). Before a read, the key
    /// and the build.
    pub fn line_in(&self, state: Option<&ChairState>) -> String {
        match self {
            Self::Ruled {
                question,
                ready: Some(task),
            } => format!("{question} ruled; {task} ready"),
            Self::Ruled {
                question,
                ready: None,
            } => format!("{question} ruled"),
            Self::Refused { question, why } | Self::Failed { question, why } => {
                format!("{question} was not ruled: {why}")
            }
            Self::Fixed { command, said } if said.is_empty() => format!("{command} ran"),
            Self::Fixed { command, said } => format!("{command} ran: {said}"),
            Self::NotFixed { command, why } => format!("{command} failed: {why}"),
            Self::Signed {
                epic,
                already: true,
                ..
            } => format!("epic {epic} was already signed"),
            Self::Signed {
                epic,
                builds: Some(version),
                ..
            } => {
                let (name, next) = signed_release(state, version);
                format!("epic {epic} signed; every epic of {name} is signed: {next}")
            }
            Self::Signed { epic, .. } => format!("epic {epic} signed; zaf plans its tickets"),
            Self::NotSigned { epic, why } => format!("epic {epic} was not signed: {why}"),
        }
    }
}

/// Writes `action` through `actions`, as [`commit`] does, and says a panic on the way as a failed
/// write: the thread that writes goes on with the next action.
pub fn commit_guarded(actions: &dyn ChairActions, action: &ChairAction) -> Outcome {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| commit(actions, action)))
        .unwrap_or_else(|_| {
            Outcome::failed(
                action,
                "zaf failed while writing it: the chair's log says why, the board what was \
                 written"
                    .to_owned(),
            )
        })
}

/// Writes `action` through `actions`.
pub fn commit(actions: &dyn ChairActions, action: &ChairAction) -> Outcome {
    match action {
        ChairAction::Rule(ruling) => match actions.rule(ruling) {
            Ok(ready) => Outcome::Ruled {
                question: ruling.question,
                ready,
            },
            Err(Failure::Refused(why)) => Outcome::Refused {
                question: ruling.question,
                why: printable(&why),
            },
            Err(Failure::Failed(why)) => Outcome::Failed {
                question: ruling.question,
                why: printable(&why),
            },
        },
        ChairAction::Fix(fix) => match actions.fix(fix) {
            Ok(said) => Outcome::Fixed {
                command: fix.command.clone(),
                said: printable(&said),
            },
            Err(Failure::Refused(why) | Failure::Failed(why)) => Outcome::NotFixed {
                command: fix.command.clone(),
                why: printable(&why),
            },
        },
        ChairAction::Sign(signing) => match actions.sign(signing) {
            Ok(signed) => Outcome::Signed {
                epic: signing.epic,
                already: !signed,
                builds: signing.version.clone().filter(|_| signing.last && signed),
            },
            Err(Failure::Refused(why) | Failure::Failed(why)) => Outcome::NotSigned {
                epic: signing.epic,
                why: printable(&why),
            },
        },
    }
}

#[cfg(test)]
mod tests;
