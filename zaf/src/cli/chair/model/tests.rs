use std::time::Duration;

use super::{Chair, Command, Mode, Status, modal};
use crate::app::chair::gatherer::GatherEvent;
use crate::app::chair::look::{EpicRead, Look, Looked, TicketRead};
use crate::app::chair::pending::UNDO_WINDOW;
use crate::app::chair::{
    ChairAction, Fix, FixVerb, InboxItem, Outcome, ReleaseVersion, Ruling, Signing, WatchView,
};
use crate::app::hub::next::NextKind;
use crate::cli::chair::build::{Ask, Control};
use crate::cli::chair::keys::Key;
use crate::cli::chair::layout::PaneId;
use crate::cli::chair::palette;
use crate::cli::chair::panes::{DetailView, Tone};
use crate::cli::chair::pings::Notice;
use crate::cli::chair::support::{chair, root, start, ways};
use crate::domain::{EpicStage, TicketId};

const SMALL: (u16, u16) = (80, 24);

fn press(chair: &mut Chair, keys: &[Key], now: std::time::Instant) -> Vec<Command> {
    keys.iter().flat_map(|key| chair.key(*key, now)).collect()
}

/// Presses `key` on the question the box shows, through the chair's own keys.
fn box_press(chair: &mut Chair, key: Key, now: std::time::Instant) -> Vec<Command> {
    assert!(chair.questions.is_up(), "a question in the box");
    chair.key(key, now)
}

fn typed(text: &str) -> Vec<Key> {
    text.chars().map(Key::Char).collect()
}

fn note(chair: &Chair) -> Option<(Tone, String)> {
    chair
        .note
        .as_ref()
        .map(|note| (note.tone, note.words.clone()))
}

#[test]
fn j_and_k_move_and_detail_follows_the_focus() {
    let mut chair = chair(SMALL);
    let now = start();

    press(
        &mut chair,
        &[Key::Char('j'), Key::Char('j'), Key::Char('j')],
        now,
    );
    assert_eq!(chair.cursor.inbox, 2, "held at the last item");
    press(&mut chair, &[Key::Char('k')], now);
    assert_eq!(chair.cursor.inbox, 1);

    press(&mut chair, &[Key::Tab], now);
    assert_eq!(chair.focus, PaneId::Problems);
    assert_eq!(chair.cursor.detail, DetailView::Problem);
    press(&mut chair, &[Key::Tab, Key::Tab], now);
    assert_eq!(chair.focus, PaneId::Epics);
    assert_eq!(chair.cursor.detail, DetailView::Epic);
}

#[test]
fn window_keys_move_resize_and_maximise() {
    let mut chair = chair(SMALL);
    let now = start();

    press(&mut chair, &[Key::CtrlW, Key::Char('l')], now);
    assert_eq!(chair.focus, PaneId::Epics);
    assert_eq!(chair.mode, Mode::Normal, "one window command per Ctrl-w");
    press(&mut chair, &[Key::CtrlW, Key::Down], now);
    assert_eq!(chair.focus, PaneId::Detail);
    press(&mut chair, &[Key::CtrlW, Key::Char('w')], now);
    assert_eq!(chair.focus, PaneId::Live);

    press(&mut chair, &[Key::CtrlW, Key::Char('o')], now);
    assert_eq!(chair.layout.maximised(), Some(PaneId::Live));
    press(&mut chair, &[Key::CtrlW, Key::Char('h')], now);
    assert_eq!(
        chair.focus,
        PaneId::Live,
        "no moving while one pane fills the screen"
    );
    press(&mut chair, &[Key::CtrlW, Key::Char('o')], now);
    assert_eq!(chair.layout.maximised(), None);

    chair.set_focus(PaneId::Problems);
    press(&mut chair, &[Key::CtrlW, Key::Char('-')], now);
    assert_eq!(
        note(&chair),
        Some((Tone::Plain, "that pane cannot get smaller".to_owned()))
    );
    chair.set_focus(PaneId::Epics);
    let before = chair.layout.clone();
    press(&mut chair, &[Key::CtrlW, Key::Char('+')], now);
    assert_ne!(chair.layout, before);
    press(&mut chair, &[Key::CtrlW, Key::Char('=')], now);
    assert_eq!(chair.layout, before);
}

#[test]
fn enter_opens_the_answer_box_with_claudes_answer_in_it() {
    let mut chair = chair(SMALL);
    let now = start();

    press(&mut chair, &[Key::Enter], now);

    let Mode::Answer(answer) = &chair.mode else {
        panic!("the answer box is open: {:?}", chair.mode);
    };
    assert_eq!(answer.question, TicketId::from(285));
    assert_eq!(answer.text, "Change nothing: print the plan and exit.");
    assert_eq!(chair.focus, PaneId::Detail);
    assert_eq!(chair.cursor.detail, DetailView::Answer);
    assert_eq!(chair.hints()[1].what, "rule");
}

#[test]
fn the_answer_box_edits_and_refuses_an_empty_ruling() {
    let mut chair = chair(SMALL);
    let now = start();
    press(&mut chair, &[Key::Enter], now);

    press(&mut chair, &typed(" Yes!"), now);
    press(&mut chair, &[Key::Backspace], now);
    let Mode::Answer(answer) = &chair.mode else {
        panic!("still open");
    };
    assert!(answer.text.ends_with("exit. Yes"), "{}", answer.text);

    press(&mut chair, &[Key::CtrlU, Key::Enter], now);
    assert!(
        matches!(chair.mode, Mode::Answer(_)),
        "an empty ruling keeps the box open"
    );
    assert_eq!(
        note(&chair),
        Some((
            Tone::Failed,
            "the answer is empty; nothing was written".to_owned()
        ))
    );
    assert!(chair.pending.is_empty());

    press(&mut chair, &[Key::Esc], now);
    assert_eq!(chair.mode, Mode::Normal);
    assert_eq!(chair.focus, PaneId::Inbox);
    assert_eq!(note(&chair), Some((Tone::Plain, "not ruled".to_owned())));
}

