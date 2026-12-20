use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::*;
use crate::app::actions::{Caller, Nesting, RunRequest, run_action};
use crate::app::spawn::runs;
use crate::app::spawn::tick::PlannedLaunch;
use crate::domain::{
    DocumentSignature, Instance, InstanceNumber, RoleName, Signature, TicketId, with_release,
};
use crate::fakes::FakeBoard;
use crate::manifest::Manifest;
use crate::ports::Holder;

const EPIC: u64 = 10;
const VERSION: &str = "0.6.0";
const MANIFEST: &str =
    "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

fn holder(pid: u32) -> Holder {
    Holder {
        pid,
        start: "1000".to_owned(),
    }
}

fn all_alive(_: &Holder) -> bool {
    true
}

fn folder_in(root: &Path) -> ReleaseFolder {
    let manifest: Manifest = MANIFEST.parse().expect("the manifest loads");
    ReleaseFolder::of(root, &manifest, VERSION)
}

fn write_signed(folder: &ReleaseFolder, name: &str, body: &str) {
    folder.ensure().expect("ensure");
    std::fs::write(
        folder.path().join(name),
        DocumentSignature::sign(body, UNIX_EPOCH),
    )
    .expect("write");
}

/// A project whose objectives and design are signed.
fn signed_folder(root: &Path) -> ReleaseFolder {
    let folder = folder_in(root);
    write_signed(&folder, "objectives.md", "Objectives.\n");
    write_signed(&folder, "design.md", "Design.\n");
    folder
}

/// A board with one open epic of the version, signed or not.
fn board_with_epic(signed: bool) -> FakeBoard {
    let board = FakeBoard::default();
    let id = TicketId::from(EPIC);
    board.add_epic(id, "tickets");
    let body = with_release(VERSION, "Goal: one ticket shape.");
    board.set_body(id, &body);
    if signed {
        board
            .sign(id, &Signature::of(&body.as_str().into(), UNIX_EPOCH))
            .expect("signs");
    }
    board
}

fn begin_as(
    board: &FakeBoard,
    folder: &ReleaseFolder,
    state_dir: &Path,
    ancestors: &[Holder],
    terminal: Terminal,
) -> BeginOutcome {
    begin_phase(board, folder, state_dir, ancestors, terminal, None)
}

fn begin_phase(
    board: &FakeBoard,
    folder: &ReleaseFolder,
    state_dir: &Path,
    ancestors: &[Holder],
    terminal: Terminal,
    phase: Option<Phase>,
) -> BeginOutcome {
    let guard = SignGuard {
        state_dir,
        ancestors,
        alive: &all_alive,
    };
    let request = BeginRequest {
        version: VERSION,
        folder,
        terminal,
        guard: &guard,
        phase,
        deliverable: None,
    };
    begin(board, &request).expect("begins")
}

fn launch() -> PlannedLaunch {
    PlannedLaunch {
        instance: Instance {
            role: RoleName::from("team"),
            epic: TicketId::from(EPIC),
            number: InstanceNumber::from(3),
        },
    }
}

#[test]
fn begin_refuses_inside_an_instance() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = signed_folder(dir.path());
    let state = dir.path().join("state");
    runs::reserve(&state, &launch(), &holder(4242), "2026-11-09T08:00:00Z").expect("reserves");
    let outcome = begin_as(
        &board_with_epic(false),
        &folder,
        &state,
        &[holder(5000), holder(4242), holder(1)],
        Terminal::Present,
    );
    assert_eq!(
        outcome,
        BeginOutcome::Refused(BeginRefusal::InsideInstance {
            instance: "team instance 3 on #10".to_owned()
        })
    );
    let BeginOutcome::Refused(refusal) = outcome else {
        unreachable!()
    };
    assert!(!refusal.to_string().contains('\n'), "one sentence");
}

#[test]
fn begin_refuses_without_a_terminal() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = signed_folder(dir.path());
    let outcome = begin_as(
        &board_with_epic(false),
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Absent,
    );
    assert_eq!(outcome, BeginOutcome::Refused(BeginRefusal::NoTerminal));
}

#[test]
fn begin_with_nothing_due_lists_the_epics_to_sign() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = signed_folder(dir.path());
    let outcome = begin_as(
        &board_with_epic(false),
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Present,
    );
    let BeginOutcome::NothingDue(epics) = outcome else {
        panic!("expected nothing due, got {outcome:?}");
    };
    assert_eq!(epics.len(), 1);
    assert_eq!(
        epics[0].render(),
        "#10 unsigned 0 of 0  tickets\n  zaf epic sign #10"
    );
}

#[test]
fn begin_omits_the_sign_command_for_a_signed_epic() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = signed_folder(dir.path());
    let outcome = begin_as(
        &board_with_epic(true),
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Present,
    );
    let BeginOutcome::NothingDue(epics) = outcome else {
        panic!("expected nothing due, got {outcome:?}");
    };
    assert_eq!(epics.len(), 1);
    assert!(!epics[0].unsigned);
    assert!(epics[0].render().starts_with("#10 signed "));
    assert!(!epics[0].render().contains("zaf epic sign"));
}

const UNDERSTANDING: &str =
    "# Understanding\n\n## Deliverables\n\n- **DL1.** A first.\n- **DL2.** A second.\n";

/// [`begin`] asked to open the understanding on `deliverable`, as the Engineer on a terminal.
fn begin_on(folder: &ReleaseFolder, state_dir: &Path, deliverable: &str) -> BeginOutcome {
    let guard = SignGuard {
        state_dir,
        ancestors: &[holder(1)],
        alive: &all_alive,
    };
    let request = BeginRequest {
        version: VERSION,
        folder,
        terminal: Terminal::Present,
        guard: &guard,
        phase: Some(Phase::Understanding),
        deliverable: Some(DeliverableId::from(deliverable)),
    };
    begin(&board_with_epic(false), &request).expect("begins")
}

