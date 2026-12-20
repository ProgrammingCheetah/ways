use std::path::{Path, PathBuf};

use super::*;

fn file() -> PathBuf {
    PathBuf::from(".zaf/actions/land")
}

fn parsed(text: &str) -> ParsedAction {
    parse(&file(), text).unwrap_or_else(|error| panic!("refused: {error}"))
}

/// The refusal for `text`: its line and reason.
fn refusal(text: &str) -> MetadataError {
    parse(&file(), text).expect_err("should be refused")
}

/// A valid block with `extra` lines after the two required ones.
fn block(extra: &str) -> String {
    format!("# zaf description: land it\n# zaf 1: failed\n{extra}echo body\n")
}

#[test]
fn metadata_parses_each_marker() {
    for marker in ["#", "//", "--", ";", "REM", "::", "///", ";;"] {
        let text = format!(
            "{marker} zaf description: do it\n{marker} zaf 1: failed\n{marker} zaf 2: broke\nbody\n"
        );
        let action = parsed(&text);
        assert_eq!(action.metadata.description, "do it", "marker {marker}");
        assert_eq!(action.metadata.codes.len(), 2, "marker {marker}");
        assert_eq!(action.body_line, 4, "marker {marker}");
    }
}

#[test]
fn metadata_ends_at_the_first_other_line() {
    // A shebang is skipped; the body starts at the first non-metadata line,
    // and a metadata-looking line after it is body.
    let text = "#!/bin/sh\n# zaf description: d\n# zaf 1: f\nset -e\n# zaf mode: 000\n";
    let action = parsed(text);
    assert_eq!(action.body_line, 4);
    assert_eq!(action.metadata.mode, ActionMode::DEFAULT);

    // A plain comment ends the block too.
    let action = parsed("# zaf description: d\n# zaf 1: f\n# just a comment\n# zaf 2: late\n");
    assert_eq!(action.body_line, 3);
    assert!(!action.metadata.codes.contains_key(&2));

    // A file that is all metadata has its body one past the last line.
    assert_eq!(parsed("# zaf description: d\n# zaf 1: f\n").body_line, 3);

    // Lookalikes are body: no blank after the marker, no colon, REM run on.
    for lookalike in [
        "#zaf mode: 000",
        "# zaf mode 000",
        "REMzaf mode: 000",
        "echo # zaf mode: 000",
    ] {
        let text = format!("# zaf description: d\n# zaf 1: f\n{lookalike}\n");
        assert_eq!(parsed(&text).body_line, 3, "{lookalike}");
    }

    // The shebang is only skipped on the first line.
    assert!(parse(&file(), "\n#!/bin/sh\n# zaf description: d\n# zaf 1: f\n").is_err());
}

#[test]
fn metadata_refusals_name_the_line() {
    // No metadata at all: the first line.
    let error = refusal("echo hi\n");
    assert_eq!((error.line, error.file.as_path()), (1, file().as_path()));
    assert!(
        error.to_string().starts_with(".zaf/actions/land:1: "),
        "{error}"
    );
    assert!(error.reason.contains("no metadata"), "{error}");

    // After a shebang, the line after it.
    assert_eq!(refusal("#!/bin/sh\necho hi\n").line, 2);
    assert_eq!(refusal("").line, 1);

    // No description, or no code 1: the line the block opens on.
    let error = refusal("# zaf 1: f\n");
    assert_eq!(error.line, 1);
    assert!(error.reason.contains("description"), "{error}");
    let error = refusal("#!/bin/sh\n# zaf description: d\n# zaf 2: f\n");
    assert_eq!(error.line, 2);
    assert!(error.reason.contains("code 1"), "{error}");

    // The rest name the offending line itself.
    for (extra, reason) in [
        ("# zaf 0: success\n", "code 0"),
        ("# zaf one: x\n", "unknown key"),
        ("# zaf 1.5: x\n", "not an integer"),
        ("# zaf 256: x\n", "1 to 255"),
        ("# zaf -3: x\n", "1 to 255"),
        ("# zaf 3:\n", "no meaning"),
        ("# zaf 1: again\n", "twice"),
        ("# zaf timeout: soon\n", "timeout"),
        ("# zaf timeout: 0\n", "timeout"),
        ("# zaf timeout: 1.5\n", "timeout"),
        ("# zaf timeout:\n", "timeout"),
        ("# zaf colour: red\n", "unknown key"),
        ("# zaf mode: 755\n# zaf mode: 750\n", "twice"),
        ("# zaf description: again\n", "twice"),
    ] {
        let error = refusal(&block(extra));
        let first_bad = extra.lines().last().expect("a line");
        let expected_line = 3 + extra.lines().count() - 1;
        assert_eq!(error.line, expected_line, "{first_bad}: {error}");
        assert!(error.reason.contains(reason), "{first_bad}: {error}");
    }

    // An empty description is not a description.
    assert_eq!(refusal("# zaf description:\n# zaf 1: f\n").line, 1);
}

#[test]
fn every_kind_parses() {
    for (value, kind) in [
        ("model", ActionKind::Model),
        ("wait", ActionKind::Wait),
        ("zaf", ActionKind::Zaf),
    ] {
        let action = parsed(&block(&format!("# zaf kind: {value}\n# zaf ends: exit\n")));
        assert_eq!(action.metadata.kind, Some(kind), "kind {value}");
        assert_eq!(kind.to_string(), value);
    }
}

#[test]
fn only_a_model_costs_the_budget() {
    assert!(ActionKind::Model.costs_budget());
    assert!(!ActionKind::Wait.costs_budget());
    assert!(!ActionKind::Zaf.costs_budget());
}

#[test]
fn an_unknown_kind_is_refused() {
    for value in ["agent", "", "Model", "model, wait"] {
        let error = refusal(&block(&format!("# zaf kind: {value}\n")));
        assert_eq!(error.line, 3, "kind {value:?}");
        for word in ["kind", "model", "wait", "zaf"] {
            assert!(error.reason.contains(word), "kind {value:?}: {error}");
        }
    }
    let error = refusal(&block("# zaf kind: wait\n# zaf kind: zaf\n"));
    assert_eq!(error.line, 4);
    assert!(error.reason.contains("twice"), "{error}");
}

#[test]
fn kind_is_optional() {
    assert_eq!(parsed(&block("")).metadata.kind, None);
}

#[test]
fn every_end_parses() {
    for (value, end) in [
        ("pr-open", PhaseEnd::PrOpen),
        ("review-posted", PhaseEnd::ReviewPosted),
        ("ci-done", PhaseEnd::CiDone),
        ("merged", PhaseEnd::Merged),
        ("exit", PhaseEnd::Exit),
    ] {
        let action = parsed(&block(&format!("# zaf kind: wait\n# zaf ends: {value}\n")));
        assert_eq!(action.metadata.ends, Some(end), "ends {value}");
        assert_eq!(end.to_string(), value);
    }
    assert_eq!(parsed(&block("")).metadata.ends, None);
}

#[test]
fn an_unknown_end_is_refused() {
    for value in ["done", "", "Exit", "pr-open, merged", "pr_open"] {
        let error = refusal(&block(&format!("# zaf kind: wait\n# zaf ends: {value}\n")));
        assert_eq!(error.line, 4, "ends {value:?}");
        for word in [
            "ends",
            "pr-open",
            "review-posted",
            "ci-done",
            "merged",
            "exit",
        ] {
            assert!(error.reason.contains(word), "ends {value:?}: {error}");
        }
    }
    let error = refusal(&block(
        "# zaf kind: wait\n# zaf ends: exit\n# zaf ends: merged\n",
    ));
    assert_eq!(error.line, 5);
    assert!(error.reason.contains("twice"), "{error}");
}

