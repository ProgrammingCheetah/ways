//! A project's state for the chair's tests: ways on 2026-11-19, shortened.

use std::path::PathBuf;
use std::time::Instant;

use super::model::{Chair, Project};
use super::theme::Theme;
use crate::app::chair::gatherer::GatherEvent;
use crate::app::chair::{
    BookkeeperView, ChairState, EpicView, InboxItem, NowView, ProblemItem, QuestionView,
    ReleaseDue, ReleaseRow, ReleaseVersion, RunningLine, SlotsView, Square, SquareState,
    TroubleKind, WatchView,
};
use crate::app::hub::next::NextKind;
use crate::app::hub::state::{FixVerb, ProblemKind, TicketCost, WaitKind, WaitState};
use crate::app::plan::show::{PlanView, ViewKind, ViewNode};
use crate::domain::plan::{Measures, Name, NodeId, NodeKind, Order};
use crate::domain::{EpicStage, TicketId};
use crate::manifest::ProjectName;

/// The root of the test project.
pub fn root() -> PathBuf {
    PathBuf::from("/srv/ways")
}

fn ask(
    number: u64,
    on: u64,
    blocks: u32,
    text: &str,
    proposal: Option<&str>,
    holds: &[u64],
) -> InboxItem {
    InboxItem {
        kind: NextKind::Question,
        title: format!("Question #{number}: {text}"),
        blocks,
        how: "Rule it.".to_owned(),
        command: Some(format!(
            "cd /srv/ways && zaf board ruling {number} '<ruling>'"
        )),
        link: None,
        number: Some(TicketId::from(number)),
        question: Some(QuestionView {
            text: text.to_owned(),
            raised_on: Some(TicketId::from(on)),
            door: false,
            proposal: proposal.map(str::to_owned),
            escalation: None,
            holds: holds.iter().copied().map(TicketId::from).collect(),
        }),
        release: None,
    }
}

/// A square of `ticket` in `state`, titled after it, with nothing else known.
pub fn square(ticket: u64, state: SquareState) -> Square {
    Square {
        ticket: TicketId::from(ticket),
        title: format!("Ticket {ticket}"),
        state,
        phase: None,
        blocked_by: Vec::new(),
        question: None,
        waits: Vec::new(),
        phases_done: 0,
        phases_total: 0,
        pull_request: None,
        cost: None,
    }
}

/// What a square waits on, as the core names it.
pub fn wait(on: WaitKind, number: u64) -> WaitState {
    WaitState {
        on,
        number: Some(number),
        commit: None,
    }
}

/// The squares of epic #224: #230 orphaned; #233 and #240 under it, #240 under #233 too; #234
/// held by question #285; #235 done; #241 ready; #243 running its implement phase.
fn squares_224() -> Vec<Square> {
    let blocked = |ticket: u64, state, by: &[u64]| Square {
        blocked_by: by.iter().copied().map(TicketId::from).collect(),
        phases_total: 4,
        ..square(ticket, state)
    };
    vec![
        square(230, SquareState::Failed),
        Square {
            waits: vec![wait(WaitKind::Ticket, 230)],
            phase: Some("implement".to_owned()),
            ..blocked(233, SquareState::Waiting, &[230])
        },
        Square {
            waits: vec![wait(WaitKind::Question, 285)],
            question: Some(TicketId::from(285)),
            ..blocked(234, SquareState::Question, &[230])
        },
        Square {
            phases_done: 4,
            phases_total: 4,
            ..square(235, SquareState::Done)
        },
        Square {
            waits: vec![wait(WaitKind::Ticket, 233)],
            ..blocked(240, SquareState::Waiting, &[233, 230])
        },
        Square {
            phase: Some("implement".to_owned()),
            phases_total: 4,
            ..square(241, SquareState::Ready)
        },
        Square {
            phase: Some("implement".to_owned()),
            phases_total: 4,
            pull_request: Some((337, Some("https://forge.invalid/pulls/337".to_owned()))),
            cost: Some(TicketCost {
                tokens: 1_250_000,
                seconds: 725,
            }),
            ..square(243, SquareState::Running)
        },
    ]
}

