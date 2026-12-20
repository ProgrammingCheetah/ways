//! The pack's two Designer actions, run as files with stand-ins for `zaf` and `claude` first on
//! PATH (docs/zaf-actions.md §7): `design` opens the Engineer's session in their own profile, and
//! `review-epic` checks the epic is open, then starts the Designer once, headless, with
//! `zaf launch designer`. Outside the ways repository, where the pack is not beside the crate, nothing runs.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

mod common;
use common::outcome;

/// A stand-in `claude`: records its arguments one per line, its profile and its directory, then
/// exits `FAKE_CLAUDE_EXIT`.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
printf '%s\n' "$@" > "$FAKE_DIR/claude.args"
printf '%s' "${CLAUDE_CONFIG_DIR-unset}" > "$FAKE_DIR/claude.profile"
pwd > "$FAKE_DIR/claude.cwd"
exit "${FAKE_CLAUDE_EXIT:-0}"
"#;

/// A stand-in `zaf`: records each call's arguments. A `launch` records its arguments one per line,
/// its instance and its directory, as the `claude` stand-in does, and exits `FAKE_LAUNCH_EXIT`;
/// any other call prints one line and exits `FAKE_ZAF_EXIT`.
const FAKE_ZAF: &str = r##"#!/bin/sh
printf '%s\n' "$*" >> "$FAKE_DIR/zaf.calls"
if [ "$1" = launch ]; then
    shift
    printf '%s\n' "$@" > "$FAKE_DIR/launch.args"
    printf '%s' "${ZAF_INSTANCE-unset}" > "$FAKE_DIR/launch.instance"
    exit "${FAKE_LAUNCH_EXIT:-0}"
fi
echo "#12 signed 0 of 0  an epic"
exit "${FAKE_ZAF_EXIT:-0}"
"##;

/// A project root and a folder of stand-ins, in one temp folder.
struct Scene {
    _temp: tempfile::TempDir,
    root: PathBuf,
    fakes: PathBuf,
}

impl Scene {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path().join("project");
        let fakes = temp.path().join("fakes");
        fs::create_dir_all(&root).expect("root");
        for (name, text) in [("claude", FAKE_CLAUDE), ("zaf", FAKE_ZAF)] {
            let file = fakes.join(name);
            fs::create_dir_all(&fakes).expect("fakes");
            fs::write(&file, text).expect("fake");
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("mode");
        }
        Self {
            _temp: temp,
            root: real(&root),
            fakes,
        }
    }

    /// Runs the pack's action `name` with `args`, `ZAF_ROOT` and `ZAF_STATE` set as zaf sets them
    /// (unless `root` is false) and the stand-ins first on PATH, from the temp folder, never the
    /// root. `env` is set on top.
    fn run(&self, name: &str, args: &[&str], root: bool, env: &[(&str, &str)]) -> (i32, String) {
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let path = std::env::join_paths(
            std::iter::once(self.fakes.clone()).chain(std::env::split_paths(&inherited)),
        )
        .expect("search path");
        let mut command = Command::new(pack().join(name));
        command
            .args(args)
            .current_dir(&self.fakes)
            .env("PATH", path)
            .env("FAKE_DIR", &self.fakes)
            .env_remove("ZAF_ROOT")
            .env_remove("ZAF_STATE")
            .env_remove("ZAF_WORKSPACES")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("ZAF_PHASE")
            .env_remove("ZAF_VERSION")
            .env_remove("ZAF_RELEASE")
            .env_remove("ZAF_RELEASE_LABEL")
            .env_remove("ZAF_RELEASE_DIR")
            .env_remove("ZAF_PHASE_INPUT")
            .env_remove("ZAF_INSTANCE")
            .envs(env.iter().copied());
        if root {
            command
                .env("ZAF_ROOT", &self.root)
                .env("ZAF_STATE", self.root.join(".zaf"));
        }
        let (code, stdout, stderr) = outcome(&command.output().expect("run the action"));
        (code, format!("{stdout}{stderr}"))
    }

    /// The stand-in's record `file`, none when it never ran.
    fn record(&self, file: &str) -> Option<String> {
        fs::read_to_string(self.fakes.join(file)).ok()
    }

    /// The arguments `claude` was given, one per entry.
    fn claude_args(&self) -> Vec<String> {
        self.record("claude.args")
            .expect("claude ran")
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

/// The pack's actions folder.
fn pack() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../plugins/teams/actions")
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().expect("canonical")
}