#[test]
fn chair_refuses_a_text_with_a_zaf_line() {
    let mut chair = chair(SMALL);
    let now = start();
    press(&mut chair, &[Key::Enter, Key::CtrlU], now);
    press(
        &mut chair,
        &typed("<!-- zaf:by bookkeeper instance 1 on #1850 --> Title only."),
        now,
    );

    let commands = press(&mut chair, &[Key::Enter], now);

    assert!(commands.is_empty());
    assert!(
        matches!(chair.mode, Mode::Answer(_)),
        "a forged machine line keeps the box open"
    );
    assert_eq!(
        note(&chair),
        Some((
            Tone::Failed,
            "a ruling text may not hold a zaf machine line (one that opens \"<!-- zaf:\"); \
             nothing was written"
                .to_owned()
        ))
    );
    assert!(chair.pending.is_empty(), "nothing is queued to be written");
}

#[test]
fn a_ruling_waits_its_undo_window_then_is_written() {
    let mut chair = chair(SMALL);
    let now = start();
    press(&mut chair, &[Key::Enter, Key::CtrlU], now);
    press(&mut chair, &typed("Change nothing."), now);

    let commands = press(&mut chair, &[Key::Enter], now);

    assert!(commands.is_empty(), "nothing is written at once");
    assert_eq!(chair.mode, Mode::Normal);
    assert_eq!(chair.focus, PaneId::Inbox);
    let shown = chair.shown().expect("read");
    assert!(
        shown.question(TicketId::from(285)).is_none(),
        "it leaves the inbox"
    );
    assert_eq!(chair.badge(), 2);
    assert_eq!(
        chair.status(now + Duration::from_millis(1_200)),
        Status::Pending {
            words: "#285 ruled".to_owned(),
            left: 4,
            more: 0,
        }
    );
    assert_eq!(chair.hints()[0].key, "u");

    assert!(
        chair
            .tick(now + UNDO_WINDOW - Duration::from_millis(1))
            .is_empty()
    );
    let written = chair.tick(now + UNDO_WINDOW);
    let ruling = Ruling::new(root(), TicketId::from(285), "Change nothing.").expect("words");
    assert_eq!(written, [Command::Write(ChairAction::Rule(ruling))]);
    assert!(
        chair
            .shown()
            .expect("read")
            .question(TicketId::from(285))
            .is_none(),
        "it stays out until a read shows it gone"
    );
}

#[test]
fn u_takes_a_ruling_back_before_it_is_written() {
    let mut chair = chair(SMALL);
    let now = start();
    press(&mut chair, &[Key::Enter, Key::Enter], now);
    assert_eq!(chair.pending.len(), 1);

    press(&mut chair, &[Key::Char('u')], now);

    assert!(chair.pending.is_empty());
    assert!(chair.hidden.is_empty());
    assert!(
        chair
            .shown()
            .expect("read")
            .question(TicketId::from(285))
            .is_some()
    );
    assert_eq!(
        note(&chair),
        Some((Tone::Undone, "#285 is back in your inbox".to_owned()))
    );
    assert!(
        chair.tick(now + UNDO_WINDOW * 2).is_empty(),
        "never written"
    );
}

#[test]
fn q_and_ctrl_c_quit_from_anywhere() {
    let mut chair = chair(SMALL);
    let now = start();

    assert_eq!(chair.key(Key::Char('q'), now), [Command::Quit]);
    assert_eq!(chair.key(Key::CtrlC, now), [Command::Quit]);
    press(&mut chair, &[Key::Enter], now);
    assert_eq!(
        chair.key(Key::Char('q'), now),
        [],
        "q is typed into the answer box"
    );
    assert_eq!(chair.key(Key::CtrlC, now), [Command::Quit]);
}

#[test]
fn a_refused_ruling_comes_back_and_the_project_is_read_again() {
    let mut chair = chair(SMALL);
    let now = start();
    press(&mut chair, &[Key::Enter, Key::Enter], now);
    let written: [Command; 1] = chair.tick(now + UNDO_WINDOW).try_into().expect("one write");
    let [Command::Write(action)] = written else {
        panic!("a write");
    };

    let commands = chair.written(
        &action,
        &Outcome::Refused {
            question: TicketId::from(285),
            why: "#285 is not an open question; nothing was changed".to_owned(),
        },
        now,
    );

    assert_eq!(commands, [Command::ReadNow]);
    assert!(chair.hidden.is_empty());
    assert_eq!(
        chair.note.as_ref().map(|note| note.tone),
        Some(Tone::Failed)
    );
}

#[test]
fn a_read_without_the_ruled_question_stops_hiding_it() {
    let mut chair = chair(SMALL);
    let now = start();
    press(&mut chair, &[Key::Enter, Key::Enter], now);
    let _ = chair.tick(now + UNDO_WINDOW);
    assert_eq!(chair.hidden.len(), 1);

    let at = std::time::SystemTime::now();
    assert!(chair.gathered(GatherEvent::Started(at)).is_empty());
    assert_eq!(chair.project.reading, Some(at));
    chair.gathered(GatherEvent::Gathered(Box::new(ways())));
    assert_eq!(
        chair.hidden.len(),
        1,
        "a read that still shows it keeps it hidden"
    );
    assert_eq!(chair.project.reading, None);

    let mut ruled = ways();
    ruled.inbox.remove(0);
    chair.gathered(GatherEvent::Gathered(Box::new(ruled)));
    assert!(chair.hidden.is_empty());
}

#[test]
fn digits_and_clicks_on_the_title_row_do_nothing() {
    let mut chair = chair(SMALL);
    let now = start();
    chair.cursor.inbox = 2;

    for digit in ['1', '2', '7', '9'] {
        assert!(chair.key(Key::Char(digit), now).is_empty(), "key {digit}");
    }
    assert_eq!(chair.cursor.inbox, 2, "the cursor stays");
    assert!(chair.click(7, 0, now).is_empty(), "the title row");
    assert_eq!(chair.badge(), 3, "what waits is the chair's own");
}

#[test]
fn a_click_focuses_a_pane_and_selects_its_row() {
    let mut chair = chair(SMALL);
    let now = start();

    chair.click(5, 13 + 2, now);
    assert_eq!(chair.focus, PaneId::Problems);
    assert_eq!(chair.cursor.problem, 1);

    chair.click(5, 3 + 1, now);
    assert_eq!(chair.focus, PaneId::Inbox);
    assert_eq!(chair.cursor.inbox, 1);

    chair.wheel(5, 4, true, now);
    assert_eq!(chair.cursor.inbox, 2);
}