#[test]
fn begin_reopens_understanding_on_one_deliverable() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_signed(&folder, "understanding.md", UNDERSTANDING);

    assert_eq!(
        begin_on(&folder, &dir.path().join("state"), "DL2"),
        BeginOutcome::Due {
            phase: Phase::Understanding,
            malformed: Vec::new()
        }
    );

    project_action(
        dir.path(),
        "understanding",
        "printf '%s\\n' \"${ZAF_DELIVERABLE-unset}\" > \"$ZAF_ROOT/seen\"",
    );
    let home = dir.path().join("home");
    let run = |name: &str, env: PhaseEnv| {
        let request = RunRequest {
            name,
            args: &[],
            cwd: dir.path(),
            project_root: Some(dir.path()),
            places: None,
            home: &home,
            timeout_minutes: 1,
            minute: crate::app::actions::MINUTE,
            nesting: Nesting::default(),
            caller: Caller::Engineer,
            only: None,
            slice: None,
            env: std::collections::BTreeMap::new(),
            manifest: None,
            terminal: Terminal::Absent,
            run: None,
            phase: None,
            vcs: None,
            settings: std::collections::BTreeMap::new(),
        };
        run_action(&request.with_phase(env))
    };
    let deliverable = DeliverableId::from("DL2");
    let ran = run_phase(
        &folder,
        VERSION,
        Phase::Understanding,
        Some(&deliverable),
        &run,
    );
    assert_eq!(ran.expect("runs"), PhaseRun::Done);
    assert_eq!(seen(dir.path()), ["DL2"]);
}

#[test]
fn begin_refuses_an_unknown_deliverable() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_signed(&folder, "understanding.md", UNDERSTANDING);

    assert_eq!(
        begin_on(&folder, &dir.path().join("state"), "DL9"),
        BeginOutcome::Refused(BeginRefusal::UnknownDeliverable {
            id: DeliverableId::from("DL9")
        })
    );
}

#[test]
fn begin_with_a_phase_due_exits_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_signed(&folder, "understanding.md", "Understanding.\n");
    let outcome = begin_as(
        &board_with_epic(false),
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Present,
    );
    assert_eq!(
        outcome,
        BeginOutcome::Due {
            phase: Phase::Objectives,
            malformed: Vec::new()
        }
    );
}

/// Writes the project action `name` under `root`, its body `body`, with `3` declared as a code.
fn project_action(root: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = root.join(".zaf/actions").join(name);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    let text =
        format!("#!/bin/sh\n# zaf description: d\n# zaf 1: failed\n# zaf 3: three\n{body}\n");
    std::fs::write(&path, text).expect("write");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
}

/// An action that records the four phase variables, one per line, `unset` for one it lacks, and
/// each run on a line of `runs`.
const RECORD: &str = "echo run >> \"$ZAF_ROOT/runs\"\nprintf '%s\\n' \"${ZAF_VERSION-unset}\" \"${ZAF_PHASE-unset}\" \"${ZAF_RELEASE_DIR-unset}\" \"${ZAF_PHASE_INPUT-unset}\" > \"$ZAF_ROOT/seen\"";

/// [`run_phase`] with the real action runner, the project at `root` and no home.
fn run_due(root: &Path, folder: &ReleaseFolder, phase: Phase) -> PhaseRun {
    let home = root.join("home");
    let run = |name: &str, env: PhaseEnv| {
        run_action(
            &RunRequest {
                name,
                args: &[],
                cwd: root,
                project_root: Some(root),
                places: None,
                home: &home,
                timeout_minutes: 1,
                minute: crate::app::actions::MINUTE,
                nesting: Nesting::default(),
                caller: Caller::Engineer,
                only: None,
                slice: None,
                env: std::collections::BTreeMap::new(),
                manifest: None,
                terminal: Terminal::Absent,
                run: None,
                phase: None,
                vcs: None,
                settings: std::collections::BTreeMap::new(),
            }
            .with_phase(env),
        )
    };
    run_phase(folder, VERSION, phase, None, &run).expect("runs")
}

fn seen(root: &Path) -> Vec<String> {
    std::fs::read_to_string(root.join("seen"))
        .expect("seen")
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn begin_runs_the_objectives_action_with_its_phase_env() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    project_action(dir.path(), "objectives", RECORD);

    assert_eq!(
        run_due(dir.path(), &folder, Phase::Objectives),
        PhaseRun::Done
    );

    let runs = std::fs::read_to_string(dir.path().join("runs")).expect("runs");
    assert_eq!(runs.lines().count(), 1, "it ran once");
    let seen = seen(dir.path());
    assert_eq!(seen[0], VERSION);
    assert_eq!(seen[1], "objectives");
    assert!(Path::new(&seen[2]).is_absolute(), "{seen:?}");
    assert!(seen[2].ends_with(".teams/releases/0.6.0"), "{seen:?}");
    assert_eq!(seen[3], "unset", "objectives has no input");
}

#[test]
fn begin_gives_design_the_objectives_as_input() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_signed(&folder, "objectives.md", "Objectives.\n");
    project_action(dir.path(), "design", RECORD);

    assert_eq!(run_due(dir.path(), &folder, Phase::Design), PhaseRun::Done);

    let seen = seen(dir.path());
    assert_eq!(seen[1], "design");
    assert_eq!(
        Path::new(&seen[3]),
        folder.path().join("objectives.md"),
        "{seen:?}"
    );
}

#[test]
fn begin_gives_design_the_scope_document_when_there_is_no_objectives_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_signed(&folder, "scope.md", "Scope.\n");
    assert_eq!(
        phase_env(&folder, VERSION, Phase::Design).input,
        Some(folder.path().join("scope.md"))
    );
}