#[test]
fn every_kind_needs_an_end() {
    for kind in ["model", "wait", "zaf"] {
        let error = refusal(&block(&format!("# zaf kind: {kind}\n")));
        assert!(
            error.reason.contains("`land`"),
            "kind {kind} names the action: {error}"
        );
        assert!(error.reason.contains("ends"), "kind {kind}: {error}");
    }
}

#[test]
fn an_end_needs_a_kind() {
    let error = refusal(&block("# zaf ends: merged\n"));
    assert_eq!(error.line, 3);
    assert!(error.reason.contains("`land`"), "{error}");
    assert!(error.reason.contains("without a `kind`"), "{error}");
}

#[test]
fn on_fail_is_for_waits_and_zaf_actions() {
    let wait = parsed(&block(
        "# zaf kind: wait\n# zaf ends: ci-done\n# zaf on-fail: fix\n",
    ));
    assert_eq!(
        wait.metadata.on_fail,
        Some(ActionName::from("fix")),
        "a wait names its fix"
    );
    // A merge refused for a conflict starts the fix (slice 8).
    let merge = parsed(&block(
        "# zaf kind: zaf\n# zaf ends: merged\n# zaf on-fail: fix\n",
    ));
    assert_eq!(merge.metadata.on_fail, Some(ActionName::from("fix")));
    let error = refusal(&block(
        "# zaf kind: model\n# zaf ends: exit\n# zaf on-fail: fix\n",
    ));
    assert_eq!(error.line, 5);
    assert!(error.reason.contains("on-fail"), "{error}");
    assert!(error.reason.contains("wait"), "{error}");
    let error = refusal(&block("# zaf on-fail: fix\n"));
    assert_eq!(error.line, 3);
    assert!(error.reason.contains("on-fail"), "{error}");
    let error = refusal(&block(
        "# zaf kind: wait\n# zaf ends: exit\n# zaf on-fail:\n",
    ));
    assert_eq!(error.line, 5);
}

#[test]
fn a_wait_may_omit_on_fail() {
    let action = parsed(&block("# zaf kind: wait\n# zaf ends: review-posted\n"));
    assert_eq!(action.metadata.kind, Some(ActionKind::Wait));
    assert_eq!(action.metadata.on_fail, None);
}

#[test]
fn terminal_is_off_unless_declared() {
    assert!(!parsed(&block("")).metadata.terminal);
    assert!(parsed(&block("# zaf terminal: yes\n")).metadata.terminal);
}

#[test]
fn terminal_takes_only_yes_and_only_once() {
    for value in ["no", "Yes", "true", "", "yes please"] {
        let error = refusal(&block(&format!("# zaf terminal: {value}\n")));
        assert_eq!(error.line, 3, "terminal {value:?}");
        assert!(error.reason.contains("terminal"), "{value:?}: {error}");
        assert!(error.reason.contains("`yes`"), "{value:?}: {error}");
    }
    let error = refusal(&block("# zaf terminal: yes\n# zaf terminal: yes\n"));
    assert_eq!(error.line, 4);
    assert!(error.reason.contains("twice"), "{error}");
    // The unknown-key refusal names it among the keys.
    let error = refusal(&block("# zaf terminals: yes\n"));
    assert!(error.reason.contains("terminal and vcs"), "{error}");
}

#[test]
fn vcs_takes_only_jj_and_only_once() {
    let parsed = parse(Path::new(".zaf/actions/land"), &block("# zaf vcs: jj\n"))
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(parsed.metadata.jj_only);

    let error = refusal(&block("# zaf vcs: git\n"));
    assert!(error.reason.contains("is not `jj`"), "{error}");
    let error = refusal(&block("# zaf vcs: jj\n# zaf vcs: jj\n"));
    assert!(error.reason.contains("twice"), "{error}");
}

#[test]
fn only_the_metadata_line_marks_jj() {
    use crate::app::actions::marks_jj;
    assert!(marks_jj(
        "#!/bin/sh\n# zaf description: x\n# zaf vcs: jj\n# zaf 1: no\nbody\n"
    ));
    assert!(marks_jj("// zaf vcs: jj\n"));
    // Not a mark: a comment, the body, a description that says it, another value, no `zaf`.
    assert!(!marks_jj(
        "#!/bin/sh\n# zaf description: vcs: jj\n# jj\n# zaf 1: no\n"
    ));
    assert!(!marks_jj(
        "#!/bin/sh\n# zaf description: x\nbody\n# zaf vcs: jj\n"
    ));
    assert!(!marks_jj("# zaf description: x\n# vcs: jj\n"));
    assert!(!marks_jj("# zaf description: x\n# zaf vcs: jjx\n"));
    assert!(!marks_jj("# zaf description: x\n# zaf vcs:jj-ish\n"));
}

#[test]
fn terminal_is_not_for_a_phase_action() {
    for kind in ["model", "wait", "zaf"] {
        let error = refusal(&block(&format!(
            "# zaf kind: {kind}\n# zaf ends: exit\n# zaf terminal: yes\n"
        )));
        assert_eq!(error.line, 5, "kind {kind}: the terminal line");
        assert!(error.reason.contains("`land`"), "kind {kind}: {error}");
        assert!(error.reason.contains("`terminal`"), "kind {kind}: {error}");
        assert!(error.reason.contains("`kind`"), "kind {kind}: {error}");
    }
    // Declared in the other order, the same refusal on the same line.
    let error = refusal(&block(
        "# zaf terminal: yes\n# zaf kind: model\n# zaf ends: exit\n",
    ));
    assert_eq!(error.line, 3);
}

#[test]
fn the_stdio_plan_follows_the_file_and_the_caller() {
    let logged = parsed(&block("")).metadata;
    let terminal = parsed(&block("# zaf terminal: yes\n")).metadata;
    for (runs_as, caller) in [
        (RunsAs::Action, Terminal::Present),
        (RunsAs::Action, Terminal::Absent),
        (RunsAs::Hook, Terminal::Present),
        (RunsAs::Hook, Terminal::Absent),
    ] {
        assert_eq!(
            stdio_plan(&logged, runs_as, caller),
            Ok(StdioPlan::Logged),
            "{runs_as:?}, {caller:?}"
        );
    }
    assert_eq!(
        stdio_plan(&terminal, RunsAs::Action, Terminal::Present),
        Ok(StdioPlan::OnTerminal)
    );
    assert_eq!(
        stdio_plan(&terminal, RunsAs::Action, Terminal::Absent),
        Err("it needs a terminal, and this run has none")
    );
    let side = PtySide::new(7);
    assert_eq!(
        stdio_plan(&terminal, RunsAs::Action, Terminal::Pty(side)),
        Ok(StdioPlan::OnPty(side))
    );
    assert_eq!(
        stdio_plan(&logged, RunsAs::Action, Terminal::Pty(side)),
        Ok(StdioPlan::Logged),
        "a file that asks for no terminal is logged, whoever holds one"
    );
    for caller in [Terminal::Present, Terminal::Absent, Terminal::Pty(side)] {
        assert_eq!(
            stdio_plan(&terminal, RunsAs::Hook, caller),
            Err(HOOK_HAS_NO_TERMINAL),
            "{caller:?}"
        );
    }
}

#[test]
fn only_a_logged_run_takes_the_manifests_bound() {
    assert_eq!(StdioPlan::Logged.time_bound(None, 30), Some(30));
    assert_eq!(StdioPlan::Logged.time_bound(Some(5), 30), Some(5));
    assert_eq!(StdioPlan::OnTerminal.time_bound(None, 30), None);
    assert_eq!(StdioPlan::OnTerminal.time_bound(Some(5), 30), Some(5));
    let on_pty = StdioPlan::OnPty(PtySide::new(7));
    assert_eq!(on_pty.time_bound(None, 30), None);
    assert_eq!(on_pty.time_bound(Some(5), 30), Some(5));
}