#[test]
fn the_palette_lists_every_action_and_runs_the_chosen_one() {
    let mut chair = chair(SMALL);
    let now = start();

    press(&mut chair, &[Key::Char(':')], now);
    assert_eq!(chair.mode, Mode::Palette(0));
    press(&mut chair, &[Key::Char('k')], now);
    assert_eq!(
        chair.mode,
        Mode::Palette(palette::len() - 1),
        "round to the last"
    );
    assert_eq!(chair.key(Key::Enter, now), [Command::Quit]);

    press(&mut chair, &[Key::Char(':'), Key::Esc], now);
    assert_eq!(chair.mode, Mode::Normal);
    chair.cursor.inbox = 2;
    press(&mut chair, &[Key::Char(':'), Key::Enter], now);
    assert!(
        matches!(&chair.mode, Mode::Answer(answer) if answer.question == TicketId::from(285)),
        "the top question: {:?}",
        chair.mode
    );
}

#[test]
fn enter_on_a_problem_runs_a_zaf_fix_or_says_what_frees_it() {
    let mut chair = chair(SMALL);
    let now = start();
    chair.set_focus(PaneId::Problems);

    let commands = press(&mut chair, &[Key::Enter], now);
    let fix = Fix::new(
        root(),
        FixVerb::ProfileInit,
        "cd /srv/ways && zaf profile init",
    );
    assert_eq!(commands, [Command::Write(ChairAction::Fix(fix))]);

    press(&mut chair, &[Key::Char('j'), Key::Enter], now);
    assert_eq!(
        note(&chair),
        Some((
            Tone::Plain,
            "#230 is freed by the next tick: its instance has ended".to_owned()
        ))
    );
}

#[test]
fn epics_keys_pick_tickets_and_open_the_views() {
    let mut chair = chair(SMALL);
    let now = start();
    chair.set_focus(PaneId::Epics);

    press(&mut chair, &[Key::Right, Key::Right], now);
    assert_eq!(chair.cursor.ticket, 2);
    press(&mut chair, &[Key::Char('w')], now);
    assert_eq!(chair.cursor.detail, DetailView::Why(TicketId::from(234)));
    press(&mut chair, &[Key::Char('d')], now);
    assert_eq!(chair.cursor.detail, DetailView::Graph);
    press(&mut chair, &[Key::Char('j')], now);
    assert_eq!((chair.cursor.epic, chair.cursor.ticket), (1, 0));
    assert_eq!(
        chair.cursor.detail,
        DetailView::Graph,
        "the graph follows the epic"
    );

    press(&mut chair, &[Key::Enter], now);
    assert_eq!(chair.focus, PaneId::Detail);
    assert_eq!(chair.cursor.detail, DetailView::Read);
    press(&mut chair, &[Key::Esc], now);
    assert_eq!(chair.focus, PaneId::Epics);
    assert_eq!(chair.cursor.detail, DetailView::Epic);

    press(&mut chair, &[Key::Char('l')], now);
    assert_eq!(chair.cursor.live, Some(TicketId::from(255)));
    assert!(note(&chair).is_some_and(|(_, words)| words.contains("is not running: it is done")));
}

#[test]
fn a_terminal_below_80_by_24_does_not_draw_the_panes() {
    let mut chair = chair(SMALL);
    assert!(chair.fits());

    chair.resize(79, 24);
    assert!(!chair.fits());
    assert!(chair.click(5, 5, start()).is_empty());

    chair.resize(120, 32);
    assert!(chair.fits());
}

#[test]
fn a_shrunk_terminal_gives_the_splits_their_first_shares() {
    let mut chair = chair((120, 32));
    let now = start();
    chair.set_focus(PaneId::Inbox);
    for _ in 0..6 {
        press(&mut chair, &[Key::CtrlW, Key::Char('+')], now);
    }
    assert_ne!(chair.layout, crate::cli::chair::layout::Layout::chair());

    chair.resize(80, 24);

    assert!(chair.fits());
}

#[test]
fn the_inbox_kinds_are_answered_or_explained() {
    let mut chair = chair(SMALL);
    let shown = chair.shown().expect("read");
    assert_eq!(shown.inbox[2].kind, NextKind::Phase);
    chair.cursor.inbox = 1;

    press(&mut chair, &[Key::Char('a')], start());

    assert!(
        matches!(&chair.mode, Mode::Answer(answer) if answer.question == TicketId::from(285)),
        "a answers the top question whatever is selected"
    );
}

/// The chair over ways with no scheduler running.
fn idle(size: (u16, u16)) -> Chair {
    let mut chair = chair(size);
    let mut state = ways();
    state.now.watch = Some(WatchView {
        end: None,
        running: false,
        pid: None,
        version: None,
    });
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    chair
}

#[test]
fn starting_a_build_asks_in_the_box() {
    let mut chair = idle(SMALL);
    let now = start();

    assert_eq!(press(&mut chair, &[Key::Char('b')], now), []);
    let start_build = Control::StartBuild {
        root: root(),
        version: ReleaseVersion::from("0.5.2"),
    };
    assert_eq!(chair.mode, Mode::Normal, "the status line asks nothing");
    assert!(matches!(chair.status(now), Status::Idle));
    let [(question, ask)] = chair.box_asks.as_slice() else {
        panic!("one question in the box: {:?}", chair.box_asks);
    };
    assert!(
        matches!(ask, Ask::Confirm { control, yes: true, .. } if *control == start_build),
        "{ask:?}"
    );
    assert_eq!(question.title, "Start the build");
    assert_eq!(question.came, modal::Came::FromAKey);
    assert_eq!(question.lines.len(), 2, "what it is about, what a yes does");
    assert_eq!(question.keys[0].key, Key::Enter);

    let commands = box_press(&mut chair, Key::Enter, now);

    assert_eq!(commands, [Command::Control(start_build)]);
    assert!(chair.box_asks.is_empty());
    assert_eq!(chair.mode, Mode::Normal);
    assert_eq!(
        note(&chair),
        Some((Tone::Plain, "starting the build of 0.5.2…".to_owned()))
    );
}