#[test]
fn objectives_input_is_the_understanding() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    folder.ensure().expect("mkdir");
    std::fs::write(folder.understanding_document(), "Understanding.\n").expect("write");
    project_action(dir.path(), "objectives", RECORD);

    assert_eq!(
        run_due(dir.path(), &folder, Phase::Objectives),
        PhaseRun::Done
    );

    let seen = seen(dir.path());
    assert_eq!(seen[1], "objectives");
    assert_eq!(
        Path::new(&seen[3]),
        folder.path().join("understanding.md"),
        "{seen:?}"
    );
}

#[test]
fn objectives_in_an_older_folder_have_no_input() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_signed(&folder, "scope.md", "Scope.\n");
    assert_eq!(phase_env(&folder, VERSION, Phase::Objectives).input, None);
}

#[test]
fn begin_makes_a_missing_release_folder() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    project_action(dir.path(), "objectives", RECORD);
    assert!(!folder.path().exists());

    run_due(dir.path(), &folder, Phase::Objectives);

    assert!(folder.path().is_dir());
}

#[test]
fn begin_reports_a_failed_phase_action() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    project_action(dir.path(), "objectives", "exit 3");

    let PhaseRun::Undone { outcome } = run_due(dir.path(), &folder, Phase::Objectives) else {
        panic!("expected the phase undone");
    };
    assert_eq!(outcome.exit, 3);
}

#[test]
fn begin_reports_a_phase_action_that_is_not_found() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());

    let PhaseRun::NotRun { outcome } = run_due(dir.path(), &folder, Phase::Design) else {
        panic!("expected the action not run");
    };
    let headline = outcome.headline().expect("headline");
    assert!(headline.starts_with("NOT_RUN design: "), "{headline}");
}

/// The answer the Engineer types, as the injected reader hands it back.
fn answering(answer: &'static str) -> impl Fn(&str) -> std::io::Result<String> {
    move |_prompt| Ok(answer.to_owned())
}

/// [`complete_phase`] for `phase` with the Engineer answering `answer`.
fn complete(
    board: &FakeBoard,
    folder: &ReleaseFolder,
    phase: Phase,
    answer: &'static str,
) -> Completion {
    complete_phase(
        board,
        folder,
        VERSION,
        phase,
        UNIX_EPOCH,
        &answering(answer),
    )
    .expect("completes")
}

/// [`complete_phase`] for the objectives with the Engineer typing `lines` in turn, then closing
/// the input (an empty string); returns what came of it, the prompts shown and the events
/// (`ask`) in order.
fn complete_typing(lines: &[&str]) -> (Completion, Vec<String>, Vec<&'static str>, bool) {
    use std::cell::RefCell;
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(&folder, "objectives.md", "The objectives.\n");
    let events = RefCell::new(Vec::new());
    let prompts = RefCell::new(Vec::new());
    let queue = RefCell::new(lines.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>());
    let ask = |prompt: &str| -> std::io::Result<String> {
        events.borrow_mut().push("ask");
        prompts.borrow_mut().push(prompt.to_owned());
        let mut queue = queue.borrow_mut();
        Ok(if queue.is_empty() {
            String::new()
        } else {
            queue.remove(0)
        })
    };
    let done = complete_phase(
        &board_with_epic(false),
        &folder,
        VERSION,
        Phase::Objectives,
        UNIX_EPOCH,
        &ask,
    )
    .expect("completes");
    let signed = is_signed(&folder, "objectives.md");
    (done, prompts.into_inner(), events.into_inner(), signed)
}

#[test]
fn sign_question_is_yes_by_default_in_json() {
    let (done, prompts, _, signed) = complete_typing(&["\n"]);
    assert!(matches!(done, Completion::Signed(..)), "{done:?}");
    assert!(signed);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].ends_with("? [Y/n] "), "{prompts:?}");
    for yes in ["y\n", "yes\n", "YES\n"] {
        let (done, _, _, signed) = complete_typing(&[yes]);
        assert!(matches!(done, Completion::Signed(..)), "{yes:?}");
        assert!(signed, "{yes:?}");
    }
    for no in ["n\n", "nope\n", "No\n", ""] {
        let (done, _, _, signed) = complete_typing(&[no]);
        assert!(matches!(done, Completion::NotSigned(_)), "{no:?}");
        assert!(!signed, "{no:?}");
    }
}

#[test]
fn sign_question_other_answers_ask_again() {
    let (done, prompts, events, signed) = complete_typing(&["q\n", "maybe\n", "y\n"]);
    assert!(matches!(done, Completion::Signed(..)), "{done:?}");
    assert!(signed);
    assert_eq!(prompts.len(), 3);
    assert_eq!(events, ["ask", "ask", "ask"]);
    let (done, prompts, _, signed) = complete_typing(&["q\n", "n\n"]);
    assert!(matches!(done, Completion::NotSigned(_)));
    assert!(!signed);
    assert_eq!(prompts.len(), 2);
}

fn write_plain(folder: &ReleaseFolder, name: &str, text: &str) {
    folder.ensure().expect("ensure");
    std::fs::write(folder.path().join(name), text).expect("write");
}

fn is_signed(folder: &ReleaseFolder, name: &str) -> bool {
    let text = std::fs::read_to_string(folder.path().join(name)).expect("read");
    matches!(
        DocumentSignature::read(&text),
        crate::domain::SignatureState::Signed { .. }
    )
}

/// A board with one open epic of the version whose whole body is `body`.
fn board_with_body(body: &str) -> FakeBoard {
    let board = FakeBoard::default();
    let id = TicketId::from(EPIC);
    board.add_epic(id, "tickets");
    board.set_body(id, body);
    board
}

#[test]
fn begin_says_the_objectives_were_not_written() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    folder.ensure().expect("ensure");
    let board = FakeBoard::default();
    assert_eq!(
        complete(&board, &folder, Phase::Objectives, "y\n"),
        Completion::Missing(vec!["the objectives were not written".to_owned()])
    );
    write_plain(&folder, "objectives.md", "  \n\n");
    assert_eq!(
        complete(&board, &folder, Phase::Objectives, "y\n"),
        Completion::Missing(vec!["the objectives were not written".to_owned()]),
        "an empty body is not written"
    );
    assert!(!is_signed(&folder, "objectives.md"));
}