#[test]
fn design_opens_the_designer_in_the_engineers_own_profile() {
    if !pack().is_dir() {
        return;
    }
    let scene = Scene::new();
    let (code, said) = scene.run(
        "design",
        &[],
        true,
        &[("CLAUDE_CONFIG_DIR", "/own/profile")],
    );
    assert_eq!(code, 0, "{said}");
    let args = scene.claude_args();
    assert_eq!(args[..2], ["--agent", "teams:designer"], "{args:?}");
    assert_eq!(args.len(), 3, "{args:?}");
    for words in [
        "design session",
        &scene.root.display().to_string(),
        "CLAUDE.md",
        "ask me what I want to design",
    ] {
        assert!(args[2].contains(words), "{words}: {}", args[2]);
    }
    assert_eq!(
        scene.record("claude.profile").as_deref(),
        Some("/own/profile"),
        "the Engineer's profile is left as it is"
    );
    assert_eq!(
        scene.record("claude.cwd").map(|cwd| cwd.trim().to_owned()),
        Some(scene.root.display().to_string()),
        "the session starts at the project root"
    );
}

#[test]
fn design_takes_its_arguments_as_the_opening_prompt() {
    if !pack().is_dir() {
        return;
    }
    let scene = Scene::new();
    let (code, said) = scene.run("design", &["/teams:objectives", "v0.2"], true, &[]);
    assert_eq!(code, 0, "{said}");
    assert_eq!(
        scene.claude_args(),
        ["--agent", "teams:designer", "/teams:objectives v0.2"]
    );
    assert_eq!(
        scene.record("claude.profile").as_deref(),
        Some("unset"),
        "no profile is set for it"
    );
}

#[test]
fn design_exits_with_claudes_code_and_refuses_without_a_root() {
    if !pack().is_dir() {
        return;
    }
    let scene = Scene::new();
    let (code, _) = scene.run("design", &[], true, &[("FAKE_CLAUDE_EXIT", "7")]);
    assert_eq!(code, 7, "claude's own code passes through");

    let scene = Scene::new();
    let (code, said) = scene.run("design", &[], false, &[]);
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("usage: design"), "{said}");
    assert_eq!(scene.record("claude.args"), None, "claude never ran");

    let scene = Scene::new();
    let phase = [("ZAF_PHASE", "objectives"), ("FAKE_CLAUDE_EXIT", "9")];
    let (code, _) = scene.run("objectives", &[], true, &phase);
    assert_eq!(code, 9, "claude's own code passes through");

    let scene = Scene::new();
    let (code, said) = scene.run("objectives", &[], false, &phase);
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("usage: objectives"), "{said}");
    assert_eq!(scene.record("claude.args"), None, "claude never ran");
}

const PHASE_ENV: [(&str, &str); 4] = [
    ("ZAF_PHASE", "objectives"),
    ("ZAF_VERSION", "0.6.0"),
    ("ZAF_RELEASE_DIR", ".teams/releases/0.6.0"),
    ("ZAF_PHASE_INPUT", ".teams/releases/0.6.0/objectives.md"),
];

#[test]
fn objectives_opens_the_designer_with_the_phase_header() {
    if !pack().is_dir() {
        return;
    }
    let scene = Scene::new();
    let (code, said) = scene.run(
        "objectives",
        &[],
        true,
        &[
            ("ZAF_PHASE", "objectives"),
            ("ZAF_VERSION", "0.6.0"),
            ("ZAF_RELEASE_DIR", ".teams/releases/0.6.0"),
            ("ZAF_PHASE_INPUT", ".teams/releases/0.6.0/understanding.md"),
        ],
    );
    assert_eq!(code, 0, "{said}");
    let args = scene.claude_args();
    assert_eq!(args[..2], ["--agent", "teams:designer"], "{args:?}");
    let prompt = args[2..].join("\n");
    for words in [
        "objectives",
        "0.6.0",
        ".teams/releases/0.6.0",
        "Input: .teams/releases/0.6.0/understanding.md",
        "objectives.md",
        "scope.md",
        "zaf takes the Engineer's signature",
        "no sign-off",
        "say \"Ready for Exit.\" and run 'zaf begin ready'",
    ] {
        assert!(prompt.contains(words), "{words}: {prompt}");
    }
    assert!(
        prompt.ends_with("\n\n/teams:objectives 0.6.0"),
        "the command follows the header: {prompt}"
    );
    assert!(prompt.starts_with("Phase: objectives\n"), "{prompt}");

    // Without a phase the session opens on the command alone.
    let scene = Scene::new();
    let (code, said) = scene.run("objectives", &[], true, &[("ZAF_VERSION", "0.6.0")]);
    assert_eq!(code, 0, "{said}");
    assert_eq!(
        scene.claude_args(),
        ["--agent", "teams:designer", "/teams:objectives 0.6.0"]
    );
}