#[test]
fn declared_125_is_refused() {
    let error = refusal(&block("# zaf 125: nested\n"));
    assert_eq!(error.line, 3);
    assert!(error.reason.contains("125"), "{error}");
    assert!(error.reason.contains("reserved"), "{error}");
    // 124 and 126 are ordinary codes.
    let action = parsed(&block("# zaf 124: a\n# zaf 126: b\n"));
    assert_eq!(
        action.metadata.codes.keys().copied().collect::<Vec<_>>(),
        [1, 124, 126]
    );
}

#[test]
fn mode_and_group_parse() {
    let plain = parsed(&block(""));
    assert_eq!(plain.metadata.mode, ActionMode::DEFAULT);
    assert_eq!(plain.metadata.mode.to_string(), "755");
    assert!(plain.metadata.group.is_empty());
    assert_eq!(plain.metadata.target, None);
    assert!(plain.metadata.phases.is_empty());
    assert_eq!(plain.metadata.timeout, None);

    let action = parsed(&block(
        "# zaf mode: 750\n# zaf group: team, release\n# zaf timeout: 10\n",
    ));
    let mode = action.metadata.mode;
    assert_eq!(mode.to_string(), "750");
    assert!(mode.owner().read() && mode.owner().write() && mode.owner().run());
    assert!(mode.group().read() && !mode.group().write() && mode.group().run());
    assert!(!mode.others().read() && !mode.others().write() && !mode.others().run());
    assert_eq!(action.metadata.group, ["team", "release"]);
    assert_eq!(action.metadata.timeout, Some(10));

    // One role, and leading zeros in a mode.
    assert_eq!(
        parsed(&block("# zaf group: team\n")).metadata.group,
        ["team"]
    );
    assert_eq!(
        parsed(&block("# zaf mode: 005\n"))
            .metadata
            .mode
            .to_string(),
        "005"
    );
    assert_eq!(
        parsed("# zaf description: d\n# zaf 1: f\n# zaf 2: g\n")
            .metadata
            .codes[&2],
        "g"
    );
}

#[test]
fn bad_mode_is_refused() {
    for mode in ["", "75", "7555", "758", "abc", "0o75", "-75", "7 5", "٧٥٥"] {
        let error = refusal(&block(&format!("# zaf mode: {mode}\n")));
        assert_eq!(error.line, 3, "mode {mode:?}");
        assert!(
            error.reason.contains("three octal digits"),
            "mode {mode:?}: {error}"
        );
    }
    // An empty group or an empty entry.
    for group in ["", "team,", ",team", "team,,release", " , "] {
        let error = refusal(&block(&format!("# zaf group: {group}\n")));
        assert_eq!(error.line, 3, "group {group:?}");
        assert!(error.reason.contains("group"), "group {group:?}: {error}");
    }
}

#[test]
fn target_parses() {
    let action = parsed(&block("# zaf target: task\n"));
    assert_eq!(action.metadata.target, Some(Target::Task));
    assert_eq!(Target::Task.to_string(), "task");
    for target in ["", "release", "Task", "tasks", "task, epic"] {
        let error = refusal(&block(&format!("# zaf target: {target}\n")));
        assert_eq!(error.line, 3, "target {target:?}");
        assert!(
            error.reason.contains("target"),
            "target {target:?}: {error}"
        );
    }
}

#[test]
fn phases_need_a_task_target() {
    // The phases line is the one named, whichever order the lines come in.
    let error = refusal(&block("# zaf phases: land\n"));
    assert_eq!(error.line, 3);
    assert!(error.reason.contains("target: task"), "{error}");
    let error = refusal(&block("# zaf phases: land\n# zaf mode: 750\n"));
    assert_eq!(error.line, 3);

    let phases = |extra: &str| parsed(&block(extra)).metadata.phases;
    assert_eq!(
        phases("# zaf target: task\n# zaf phases: land\n"),
        [Phase::Land]
    );
    assert_eq!(
        phases("# zaf phases: check, land\n# zaf target: task\n"),
        [Phase::Check, Phase::Land]
    );
    assert!(phases("# zaf target: task\n").is_empty());
}

#[test]
fn unknown_phase_is_refused() {
    let all = "claim, build, check, publish, review, land, done";
    let phases = parsed(&block(&format!(
        "# zaf target: task\n# zaf phases: {all}\n"
    )))
    .metadata
    .phases;
    assert_eq!(phases.len(), 7);
    assert_eq!(
        phases
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        all
    );

    for phase in ["merge", "Land", "unclaimed", "land,", "", "land build"] {
        let error = refusal(&block(&format!(
            "# zaf target: task\n# zaf phases: {phase}\n"
        )));
        assert_eq!(error.line, 4, "phase {phase:?}");
    }
    let error = refusal(&block("# zaf target: task\n# zaf phases: land, merge\n"));
    assert!(error.reason.contains("merge"), "{error}");
}

/// A project root and a machine home in one temp folder.
struct Tiers {
    _dir: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
}

impl Tiers {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("project");
        let home = dir.path().join("home");
        std::fs::create_dir_all(&root).expect("root");
        std::fs::create_dir_all(&home).expect("home");
        Self {
            _dir: dir,
            root,
            home,
        }
    }

    fn project(&self, name: &str) -> PathBuf {
        let path = self.root.join(".zaf").join("actions").join(name);
        write(&path);
        path
    }

    fn machine(&self, name: &str) -> PathBuf {
        let path = self.home.join("actions").join(name);
        write(&path);
        path
    }

    fn resolve(&self, name: &str) -> Option<Resolved> {
        resolve(&self.root, &self.home, name).expect("resolve")
    }

    fn list(&self) -> Vec<Resolved> {
        list(&self.root, &self.home).expect("list")
    }
}

fn write(path: &Path) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(path, "# zaf description: d\n# zaf 1: f\n").expect("write");
}

#[test]
fn project_shadows_machine() {
    let tiers = Tiers::new();
    let project = tiers.project("land");
    let machine = tiers.machine("land");
    tiers.machine("only-machine");
    tiers.project("only-project");

    let land = tiers.resolve("land").expect("land");
    assert_eq!(
        (land.tier, land.path.as_path()),
        (Tier::Project, project.as_path())
    );
    assert_eq!(land.shadows, Some(Tier::Machine));
    assert_eq!(
        tiers.resolve("only-machine").expect("machine").tier,
        Tier::Machine
    );
    assert_eq!(
        tiers.resolve("only-project").expect("project").tier,
        Tier::Project
    );

    // The other tier is still reachable by asking for it.
    let hidden = resolve_in(Tier::Machine, &tiers.root, &tiers.home, "land")
        .expect("resolve_in")
        .expect("found");
    assert_eq!(
        (hidden.tier, hidden.path.as_path()),
        (Tier::Machine, machine.as_path())
    );
    let own = resolve_in(Tier::Project, &tiers.root, &tiers.home, "land").expect("resolve_in");
    assert_eq!(own.expect("found").path, project);
    assert!(
        resolve_in(Tier::Project, &tiers.root, &tiers.home, "only-machine")
            .expect("ok")
            .is_none()
    );
    assert!(
        resolve_in(Tier::Machine, &tiers.root, &tiers.home, "only-project")
            .expect("ok")
            .is_none()
    );
}