#[test]
fn begin_signs_the_objectives_on_yes_and_opens_design() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(&folder, "objectives.md", "The objectives.\n");
    let board = board_with_epic(false);

    let done = complete(&board, &folder, Phase::Objectives, "y\n");

    assert_eq!(
        done,
        Completion::Signed(folder.path().join("objectives.md"), None)
    );
    let text = std::fs::read_to_string(folder.path().join("objectives.md")).expect("read");
    assert!(text.starts_with("---\nsigned: "), "{text}");
    assert_eq!(DocumentSignature::body(&text), "The objectives.\n");
    assert!(is_signed(&folder, "objectives.md"));
    let next = begin_as(
        &board,
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Present,
    );
    assert_eq!(
        next,
        BeginOutcome::Due {
            phase: Phase::Design,
            malformed: Vec::new()
        }
    );
}

#[test]
fn complete_phase_signs_an_unchanged_document() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(&folder, "objectives.md", "The objectives.\n");

    let done = complete(&board_with_epic(false), &folder, Phase::Objectives, "y\n");

    assert_eq!(
        done,
        Completion::Signed(folder.path().join("objectives.md"), None)
    );
    assert!(is_signed(&folder, "objectives.md"));
}

#[test]
fn complete_phase_leaves_a_document_edited_during_the_prompt_unsigned() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(&folder, "objectives.md", "The objectives.\n");
    let path = folder.path().join("objectives.md");
    let rewrite = |_prompt: &str| {
        std::fs::write(&path, "The objectives, rewritten.\n")?;
        Ok("y\n".to_owned())
    };

    let done = complete_phase(
        &board_with_epic(false),
        &folder,
        VERSION,
        Phase::Objectives,
        UNIX_EPOCH,
        &rewrite,
    )
    .expect("completes");

    assert_eq!(done, Completion::Changed(path.clone()));
    assert_eq!(
        std::fs::read_to_string(&path).expect("read"),
        "The objectives, rewritten.\n",
        "byte for byte, no block"
    );
}

#[test]
fn complete_phase_signs_on_enter_and_on_yes() {
    for answer in ["\n", "y\n", "yes\n"] {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = folder_in(dir.path());
        write_plain(&folder, "objectives.md", "The objectives.\n");

        let done = complete(&board_with_epic(false), &folder, Phase::Objectives, answer);

        assert_eq!(
            done,
            Completion::Signed(folder.path().join("objectives.md"), None),
            "{answer:?}"
        );
        assert!(is_signed(&folder, "objectives.md"), "{answer:?}");
    }
}

#[test]
fn begin_leaves_the_objectives_unsigned_on_no() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(&folder, "objectives.md", "The objectives.\n");
    for answer in ["n\n", "no\n", "nope\n", ""] {
        assert_eq!(
            complete(&board_with_epic(false), &folder, Phase::Objectives, answer),
            Completion::NotSigned(folder.path().join("objectives.md")),
            "{answer:?}"
        );
        let text = std::fs::read_to_string(folder.path().join("objectives.md")).expect("read");
        assert_eq!(text, "The objectives.\n", "no block");
    }
}

#[test]
fn begin_names_a_missing_epic_after_design() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(&folder, "design.md", "The design.\n");

    let done = complete(&FakeBoard::default(), &folder, Phase::Design, "y\n");

    let Completion::Missing(missing) = done else {
        panic!("expected missing, got {done:?}");
    };
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(missing[0].contains("no open epic of 0.6.0"), "{missing:?}");
    assert!(!is_signed(&folder, "design.md"));
}

#[test]
fn begin_names_a_missing_design_document() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    folder.ensure().expect("ensure");

    let done = complete(&board_with_epic(false), &folder, Phase::Design, "y\n");

    let Completion::Missing(missing) = done else {
        panic!("expected missing, got {done:?}");
    };
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(
        missing[0].contains("design.md was not written"),
        "{missing:?}"
    );
}

#[test]
fn begin_ignores_an_epic_with_only_its_release_line() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(&folder, "design.md", "The design.\n");
    for body in [
        "Release: 0.6.0",
        "Release: 0.6.0\n",
        "Release: 0.6.0\n\n  \n",
    ] {
        let done = complete(&board_with_body(body), &folder, Phase::Design, "y\n");
        assert!(matches!(done, Completion::Missing(_)), "{body:?}: {done:?}");
    }
    assert!(!is_signed(&folder, "design.md"));
}

#[test]
fn begin_signs_the_design_and_lists_the_epics() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_signed(&folder, "objectives.md", "Objectives.\n");
    write_plain(&folder, "design.md", "The design.\n");
    let board = board_with_epic(false);

    let done = complete(&board, &folder, Phase::Design, "y\n");

    assert_eq!(
        done,
        Completion::Signed(folder.path().join("design.md"), None)
    );
    assert!(is_signed(&folder, "design.md"));
    let outcome = begin_as(
        &board,
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Present,
    );
    let BeginOutcome::NothingDue(epics) = outcome else {
        panic!("expected nothing due, got {outcome:?}");
    };
    assert_eq!(epics.len(), 1);
}

#[test]
fn begin_asks_nothing_of_a_document_already_signed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_signed(&folder, "design.md", "The design.\n");
    let ask = |_: &str| -> std::io::Result<String> { panic!("no prompt for a signed document") };
    let done = complete_phase(
        &board_with_epic(false),
        &folder,
        VERSION,
        Phase::Design,
        UNIX_EPOCH,
        &ask,
    )
    .expect("completes");
    assert_eq!(
        done,
        Completion::Signed(folder.path().join("design.md"), None)
    );
}

