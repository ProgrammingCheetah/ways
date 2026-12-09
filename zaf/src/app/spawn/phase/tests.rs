use std::cell::Cell;

use super::*;

#[test]
fn the_exit_code_is_recorded() {
    let dir = tempfile::tempdir().expect("temp dir");

    record_exit(dir.path(), 3).expect("record");

    // The decimal code and a newline, and no staging file left behind.
    assert_eq!(
        std::fs::read_to_string(dir.path().join(EXIT_FILE)).expect("exit"),
        "3\n"
    );
    assert!(!dir.path().join("exit.new").exists());
    assert_eq!(exit_code(Some(3), None), 3);
    assert_eq!(exit_code(Some(0), None), 0);
}

#[test]
fn a_killed_phase_records_its_signal() {
    // SIGTERM is 15, so the shell's convention is 143; SIGKILL is 137.
    assert_eq!(exit_code(None, Some(15)), 143);
    assert_eq!(exit_code(None, Some(9)), 137);
    let dir = tempfile::tempdir().expect("temp dir");

    record_exit(dir.path(), exit_code(None, Some(15))).expect("record");

    assert_eq!(
        std::fs::read_to_string(dir.path().join(EXIT_FILE)).expect("exit"),
        "143\n"
    );
}

#[test]
fn the_exit_is_written_before_post_phase() {
    let dir = tempfile::tempdir().expect("temp dir");
    let seen = Cell::new(None);

    // What follows the exit sees the file already there, whole.
    end(dir.path(), 7, &HeadEnd::Unknown, &|| {
        seen.set(std::fs::read_to_string(dir.path().join(EXIT_FILE)).ok());
    })
    .expect("end");

    assert_eq!(seen.take().as_deref(), Some("7\n"));
}

#[test]
fn what_follows_still_runs_when_the_exit_cannot_be_written() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ran = Cell::new(false);

    // A run folder that is gone cannot take the file; the error comes back, the rest still runs.
    let result = end(&dir.path().join("gone"), 1, &HeadEnd::Unknown, &|| {
        ran.set(true)
    });

    assert!(result.is_err());
    assert!(ran.get());
}

/// A project on disk whose task 7, of a signed and challenged epic, stands at `merge`, a `zaf`-kind
/// action: what two ticks that overlap both read.
struct Inline {
    _dir: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
    state_dir: PathBuf,
    board: crate::fakes::FakeBoard,
    forge: crate::fakes::FakeForge,
    manifest: Manifest,
}

impl Inline {
    fn new() -> Self {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("project");
        let home = dir.path().join("home");
        let state_dir = root.join(".zaf");
        std::fs::create_dir_all(state_dir.join("actions")).expect("actions");
        std::fs::create_dir_all(&home).expect("home");
        let file = state_dir.join("actions/merge");
        std::fs::write(
            &file,
            "#!/bin/sh\n# zaf description: merge\n# zaf 1: failed\n\
             # zaf kind: zaf\n# zaf ends: merged\nexit 0\n",
        )
        .expect("action");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let board = crate::fakes::FakeBoard::default();
        board.add_challenged_epic(TicketId::from(2), "Issue 2");
        board.add_ticket(crate::domain::Ticket {
            id: TicketId::from(7),
            epic: Some(TicketId::from(2)),
            title: "Issue 7".into(),
            body: "Goal: do it\nOwned paths: src/\nInterfaces: none\nDesign pages: none\n\
                   Acceptance:\n  - it works\nTests: it_works\nSecurity trigger: no\n\
                   Model: sonnet\nSize: S\nBlocked by: none\n"
                .into(),
            state: Some(crate::domain::TicketState::Claimed),
            url: "".into(),
            kind: None,
        });
        let manifest = "[project]\nname = \"bookshelf\"\n\n\
                        [board]\nkind = \"github-issues\"\nrepo = \"example/board\"\n\n\
                        [phases]\nTask = [\"merge\"]\n"
            .parse()
            .expect("manifest parses");
        Self {
            _dir: dir,
            root,
            home,
            state_dir,
            board,
            forge: crate::fakes::FakeForge::default(),
            manifest,
        }
    }