#[test]
fn list_names_the_shadowed_tier() {
    let tiers = Tiers::new();
    assert!(tiers.list().is_empty(), "no folders, no actions");
    tiers.project("land");
    tiers.machine("land");
    tiers.machine("beta");
    tiers.project("alpha");
    std::fs::create_dir_all(tiers.root.join(".zaf/actions/a-directory")).expect("dir");

    let listed: Vec<_> = tiers
        .list()
        .into_iter()
        .map(|found| (found.name, found.tier, found.shadows))
        .collect();
    assert_eq!(
        listed,
        [
            ("alpha".to_owned(), Tier::Project, None),
            ("beta".to_owned(), Tier::Machine, None),
            ("land".to_owned(), Tier::Project, Some(Tier::Machine)),
        ]
    );
    assert_eq!(Tier::Project.to_string(), "project");
    assert_eq!(Tier::Machine.to_string(), "machine");
}

#[test]
fn unknown_name_resolves_to_nothing() {
    let tiers = Tiers::new();
    // No built-in table: not even the names the design uses are special.
    for name in [
        "land",
        "slice-open",
        "slice-merge",
        "gate",
        "pr-merge",
        "release",
        "x",
    ] {
        assert_eq!(tiers.resolve(name), None, "{name}");
        for tier in [Tier::Project, Tier::Machine] {
            let found = resolve_in(tier, &tiers.root, &tiers.home, name).expect("ok");
            assert_eq!(found, None, "{name}");
        }
    }
    tiers.project("land");
    assert_eq!(tiers.resolve("slice-open"), None);
    assert_eq!(tiers.list().len(), 1);
}

#[test]
fn the_listing_leaves_hooks_out() {
    let tiers = Tiers::new();
    tiers.project("land");
    tiers.project("hooks/pre-tick");
    tiers.machine("hooks/post-tick");
    tiers.machine("hooks/on-merge");

    let names: Vec<_> = tiers.list().into_iter().map(|found| found.name).collect();
    assert_eq!(names, ["land"]);

    // A name under `hooks/` is no action, in either tier, however it is asked for.
    for name in ["hooks/pre-tick", "hooks/post-tick", "hooks/on-merge"] {
        assert!(
            matches!(
                resolve(&tiers.root, &tiers.home, name),
                Err(ResolveError::Hook)
            ),
            "{name}"
        );
        for tier in [Tier::Project, Tier::Machine] {
            assert!(
                matches!(
                    resolve_in(tier, &tiers.root, &tiers.home, name),
                    Err(ResolveError::Hook)
                ),
                "{name}"
            );
        }
    }
    // Only the folder is reserved: a name that merely starts with its letters is an action.
    assert!(check_name("hooks").is_ok());
    assert!(check_name("hooks-up").is_ok());
}

#[test]
fn the_project_hook_wins() {
    let tiers = Tiers::new();
    assert_eq!(hook(&tiers.root, &tiers.home, "post-tick"), None, "none");

    let machine = tiers.machine("hooks/post-tick");
    let found = hook(&tiers.root, &tiers.home, "post-tick").expect("the machine's");
    assert_eq!(
        (found.tier, found.path.as_path(), found.shadows),
        (Tier::Machine, machine.as_path(), None)
    );

    let project = tiers.project("hooks/post-tick");
    let found = hook(&tiers.root, &tiers.home, "post-tick").expect("the project's");
    assert_eq!(
        (found.tier, found.path.as_path(), found.shadows),
        (Tier::Project, project.as_path(), Some(Tier::Machine))
    );
    assert_eq!(found.name, "hooks/post-tick");

    // Another event's hook is another file, and a file that is no event is no hook.
    assert_eq!(hook(&tiers.root, &tiers.home, "pre-tick"), None);
    tiers.project("hooks/on-merge");
    assert_eq!(hook(&tiers.root, &tiers.home, "on-merge"), None);
    assert_eq!(hook(&tiers.root, &tiers.home, "../actions/land"), None);
}

#[test]
fn action_name_rules() {
    let tiers = Tiers::new();
    for name in [
        "land",
        "slice-open",
        "pr_merge",
        "build.sh",
        "a.b-c_d",
        "v1.2",
        "UPPER",
        ".hidden",
        "..x",
    ] {
        let path = tiers.project(name);
        let found = tiers
            .resolve(name)
            .unwrap_or_else(|| panic!("{name} not found"));
        assert_eq!(
            (found.name.as_str(), found.path.as_path()),
            (name, path.as_path())
        );
    }
    // No extension is dropped: `build.sh` is `build.sh`, never `build`.
    assert_eq!(tiers.resolve("build"), None);

    for name in [
        "",
        " ",
        "two words",
        "tab\there",
        "new\nline",
        "trailing ",
        "a/b",
        "/abs",
        "../land",
        "..",
        ".",
        "a\\b",
        "x/../y",
        "nul\0",
    ] {
        for result in [
            resolve(&tiers.root, &tiers.home, name).map(|_| ()),
            resolve_in(Tier::Machine, &tiers.root, &tiers.home, name).map(|_| ()),
        ] {
            assert!(
                matches!(result, Err(ResolveError::BadName { .. })),
                "{name:?}: {result:?}"
            );
        }
        assert!(check_name(name).is_err(), "{name:?}");
    }
}

#[test]
fn workspace_actions_are_not_resolved() {
    let tiers = Tiers::new();
    // A slice workspace lives under the root's .zaf/workspaces and carries its
    // own copy of the repository, actions folder included.
    let workspace = tiers.root.join(".zaf/workspaces/feature/0.2.0-103-107");
    let edited = workspace.join(".zaf/actions/land");
    write(&edited);
    write(&workspace.join(".zaf/actions/brand-new"));
    assert!(edited.is_file());

    assert_eq!(tiers.resolve("land"), None);
    assert_eq!(tiers.resolve("brand-new"), None);
    assert!(tiers.list().is_empty());

    // The root's file wins over the workspace edit, and the machine's is
    // still seen when the root has none.
    let committed = tiers.project("land");
    assert_eq!(tiers.resolve("land").expect("land").path, committed);
    let machine = tiers.machine("brand-new");
    assert_eq!(tiers.resolve("brand-new").expect("machine").path, machine);

    // A workspace passed as the root is the caller's mistake to make, not a
    // fallback: resolution never looks above or below the root it is given.
    assert_eq!(
        resolve(&tiers.root.join(".zaf"), &tiers.home, "land").expect("ok"),
        None
    );
}

fn role(name: &str) -> Caller {
    Caller::Role(name.into())
}

/// Whether `caller` may run under `digits` with `group`.
fn permits(caller: &Caller, digits: &str, group: &[&str]) -> bool {
    let mode = ActionMode::parse(digits).expect("a mode");
    let group: Vec<String> = group.iter().map(|name| (*name).to_owned()).collect();
    caller.permits(mode, &group)
}

#[test]
fn permits_reads_only_the_callers_digit() {
    for digit in 0..8_u8 {
        let open = digit & 1 == 1;
        let group = ["team"];
        let cases = [
            (Caller::Engineer, format!("{digit}00")),
            (role("team"), format!("0{digit}0")),
            (role("programmer"), format!("00{digit}")),
            (role("auditor"), format!("00{digit}")),
        ];
        for (caller, mode) in cases {
            assert_eq!(permits(&caller, &mode, &group), open, "{caller:?} {mode}");
        }
        // A role named in the group reads the group digit, whatever its name.
        let auditor = ["auditor"];
        assert_eq!(
            permits(&role("auditor"), &format!("0{digit}0"), &auditor),
            open
        );
        assert!(!permits(&role("auditor"), &format!("70{digit}"), &auditor));
    }
}