#[test]
fn design_in_its_phase_names_its_input_and_outputs() {
    if !pack().is_dir() {
        return;
    }
    let scene = Scene::new();
    let mut env = PHASE_ENV.to_vec();
    env[0] = ("ZAF_PHASE", "design");
    let (code, said) = scene.run("design", &[], true, &env);
    assert_eq!(code, 0, "{said}");
    let args = scene.claude_args();
    assert_eq!(args[..2], ["--agent", "teams:designer"], "{args:?}");
    let prompt = args[2..].join("\n");
    assert!(prompt.starts_with("Phase: design\n"), "{prompt}");
    for words in [
        "0.6.0",
        ".teams/releases/0.6.0",
        ".teams/releases/0.6.0/objectives.md",
        "design.md",
        "zaf epic file",
        "zaf takes the Engineer's signature",
        "no sign-off",
        "objectives document",
        "say \"Ready for Exit.\" and run 'zaf begin ready'",
    ] {
        assert!(prompt.contains(words), "{words}: {prompt}");
    }
}

#[test]
fn designer_actions_declare_their_terminal_and_mode() {
    if !pack().is_dir() {
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    for folder in ["plugins/teams/actions", ".zaf/actions"] {
        for name in ["objectives", "design"] {
            let file = root.join(folder).join(name);
            let text =
                fs::read_to_string(&file).unwrap_or_else(|error| panic!("{file:?}: {error}"));
            let parsed = zaf::app::actions::parse(&file, &text).unwrap_or_else(|e| panic!("{e}"));
            assert!(parsed.metadata.terminal, "{folder}/{name}: terminal");
            assert_eq!(
                parsed.metadata.mode,
                zaf::app::actions::ActionMode::parse("700").expect("mode"),
                "{folder}/{name}: mode"
            );
        }
    }
}

/// The pack's and the project's `review-epic`, which are one file (the project's shadows the pack's).
fn review_epics() -> [PathBuf; 2] {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    [
        root.join("plugins/teams/actions/review-epic"),
        root.join(".zaf/actions/review-epic"),
    ]
}

#[test]
fn review_epic_is_the_same_in_the_pack_and_the_project() {
    if !pack().is_dir() {
        return;
    }
    let [pack, project] = review_epics()
        .map(|file| fs::read_to_string(&file).unwrap_or_else(|error| panic!("{file:?}: {error}")));
    assert_eq!(pack, project);
}

/// `review-epic` starts the Designer through zaf's one launcher (0.6.1 D9, ruling #1789): as the
/// `designer` role, whose settings carry the build profile, opus and xhigh, in the project root,
/// on a prompt that opens on the designer brief, since no `--agent` reaches the runner. It never
/// runs `claude` itself.
#[test]
fn review_epic_launches_the_designer_once_in_the_project_root() {
    if !pack().is_dir() {
        return;
    }
    let scene = Scene::new();
    let (code, said) = scene.run("review-epic", &["#12"], true, &[]);
    assert_eq!(code, 0, "{said}");
    let root = scene.root.display().to_string();
    let calls = scene.record("zaf.calls").expect("zaf ran");
    let calls: Vec<&str> = calls.lines().collect();
    assert_eq!(calls[0], "epic show 12", "{calls:?}");
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(scene.record("claude.args"), None, "claude never ran itself");
    assert_eq!(
        scene.record("launch.instance").as_deref(),
        Some("designer instance 1 on #12"),
        "with no instance set, the launch alone runs as the epic's first designer"
    );
    let args: Vec<String> = scene
        .record("launch.args")
        .expect("the Designer was launched")
        .lines()
        .map(str::to_owned)
        .collect();
    // No `--model`, `--effort` or `--agent`: the role carries the settings.
    assert_eq!(args.len(), 5, "{args:?}");
    assert_eq!(
        args[..4],
        ["designer", "--dir", &root, "--prompt"],
        "{args:?}"
    );
    let prompt = &args[4];
    assert!(
        prompt.starts_with("Read and follow the teams pack's designer brief"),
        "{prompt}"
    );
    for words in [
        "teams:designer",
        "challenger of a document the Engineer signs",
        "epic #12",
        "`epic` tool, `args` [\"show\", \"12\"] and `more` true",
        "`board` tool, `args` [\"question\", \"12\", \"<the question",
        "`\"--door\"`",
        "Never edit the epic, never sign it",
        "one-screen summary",
    ] {
        assert!(prompt.contains(words), "{words}: {prompt}");
    }

    // An instance already set (the scheduler's, or the Engineer's own) is kept.
    let scene = Scene::new();
    let set = [("ZAF_INSTANCE", "team instance 3 on #9")];
    let (code, said) = scene.run("review-epic", &["12"], true, &set);
    assert_eq!(code, 0, "{said}");
    assert_eq!(
        scene.record("launch.instance").as_deref(),
        Some("team instance 3 on #9")
    );
}

#[test]
fn review_epic_refuses_what_is_not_one_epic() {
    if !pack().is_dir() {
        return;
    }
    for args in [&[][..], &["12", "13"], &["twelve"], &["#"], &["12x"]] {
        let scene = Scene::new();
        let (code, said) = scene.run("review-epic", args, true, &[]);
        assert_eq!(code, 1, "{args:?}: {said}");
        assert_eq!(scene.record("zaf.calls"), None, "{args:?}: nothing asked");
        assert_eq!(scene.record("launch.args"), None, "{args:?}: no Designer");
    }
    let scene = Scene::new();
    let (code, said) = scene.run("review-epic", &["12"], false, &[]);
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("usage: review-epic <epic>"), "{said}");
}