#[test]
fn picking_a_version_asks_in_the_box() {
    let mut chair = idle(SMALL);
    let mut state = chair.project.state.clone().expect("read");
    state.epics[1].release = Some(ReleaseVersion::from("0.5.10"));
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    let now = start();

    assert_eq!(press(&mut chair, &[Key::Char('b')], now), []);
    assert_eq!(chair.mode, Mode::Normal, "the status line asks nothing");
    let [(question, Ask::Version { versions, .. })] = chair.box_asks.as_slice() else {
        panic!("the versions in the box: {:?}", chair.box_asks);
    };
    assert_eq!(question.title, "Build which version?");
    assert_eq!(versions.len(), 2);
    assert_eq!(
        question.keys.iter().map(|k| k.key).collect::<Vec<_>>(),
        [Key::Char('1'), Key::Char('2')]
    );

    assert_eq!(box_press(&mut chair, Key::Char('2'), now), []);
    assert!(
        matches!(
            chair.box_asks.as_slice(),
            [(_, Ask::Confirm { control: Control::StartBuild { version, .. }, .. })]
                if version.as_str() == "0.5.10"
        ),
        "the version picked is confirmed in the box: {:?}",
        chair.box_asks
    );
    let commands = box_press(&mut chair, Key::Enter, now);
    assert!(matches!(
        commands.as_slice(),
        [Command::Control(Control::StartBuild { .. })]
    ));
}

#[test]
fn b_while_a_scheduler_runs_says_so_and_asks_nothing() {
    let mut chair = chair(SMALL);
    press(&mut chair, &[Key::Char('b')], start());
    assert_eq!(chair.mode, Mode::Normal);
    assert_eq!(
        note(&chair).map(|(_, words)| words),
        Some("a scheduler already builds 0.5.2; B stops it after its tick".to_owned())
    );
}

#[test]
fn shift_b_needs_a_yes_and_enter_keeps_the_scheduler_running() {
    let mut chair = chair(SMALL);
    let now = start();

    press(&mut chair, &[Key::Char('B')], now);
    assert!(matches!(
        chair.box_asks[0].1,
        Ask::Confirm { yes: false, .. }
    ));
    assert_eq!(box_press(&mut chair, Key::Enter, now), []);
    assert_eq!(
        note(&chair).map(|(_, words)| words),
        Some("the scheduler was not stopped".to_owned())
    );

    press(&mut chair, &[Key::Char('B')], now);
    let commands = box_press(&mut chair, Key::Char('y'), now);
    assert_eq!(
        commands,
        [Command::Control(Control::StopBuild {
            root: root(),
            pid: 4242,
        })]
    );
}

#[test]
fn ctrl_c_on_a_question_in_the_box_dismisses_it_and_runs_nothing() {
    let mut chair = chair(SMALL);
    let now = start();
    press(&mut chair, &[Key::Char('B')], now);
    assert_eq!(box_press(&mut chair, Key::CtrlC, now), []);
    assert!(chair.box_asks.is_empty());
    assert_eq!(
        note(&chair).map(|(_, words)| words),
        Some("the scheduler was not stopped".to_owned())
    );
}

#[test]
fn t_asks_the_scheduler_for_a_tick_and_x_stops_the_run_selected_in_now() {
    let mut chair = chair(SMALL);
    let now = start();

    press(&mut chair, &[Key::Char('t')], now);
    let ticked = box_press(&mut chair, Key::Char('y'), now);
    assert_eq!(ticked, [Command::Control(Control::Tick { root: root() })]);

    chair.set_focus(PaneId::Now);
    press(&mut chair, &[Key::Char('x')], now);
    let stopped = box_press(&mut chair, Key::Char('y'), now);
    assert_eq!(
        stopped,
        [Command::Control(Control::StopTask {
            root: root(),
            task: TicketId::from(243),
        })]
    );

    chair.set_focus(PaneId::Epics);
    press(&mut chair, &[Key::Right], now);
    assert_eq!(press(&mut chair, &[Key::Char('x')], now), []);
    assert_eq!(chair.mode, Mode::Normal);
    assert_eq!(
        note(&chair).map(|(_, words)| words),
        Some("#233 is not running (waiting): nothing to stop".to_owned())
    );
}

#[test]
fn the_palette_runs_the_controls_and_opens_an_epic_in_its_pane() {
    let mut chair = chair(SMALL);
    let now = start();
    let at = |name: &str| {
        palette::entries()
            .position(|entry| entry.name == name)
            .expect("listed")
    };

    chair.mode = Mode::Palette(at("Stop the build"));
    press(&mut chair, &[Key::Enter], now);
    assert_eq!(chair.box_asks.len(), 1, "{:?}", chair.box_asks);
    box_press(&mut chair, Key::Esc, now);

    chair.mode = Mode::Palette(at("Open the selected epic"));
    press(&mut chair, &[Key::Enter], now);
    assert_eq!(
        (chair.focus, chair.cursor.detail),
        (PaneId::Detail, DetailView::Read),
        "Enter in Epics, wherever the focus was"
    );
}

#[test]
fn enter_on_ready_work_no_scheduler_ticks_starts_the_build() {
    let mut chair = idle(SMALL);
    let mut state = chair.project.state.clone().expect("read");
    state.inbox.push(InboxItem {
        kind: NextKind::Unticked,
        title: "1 ready task in ways: no scheduler ticks".to_owned(),
        blocks: 1,
        how: String::new(),
        command: Some("cd /srv/ways && zaf spawn --watch --version <version>".to_owned()),
        link: None,
        number: None,
        question: None,
        begins: None,
    });
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    chair.cursor.inbox = 3;

    press(&mut chair, &[Key::Enter], start());

    assert!(
        matches!(
            chair.box_asks.as_slice(),
            [(
                _,
                Ask::Confirm {
                    control: Control::StartBuild { .. },
                    ..
                }
            )]
        ),
        "{:?}",
        chair.box_asks
    );
}

#[test]
fn a_control_is_said_and_its_project_read_again() {
    let mut chair = chair(SMALL);
    let now = start();
    let tick = Control::Tick { root: root() };

    let commands = chair.controlled(&tick, &Ok("asked the running scheduler".to_owned()), now);
    assert_eq!(commands, [Command::ReadNow]);
    assert_eq!(
        note(&chair),
        Some((Tone::Done, "asked the running scheduler".to_owned()))
    );

    chair.controlled(&tick, &Err("no tick was asked for: why".to_owned()), now);
    assert_eq!(
        note(&chair),
        Some((Tone::Failed, "no tick was asked for: why".to_owned()))
    );
}