#[test]
fn begin_signing_again_replaces_the_block() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(&folder, "objectives.md", "The objectives.\n");
    complete(&board_with_epic(false), &folder, Phase::Objectives, "y\n");
    let path = folder.path().join("objectives.md");
    let edited = std::fs::read_to_string(&path)
        .expect("read")
        .replace("The objectives.", "Edited objectives.");
    std::fs::write(&path, edited).expect("write");

    complete(&board_with_epic(false), &folder, Phase::Objectives, "y\n");

    let text = std::fs::read_to_string(&path).expect("read");
    assert_eq!(text.matches("signed: ").count(), 1, "{text}");
    assert_eq!(DocumentSignature::body(&text), "Edited objectives.\n");
    assert!(is_signed(&folder, "objectives.md"));
}

#[test]
fn begin_writes_no_signoff() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(&folder, "objectives.md", "The objectives.\n");
    write_plain(&folder, "design.md", "The design.\n");
    let board = board_with_epic(false);
    complete(&board, &folder, Phase::Objectives, "y\n");
    complete(&board, &folder, Phase::Design, "n\n");
    complete(&board, &folder, Phase::Design, "y\n");
    complete(&FakeBoard::default(), &folder, Phase::Design, "y\n");
    assert!(!folder.has_signoff());
    assert!(!folder.path().join("signoff.md").exists());
}

#[test]
fn begin_phase_objectives_reopens_a_signed_document() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = signed_folder(dir.path());
    let board = board_with_epic(true);
    let outcome = begin_phase(
        &board,
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Present,
        Some(Phase::Objectives),
    );
    assert_eq!(
        outcome,
        BeginOutcome::Due {
            phase: Phase::Objectives,
            malformed: Vec::new()
        }
    );
    // The action edits the signed document; signing again leaves one fresh block.
    let path = folder.path().join("objectives.md");
    let edited = std::fs::read_to_string(&path)
        .expect("read")
        .replace("Objectives.", "Changed objectives.");
    std::fs::write(&path, edited).expect("write");
    let done = complete(&board, &folder, Phase::Objectives, "y\n");
    assert_eq!(done, Completion::Signed(path.clone(), None));
    let text = std::fs::read_to_string(&path).expect("read");
    assert_eq!(text.matches("signed: ").count(), 1, "{text}");
    assert_eq!(DocumentSignature::body(&text), "Changed objectives.\n");
    assert!(is_signed(&folder, "objectives.md"));
}

#[test]
fn begin_phase_design_is_refused_without_signed_objectives() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_signed(&folder, "understanding.md", "Understanding.\n");
    write_plain(&folder, "objectives.md", "The objectives.\n");
    let outcome = begin_phase(
        &board_with_epic(false),
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Present,
        Some(Phase::Design),
    );
    assert_eq!(
        outcome,
        BeginOutcome::Refused(BeginRefusal::ObjectivesNotSigned)
    );
    let BeginOutcome::Refused(refusal) = outcome else {
        unreachable!()
    };
    assert!(!refusal.to_string().contains('\n'), "one sentence");
}

#[test]
fn begin_phase_design_runs_with_signed_objectives() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = signed_folder(dir.path());
    let outcome = begin_phase(
        &board_with_epic(true),
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Present,
        Some(Phase::Design),
    );
    assert_eq!(
        outcome,
        BeginOutcome::Due {
            phase: Phase::Design,
            malformed: Vec::new()
        }
    );
    project_action(dir.path(), "design", RECORD);
    assert_eq!(run_due(dir.path(), &folder, Phase::Design), PhaseRun::Done);
    let seen = seen(dir.path());
    assert_eq!(seen[1], "design");
    assert_eq!(
        Path::new(&seen[3]),
        folder.path().join("objectives.md"),
        "{seen:?}"
    );
}

#[test]
fn the_ready_file_is_named_by_version_and_phase_under_zaf() {
    assert_eq!(
        ready_file(
            Path::new("/srv/ways/.zaf"),
            "0.5.3",
            Phase::Objectives,
            "00ff"
        ),
        Path::new("/srv/ways/.zaf/begin/0.5.3/objectives.00ff.ready")
    );
    assert_eq!(
        ready_file(Path::new("/srv/ways/.zaf"), "0.5.3", Phase::Design, "00ff"),
        Path::new("/srv/ways/.zaf/begin/0.5.3/design.00ff.ready")
    );
    let (one, two) = (session_token(), session_token());
    assert_eq!(one.len(), 16);
    assert!(one.chars().all(|c| c.is_ascii_hexdigit()), "{one}");
    assert_ne!(one, two, "each session its own name");
    assert_eq!(
        phase_env(&folder_in(Path::new("/srv/ways")), VERSION, Phase::Design).ready,
        None,
        "zaf begin on a terminal watches for no file"
    );
}

#[test]
fn the_ready_file_or_exit_0_leads_to_the_signature_whatever_the_code() {
    let failed = |exit: u8| PhaseRun::Undone {
        outcome: RunOutcome {
            result: RunResult::Fail,
            name: "objectives".to_owned(),
            tier: None,
            exit,
            meaning: Some("undeclared".to_owned()),
            seconds: 1.0,
            log: None,
            on_terminal: true,
        },
    };
    let not_run = PhaseRun::NotRun {
        outcome: RunOutcome::not_run("objectives", None, "no such action".to_owned()),
    };
    assert!(
        leads_to_sign(false, &PhaseRun::Done),
        "exit 0, an older pack"
    );
    assert!(leads_to_sign(true, &PhaseRun::Done));
    assert!(leads_to_sign(true, &failed(129)), "hung up once ready");
    assert!(leads_to_sign(true, &failed(1)));
    assert!(!leads_to_sign(false, &failed(1)), "ended early, not ready");
    assert!(!leads_to_sign(false, &not_run));
    assert!(!leads_to_sign(true, &not_run), "a run that never started");
}