    /// Opens the run folder of `merge` on task 7 for the tick `this`, every process in `alive`
    /// running.
    fn open(&self, this: &Holder, alive: &dyn Fn(&Holder) -> bool) -> Result<PathBuf, PhaseError> {
        let ports = Ports {
            board: &self.board,
            forge: &self.forge,
            ci_filter: None,
            manifest: &self.manifest,
            root: &self.root,
            home: &self.home,
            state_dir: &self.state_dir,
            alive,
            version: None,
            now: SystemTime::now(),
            vcs: None,
        };
        open_inline(
            &ports,
            TicketId::from(7),
            &ActionName::from("merge"),
            this,
            None,
        )
        .map(|opened| opened.run_dir)
    }
}

fn tick_process(pid: u32) -> Holder {
    Holder {
        pid,
        start: "100".to_owned(),
    }
}

#[test]
fn a_second_tick_finds_the_first_ticks_inline_run_and_runs_nothing() {
    let scene = Inline::new();
    let (first, second) = (tick_process(10), tick_process(20));
    let alive = |holder: &Holder| *holder == first || *holder == second;

    // Both ticks read the lane before either run began; the first opens its folder.
    let run = scene
        .open(&first, &alive)
        .expect("the first tick runs merge");
    assert_eq!(
        std::fs::read_to_string(run.join(record::INLINE_FILE)).expect("the inline mark"),
        first.to_string()
    );

    // The second asks the gate again under the lock, and finds the first run there, running.
    let refused = scene.open(&second, &alive);
    assert!(
        matches!(&refused, Err(PhaseError::Refused(reason)) if reason.contains("merge")),
        "{refused:?}"
    );
    let folders = std::fs::read_dir(scene.state_dir.join(PHASES_DIR))
        .expect("the run folders")
        .count();
    assert_eq!(folders, 1, "no second folder");
}

#[test]
fn an_inline_run_whose_tick_is_gone_no_longer_reads_running() {
    let scene = Inline::new();
    let first = tick_process(10);
    scene
        .open(&first, &|holder| *holder == first)
        .expect("opened");

    // The tick died mid-run: its mark names no live process, and the run reads as ended. The gate
    // then decides from the run as it stands, not from a run that holds the ticket for ever.
    let runs = record::read_runs(
        &scene.state_dir.join(PHASES_DIR),
        TicketId::from(7),
        &|_| false,
    )
    .expect("the runs read");
    assert_eq!(runs.len(), 1);
    assert!(!runs[0].alive, "{runs:?}");
    // While it lives, it reads running.
    let runs = record::read_runs(
        &scene.state_dir.join(PHASES_DIR),
        TicketId::from(7),
        &|holder| *holder == first,
    )
    .expect("the runs read");
    assert!(runs[0].alive, "{runs:?}");
}

/// A planned ticket's phase run is launched with what is derived from its sections: the run
/// folder holds size `M` for two behaviours sized `S`, and the launcher reads it back. A run
/// carries a size and no model of its own; the model (`sonnet`) is derived by the same
/// [`TaskBody`] from the same body.
#[test]
fn phase_run_uses_planned_ticket_model() {
    let scene = Inline::new();
    scene.board.add_ticket(crate::domain::Ticket {
        id: TicketId::from(7),
        epic: Some(TicketId::from(2)),
        title: "Issue 7".into(),
        body: crate::fakes::PLANNED_M_BODY.into(),
        state: Some(crate::domain::TicketState::Claimed),
        url: "".into(),
        kind: None,
    });
    let ports = Ports {
        board: &scene.board,
        forge: &scene.forge,
        ci_filter: None,
        manifest: &scene.manifest,
        root: &scene.root,
        home: &scene.home,
        state_dir: &scene.state_dir,
        alive: &|_: &Holder| false,
        version: None,
        now: SystemTime::now(),
        vcs: None,
    };

    let started = start(&ports, TicketId::from(7), "merge", &|_| Ok(tick_process(1)))
        .expect("a planned task starts");

    let launch = launch_of(&started.run_dir).expect("the folder reads back");
    assert_eq!(launch.size, "M");
    let body = crate::domain::TaskBody::parse(crate::fakes::PLANNED_M_BODY).expect("parses");
    assert_eq!(body.model(), crate::domain::TaskModel::Sonnet);
}