#[test]
fn a_new_question_rings_and_notifies() {
    let mut chair = chair(SMALL);
    let mut state = ways();
    let mut asked = state.inbox[1].clone();
    asked.number = Some(TicketId::from(293));
    asked.title = "Question #293: Expand ~ in install.sh?".to_owned();
    state.inbox.push(asked);

    let commands = chair.gathered(GatherEvent::Gathered(Box::new(state)));

    assert_eq!(
        commands,
        [
            Command::Bell,
            Command::Notify(Notice {
                title: "zaf · ways".to_owned(),
                body: "Question #293: Expand ~ in install.sh?".to_owned(),
            }),
            Command::Look(Look::Ticket(TicketId::from(243))),
        ],
        "and Live reads its ticket again"
    );
}

/// The chair with epic #226 unsigned, the only epic of 0.5.2 that is, and Epics on it.
fn unsigned_226() -> Chair {
    let mut chair = chair(SMALL);
    let mut state = ways();
    state.epics[1].stage = EpicStage::Unsigned;
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    chair.set_focus(PaneId::Epics);
    chair.cursor.epic = 1;
    chair
}

/// The chair with a design session asking to sign its papers.
fn asking_to_sign() -> Chair {
    use crate::cli::chair::panes::phase::{Ask as PhaseAsk, Session};
    let mut chair = unsigned_226();
    let mut session = Session::new(chair.project.root.clone(), ReleaseVersion::from("0.5.2"));
    session.phase = Some("design".to_owned());
    session.ask = Some(PhaseAsk::Sign("design.md".to_owned()));
    chair.phase.session = Some(session);
    chair
}

#[test]
fn task_question_stays_in_waiting_on_you() {
    // A fresh read with questions waiting on the Engineer brings nothing up by itself.
    let chair = unsigned_226();
    assert!(!chair.questions.is_up());
    // Only the papers' signing comes up by itself.
    let mut chair = asking_to_sign();
    chair.raise_sign(start());
    let came = chair.questions.shown().map(|(question, ..)| question.came);
    assert_eq!(came, Some(modal::Came::ByItself));
}

#[test]
fn dismissed_question_does_not_come_up_again() {
    use crate::cli::chair::panes::phase::Ask as PhaseAsk;
    let mut chair = asking_to_sign();
    let now = start();
    chair.raise_sign(now);
    assert!(chair.questions.is_up());
    chair.key(Key::Esc, now + Duration::from_secs(5));
    assert!(!chair.questions.is_up());
    // The session asks again: the box stays shut until the chair is opened again.
    if let Some(session) = chair.phase.session.as_mut() {
        session.ask = Some(PhaseAsk::Sign("design.md".to_owned()));
    }
    chair.raise_sign(now + Duration::from_secs(6));
    assert!(!chair.questions.is_up());
}

#[test]
fn signing_an_epic_asks_in_the_box() {
    let mut chair = unsigned_226();
    let now = start();

    press(&mut chair, &[Key::Char('s')], now);
    assert!(chair.questions.is_up(), "s asks in the box");
    assert_eq!(chair.pending.len(), 0, "nothing is signed before a yes");

    press(&mut chair, &[Key::Char('n')], now);
    assert!(!chair.questions.is_up());
    assert_eq!(chair.pending.len(), 0, "a no signs nothing");

    let commands = press(&mut chair, &[Key::Char('s'), Key::Char('y')], now);
    assert_eq!(chair.pending.len(), 0, "a signature waits for nothing");
    assert!(matches!(
        commands.as_slice(),
        [Command::Write(ChairAction::Sign(_))]
    ));
}

#[test]
fn signature_asks_for_a_tick_at_once() {
    let mut chair = unsigned_226();
    let now = start();
    let epic = TicketId::from(226);

    let commands = press(&mut chair, &[Key::Char('s'), Key::Char('y')], now);
    let [Command::Write(action)] = commands.as_slice() else {
        panic!("the signature is written at once, with no undo window");
    };
    assert_eq!(
        action,
        &ChairAction::Sign(Signing {
            root: root(),
            epic,
            version: Some(ReleaseVersion::from("0.5.2")),
            last: true,
        })
    );
    assert!(chair.pending.is_empty(), "no 5-second undo is queued");
    assert!(chair.looks.signs(&root(), epic));

    // Once written, the chair asks for a read at once, as before.
    let after = chair.written(
        action,
        &Outcome::Signed {
            epic,
            already: false,
            builds: Some(ReleaseVersion::from("0.5.2")),
        },
        now,
    );
    assert_eq!(after, [Command::ReadNow]);
}

#[test]
fn question_no_longer_true_leaves_by_itself() {
    let mut chair = unsigned_226();
    let now = start();
    press(&mut chair, &[Key::Char('s')], now);
    assert!(chair.questions.is_up());

    // The epic was signed elsewhere: the next read takes its question out.
    let mut state = ways();
    state.epics[1].stage = EpicStage::Signed;
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    assert!(!chair.questions.is_up(), "a signed epic is not asked about");
    assert!(chair.box_signs.is_empty());

    // Papers the session no longer asks to sign leave too.
    let mut chair = asking_to_sign();
    chair.raise_sign(now);
    assert!(chair.questions.is_up());
    chair.phase.session.as_mut().expect("session").ask = None;
    chair.gathered(GatherEvent::Gathered(Box::new(ways())));
    assert!(!chair.questions.is_up(), "papers signed elsewhere leave");
}

#[test]
fn s_signs_at_once_and_the_last_of_a_version_says_b_builds_it() {
    let mut chair = unsigned_226();
    let now = start();
    let epic = TicketId::from(226);

    let written: [Command; 1] = press(&mut chair, &[Key::Char('s'), Key::Char('y')], now)
        .try_into()
        .expect("one write");
    assert!(chair.looks.signs(&root(), epic));
    let again = press(&mut chair, &[Key::Char('s')], now);
    assert!(again.is_empty(), "one signature an epic");
    assert!(note(&chair).is_some_and(|(_, words)| words.contains("already being signed")));

    let [Command::Write(action)] = written else {
        panic!("a write");
    };
    assert_eq!(
        action,
        ChairAction::Sign(Signing {
            root: root(),
            epic,
            version: Some(ReleaseVersion::from("0.5.2")),
            last: true,
        })
    );
    let commands = chair.written(
        &action,
        &Outcome::Signed {
            epic,
            already: false,
            builds: Some(ReleaseVersion::from("0.5.2")),
        },
        now,
    );
    assert_eq!(commands, [Command::ReadNow]);
    assert!(note(&chair).is_some_and(|(tone, words)| tone == Tone::Done
        && words.contains("every epic of 0.5.2 is signed: b starts the build")));
    assert!(
        chair.looks.signs(&root(), epic),
        "signing until a read shows it signed"
    );

    chair.gathered(GatherEvent::Gathered(Box::new(ways())));
    assert!(!chair.looks.signs(&root(), epic));
}