#[test]
fn begin_ready_writes_the_named_file_and_refuses_without_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let file = dir.path().join(".zaf/begin/0.5.3/design.ready");

    let written = mark_ready(Some(&file), UNIX_EPOCH).expect("written");

    assert_eq!(written, file);
    assert_eq!(
        std::fs::read_to_string(&file).expect("the file"),
        "1970-01-01T00:00:00Z\n"
    );
    assert!(matches!(
        mark_ready(None, UNIX_EPOCH),
        Err(ReadyError::Unset)
    ));
    assert!(matches!(
        mark_ready(Some(Path::new("")), UNIX_EPOCH),
        Err(ReadyError::Unset)
    ));
    let elsewhere = dir.path().join("notes.md");
    assert!(matches!(
        mark_ready(Some(&elsewhere), UNIX_EPOCH),
        Err(ReadyError::NotReadyFile(_))
    ));
    assert!(!elsewhere.exists(), "nothing written");
    let refusal = ReadyError::Unset.to_string();
    assert!(refusal.contains("ZAF_READY is unset"), "{refusal}");
    assert!(!refusal.contains('\n'), "one sentence");
}

#[test]
fn begin_ready_never_writes_through_a_link() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = dir.path().join(".zaf/begin/0.5.3");
    std::fs::create_dir_all(&folder).expect("folder");
    let target = dir.path().join("precious.ready");
    std::fs::write(&target, "keep me\n").expect("target");
    let file = folder.join("design.cafe.ready");
    std::os::unix::fs::symlink(&target, &file).expect("a planted link");

    let refused = mark_ready(Some(&file), UNIX_EPOCH);

    assert!(matches!(refused, Err(ReadyError::Io { .. })), "{refused:?}");
    assert_eq!(
        std::fs::read_to_string(&target).expect("still there"),
        "keep me\n"
    );
    assert!(!is_ready(&file), "a link is no ready file");

    // Said twice by the session: the file is there, and that is fine.
    let real = folder.join("design.beef.ready");
    mark_ready(Some(&real), UNIX_EPOCH).expect("written");
    mark_ready(Some(&real), UNIX_EPOCH).expect("said again");
    assert!(is_ready(&real));
}

#[test]
fn a_signature_is_written_whole_beside_the_document_then_renamed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let document = dir.path().join("design.md");
    std::fs::write(&document, "old\n").expect("document");
    std::fs::set_permissions(&document, std::fs::Permissions::from_mode(0o640)).expect("mode");

    super::replace_whole(&document, "new\n").expect("replaced");

    assert_eq!(std::fs::read_to_string(&document).expect("read"), "new\n");
    let mode = std::fs::metadata(&document)
        .expect("meta")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o640, "its mode is kept");
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .expect("folder")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(left.len(), 1, "no temporary file left: {left:?}");
}

#[test]
fn signing_a_linked_document_signs_the_file_it_links_to() {
    let dir = tempfile::tempdir().expect("temp dir");
    let kept = dir.path().join("kept");
    std::fs::create_dir(&kept).expect("folder");
    let real = kept.join("real-design.md");
    std::fs::write(&real, "# Design\n").expect("real");
    let release = dir.path().join("release");
    std::fs::create_dir(&release).expect("release");
    let document = release.join("design.md");
    std::os::unix::fs::symlink(&real, &document).expect("a link");

    super::replace_whole(&document, "# Design\nsigned\n").expect("replaced");

    assert!(
        std::fs::symlink_metadata(&document)
            .expect("there")
            .file_type()
            .is_symlink(),
        "the link stays a link"
    );
    assert_eq!(
        std::fs::read_to_string(&real).expect("real"),
        "# Design\nsigned\n"
    );
    let left = |folder: &Path| std::fs::read_dir(folder).expect("folder").count();
    assert_eq!(left(&kept), 1, "no temporary file left beside the real one");
    assert_eq!(left(&release), 1, "nor beside the link");
}

const UNDERSTANDING_OK: &str =
    "## What I understood\nx\n\n## Deliverables\n- **DL1.** One.\n- **DL2.** Two.\n";

/// The completion of `understanding.md` holding `text`, the Engineer answering yes.
fn complete_understanding(text: &str) -> Completion {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(&folder, "understanding.md", text);
    complete(&FakeBoard::default(), &folder, Phase::Understanding, "y\n")
}

fn assert_missing(done: &Completion, needle: &str) {
    match done {
        Completion::Missing(lines) => {
            assert!(lines.iter().any(|l| l.contains(needle)), "{lines:?}");
        }
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn document_with_an_unclear_line_is_not_signed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(
        &folder,
        "objectives.md",
        "The objectives.\nUnclear: DL2: what is meant?\n",
    );
    let done = complete(&board_with_epic(false), &folder, Phase::Objectives, "y\n");
    assert_missing(&done, "Unclear: DL2: what is meant?");
    assert!(!is_signed(&folder, "objectives.md"));
}

#[test]
fn understanding_without_deliverables_is_not_signed() {
    assert_missing(
        &complete_understanding("## What I understood\nx\n"),
        "## Deliverables",
    );
}

#[test]
fn understanding_with_an_id_twice_is_not_signed() {
    let text = format!("{UNDERSTANDING_OK}- **DL1.** Again.\n");
    assert_missing(&complete_understanding(&text), "DL1 appears twice");
}

#[test]
fn understanding_with_a_backticked_span_in_deliverables_is_not_signed() {
    let text = format!("{UNDERSTANDING_OK}- **DL3.** Edit `a.rs`.\n");
    assert_missing(&complete_understanding(&text), "backticked");
}

#[test]
fn well_formed_understanding_is_asked_to_sign() {
    let done = complete_understanding(UNDERSTANDING_OK);
    assert!(matches!(done, Completion::Signed(..)), "{done:?}");
}

#[test]
fn begin_opens_understanding_when_due() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    let outcome = begin_as(
        &board_with_epic(false),
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Present,
    );
    assert_eq!(
        outcome,
        BeginOutcome::Due {
            phase: Phase::Understanding,
            malformed: Vec::new()
        }
    );
}