#[test]
fn review_epic_passes_on_the_epics_refusal_and_a_backend_failure() {
    if !pack().is_dir() {
        return;
    }
    // A refused launch (the build is stopped, or no broker answers) is a refusal; a Designer that
    // failed, or a launch that could not start it, is a backend.
    for (zaf_exit, launch_exit, expected, designer) in [
        ("1", "0", 1, false),
        ("2", "0", 2, false),
        ("125", "0", 2, false),
        ("0", "1", 1, true),
        ("0", "2", 2, true),
        ("0", "3", 2, true),
    ] {
        let scene = Scene::new();
        let env = [
            ("FAKE_ZAF_EXIT", zaf_exit),
            ("FAKE_LAUNCH_EXIT", launch_exit),
        ];
        let (code, said) = scene.run("review-epic", &["12"], true, &env);
        assert_eq!(
            code, expected,
            "zaf {zaf_exit}, launch {launch_exit}: {said}"
        );
        assert_eq!(
            scene.record("launch.args").is_some(),
            designer,
            "zaf {zaf_exit}: the Designer runs only on an open epic"
        );
    }
}

#[test]
fn designer_asks_for_the_vocabulary_block() {
    if !pack().is_dir() {
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    for file in [
        "plugins/teams/agents/designer.md",
        "plugins/teams/actions/design",
    ] {
        let text = fs::read_to_string(root.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        for words in ["toml vocabulary", "New names:"] {
            assert!(text.contains(words), "{file} names `{words}`");
        }
    }
}

#[test]
fn designer_asks_for_a_named_test_per_done_when() {
    if !pack().is_dir() {
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    for file in [
        "plugins/teams/agents/designer.md",
        "plugins/teams/actions/design",
    ] {
        let text = fs::read_to_string(root.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        for words in ["Done when", "line names a test in backticks"] {
            assert!(text.contains(words), "{file} names `{words}`");
        }
    }
}