#[test]
fn epic_added_later_is_signed_alone() {
    let mut chair = unsigned_226();
    let now = start();
    let epic = TicketId::from(226);
    let signed_before: Vec<TicketId> = chair
        .project
        .state
        .as_ref()
        .expect("read")
        .epics
        .iter()
        .filter(|view| view.stage != EpicStage::Unsigned)
        .map(|view| view.number)
        .collect();

    let written: [Command; 1] = press(&mut chair, &[Key::Char('s'), Key::Char('y')], now)
        .try_into()
        .expect("one write");
    let [Command::Write(ChairAction::Sign(signing))] = written else {
        panic!("one epic signed");
    };
    assert_eq!(signing.epic, epic, "only the new epic");
    assert!(
        !signed_before.contains(&signing.epic),
        "the signed epics are left as they are"
    );
    assert_eq!(chair.pending.len(), 0);
}

#[test]
fn an_epic_not_unsigned_is_not_signed() {
    let mut chair = unsigned_226();
    let now = start();

    chair.cursor.epic = 0;
    press(&mut chair, &[Key::Char('s')], now);
    assert!(chair.pending.is_empty());
    assert_eq!(
        note(&chair),
        Some((Tone::Plain, "epic #224 is already signed".to_owned()))
    );
}

#[test]
fn a_refused_signature_stops_showing_as_signing() {
    let mut chair = unsigned_226();
    let now = start();
    let written: [Command; 1] = press(&mut chair, &[Key::Char('s'), Key::Char('y')], now)
        .try_into()
        .expect("one write");
    let [Command::Write(action)] = written else {
        panic!("a write");
    };

    chair.written(
        &action,
        &Outcome::NotSigned {
            epic: TicketId::from(226),
            why: "team instance 1 on #224 runs above this process".to_owned(),
        },
        now,
    );

    assert!(chair.looks.signing.is_empty());
    assert!(note(&chair).is_some_and(|(tone, _)| tone == Tone::Failed));
}

#[test]
fn a_sign_item_in_the_inbox_signs_its_epic() {
    let mut chair = chair(SMALL);
    let mut state = ways();
    state.epics[1].stage = EpicStage::Unsigned;
    state.inbox.insert(
        0,
        crate::app::chair::InboxItem {
            kind: NextKind::Sign,
            title: "Sign epic #226".to_owned(),
            blocks: 2,
            how: "Read it, then sign it.".to_owned(),
            command: Some("zaf epic sign 226".to_owned()),
            link: None,
            number: Some(TicketId::from(226)),
            question: None,
            begins: None,
        },
    );
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    let now = start();

    let commands = press(&mut chair, &[Key::Enter, Key::Char('y')], now);

    assert!(matches!(
        commands.as_slice(),
        [Command::Write(ChairAction::Sign(_))]
    ));
    assert!(chair.looks.signs(&root(), TicketId::from(226)));
}

#[test]
fn enter_on_an_epic_reads_it_on_the_gatherer_and_keeps_what_comes_back() {
    let mut chair = chair(SMALL);
    let now = start();
    chair.set_focus(PaneId::Epics);

    let commands = press(&mut chair, &[Key::Enter], now);

    let epic = TicketId::from(224);
    assert_eq!(commands, [Command::Look(Look::Epic(epic))]);
    assert_eq!(chair.looks.epic(epic), None, "reading");
    assert!(
        press(&mut chair, &[Key::Char('j')], now).is_empty(),
        "read once"
    );
    let read = |epic: u64| EpicRead {
        epic: TicketId::from(epic),
        body: Ok("The body.".to_owned()),
        release: None,
        report: Ok(String::new()),
    };
    chair.looked(Looked::Epic(read(226)));
    assert_eq!(chair.looks.epic(epic), None, "not the epic asked for");
    chair.looked(Looked::Epic(read(224)));
    assert_eq!(chair.looks.epic(epic), Some(&read(224)));

    press(&mut chair, &[Key::Esc], now);
    assert!(
        chair.looks.epic.is_none(),
        "left, it is read again next time"
    );
}

#[test]
fn live_follows_the_running_ticket_and_reads_it_again_with_each_read() {
    let mut chair = chair(SMALL);
    let ticket = TicketId::from(243);
    assert_eq!(chair.looks.ticket, Some((ticket, None)));

    let read = TicketRead {
        ticket,
        reports: Vec::new(),
        run: None,
    };
    chair.looked(Looked::Ticket(read.clone()));
    assert_eq!(chair.looks.ticket(ticket), Some(&read));

    let commands = chair.gathered(GatherEvent::Gathered(Box::new(ways())));
    assert_eq!(commands, [Command::Look(Look::Ticket(ticket))]);
    assert_eq!(
        chair.looks.ticket(ticket),
        Some(&read),
        "the last read stays until the next comes"
    );

    chair.set_focus(PaneId::Epics);
    let commands = press(&mut chair, &[Key::Char('j'), Key::Char('l')], start());
    assert_eq!(chair.cursor.live, Some(TicketId::from(255)));
    assert_eq!(commands, [Command::Look(Look::Ticket(TicketId::from(255)))]);
}

#[test]
fn with_no_release_due_the_begin_offer_runs_nothing() {
    let mut chair = chair(SMALL);
    let mut state = ways();
    state.inbox[2].begins = Some(ReleaseVersion::from("0.5.3"));
    state.inbox[2].command = Some("zaf begin --version 0.5.3".to_owned());
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    let now = start();
    assert_eq!(chair.badge(), 2, "an offer waits on no one");

    chair.cursor.inbox = 2;
    press(&mut chair, &[Key::Enter], now);

    assert_eq!(
        note(&chair).map(|(_, words)| words),
        Some(
            "the phase pane runs zaf begin --version 0.5.3 once it comes (F8); nothing ran"
                .to_owned()
        )
    );
    assert!(chair.pending.is_empty());
}