#[test]
fn begin_phase_understanding_opens_a_folder_with_signed_objectives() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = signed_folder(dir.path());
    let outcome = begin_phase(
        &board_with_epic(true),
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Present,
        Some(Phase::Understanding),
    );
    assert_eq!(
        outcome,
        BeginOutcome::Due {
            phase: Phase::Understanding,
            malformed: Vec::new()
        }
    );
}

#[test]
fn begin_refuses_objectives_before_a_signed_understanding() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    let outcome = begin_phase(
        &board_with_epic(false),
        &folder,
        &dir.path().join("state"),
        &[holder(1)],
        Terminal::Present,
        Some(Phase::Objectives),
    );
    let BeginOutcome::Refused(refusal) = outcome else {
        panic!("expected a refusal, got {outcome:?}");
    };
    assert_eq!(
        refusal.to_string(),
        "Understanding comes first: run `zaf begin --version 0.6.0`"
    );
}

#[test]
fn understanding_left_unwritten_is_missing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    let board = board_with_epic(false);
    let missing = |folder: &ReleaseFolder| {
        missing_after(&board, folder, VERSION, Phase::Understanding).expect("reads")
    };
    folder.ensure().expect("ensure");
    let unwritten = missing(&folder);
    assert_eq!(unwritten.len(), 1);
    assert!(unwritten[0].contains("understanding.md"));
    write_plain(&folder, "understanding.md", "  \n");
    assert_eq!(missing(&folder).len(), 1);
    write_plain(&folder, "understanding.md", UNDERSTANDING_OK);
    assert!(missing(&folder).is_empty());
}

#[test]
fn signed_understanding_leads_on_to_objectives() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    write_plain(&folder, "understanding.md", UNDERSTANDING_OK);
    assert_eq!(phase_due(&folder, &[], VERSION).phase, Phase::Understanding);
    let done = complete_phase(
        &board_with_epic(false),
        &folder,
        VERSION,
        Phase::Understanding,
        UNIX_EPOCH,
        &|_| Ok("y\n".to_owned()),
    )
    .expect("completes");
    assert!(matches!(done, Completion::Signed(..)), "{done:?}");
    assert!(is_signed(&folder, "understanding.md"));
    assert_eq!(phase_due(&folder, &[], VERSION).phase, Phase::Objectives);
}

#[test]
fn stale_document_is_asked_to_sign_though_unchanged() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    let later = UNIX_EPOCH + std::time::Duration::from_secs(60);
    folder.ensure().expect("ensure");
    std::fs::write(
        folder.path().join("understanding.md"),
        DocumentSignature::sign("Understanding.\n", later),
    )
    .expect("write");
    write_signed(&folder, "objectives.md", "Objectives.\n");
    assert_eq!(phase_due(&folder, &[], VERSION).phase, Phase::Objectives);
    let asked = std::cell::Cell::new(0);
    let done = complete_phase(
        &board_with_epic(false),
        &folder,
        VERSION,
        Phase::Objectives,
        later,
        &|_| {
            asked.set(asked.get() + 1);
            Ok("y\n".to_owned())
        },
    )
    .expect("completes");
    assert!(matches!(done, Completion::Signed(..)), "{done:?}");
    assert_eq!(asked.get(), 1);
    assert_eq!(phase_due(&folder, &[], VERSION).phase, Phase::Design);
}

/// The completion of `name` holding `text`, in a folder whose Understanding is `UNDERSTANDING_OK`
/// plus `extra`, or in one with no Understanding when `extra` is none.
fn complete_traced(name: &str, text: &str, extra: Option<&str>) -> Completion {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    if let Some(extra) = extra {
        let body = format!("{UNDERSTANDING_OK}{extra}");
        write_plain(&folder, "understanding.md", &body);
    }
    write_plain(&folder, name, text);
    complete(&board_with_epic(false), &folder, Phase::Objectives, "y\n")
}

#[test]
fn objectives_leaving_a_deliverable_out_are_not_signed() {
    let text = "| Id | Serves |\n|---|---|\n| O1 | DL1 |\n";
    let done = complete_traced("objectives.md", text, Some(""));
    assert_missing(&done, "DL2 is named in no row");
}

#[test]
fn objective_row_naming_no_deliverable_is_not_signed() {
    let text = "| O1 | DL1 DL2 |\n| O2 | nothing |\n";
    let done = complete_traced("objectives.md", text, Some(""));
    assert_missing(&done, "row O2 names no Deliverable");
}

#[test]
fn objective_row_naming_an_unknown_deliverable_is_not_signed() {
    let text = "| O1 | DL1 DL2 DL9 |\n";
    let done = complete_traced("objectives.md", text, Some(""));
    assert_missing(&done, "DL9, which understanding.md does not hold");
}

#[test]
fn deliverable_named_out_of_scope_is_traced() {
    let text = "| O1 | DL1 |\n\n## Out of scope\n- DL2: later.\n";
    let done = complete_traced("objectives.md", text, Some("- **DL3.** Gone. (dropped)\n"));
    assert!(matches!(done, Completion::Signed(..)), "{done:?}");
}

#[test]
fn scope_rows_are_traced_in_a_small_release() {
    let done = complete_traced("scope.md", "| S1 | DL1 |\n", Some(""));
    assert_missing(&done, "DL2 is named in no row");
}

#[test]
fn older_folder_objectives_skip_the_trace() {
    let done = complete_traced("objectives.md", "Objectives.\n", None);
    assert!(matches!(done, Completion::Signed(..)), "{done:?}");
}

/// A box that marks each command it wraps with `ZAF_TEST_BOX=yes` and notes its plan; none when
/// it holds `refuse`.
struct MarkLock {
    wrapped: std::sync::Mutex<Vec<crate::ports::LockPlan>>,
    refuse: Option<&'static str>,
}