#[test]
fn permits_read_takes_the_read_bit_of_the_callers_digit() {
    let reads = |caller: &Caller, digits: &str, group: &[String]| {
        caller.permits_read(ActionMode::parse(digits).expect("a mode"), group)
    };
    let team = vec!["team".to_owned()];
    for digit in 0..8_u8 {
        let open = digit & 4 == 4;
        let cases = [
            (Caller::Engineer, format!("{digit}00")),
            (role("team"), format!("0{digit}0")),
            (role("programmer"), format!("00{digit}")),
        ];
        for (caller, mode) in cases {
            assert_eq!(reads(&caller, &mode, &team), open, "{caller:?} {mode}");
        }
    }
    // Only the caller's own digit counts: the group is not read in by the others digit.
    assert!(!reads(&role("team"), "707", &team));
    // Neither bit stands in for the other.
    assert!(!reads(&role("programmer"), "711", &team));
    assert!(permits(&role("programmer"), "711", &["team"]));
    assert!(reads(&role("programmer"), "744", &team));
    assert!(!permits(&role("programmer"), "744", &["team"]));
}

#[test]
fn can_shadow_reads_only_the_owner_w() {
    for owner in 0..8_u8 {
        for rest in ["00", "22", "77"] {
            let mode = ActionMode::parse(&format!("{owner}{rest}")).expect("a mode");
            assert_eq!(can_shadow(mode), owner & 2 == 2, "{mode}");
        }
    }
    assert!(can_shadow(ActionMode::DEFAULT));
}

#[test]
fn only_an_absent_instance_is_the_engineer() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    assert_eq!(Caller::from_value(None), Ok(Caller::Engineer));
    assert_eq!(
        Caller::from_value(Some(OsStr::new("team instance 2 on #7"))),
        Ok(role("team"))
    );
    assert_eq!(
        Caller::from_value(Some(OsStr::new("engineer instance 2 on #7"))),
        Ok(role("engineer"))
    );
    for value in [
        OsStr::new(""),
        OsStr::new("local"),
        OsStr::from_bytes(b"team\xff instance 2 on #7"),
    ] {
        let refusal = Caller::from_value(Some(value)).expect_err("should be refused");
        assert!(refusal.starts_with("ZAF_INSTANCE is "), "{refusal}");
    }
}

#[test]
fn a_brokered_run_is_the_brokered_instance() {
    use std::ffi::OsStr;

    let instance = Some(OsStr::new("team instance 2 on #7"));
    let one = Some(OsStr::new("1"));
    let caller = Caller::from_values(instance, one).expect("a brokered caller");
    assert_eq!(
        caller,
        Caller::Brokered("team instance 2 on #7".parse().expect("an instance"))
    );
    assert_eq!(caller.role().map(AsRef::as_ref), Some("team"));
    assert_eq!(Caller::from_values(instance, None), Ok(role("team")));
    assert_eq!(Caller::from_values(None, None), Ok(Caller::Engineer));
    // Brokered with no instance, or with a value it does not know, fails closed.
    assert!(Caller::from_values(None, one).is_err());
    assert!(Caller::from_values(Some(OsStr::new("local")), one).is_err());
    assert!(Caller::from_values(instance, Some(OsStr::new("yes"))).is_err());
}

/// #1727's ruling: `ZAF_BROKERED` only names the author of a call. A process that sets it by
/// hand gets no more than the same call without it: every mode and group answers the same, and
/// with no instance it fails closed rather than running as the Engineer.
#[test]
fn a_hand_set_brokered_mark_gets_no_more() {
    use std::ffi::OsStr;

    let one = Some(OsStr::new(BROKERED));
    for instance in ["team instance 2 on #7", "engineer instance 1 on #7"] {
        let instance = Some(OsStr::new(instance));
        let plain = Caller::from_values(instance, None).expect("a caller");
        let marked = Caller::from_values(instance, one).expect("a caller");
        assert_eq!(marked.role(), plain.role());
        assert_eq!(marked.to_string(), plain.to_string());
        for text in ["700", "750", "755", "770", "705", "777", "000", "640"] {
            let mode = ActionMode::parse(text).expect("a mode");
            for group in [vec![], vec!["team".to_owned()], vec!["engineer".to_owned()]] {
                assert_eq!(
                    marked.permits(mode, &group),
                    plain.permits(mode, &group),
                    "{text}"
                );
                assert_eq!(
                    marked.permits_read(mode, &group),
                    plain.permits_read(mode, &group),
                    "{text}"
                );
            }
        }
    }
    // The mark never stands in for the Engineer's own digit.
    assert_eq!(Caller::from_values(None, None), Ok(Caller::Engineer));
    assert!(Caller::from_values(None, one).is_err());
}

#[test]
fn a_caller_prints_on_one_line() {
    assert_eq!(Caller::Engineer.to_string(), "the Engineer");
    assert_eq!(role("programmer").to_string(), "programmer");
    assert_eq!(role("a\nNOT_RUN b").to_string(), "a\\nNOT_RUN b");
}

/// Runs the project action `name` as the Engineer from the project root.
fn run_project_action(place: &Tiers, name: &str) -> RunOutcome {
    run_action(&request(place, name, Terminal::Absent, MINUTE))
}

/// A run of the project action `name` as the Engineer from the project root, for a caller with or
/// without a terminal, whose manifest bound is one `minute`.
fn request<'a>(
    place: &'a Tiers,
    name: &'a str,
    terminal: Terminal,
    minute: std::time::Duration,
) -> RunRequest<'a> {
    RunRequest {
        name,
        args: &[],
        cwd: &place.root,
        project_root: Some(&place.root),
        places: None,
        home: &place.home,
        timeout_minutes: 1,
        minute,
        nesting: Nesting::default(),
        caller: Caller::Engineer,
        only: None,
        slice: None,
        env: std::collections::BTreeMap::new(),
        manifest: None,
        terminal,
        run: None,
        phase: None,
        vcs: None,
        settings: std::collections::BTreeMap::new(),
    }
}

/// An executable file at `path` with the usual metadata, `extra` lines of it, then `body`.
fn script(path: &Path, extra: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    let text = format!("#!/bin/sh\n# zaf description: d\n# zaf 1: failed\n{extra}{body}\n");
    std::fs::write(path, text).expect("write");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
}