/// A project where task 7 stands at `implement`, a model action, with one slot in all.
fn one_slot_scene() -> Inline {
    use std::os::unix::fs::PermissionsExt;
    let mut scene = Inline::new();
    let file = scene.state_dir.join("actions/implement");
    std::fs::write(
        &file,
        "#!/bin/sh\n# zaf description: implement\n# zaf 1: failed\n# zaf kind: model\n# zaf ends: merged\nexit 0\n",
    )
    .expect("action");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    scene.manifest = "[project]\nname = \"bookshelf\"\n\n\
                      [board]\nkind = \"github-issues\"\nrepo = \"example/board\"\n\n\
                      [spawn]\nslots = 1\n\n\
                      [phases]\nTask = [\"implement\"]\n"
        .parse()
        .expect("manifest parses");
    scene
}

/// A live run of `role` on epic 2 in the scene's run folders.
fn live_run(scene: &Inline, role: &str) {
    let planned = crate::app::spawn::tick::PlannedLaunch {
        instance: Instance {
            role: crate::domain::RoleName::from(role),
            epic: TicketId::from(2),
            number: crate::domain::InstanceNumber::from(1),
        },
    };
    crate::app::spawn::runs::reserve(
        &scene.state_dir,
        &planned,
        &tick_process(4343),
        "2026-12-01T01:00:00Z",
    )
    .expect("reserves");
}

fn start_implement(scene: &Inline) -> Result<Started, PhaseError> {
    let ports = Ports {
        board: &scene.board,
        forge: &scene.forge,
        ci_filter: None,
        manifest: &scene.manifest,
        root: &scene.root,
        home: &scene.home,
        state_dir: &scene.state_dir,
        alive: &|_: &Holder| true,
        version: None,
        now: SystemTime::now(),
        vcs: None,
    };
    start(&ports, TicketId::from(7), "implement", &|_| {
        Ok(tick_process(1))
    })
}

#[test]
fn spawn_phase_slots_leave_out_the_bookkeeper() {
    let scene = one_slot_scene();
    live_run(&scene, "bookkeeper");
    let started = start_implement(&scene);
    assert!(started.is_ok(), "the only slot is free: {started:?}");
}

#[test]
fn spawn_phase_slots_count_every_other_run() {
    let scene = one_slot_scene();
    live_run(&scene, "planning");
    let refused = start_implement(&scene);
    assert!(
        matches!(&refused, Err(PhaseError::Refused(why)) if why.contains("every slot is in use (1 of 1)")),
        "{refused:?}"
    );
}

/// The mark the build stop writes, as of now.
fn stop_mark() -> mark::Stopped {
    mark::Stopped {
        version: "0.6.1".to_owned(),
        at: SystemTime::now(),
    }
}

/// The phase run folders under the scene's state folder.
fn phase_folders(scene: &Inline) -> usize {
    std::fs::read_dir(scene.state_dir.join(PHASES_DIR)).map_or(0, Iterator::count)
}

#[test]
fn an_inline_run_is_not_opened_once_the_build_is_stopped() {
    let scene = Inline::new();
    let tick = tick_process(10);
    mark::mark_stopped(&scene.state_dir, &stop_mark()).expect("marked");

    let refused = scene.open(&tick, &|holder| *holder == tick);

    assert!(
        matches!(&refused, Err(PhaseError::Refused(reason)) if reason.contains("spawn start")),
        "{refused:?}"
    );
    assert_eq!(phase_folders(&scene), 0, "no run folder");
}