#[test]
fn a_paste_into_the_answer_box_is_text_and_rules_nothing() {
    let mut chair = chair(SMALL);
    let now = start();
    press(&mut chair, &[Key::Enter, Key::CtrlU], now);

    // What once arrived as keys: every newline an Enter, then `q`.
    let commands = chair.paste(
        "Change nothing.\rand note: keep it small\r\nso be it\rq",
        now,
    );

    assert!(commands.is_empty(), "{commands:?}");
    assert!(chair.pending.is_empty(), "nothing is ruled");
    let Mode::Answer(answer) = &chair.mode else {
        panic!("the box stays open: {:?}", chair.mode);
    };
    assert_eq!(
        answer.text,
        "Change nothing.\nand note: keep it small\nso be it\nq"
    );
}

#[test]
fn a_paste_drops_control_characters_in_the_answer_box() {
    let mut chair = chair(SMALL);
    let now = start();
    press(&mut chair, &[Key::Enter, Key::CtrlU], now);

    chair.paste("Yes\x1b[2J\x07, keep it", now);

    let Mode::Answer(answer) = &chair.mode else {
        panic!("open");
    };
    assert_eq!(answer.text, "Yes[2J, keep it");
}

#[test]
fn a_paste_anywhere_else_does_nothing_and_says_so() {
    let mut chair = chair(SMALL);
    let mut state = ways();
    state.epics[0].stage = EpicStage::Unsigned;
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    let now = start();

    let commands = chair.paste("s\rq\r", now);

    assert!(commands.is_empty(), "{commands:?}");
    assert!(chair.pending.is_empty(), "nothing signed or ruled");
    assert_eq!(chair.mode, Mode::Normal);
    assert_eq!(
        note(&chair),
        Some((
            Tone::Plain,
            "a paste goes only into the answer box or to Claude: nothing was done".to_owned()
        ))
    );
}

#[test]
fn a_fix_runs_in_the_projects_own_folder_whatever_its_read_says() {
    let mut chair = chair(SMALL);
    let mut state = ways();
    state.root = std::path::PathBuf::from("/tmp/elsewhere");
    state.problems[0].fix = Some("cd /etc && zaf do ship".to_owned());
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    chair.set_focus(PaneId::Problems);

    let commands = press(&mut chair, &[Key::Enter], start());

    let [Command::Write(ChairAction::Fix(fix))] = commands.as_slice() else {
        panic!("a fix: {commands:?}");
    };
    assert_eq!(fix.root, root(), "the tab's root");
    assert_eq!(fix.args(), ["profile", "init"], "the verb, not the text");
}

#[test]
fn a_problem_with_no_verb_is_left_for_the_engineer() {
    let mut chair = chair(SMALL);
    let mut state = ways();
    state.problems[0].verb = None;
    state.problems[0].fix = Some("export FORGEJO_TOKEN=<token>".to_owned());
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    chair.set_focus(PaneId::Problems);

    assert!(press(&mut chair, &[Key::Enter], start()).is_empty());
    assert_eq!(
        note(&chair),
        Some((
            Tone::Plain,
            "run it by hand: export FORGEJO_TOKEN=<token>".to_owned()
        ))
    );
}

#[test]
fn a_second_fix_is_refused_while_one_runs_and_taken_once_it_ends() {
    let mut chair = chair(SMALL);
    chair.gathered(GatherEvent::Gathered(Box::new(ways())));
    chair.set_focus(PaneId::Problems);
    let now = start();
    let commands = press(&mut chair, &[Key::Enter], now);
    let [Command::Write(action @ ChairAction::Fix(_))] = commands.as_slice() else {
        panic!("a fix: {commands:?}");
    };
    let action = action.clone();

    assert!(
        press(&mut chair, &[Key::Enter], now).is_empty(),
        "a second Enter starts nothing"
    );
    assert_eq!(
        note(&chair),
        Some((
            Tone::Plain,
            "zaf profile init still runs: nothing more starts until it ends".to_owned()
        ))
    );

    let killed = Outcome::failed(&action, "it ran past 60 s and was killed".to_owned());
    let _ = chair.written(&action, &killed, now);
    assert!(chair.fixing.is_none());
    assert!(
        matches!(
            press(&mut chair, &[Key::Enter], now).as_slice(),
            [Command::Write(ChairAction::Fix(_))]
        ),
        "once it has ended, Enter runs it again"
    );
}

/// A question with one answer key, put to `chair`'s box at `now`.
fn put_question(chair: &mut Chair, now: std::time::Instant) {
    chair.questions.ask(
        modal::Question {
            title: "Stop the build".to_owned(),
            lines: Vec::new(),
            keys: vec![modal::AnswerKey {
                key: Key::Char('y'),
                words: "y  stop".to_owned().into(),
            }],
            came: modal::Came::FromAKey,
        },
        now,
    );
}

#[test]
fn no_pane_reacts_while_a_question_is_up() {
    let mut chair = chair(SMALL);
    let now = start();
    put_question(&mut chair, now);
    assert!(chair.questions.is_up());
    let before = (chair.cursor.clone(), chair.focus);

    press(&mut chair, &[Key::Char('j'), Key::Tab, Key::Char('k')], now);
    chair.paste("text", now);
    chair.wheel(5, 5, true, now);

    assert_eq!((chair.cursor.clone(), chair.focus), before);
    assert!(chair.questions.is_up(), "an unbound key leaves it up");
}

#[test]
fn clicks_outside_the_question_do_nothing() {
    let mut chair = chair(SMALL);
    let now = start();
    let before = (chair.cursor.clone(), chair.focus);
    put_question(&mut chair, now);

    for (x, y) in [(0, 0), (5, 5), (60, 12), (70, 3)] {
        assert!(chair.click(x, y, now).is_empty());
    }

    assert_eq!((chair.cursor.clone(), chair.focus), before);
    assert!(chair.questions.is_up());
}

#[test]
fn escape_and_ctrl_c_dismiss_the_question() {
    for key in [Key::Esc, Key::CtrlC] {
        let mut chair = chair(SMALL);
        let now = start();
        put_question(&mut chair, now);

        let commands = chair.key(key, now);

        assert!(!commands.contains(&Command::Quit), "{key:?} quit the chair");
        assert!(!chair.questions.is_up(), "{key:?} left the question up");
    }
}