/// The process group `pid` is in, as `ps` reads it.
fn group_of(pid: &str) -> String {
    let output = std::process::Command::new("ps")
        .args(["-o", "pgid=", "-p", pid])
        .output()
        .expect("ps");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// An executable project action with valid metadata that leaves `ran` in the root when it runs.
fn executable_action(place: &Tiers, name: &str, shebang: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = place.root.join(".zaf").join("actions").join(name);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    let text = format!("{shebang}# zaf description: d\n# zaf 1: failed\n: > \"$ZAF_ROOT/ran\"\n");
    std::fs::write(&path, text).expect("write");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    path
}

#[test]
fn do_refuses_the_login_action_to_an_instance() {
    let place = Tiers::new();
    // A mode that lets every caller run it, in each tier.
    for actions in [place.root.join(".zaf/actions"), place.home.join("actions")] {
        for name in ["login", "login.git"] {
            script(
                &actions.join(name),
                "# zaf mode: 777\n",
                ": > \"$ZAF_ROOT/ran\"",
            );
        }
    }
    let instance = "programmer instance 1 on #2";
    let brokered = Caller::Brokered(instance.parse().expect("an instance"));
    let role = Caller::from_value(Some(instance.as_ref())).expect("a role");

    for caller in [brokered, role] {
        for name in ["login", "login.git", "LOGIN"] {
            for only in [None, Some(Tier::Machine)] {
                for above in [0, 1] {
                    let mut run = request(&place, name, Terminal::Absent, MINUTE);
                    run.caller = caller.clone();
                    run.only = only;
                    run.nesting.above = above;
                    let outcome = run_action(&run);
                    assert_eq!(outcome.exit, NOT_RUN_EXIT, "{outcome:?}");
                    assert_eq!(
                        outcome.headline().expect("a refusal prints"),
                        format!("NOT_RUN {name}: not permitted for programmer")
                    );
                }
            }
        }
    }
    assert!(!place.root.join("ran").exists(), "the body never ran");

    // The Engineer's own run is as any other action's.
    let outcome = run_project_action(&place, "login");
    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
}

#[test]
fn no_shebang_is_refused_before_spawning() {
    let place = Tiers::new();
    executable_action(&place, "bare", "");

    let outcome = run_project_action(&place, "bare");
    assert_eq!(outcome.result, RunResult::NotRun);
    assert_eq!(outcome.exit, NOT_RUN_EXIT);
    assert_eq!(outcome.log, None, "no log is left");
    let headline = outcome.headline().expect("a refusal prints");
    assert!(headline.starts_with("NOT_RUN bare: "), "{headline}");
    assert!(headline.contains("no shebang"), "{headline}");
    assert!(!place.root.join("ran").exists(), "the body never ran");
    let logs = place.root.join(".zaf").join("logs");
    assert!(!logs.exists(), "no log folder was made");

    // The same file with a shebang runs as before.
    executable_action(&place, "bare", "#!/bin/sh\n");
    let outcome = run_project_action(&place, "bare");
    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    assert!(place.root.join("ran").exists(), "the body ran");
}

#[test]
fn a_terminal_action_never_runs_without_a_terminal() {
    let place = Tiers::new();
    let file = place.root.join(".zaf/actions/talk");
    script(&file, "# zaf terminal: yes\n", ": > \"$ZAF_ROOT/ran\"");

    let outcome = run_project_action(&place, "talk");

    assert_eq!(outcome.result, RunResult::NotRun);
    assert_eq!(outcome.exit, NOT_RUN_EXIT);
    assert_eq!(outcome.log, None, "no log is left");
    assert_eq!(
        outcome.headline().expect("a refusal prints"),
        "NOT_RUN talk: it needs a terminal, and this run has none"
    );
    assert!(!place.root.join("ran").exists(), "the body never ran");
    assert!(!place.root.join(".zaf/logs").exists(), "no log folder");
}

#[test]
fn a_terminal_action_keeps_the_callers_group_and_logs_one_line() {
    let place = Tiers::new();
    let file = place.root.join(".zaf/actions/talk");
    // Its group, and a sleep past the manifest's bound of one (short) minute, which a body on the
    // terminal does not take.
    script(
        &file,
        "# zaf terminal: yes\n",
        "ps -o pgid= -p $$ | tr -d ' ' > \"$ZAF_ROOT/group\"\nsleep 0.6",
    );

    let outcome = run_action(&request(
        &place,
        "talk",
        Terminal::Present,
        std::time::Duration::from_millis(200),
    ));

    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    assert!(outcome.on_terminal);
    assert!(outcome.seconds >= 0.6, "no bound applied: {outcome:?}");
    let group = std::fs::read_to_string(place.root.join("group")).expect("the body wrote it");
    assert_eq!(
        group.trim(),
        group_of(&std::process::id().to_string()),
        "the body is in the caller's group, not one of its own"
    );
    let log = outcome.log.expect("a log");
    assert_eq!(
        std::fs::read_to_string(&log).expect("the log"),
        "zaf: talk ran on the terminal; its output went there and is not kept here\n"
    );
}

/// A pseudo-terminal pair made with the C library, as the chair's adapter makes one: (master,
/// slave), both closed when dropped.
fn pty_pair() -> (std::os::fd::OwnedFd, std::os::fd::OwnedFd) {
    use std::os::fd::FromRawFd;
    let (mut master, mut slave) = (-1, -1);
    // SAFETY: openpty writes two descriptors it opened into the pointers; no name, termios or size
    // is passed.
    let made = unsafe {
        libc::openpty(
            &raw mut master,
            &raw mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(made, 0, "openpty: {}", std::io::Error::last_os_error());
    // SAFETY: both descriptors were just opened by openpty and are owned by nothing else.
    unsafe {
        (
            std::os::fd::OwnedFd::from_raw_fd(master),
            std::os::fd::OwnedFd::from_raw_fd(slave),
        )
    }
}

#[test]
fn a_pty_action_runs_on_the_callers_side_in_a_session_of_its_own() {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    let place = Tiers::new();
    let file = place.root.join(".zaf/actions/talk");
    script(
        &file,
        "# zaf terminal: yes\n",
        "[ -t 0 ] && [ -t 1 ] && [ -t 2 ] && : > \"$ZAF_ROOT/on-a-terminal\"\n\
         ps -o sid= -p $$ | tr -d ' ' > \"$ZAF_ROOT/session\"\n\
         echo $$ > \"$ZAF_ROOT/pid\"\n\
         echo hello there",
    );
    let (master, slave) = pty_pair();

    let outcome = run_action(&request(
        &place,
        "talk",
        Terminal::Pty(PtySide::new(slave.as_raw_fd())),
        MINUTE,
    ));

    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    assert!(outcome.on_terminal, "its output went to the pty");
    assert!(
        place.root.join("on-a-terminal").exists(),
        "stdio is the pty"
    );
    let read = |name: &str| {
        std::fs::read_to_string(place.root.join(name))
            .expect("the body wrote it")
            .trim()
            .to_owned()
    };
    assert_eq!(
        read("session"),
        read("pid"),
        "the body leads its own session"
    );
    drop(slave);
    let mut said = Vec::new();
    let _ = std::fs::File::from(master).read_to_end(&mut said);
    assert!(
        String::from_utf8_lossy(&said).contains("hello there"),
        "{:?}",
        String::from_utf8_lossy(&said)
    );
    assert_eq!(
        std::fs::read_to_string(outcome.log.expect("a log")).expect("the log"),
        "zaf: talk ran on a pseudo-terminal zaf drew; its output went there and is not kept here\n"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_pty_action_inherits_no_descriptor_of_its_callers_beyond_its_stdio() {
    use std::os::fd::AsRawFd;
    let place = Tiers::new();
    let file = place.root.join(".zaf/actions/talk");
    script(
        &file,
        "# zaf terminal: yes\n",
        "ls -l /proc/$$/fd > \"$ZAF_ROOT/descriptors\"",
    );
    let held = std::fs::File::create(place.root.join("held-by-the-caller")).expect("a file");
    // SAFETY: dup takes a plain descriptor that is open; the copy is closed below. A plain dup is
    // not close-on-exec, as the chair's copy of the terminal once was.
    let leaked = unsafe { libc::dup(held.as_raw_fd()) };
    assert!(leaked >= 0);
    let (master, slave) = pty_pair();

    let outcome = run_action(&request(
        &place,
        "talk",
        Terminal::Pty(PtySide::new(slave.as_raw_fd())),
        MINUTE,
    ));

    // SAFETY: `leaked` is the copy dup returned.
    unsafe { libc::close(leaked) };
    drop((master, slave));
    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    let listing = std::fs::read_to_string(place.root.join("descriptors")).expect("listed");
    assert!(listing.contains(" 0 -> "), "{listing}");
    assert!(
        !listing.contains("held-by-the-caller"),
        "descriptor {leaked} is the caller's own:\n{listing}"
    );
    assert!(
        !listing.contains("/dev/ptmx"),
        "the pseudo-terminal's master stays with the caller:\n{listing}"
    );
}

#[test]
fn a_terminal_action_keeps_a_bound_it_declares() {
    let place = Tiers::new();
    let file = place.root.join(".zaf/actions/talk");
    // The inner shell is the body's child, in the caller's group with it: the kill must take it
    // too, or it outlives the body and leaves its mark.
    script(
        &file,
        "# zaf terminal: yes\n# zaf timeout: 1\n",
        "sh -c 'sleep 3; : > \"$ZAF_ROOT/child-survived\"'\n: > \"$ZAF_ROOT/survived\"",
    );

    let started = std::time::Instant::now();
    let outcome = run_action(&request(
        &place,
        "talk",
        Terminal::Present,
        std::time::Duration::from_millis(300),
    ));

    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(
        (outcome.result, outcome.exit),
        (RunResult::Fail, TIMEOUT_EXIT)
    );
    assert_eq!(outcome.meaning.as_deref(), Some("timed out after 1 min"));
    assert!(outcome.on_terminal);
    std::thread::sleep(std::time::Duration::from_millis(3500).saturating_sub(started.elapsed()));
    assert!(!place.root.join("survived").exists(), "the body was killed");
    assert!(
        !place.root.join("child-survived").exists(),
        "the body's child was killed"
    );
}

#[test]
fn a_hook_never_takes_the_terminal() {
    let place = Tiers::new();
    let file = place.root.join(".zaf/actions/hooks/pre-tick");
    script(&file, "# zaf terminal: yes\n", ": > \"$ZAF_ROOT/ran\"");

    let outcome = run_hook(&request(
        &place,
        "hooks/pre-tick",
        Terminal::Present,
        MINUTE,
    ));

    assert_eq!(outcome.result, RunResult::NotRun, "{outcome:?}");
    assert_eq!(outcome.exit, NOT_RUN_EXIT);
    assert_eq!(
        outcome.meaning.as_deref(),
        Some("it needs a terminal, and a hook runs with no one there")
    );
    assert!(!place.root.join("ran").exists(), "the hook never ran");
}

/// Runs the project action `probe` with `phase` and returns what it saw of the six phase
/// variables, `unset` for one the body did not have, one per line.
fn phase_env_seen(place: &Tiers, phase: Option<PhaseEnv>) -> Vec<String> {
    let file = place.root.join(".zaf/actions/probe");
    script(
        &file,
        "",
        "printf '%s\\n' \"${ZAF_VERSION-unset}\" \"${ZAF_PHASE-unset}\" \"${ZAF_RELEASE_DIR-unset}\" \"${ZAF_PHASE_INPUT-unset}\" \"${ZAF_READY-unset}\" \"${ZAF_DELIVERABLE-unset}\" >\"$ZAF_ROOT/seen\"",
    );
    let mut request = request(place, "probe", Terminal::Absent, MINUTE);
    if let Some(phase) = phase {
        request = request.with_phase(phase);
    }
    let outcome = run_action(&request);
    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    std::fs::read_to_string(place.root.join("seen"))
        .expect("seen")
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn phase_env_reaches_the_action() {
    let place = Tiers::new();
    let seen = phase_env_seen(
        &place,
        Some(PhaseEnv {
            release: crate::app::actions::RunRelease::bare("0.5.0", ".teams/releases/0.5.0"),
            phase: "design".to_owned(),
            input: Some(PathBuf::from("/in/brief.md")),
            ready: None,
            deliverable: None,
            lock: None,
            header: None,
        }),
    );
    assert_eq!(seen[0], "0.5.0");
    assert_eq!(seen[1], "design");
    assert!(Path::new(&seen[2]).is_absolute(), "{seen:?}");
    assert!(seen[2].ends_with(".teams/releases/0.5.0"), "{seen:?}");
    assert_eq!(seen[3], "/in/brief.md");
}

#[test]
fn objectives_phase_has_no_input() {
    let place = Tiers::new();
    let seen = phase_env_seen(
        &place,
        Some(PhaseEnv {
            release: crate::app::actions::RunRelease::bare("0.5.0", place.root.join("release")),
            phase: "objectives".to_owned(),
            input: None,
            ready: None,
            deliverable: None,
            lock: None,
            header: None,
        }),
    );
    assert_eq!(seen[1], "objectives");
    assert_eq!(seen[3], "unset", "{seen:?}");
    assert_eq!(seen[4], "unset", "no one watches: {seen:?}");
}

#[test]
fn the_ready_file_reaches_the_action_when_someone_watches() {
    let place = Tiers::new();
    let ready = place.root.join(".zaf/begin/0.5.0/objectives.ready");
    let seen = phase_env_seen(
        &place,
        Some(
            PhaseEnv {
                release: crate::app::actions::RunRelease::bare("0.5.0", place.root.join("release")),
                phase: "objectives".to_owned(),
                input: None,
                ready: None,
                deliverable: None,
                lock: None,
                header: None,
            }
            .with_ready(ready.clone()),
        ),
    );
    assert_eq!(Path::new(&seen[4]), ready, "{seen:?}");
}

/// A run with no phase sets no phase variable: its body sees what the caller had, which is
/// `unset` by hand and the build's own phase when a build start runs these tests as its CI.
#[test]
fn plain_run_has_no_phase_env() {
    let place = Tiers::new();
    let seen = phase_env_seen(&place, None);
    let callers = [
        PHASE_VAR,
        RELEASE_DIR_VAR,
        PHASE_INPUT_VAR,
        READY_VAR,
        DELIVERABLE_VAR,
    ]
    .map(|name| std::env::var(name).unwrap_or_else(|_| "unset".to_owned()));
    assert_eq!(&seen[1..], callers, "{seen:?}");
}

#[test]
fn phase_env_carries_the_deliverable() {
    let place = Tiers::new();
    let phase = PhaseEnv {
        release: crate::app::actions::RunRelease::bare("0.6.4", place.root.join("release")),
        phase: "understanding".to_owned(),
        input: None,
        ready: None,
        deliverable: None,
        lock: None,
        header: None,
    };
    let seen = phase_env_seen(&place, Some(phase.clone()));
    assert_eq!(seen[5], "unset", "no Deliverable: {seen:?}");
    let seen = phase_env_seen(
        &place,
        Some(phase.with_deliverable(crate::domain::DeliverableId::from("DL3"))),
    );
    assert_eq!(seen[5], "DL3", "{seen:?}");
}

/// A lock that runs the command through `env BOXED=yes`, and records its plan.
struct MarkLock(std::sync::Mutex<Vec<crate::ports::LockPlan>>);

impl crate::ports::SessionLock for MarkLock {
    fn wrap(
        &self,
        command: std::process::Command,
        plan: &crate::ports::LockPlan,
    ) -> Result<std::process::Command, crate::ports::NoLock> {
        self.0.lock().expect("plans").push(plan.clone());
        let mut boxed = std::process::Command::new("env");
        boxed.arg("BOXED=yes").arg(command.get_program());
        boxed.args(command.get_args());
        if let Some(dir) = command.get_current_dir() {
            boxed.current_dir(dir);
        }
        for (key, value) in command.get_envs() {
            match value {
                Some(value) => boxed.env(key, value),
                None => boxed.env_remove(key),
            };
        }
        Ok(boxed)
    }
}

#[test]
fn projects_own_phase_action_runs_in_the_box() {
    let place = Tiers::new();
    script(
        &place.root.join(".zaf/actions/design"),
        "",
        "printf '%s\\n' \"${BOXED-unset}\" >\"$ZAF_ROOT/seen\"",
    );
    let lock = std::sync::Arc::new(MarkLock(std::sync::Mutex::new(Vec::new())));
    let phase = PhaseEnv {
        release: crate::app::actions::RunRelease::bare("0.6.5", place.root.join("release")),
        phase: "design".to_owned(),
        input: None,
        ready: None,
        deliverable: None,
        lock: None,
        header: None,
    }
    .with_lock(SessionBox(lock.clone()));
    let request = request(&place, "design", Terminal::Absent, MINUTE).with_phase(phase);
    let outcome = run_action(&request);
    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    let seen = std::fs::read_to_string(place.root.join("seen")).expect("seen");
    assert_eq!(seen.trim(), "yes", "the project's action ran in the box");
    let plans = lock.0.lock().expect("plans");
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].writable, vec![place.root.join("release")]);
}

/// Runs the project action `probe` under a manifest whose `[env]` sets `FROM_ENV` and whose
/// `[environment.actions]` is `table`, and returns what the body saw of `HOME` (inherited),
/// `FROM_ENV`, `SET_HERE` and `ZAF_ACTION`, `unset` for one it did not have, one per line.
fn actions_env_seen(table: &str) -> Vec<String> {
    let place = Tiers::new();
    let manifest: crate::manifest::Manifest = format!(
        "[project]\nname = \"p\"\n\
         [board]\nkind = \"forgejo-issues\"\nrepo = \"example/b\"\nurl = \"https://forgejo.test\"\n\
         [forge]\nkind = \"forgejo\"\nrepo = \"example/f\"\nurl = \"https://forgejo.test\"\n\
         [env]\nFROM_ENV = \"e\"\n[environment.actions]\n{table}"
    )
    .parse()
    .expect("the manifest loads");
    let file = place.root.join(".zaf/actions/probe");
    script(
        &file,
        "",
        "printf '%s\\n' \"${HOME-unset}\" \"${FROM_ENV-unset}\" \"${SET_HERE-unset}\" \"${ZAF_ACTION-unset}\" > \"$ZAF_ROOT/seen\"",
    );
    let mut request = request(&place, "probe", Terminal::Absent, MINUTE);
    request.env = manifest
        .env
        .resolve(&place.root, crate::manifest::EnvRelease::default());
    request.manifest = Some(&manifest);
    let outcome = run_action(&request);
    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    std::fs::read_to_string(place.root.join("seen"))
        .expect("seen")
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn environment_actions_unset_takes_effect() {
    let home = std::env::var("HOME").expect("the test runs with a HOME");
    // No table: the body's environment as it was.
    assert_eq!(actions_env_seen(""), [home.as_str(), "e", "unset", "probe"]);
    // `unset` removes an inherited name and an `[env]` one; `set` adds; zaf's own still come.
    let seen = actions_env_seen("unset = [\"HOME\", \"FROM_ENV\"]\nset = { SET_HERE = \"s\" }\n");
    assert_eq!(seen, ["unset", "unset", "s", "probe"]);
}

#[test]
fn environment_actions_clean_keeps_only_keep_env_and_zaf() {
    let home = std::env::var("HOME").expect("the test runs with a HOME");
    assert_eq!(
        actions_env_seen("clean = true\n"),
        ["unset", "e", "unset", "probe"]
    );
    assert_eq!(
        actions_env_seen("clean = true\nkeep = [\"HOME\"]\n"),
        [home.as_str(), "e", "unset", "probe"]
    );
}

#[test]
fn gate_slot_wait_extends_the_runs_time_bound() {
    let place = Tiers::new();
    // A body of two seconds under a one-second bound (a "minute" is a second long). One says it
    // waited three seconds on the gate's slot, so its bound is four and it ends; the other does not.
    script(
        &place.root.join(".zaf/actions/waits"),
        "",
        "echo 3 >> \"$ZAF_RUN/gate-waits\"\nsleep 2",
    );
    script(&place.root.join(".zaf/actions/idles"), "", "sleep 2");
    let (waits_dir, idles_dir) = (place.root.join("run-waits"), place.root.join("run-idles"));
    std::fs::create_dir_all(&waits_dir).expect("run folder");
    std::fs::create_dir_all(&idles_dir).expect("run folder");
    let second = std::time::Duration::from_secs(1);
    let told = |_: u32| {};
    let step = |dir| RunStep {
        dir: Some(dir),
        head: None,
        started: &told,
    };
    let mut waits = request(&place, "waits", Terminal::Absent, second);
    waits.run = Some(step(&waits_dir));
    assert_eq!(run_action(&waits).result, RunResult::Ok);
    let mut idles = request(&place, "idles", Terminal::Absent, second);
    idles.run = Some(step(&idles_dir));
    assert_eq!(run_action(&idles).result, RunResult::Fail);
}

/// A box that wraps a command in `sh`, which leaves a mark before it runs the command: a stand-in
/// for an adapter of the port, to see that a session is started through it.
struct MarkingBox(PathBuf);

impl crate::ports::SessionLock for MarkingBox {
    fn wrap(
        &self,
        command: std::process::Command,
        _: &crate::ports::LockPlan,
    ) -> Result<std::process::Command, crate::ports::NoLock> {
        let mut wrapped = std::process::Command::new("/bin/sh");
        wrapped
            .arg("-c")
            .arg("echo boxed > \"$1\"; shift; exec \"$@\"")
            .arg("box")
            .arg(&self.0)
            .arg(command.get_program())
            .args(command.get_args());
        for (key, value) in command.get_envs() {
            match value {
                Some(value) => wrapped.env(key, value),
                None => wrapped.env_remove(key),
            };
        }
        if let Some(dir) = command.get_current_dir() {
            wrapped.current_dir(dir);
        }
        Ok(wrapped)
    }
}

/// A box that cannot be made.
struct NoBox;

impl crate::ports::SessionLock for NoBox {
    fn wrap(
        &self,
        _: std::process::Command,
        _: &crate::ports::LockPlan,
    ) -> Result<std::process::Command, crate::ports::NoLock> {
        Err(crate::ports::NoLock("no box here".to_owned()))
    }
}

/// Runs the action `session`, which leaves `ran`, in `place` with `lock` as its box.
fn boxed_run(
    place: &Tiers,
    lock: std::sync::Arc<dyn crate::ports::SessionLock + Send + Sync>,
    terminal: Terminal,
) -> RunOutcome {
    script(
        &place.root.join(".zaf/actions/design"),
        "",
        &format!("echo ran > {}", place.root.join("ran").display()),
    );
    let phase = PhaseEnv {
        release: crate::app::actions::RunRelease::bare("0.6.5", place.root.join("release")),
        phase: "design".to_owned(),
        input: None,
        ready: None,
        deliverable: None,
        lock: None,
        header: None,
    }
    .with_lock(SessionBox(lock));
    run_action(&request(place, "design", terminal, MINUTE).with_phase(phase))
}

#[test]
fn window_session_runs_in_the_box() {
    let place = Tiers::new();
    let mark = place.root.join("mark");
    let outcome = boxed_run(
        &place,
        std::sync::Arc::new(MarkingBox(mark.clone())),
        Terminal::Present,
    );
    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    assert!(mark.exists(), "the session was started through the box");
    assert!(place.root.join("ran").exists(), "and it ran");
}

#[test]
fn pane_session_runs_in_the_box() {
    let place = Tiers::new();
    let mark = place.root.join("mark");
    let outcome = boxed_run(
        &place,
        std::sync::Arc::new(MarkingBox(mark.clone())),
        Terminal::Absent,
    );
    assert_eq!(outcome.result, RunResult::Ok, "{outcome:?}");
    assert!(mark.exists(), "the session was started through the box");
    assert!(place.root.join("ran").exists(), "and it ran");
}

#[test]
fn a_session_that_cannot_be_boxed_does_not_run() {
    let place = Tiers::new();
    let outcome = boxed_run(&place, std::sync::Arc::new(NoBox), Terminal::Absent);
    assert_eq!(outcome.result, RunResult::NotRun, "{outcome:?}");
    assert!(
        !place.root.join("ran").exists(),
        "it never ran outside the box"
    );
}