/// The ways project: two questions and a due design in the inbox, an orphaned claim and stale
/// profiles, one instance running, two epics.
pub fn ways() -> ChairState {
    ChairState {
        project: ProjectName::from("ways"),
        root: root(),
        gathered_at: humantime::parse_rfc3339("2026-11-19T03:00:00Z").expect("time"),
        reason: None,
        inbox: vec![
            ask(
                285,
                228,
                2,
                "With no terminal, should zaf update change nothing after printing its plan?",
                Some("Change nothing: print the plan and exit."),
                &[234, 240],
            ),
            ask(
                278,
                235,
                1,
                "May this task add a tag listing to the Vcs port?",
                None,
                &[],
            ),
            InboxItem {
                kind: NextKind::Phase,
                title: "Release 0.5.3: its design is due".to_owned(),
                blocks: 0,
                how: "Run the phase.".to_owned(),
                command: Some("cd /srv/ways && zaf begin --version 0.5.3".to_owned()),
                link: None,
                number: None,
                question: None,
                release: Some(ReleaseVersion::from("0.5.3")),
            },
        ],
        problems: vec![
            ProblemItem {
                kind: TroubleKind::Project(ProblemKind::Profile),
                ticket: None,
                question: None,
                headline: "profiles lean and build are older than the manifest".to_owned(),
                detail: "profiles lean and build are older than the manifest".to_owned(),
                fix: Some("cd /srv/ways && zaf profile init".to_owned()),
                verb: Some(FixVerb::ProfileInit),
                holds: 0,
            },
            ProblemItem {
                kind: TroubleKind::Orphaned,
                ticket: Some(TicketId::from(230)),
                question: None,
                headline: "#230 orphaned".to_owned(),
                detail: "#230 is still claimed by team instance 3 on #224.".to_owned(),
                fix: None,
                verb: None,
                holds: 1,
            },
        ],
        now: NowView {
            running: vec![RunningLine {
                ticket: Some(TicketId::from(243)),
                title: Some("setup plan before writing".to_owned()),
                instance: "team instance 1 on #224".to_owned(),
                phase: Some("implement".to_owned()),
                run_seconds: Some(95),
                doing: Some("testing".to_owned()),
            }],
            ready: 1,
            waiting: 2,
            due: vec![ReleaseDue {
                version: ReleaseVersion::from("0.5.3"),
                shown: "0.5.3".to_owned(),
                phase: "design".to_owned(),
                command: "zaf begin --version 0.5.3".to_owned(),
            }],
            start: None,
            watch: Some(WatchView {
                end: None,
                running: true,
                pid: Some(4242),
                version: Some(ReleaseVersion::from("0.5.2")),
            }),
            slots: Some(SlotsView {
                total: 4,
                in_use: 1,
            }),
            slots_source: None,
            guard: None,
            budget: None,
        },
        epics: vec![
            EpicView {
                number: TicketId::from(224),
                title: "the screens and setup".to_owned(),
                stage: EpicStage::Challenged,
                half_filed: false,
                release: Some(ReleaseVersion::from("0.5.2")),
                done: 1,
                total: 7,
                question: None,
                hold: None,
                hold_way_out: None,
                squares: squares_224(),
                closed: false,
            },
            EpicView {
                number: TicketId::from(226),
                title: "begin and the build start".to_owned(),
                stage: EpicStage::Planned,
                half_filed: false,
                release: Some(ReleaseVersion::from("0.5.2")),
                done: 1,
                total: 2,
                question: None,
                hold: None,
                hold_way_out: None,
                squares: vec![
                    square(255, SquareState::Done),
                    square(257, SquareState::Ready),
                ],
                closed: false,
            },
        ],
        versions: Vec::new(),
        releases: Vec::new(),
        closed: Vec::new(),
        bookkeeper: BookkeeperView::default(),
    }
}

/// The key of Steadier build, a release labelled before it has a number (0.6.6 D9).
pub const STEADIER: &str = "01a3185c-5000-7bab-abab-abababababab";

/// A row of Releases for `key`, read as `name`: its number the first word of `name` when that is
/// one.
pub fn release_row(key: &str, name: &str, unnumbered: bool) -> ReleaseRow {
    ReleaseRow {
        key: ReleaseVersion::from(key),
        name: name.to_owned(),
        label: None,
        out: false,
        active: true,
        standing: "build".to_owned(),
        folder: Some(format!(".teams/releases/{key}")),
        current: false,
        unnumbered,
        number: name
            .split(' ')
            .next()
            .filter(|first| first.starts_with(|c: char| c.is_ascii_digit()))
            .map(str::to_owned),
    }
}