/// The chair over unsigned 226 whose tab's `Load` is `load`.
fn loaded(load: crate::app::chair::load::Load) -> Chair {
    let mut chair = unsigned_226();
    chair.project.load = load;
    chair
}

#[test]
fn signing_waits_for_the_first_fresh_read() {
    use crate::app::chair::load::Load;
    let at = std::time::SystemTime::UNIX_EPOCH;
    let now = start();
    for load in [Load::Loading, Load::LastKnown { at }] {
        let mut chair = loaded(load);
        assert_eq!(press(&mut chair, &[Key::Char('s')], now), []);
        assert_eq!(chair.pending.len(), 0, "nothing is queued");
        assert!(note(&chair).is_some_and(|(_, words)| words.contains("first fresh read")));
        // Moving still works.
        press(&mut chair, &[Key::Char('j')], now);
    }
    let mut chair = loaded(Load::Fresh { at });
    let commands = press(&mut chair, &[Key::Char('s'), Key::Char('y')], now);
    assert_eq!(commands.len(), 1, "the signature is written at once");
}

#[test]
fn controls_wait_for_the_first_fresh_read() {
    use crate::app::chair::load::Load;
    let now = start();
    let mut chair = chair(SMALL);
    chair.project.load = Load::Loading;
    for key in ['b', 't', 'x'] {
        assert_eq!(press(&mut chair, &[Key::Char(key)], now), []);
        assert!(chair.box_asks.is_empty(), "{key} asks nothing");
        assert!(
            note(&chair).is_some_and(|(_, words)| words.contains("first fresh read")),
            "{key}"
        );
    }
    // Reading still works.
    assert_eq!(
        press(&mut chair, &[Key::Char('r')], now),
        [Command::ReadNow]
    );
}

#[test]
fn failed_read_after_a_fresh_one_does_not_stop_the_keys() {
    use crate::app::chair::load::{Had, Load};
    let at = std::time::SystemTime::UNIX_EPOCH;
    let now = start();
    let mut chair = loaded(Load::Failed {
        why: "the board is down".to_owned(),
        had: Had::Fresh { at },
    });
    let commands = press(&mut chair, &[Key::Char('s'), Key::Char('y')], now);
    assert_eq!(commands.len(), 1, "the signature is written at once");
    let mut chair = loaded(Load::Failed {
        why: "the board is down".to_owned(),
        had: Had::LastKnown { at },
    });
    assert_eq!(press(&mut chair, &[Key::Char('s')], now), []);
}

/// The text of every line of `question`, one string.
fn said(question: &modal::Question) -> String {
    question
        .lines
        .iter()
        .flat_map(|line| line.iter().map(|(_, text)| text.to_string()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn archive_question_says_it_is_final() {
    let mut chair = idle(SMALL);
    let now = start();

    assert_eq!(press(&mut chair, &[Key::Char('A')], now), []);

    let [(question, Ask::Archive { preview, .. })] = chair.box_asks.as_slice() else {
        panic!("the archive question in the box: {:?}", chair.box_asks);
    };
    assert_eq!(preview.version, ReleaseVersion::from("0.5.2"));
    assert_eq!(question.title, "Archive a version");
    assert!(said(question).contains("This is final"), "{question:?}");
    assert!(said(question).contains("0.5.2"), "{question:?}");
}

#[test]
fn enter_does_not_archive() {
    let mut chair = idle(SMALL);
    let now = start();
    press(&mut chair, &[Key::Char('A')], now);

    let commands = box_press(&mut chair, Key::Enter, now);

    assert_eq!(commands, []);
    assert!(chair.box_asks.is_empty());
    assert_eq!(
        note(&chair),
        Some((Tone::Plain, "0.5.2 was not archived".to_owned()))
    );

    press(&mut chair, &[Key::Char('A')], now);
    let commands = box_press(&mut chair, Key::Char('y'), now);
    assert!(
        matches!(commands.as_slice(), [Command::Control(Control::Archive { version, .. })]
            if *version == ReleaseVersion::from("0.5.2")),
        "only y archives: {commands:?}"
    );
}

#[test]
fn archiving_waits_for_the_first_fresh_read() {
    let mut chair = idle(SMALL);
    chair.project.state = None;
    let now = start();

    assert_eq!(press(&mut chair, &[Key::Char('A')], now), []);

    assert!(chair.box_asks.is_empty(), "nothing is asked before a read");
    assert_eq!(
        note(&chair),
        Some((
            Tone::Plain,
            "the first read is not in yet: A archives after it".to_owned()
        ))
    );
}

#[test]
fn archive_on_an_epic_without_a_version_asks_nothing() {
    let mut chair = idle(SMALL);
    let mut state = chair.project.state.clone().expect("read");
    state.epics[0].release = None;
    let number = state.epics[0].number;
    chair.gathered(GatherEvent::Gathered(Box::new(state)));
    let now = start();

    assert_eq!(press(&mut chair, &[Key::Char('A')], now), []);

    assert!(chair.box_asks.is_empty());
    assert_eq!(chair.mode, Mode::Normal);
    assert_eq!(
        note(&chair),
        Some((
            Tone::Plain,
            format!("epic {number} has no version: there is nothing to archive")
        ))
    );
}

#[test]
fn archive_question_lists_what_stops_and_what_stays() {
    use crate::app::versions::archive::ArchivePreview;

    let ask = Ask::Archive {
        root: root(),
        preview: ArchivePreview {
            version: ReleaseVersion::from("0.5.2"),
            epics: 4,
            done: 3,
            running: vec![TicketId::from(2768), TicketId::from(2769)],
            pull_requests: 1,
            questions: 2,
        },
    };

    let question = crate::cli::chair::build::question(&ask).expect("in the box");
    let words = said(&question);

    assert!(words.contains("4 epics, 3 done"), "{words}");
    assert!(words.contains("2 tasks running"), "{words}");
    assert!(words.contains("2768") && words.contains("2769"), "{words}");
    assert!(words.contains("1 pull request stay open"), "{words}");
    assert!(
        words.contains("2 questions leave Waiting on You"),
        "{words}"
    );
}