impl MarkLock {
    fn new(refuse: Option<&'static str>) -> Self {
        Self {
            wrapped: std::sync::Mutex::new(Vec::new()),
            refuse,
        }
    }
}

impl crate::ports::SessionLock for MarkLock {
    fn wrap(
        &self,
        mut command: std::process::Command,
        plan: &crate::ports::LockPlan,
    ) -> Result<std::process::Command, crate::ports::NoLock> {
        if let Some(reason) = self.refuse {
            return Err(crate::ports::NoLock(reason.to_owned()));
        }
        self.wrapped.lock().expect("lock").push(plan.clone());
        command.env("ZAF_TEST_BOX", "yes");
        Ok(command)
    }
}

/// [`run_phase_in_box`] with the real action runner in the project at `root`, the box `lock` and
/// `fetch`.
fn run_boxed(
    root: &Path,
    folder: &ReleaseFolder,
    lock: &std::sync::Arc<MarkLock>,
    fetch: &dyn Fn() -> Result<(), String>,
) -> SessionRun {
    let home = root.join("home");
    let opening = SessionOpening {
        lock: crate::app::actions::SessionBox(lock.clone()),
        fetch,
        commit: &|| Ok("abc1234".to_owned()),
    };
    let run = |name: &str, env: PhaseEnv| {
        run_action(
            &RunRequest {
                name,
                args: &[],
                cwd: root,
                project_root: Some(root),
                places: None,
                home: &home,
                timeout_minutes: 1,
                minute: crate::app::actions::MINUTE,
                nesting: Nesting::default(),
                caller: Caller::Engineer,
                only: None,
                slice: None,
                env: std::collections::BTreeMap::new(),
                manifest: None,
                terminal: Terminal::Absent,
                run: None,
                phase: None,
                vcs: None,
                settings: std::collections::BTreeMap::new(),
            }
            .with_phase(env),
        )
    };
    run_phase_in_box(folder, VERSION, Phase::Objectives, None, &opening, &run).expect("runs")
}

const BOX_RECORD: &str = "echo \"${ZAF_TEST_BOX-open}\" > \"$ZAF_ROOT/boxed\"\nif test -f \"$ZAF_ROOT/fetched\"; then echo yes > \"$ZAF_ROOT/after-fetch\"; fi";

#[test]
fn begin_in_a_terminal_runs_in_the_box() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    project_action(dir.path(), "objectives", BOX_RECORD);
    let lock = std::sync::Arc::new(MarkLock::new(None));

    let ran = run_boxed(dir.path(), &folder, &lock, &|| Ok(()));

    assert_eq!(ran, SessionRun::Ran(PhaseRun::Done));
    let boxed = std::fs::read_to_string(dir.path().join("boxed")).expect("boxed");
    assert_eq!(boxed.trim(), "yes", "the action's body ran in the box");
    let plans = lock.wrapped.lock().expect("lock");
    let plan = plans.last().expect("a plan");
    assert!(
        plan.writable.contains(&folder.path().to_owned()),
        "{plan:?}"
    );
}

#[test]
fn begin_without_a_box_opens_no_session() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    project_action(dir.path(), "objectives", BOX_RECORD);
    let lock = std::sync::Arc::new(MarkLock::new(Some("install bubblewrap")));

    let ran = run_boxed(dir.path(), &folder, &lock, &|| Ok(()));

    assert!(
        matches!(&ran, SessionRun::Refused(SessionRefusal::NoBox(_))),
        "{ran:?}"
    );
    assert!(!dir.path().join("boxed").exists(), "the action never ran");
}

#[test]
fn project_is_fetched_before_the_session_opens() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    project_action(dir.path(), "objectives", BOX_RECORD);
    let lock = std::sync::Arc::new(MarkLock::new(None));
    let root = dir.path().to_owned();
    let fetch = move || std::fs::write(root.join("fetched"), "").map_err(|error| error.to_string());

    let ran = run_boxed(dir.path(), &folder, &lock, &fetch);

    assert_eq!(ran, SessionRun::Ran(PhaseRun::Done));
    assert!(
        dir.path().join("after-fetch").exists(),
        "the session opened after the fetch"
    );
}

#[test]
fn project_that_cannot_be_fetched_opens_no_session() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    project_action(dir.path(), "objectives", BOX_RECORD);
    let lock = std::sync::Arc::new(MarkLock::new(None));

    let ran = run_boxed(dir.path(), &folder, &lock, &|| Err("no route".to_owned()));

    assert_eq!(
        ran,
        SessionRun::Refused(SessionRefusal::NotFetched("no route".to_owned()))
    );
    assert!(!dir.path().join("boxed").exists(), "the action never ran");
}

#[test]
fn phase_header_names_the_commit_and_the_lock() {
    let header = phase_header("abc1234");
    assert!(header.contains("abc1234"), "{header}");
    assert!(header.contains("read-only"), "{header}");
    assert!(header.contains("refused"), "{header}");
}

#[test]
fn phase_header_says_how_to_read_history_without_writing() {
    let header = phase_header("abc1234");
    assert!(header.contains("jj --ignore-working-copy log"), "{header}");
}

#[test]
fn boxed_session_carries_the_header_in_its_environment() {
    let dir = tempfile::tempdir().expect("temp dir");
    let folder = folder_in(dir.path());
    project_action(
        dir.path(),
        "objectives",
        "printf '%s' \"$ZAF_PHASE_HEADER\" > \"$ZAF_ROOT/header\"",
    );
    let lock = std::sync::Arc::new(MarkLock::new(None));
    let ran = run_boxed(dir.path(), &folder, &lock, &|| Ok(()));
    assert_eq!(ran, SessionRun::Ran(PhaseRun::Done));
    let header = std::fs::read_to_string(dir.path().join("header")).expect("header");
    assert_eq!(header, phase_header("abc1234"));
}