/// ways with both epics of Steadier build, which has no number, its design due, and Releases
/// listing it by its label beside 0.5.3, a release numbered before labels.
pub fn steadier() -> ChairState {
    let mut state = ways();
    let key = ReleaseVersion::from(STEADIER);
    for epic in &mut state.epics {
        epic.release = Some(key.clone());
    }
    for item in &mut state.inbox {
        if item.kind == NextKind::Phase {
            item.title = "Release Steadier build: its design is due".to_owned();
            item.command = Some(format!("cd /srv/ways && zaf begin --version {STEADIER}"));
            item.release = Some(key.clone());
        }
    }
    state.now.due = vec![ReleaseDue {
        version: key.clone(),
        shown: "Steadier build".to_owned(),
        phase: "design".to_owned(),
        command: format!("zaf begin --version {STEADIER}"),
    }];
    state.releases = vec![
        release_row(STEADIER, "Steadier build", true),
        release_row("0.5.3", "0.5.3", false),
    ];
    state
}

/// The chair over ways, read, in a terminal of `size`.
pub fn chair(size: (u16, u16)) -> Chair {
    let project = Project::new(ProjectName::from("ways"), root());
    let mut chair = Chair::new(project, Theme::new(true), size);
    chair.gathered(GatherEvent::Gathered(Box::new(ways())));
    chair
}

/// A moment to count from.
pub fn start() -> Instant {
    Instant::now()
}

/// A node of a view: held by `ticket`, titled `title`.
pub fn node(id: &str, ticket: u64, title: &str, kind: NodeKind) -> ViewNode {
    ViewNode {
        id: NodeId::from(id),
        ticket: Some(TicketId::from(ticket)),
        title: title.to_owned(),
        kind,
    }
}

/// A wait of `to` on `from`, on `name`.
pub fn order(from: &str, to: &str, name: &str) -> Order {
    Order::new(
        NodeId::from(from),
        NodeId::from(to),
        Name::from(name),
        crate::domain::plan::WaitKind::Name,
    )
}

/// Fixture 12's epic as its plan record wrote it, before optimising: A, B, C and D, no ticket
/// holding any, D waiting on C's name.
pub fn fixture_12_before() -> PlanView {
    let ids = |names: &[&str]| names.iter().map(|id| NodeId::from(*id)).collect::<Vec<_>>();
    let planned = |id: &str, title: &str| ViewNode {
        id: NodeId::from(id),
        ticket: None,
        title: title.to_owned(),
        kind: NodeKind::Body,
    };
    PlanView {
        epic: TicketId::from(224),
        kind: ViewKind::Before,
        nodes: vec![
            planned("A", "update: --yes"),
            planned("B", "update: one summary line"),
            planned("C", "the MCP server lists the verbs"),
            planned("D", "profiles register the MCP server"),
        ],
        orders: vec![order("C", "D", "mcp.catalog")],
        kept: Vec::new(),
        layers: vec![ids(&["A", "B", "C"]), ids(&["D"])],
        measures: Measures {
            nodes: 4,
            interfaces: 0,
            chain: 2,
            width: vec![3, 1],
            narrow_layers: vec![1],
            work: 4,
            critical: 2,
            quotient: 4.0 / 6.0,
            critical_path: ids(&["C", "D"]),
        },
        dropped: Vec::new(),
    }
}

/// Fixture 12's epic after optimising: A and B merged, an interface for the catalog, and C and D
/// waiting on it. Its tickets are the first epic's #230, #234, #233 and #240.
pub fn fixture_12_after() -> PlanView {
    let ids = |names: &[&str]| names.iter().map(|id| NodeId::from(*id)).collect::<Vec<_>>();
    PlanView {
        epic: TicketId::from(224),
        kind: ViewKind::After,
        nodes: vec![
            node(
                "A+B",
                230,
                "update: --yes and one summary line",
                NodeKind::Body,
            ),
            node("C", 233, "the MCP server lists the verbs", NodeKind::Body),
            node("D", 240, "profiles register the MCP server", NodeKind::Body),
            node(
                "I:mcp.catalog",
                234,
                "the signature of mcp.catalog",
                NodeKind::Interface,
            ),
        ],
        orders: vec![
            order("I:mcp.catalog", "C", "mcp.catalog"),
            order("I:mcp.catalog", "D", "mcp.catalog"),
        ],
        kept: Vec::new(),
        layers: vec![ids(&["A+B", "I:mcp.catalog"]), ids(&["C", "D"])],
        measures: Measures {
            nodes: 4,
            interfaces: 1,
            chain: 2,
            width: vec![2, 2],
            narrow_layers: vec![0, 1],
            work: 5,
            critical: 2,
            quotient: 5.0 / 6.0,
            critical_path: ids(&["A+B"]),
        },
        dropped: Vec::new(),
    }
}