#[test]
fn a_start_waiting_for_the_lock_is_refused_by_a_stop_that_landed_meanwhile() {
    let scene = Inline::new();
    // The build stop holds the spawner's lock while it writes the mark.
    let held = lock(&scene.state_dir).expect("the lock");
    let started = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            let ports = Ports {
                board: &scene.board,
                forge: &scene.forge,
                ci_filter: None,
                manifest: &scene.manifest,
                root: &scene.root,
                home: &scene.home,
                state_dir: &scene.state_dir,
                alive: &|_: &Holder| false,
                version: None,
                now: SystemTime::now(),
                vcs: None,
            };
            start(&ports, TicketId::from(7), "merge", &|_| Ok(tick_process(1)))
        });
        // Long enough for the start to read no mark and wait on the lock.
        std::thread::sleep(std::time::Duration::from_millis(300));
        mark::mark_stopped(&scene.state_dir, &stop_mark()).expect("marked");
        drop(held);
        waiting.join().expect("the start ends")
    });

    assert!(
        matches!(&started, Err(PhaseError::Refused(reason)) if reason.contains("spawn start")),
        "{started:?}"
    );
    assert_eq!(phase_folders(&scene), 0, "no run folder");
}

/// Writes the action `name` into the scene, one that ends at `ends`.
fn add_action(scene: &Inline, name: &str, ends: &str) {
    use std::os::unix::fs::PermissionsExt;
    let file = scene.state_dir.join("actions").join(name);
    std::fs::write(
        &file,
        format!(
            "#!/bin/sh\n# zaf description: {name}\n# zaf 1: failed\n# zaf kind: zaf\n\
             # zaf ends: {ends}\nexit 0\n"
        ),
    )
    .expect("action");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("chmod");
}

/// The ports of `scene`, no process alive.
fn idle_ports(scene: &Inline) -> Ports<'_> {
    Ports {
        board: &scene.board,
        forge: &scene.forge,
        ci_filter: None,
        manifest: &scene.manifest,
        root: &scene.root,
        home: &scene.home,
        state_dir: &scene.state_dir,
        alive: &|_: &Holder| false,
        version: None,
        now: SystemTime::now(),
        vcs: None,
    }
}

/// A scene whose epic 2 is of `release`, and whose `[versions."0.7.0".phases]` runs `fast`.
fn versioned_scene(release: &str) -> Inline {
    let mut scene = Inline::new();
    add_action(&scene, "work", "exit");
    add_action(&scene, "fast", "exit");
    scene
        .board
        .set_body(TicketId::from(2), &format!("Release: {release}\n\nGoal."));
    scene.manifest = "[project]\nname = \"bookshelf\"\n\n\
                      [board]\nkind = \"github-issues\"\nrepo = \"example/board\"\n\n\
                      [strategies]\nbuild = [\"work\", \"merge\"]\n\
                      build-fast = [\"work\", \"fast\", \"merge\"]\n\n\
                      [phases]\nTask = \"build\"\n\n\
                      [versions.\"0.7.0\".phases]\nTask = \"build-fast\"\n"
        .parse()
        .expect("manifest parses");
    scene
}

/// The names of the phases the gather lists for task 7 of `scene`.
fn listed_names(scene: &Inline) -> Vec<String> {
    let ports = idle_ports(scene);
    let (_, beside) = crate::app::schedule::gather::gather_one(&ports, TicketId::from(7))
        .expect("reads")
        .expect("gathered");
    beside
        .list
        .iter()
        .map(|phase| phase.action.as_str().to_owned())
        .collect()
}

#[test]
fn task_of_a_fast_version_runs_fast() {
    let names = listed_names(&versioned_scene("0.7.0"));
    assert!(names.iter().any(|name| name == "fast"), "{names:?}");
}

#[test]
fn task_of_another_version_runs_no_fast() {
    let names = listed_names(&versioned_scene("0.6.9"));
    assert!(!names.iter().any(|name| name == "fast"), "{names:?}");
    assert!(names.iter().any(|name| name == "work"), "{names:?}");
}

#[test]
fn task_cannot_merge_before_pretty_ends() {
    let mut scene = Inline::new();
    add_action(&scene, "pretty", "exit");
    scene.manifest = "[project]\nname = \"bookshelf\"\n\n\
                      [board]\nkind = \"github-issues\"\nrepo = \"example/board\"\n\n\
                      [phases]\nTask = [\"pretty\", \"merge\"]\n"
        .parse()
        .expect("manifest parses");

    let refused = start(&idle_ports(&scene), TicketId::from(7), "merge", &|_| {
        Ok(tick_process(1))
    });

    assert!(
        matches!(refused, Err(PhaseError::Refused(_))),
        "{refused:?}"
    );
    assert_eq!(phase_folders(&scene), 0, "nothing was started");
}

/// A question a run of the pack's `pretty` raised holds the task, and once it is ruled `pretty`
/// starts again with the ruling in its brief (0.6.3 D62). A model action declares no `on-fail`: a
/// failed one runs itself again.
#[test]
fn ruled_pretty_question_runs_pretty_again() {
    use std::os::unix::fs::PermissionsExt;
    let (task, question) = (TicketId::from(7), TicketId::from(45));
    let mut scene = Inline::new();
    let file = scene.state_dir.join("actions/pretty");
    let packed = include_str!("../../../../../plugins/teams/actions/pretty");
    std::fs::write(&file, packed).expect("action");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    scene.manifest = "[project]\nname = \"bookshelf\"\n\n\
                      [board]\nkind = \"github-issues\"\nrepo = \"example/board\"\n\n\
                      [phases]\nTask = [\"pretty\", \"merge\"]\n"
        .parse()
        .expect("manifest parses");
    let pretty = ActionName::from("pretty");
    // A run of pretty that raised a question and exited 0.
    let head = CommitId::from("w1");
    let instance = Instance {
        role: RoleName::from("pretty"),
        epic: TicketId::from(2),
        number: InstanceNumber::from(1),
    };
    let run = record::open(
        &scene.state_dir.join(PHASES_DIR),
        &record::Opening {
            task,
            action: &pretty,
            head: Some(&head),
            size: TaskSize::S,
            instance: &instance,
            inline: None,
        },
    )
    .expect("opened");
    std::fs::write(run.join(record::QUESTIONS_FILE), "45\n").expect("questions");
    end(&run, 0, &HeadEnd::Left(Some(head)), &|| {}).expect("ended");
    let asked = crate::ports::NewQuestion {
        on: task,
        text: "Which way?".to_owned(),
        door: false,
    };
    scene.board.add_question(crate::domain::Ticket {
        id: question,
        epic: None,
        title: asked.title().into(),
        body: asked.body().into(),
        state: None,
        url: "".into(),
        kind: None,
    });
    let again = || {
        start(&idle_ports(&scene), task, "pretty", &|_| {
            Ok(tick_process(1))
        })
    };

    let held = again();
    assert!(matches!(held, Err(PhaseError::Refused(_))), "{held:?}");

    let ruling = crate::domain::RulingRecord::engineer("That way.");
    crate::ports::Board::record_ruling(&scene.board, question, &ruling).expect("ruled");
    scene.board.close_at(question, SystemTime::now());
    again().expect("pretty runs again");

    let pack = crate::app::brief::brief(
        &crate::app::brief::BriefQuery {
            task,
            instance: "pretty-instance-2-on-2",
            state_dir: &scene.state_dir,
            style: None,
            vocabulary: None,
            papers: &[],
        },
        &crate::app::brief::BriefPorts {
            board: &scene.board,
            design: None,
            nodes: None,
        },
    )
    .expect("a pack");
    let text = std::fs::read_to_string(pack.path).expect("reads");
    assert!(text.contains("ruling: That way."), "{text}");
}
