//! The teams pack carries the 30 standard actions a project copies into its `.zaf/actions/`
//! (docs/zaf-actions.md §2, §7). Every file in `plugins/teams/actions/` is executable, parses as an
//! action, and has the mode, group and phases of the ways repository's copy. Outside the ways
//! repository, where the pack is not beside the crate, nothing runs.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use zaf::app::actions::{ActionKind, ActionMode, PhaseEnd, marks_jj, parse};

mod common;

use common::{Project, REPO, fixtures, outcome, path_with_zaf, run, write};

const NAMES: [&str; 30] = [
    "base-open",
    "ci",
    "ci-rerun",
    "ci-wait",
    "commit",
    "design",
    "fast",
    "fix",
    "implement",
    "merge",
    "merge-base",
    "objectives",
    "papers-commit",
    "pr-merge",
    "pr-open",
    "pretty",
    "publish",
    "push",
    "release-open",
    "review",
    "review-epic",
    "slice-drop",
    "slice-merge",
    "slice-open",
    "slice-pr",
    "sync-base",
    "understanding",
    "workspace-drop",
    "work",
    "workspace-open",
];

/// The git versions the pack carries beside the jj ones (design addendum D28): each takes its
/// metadata from the ways repository's copy of the name without `.git`.
const GIT_NAMES: [&str; 9] = [
    "base-open.git",
    "commit.git",
    "merge-base.git",
    "papers-commit.git",
    "push.git",
    "release-open.git",
    "slice-pr.git",
    "workspace-drop.git",
    "workspace-open.git",
];

/// The actions the pack carries for the machine tier alone (design addendum D20): they install in
/// `~/.zaf/actions/`, so the ways repository's `.zaf/actions/` holds no copy to compare with.
const MACHINE_NAMES: [&str; 4] = ["bug-report", "bug-report-query", "login", "window-open"];

/// The actions of isolated mode alone (0.6.1 design D3, D7, I12), with their git versions: the ways
/// repository is not isolated, so its `.zaf/actions/` holds no copy to compare with.
const ISOLATED_NAMES: [&str; 4] = ["deliver", "deliver.git", "store-sync", "store-sync.git"];

#[test]
fn pack_actions_parse() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let pack = root.join("plugins/teams/actions");
    if !pack.is_dir() {
        return;
    }
    let mut found: Vec<String> = fs::read_dir(&pack)
        .expect("the pack's actions folder reads")
        .map(|entry| entry.expect("entry").file_name().to_string_lossy().into())
        .collect();
    found.sort();
    let mut expected: Vec<&str> = NAMES
        .iter()
        .chain(GIT_NAMES.iter())
        .chain(MACHINE_NAMES.iter())
        .chain(ISOLATED_NAMES.iter())
        .copied()
        .collect();
    expected.sort_unstable();
    assert_eq!(
        found, expected,
        "the pack holds exactly the 30 actions, their git versions, the machine-tier ones and the isolated ones"
    );

    for name in expected {
        let file = pack.join(name);
        let mode = fs::metadata(&file).expect("metadata").permissions().mode();
        assert_ne!(mode & 0o111, 0, "{name} is not executable");
        let text = fs::read_to_string(&file).unwrap_or_else(|error| panic!("{name}: {error}"));
        let parsed = parse(&file, &text).unwrap_or_else(|error| panic!("{error}"));
        if MACHINE_NAMES.contains(&name) {
            assert_eq!(
                parsed.metadata.mode,
                ActionMode::parse("755").expect("a mode")
            );
            continue;
        }
        if ISOLATED_NAMES.contains(&name) {
            assert_eq!(
                parsed.metadata.mode,
                ActionMode::parse("750").expect("a mode")
            );
            continue;
        }

        let ways_name = name.strip_suffix(".git").unwrap_or(name);
        let ways_file = root.join(".zaf/actions").join(ways_name);
        let ways_text =
            fs::read_to_string(&ways_file).unwrap_or_else(|error| panic!("ways' {name}: {error}"));
        let ways = parse(&ways_file, &ways_text).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(parsed.metadata.mode, ways.metadata.mode, "{name}: mode");
        assert_eq!(parsed.metadata.group, ways.metadata.group, "{name}: group");
        assert_eq!(
            parsed.metadata.phases, ways.metadata.phases,
            "{name}: phases"
        );
    }
}

/// The pack carries `window-open` (release 0.6.4, D22) for the machine tier: an executable action
/// of mode 755 whose exit 3 says no window can open, and no copy in the ways repository's own tier.
#[test]
fn pack_carries_window_open_in_the_machine_tier() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let pack = root.join("plugins/teams/actions");
    if !pack.is_dir() {
        return;
    }
    assert!(MACHINE_NAMES.contains(&"window-open"));
    let file = pack.join("window-open");
    let mode = fs::metadata(&file)
        .expect("the pack has window-open")
        .permissions()
        .mode();
    assert_ne!(mode & 0o111, 0, "window-open is not executable");
    let text = fs::read_to_string(&file).expect("window-open reads");
    let parsed = parse(&file, &text).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        parsed.metadata.mode,
        ActionMode::parse("755").expect("a mode")
    );
    assert!(parsed.metadata.codes.contains_key(&3), "exit 3: no window");
    assert!(!root.join(".zaf/actions/window-open").exists());
}

/// The files in `pack` (a folder of actions) read as `(name, text)`, sorted by name.
fn pack_texts(pack: &Path) -> Vec<(String, String)> {
    let mut texts: Vec<(String, String)> = fs::read_dir(pack)
        .expect("the pack's actions folder reads")
        .map(|entry| {
            let name = entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned();
            let text = fs::read_to_string(pack.join(&name))
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            (name, text)
        })
        .collect();
    texts.sort();
    texts
}

/// The actions of `pack` marked `# zaf vcs: jj` (the metadata line only, as the runner reads it,
/// #490) that have no `<name>.git` beside them.
fn jj_without_git(pack: &Path) -> Vec<String> {
    pack_texts(pack)
        .into_iter()
        .filter(|(name, text)| !name.ends_with(".git") && marks_jj(text))
        .map(|(name, _)| name)
        .filter(|name| !pack.join(format!("{name}.git")).exists())
        .collect()
}

/// The `.git` files of `pack` with no file of the same name without `.git` beside them.
fn git_without_sibling(pack: &Path) -> Vec<String> {
    pack_texts(pack)
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| {
            name.strip_suffix(".git")
                .is_some_and(|base| !pack.join(base).exists())
        })
        .collect()
}

/// The `.git` files of `pack` whose exit codes (the numbers of the `# zaf <n>:` lines; the wording
/// names jj or git and so differs) are not those of their sibling.
fn git_with_other_codes(pack: &Path) -> Vec<String> {
    let codes = |file: &Path, text: &str| {
        parse(file, text)
            .unwrap_or_else(|error| panic!("{error}"))
            .metadata
            .codes
            .into_keys()
            .collect::<Vec<u8>>()
    };
    pack_texts(pack)
        .into_iter()
        .filter_map(|(name, text)| {
            let base = name.strip_suffix(".git")?.to_owned();
            let sibling = fs::read_to_string(pack.join(&base)).ok()?;
            let same = codes(&pack.join(&name), &text) == codes(&pack.join(&base), &sibling);
            (!same).then_some(name)
        })
        .collect()
}

/// The state and workspaces folders zaf passes an action of a project at `root` with neither key
/// set (`ZAF_STATE`, `ZAF_WORKSPACES`): for a test that runs an action itself, as zaf would.
fn places(root: &Path) -> [(&'static str, PathBuf); 2] {
    [
        ("ZAF_STATE", root.join(".zaf")),
        ("ZAF_WORKSPACES", root.join(".zaf/workspaces")),
    ]
}

/// Each line of `text` naming a `.zaf` folder of the project, as `<line number>: <line>`: a `.zaf/`
/// path, or the bare `$ZAF_ROOT/.zaf`. The machine's zaf home, `~/.zaf/`, is not the project's;
/// nor is `$workspace/.zaf/`, the project's own folder as a slice workspace checks it out, whose
/// place is fixed and never the state folder (where Pretty and Fast leave their review, 0.6.3 D62).
fn dot_zaf_paths(text: &str) -> Vec<String> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| {
            line.contains("$ZAF_ROOT/.zaf")
                || line.match_indices(".zaf/").any(|(at, _)| {
                    !line[..at].ends_with("~/") && !line[..at].ends_with("$workspace/")
                })
        })
        .map(|(index, line)| format!("{}: {line}", index + 1))
        .collect()
}

#[test]
fn dot_zaf_paths_name_the_projects_and_pass_the_machine_home() {
    assert_eq!(
        dot_zaf_paths("dir=$ZAF_ROOT/.zaf/workspaces/$slice\n"),
        ["1: dir=$ZAF_ROOT/.zaf/workspaces/$slice"]
    );
    assert_eq!(dot_zaf_paths("# nothing under .zaf/ is\n").len(), 1);
    assert_eq!(dot_zaf_paths("cd \"$ZAF_ROOT/.zaf\"\n").len(), 1);
    assert!(dot_zaf_paths("Add this table to ~/.zaf/config.toml\n").is_empty());
    assert!(dot_zaf_paths("dir=$ZAF_WORKSPACES/$slice\n").is_empty());
    assert!(dot_zaf_paths("review=$workspace/.zaf/review.md\n").is_empty());
    assert_eq!(
        dot_zaf_paths("review=$ZAF_STATE/../.zaf/review.md\n").len(),
        1
    );
}

/// The pack's actions find zaf's folders through `ZAF_STATE` and `ZAF_WORKSPACES` (0.6.1 D8, QA
/// C7): none names a `.zaf` folder of the project, in either twin, a comment included.
#[test]
fn pack_actions_name_no_dot_zaf_path() {
    let Some(pack) = pack_dir() else {
        return;
    };
    let named: Vec<String> = pack_texts(&pack)
        .into_iter()
        .flat_map(|(name, text)| {
            dot_zaf_paths(&text)
                .into_iter()
                .map(move |line| format!("{name}:{line}"))
        })
        .collect();
    assert!(
        named.is_empty(),
        "read ZAF_STATE or ZAF_WORKSPACES instead:\n{}",
        named.join("\n")
    );
}

/// The actions that start the Engineer's own session, and so run `claude` themselves (0.6.1 D9).
const ENGINEER_SESSIONS: [&str; 3] = ["understanding", "objectives", "design"];

/// Each line of `text` that runs `claude` itself, as `<line number>: <line>`: a word `claude` (or a
/// path ending `/claude`) outside a comment; the shell's quotes and punctuation part words.
fn claude_lines(text: &str) -> Vec<String> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with('#'))
        .filter(|(_, line)| {
            line.split(|c: char| !(c.is_ascii_alphanumeric() || "_.-/".contains(c)))
                .any(|word| word == "claude" || word.ends_with("/claude"))
        })
        .map(|(index, line)| format!("{}: {line}", index + 1))
        .collect()
}

#[test]
fn claude_lines_find_a_run_and_pass_comments_and_launches() {
    assert_eq!(
        claude_lines("CLAUDE_CONFIG_DIR=\"$p\" claude -p \"$prompt\" \\\n"),
        ["1: CLAUDE_CONFIG_DIR=\"$p\" claude -p \"$prompt\" \\"]
    );
    assert_eq!(
        claude_lines("exec claude --agent teams:designer\n").len(),
        1
    );
    assert_eq!(claude_lines("out=$(claude -p hi)\n").len(), 1);
    assert_eq!(claude_lines("  /usr/bin/claude -p hi\n").len(), 1);
    assert!(claude_lines("# claude's own exit 1\n").is_empty());
    assert!(claude_lines("zaf launch implement --dir \"$w\" --prompt \"$p\"\n").is_empty());
    assert!(claude_lines("prompt=\"read its CLAUDE.md\"\n").is_empty());
}

/// Every instance starts through `zaf launch` (0.6.1 D9, QA C16): no action of the pack, nor of
/// this project's own `.zaf/actions/`, which shadows the pack's, runs `claude` itself, but the three
/// that start the Engineer's own session. In 0.6.1's plan this is `actions.launched`, the actions
/// on the one launcher (#1666), which the `zaf mcp` refusal waits for.
#[test]
fn pack_actions_start_no_bare_claude() {
    let Some(pack) = pack_dir() else {
        return;
    };
    let project = repository().join(".zaf/actions");
    let mut read = 0;
    let mut runs = Vec::new();
    for folder in [&pack, &project] {
        for (name, text) in pack_texts(folder) {
            read += 1;
            let base = name.strip_suffix(".git").unwrap_or(&name);
            if ENGINEER_SESSIONS.contains(&base) {
                continue;
            }
            runs.extend(
                claude_lines(&text)
                    .into_iter()
                    .map(|line| format!("{}:{line}", folder.join(&name).display())),
            );
        }
    }
    assert!(
        read > NAMES.len() * 2,
        "both the pack's actions and .zaf/actions/ are read"
    );
    assert!(
        runs.is_empty(),
        "start the instance with `zaf launch <role> --dir <workspace> --prompt <text>`:\n{}",
        runs.join("\n")
    );
}

/// Every action zaf runs in a project gets its state folder (`[state] root`) as `ZAF_STATE` and its
/// workspaces folder (`[workspaces] path`) as `ZAF_WORKSPACES`, each under the project root,
/// whatever the caller held; outside a project neither is set.
#[test]
fn actions_receive_zaf_state_and_workspaces() {
    let seen = |project: &Project, caller: &[(&str, &str)]| {
        let mut command = project.command_in(&project.root, &["do", "places"]);
        command.envs(caller.iter().copied());
        let ran = command.output().expect("run zaf");
        let (code, stdout, stderr) = outcome(&ran);
        assert_eq!(code, 0, "{stdout}{stderr}");
        fs::read_to_string(project.root.join("seen")).expect("seen")
    };
    let action = "#!/bin/sh\n# zaf description: say the places\n# zaf 1: it failed\n\
                  printf '%s\\n%s\\n' \"${ZAF_STATE-unset}\" \"${ZAF_WORKSPACES-unset}\" > \"$ZAF_ROOT/seen\"\n";
    let with_action = |manifest: String| {
        let project = Project::new(&manifest);
        write(&project.root.join(".zaf/actions"), "places", action);
        fs::set_permissions(
            project.root.join(".zaf/actions/places"),
            fs::Permissions::from_mode(0o755),
        )
        .expect("mode");
        project
    };
    let manifest = "[project]\nname = \"example\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n";

    // Neither key: the state folder is `.zaf`, the workspaces `.zaf/workspaces`.
    let plain = with_action(manifest.to_owned());
    let caller = [
        ("ZAF_STATE", "/elsewhere"),
        ("ZAF_WORKSPACES", "/elsewhere"),
    ];
    assert_eq!(
        seen(&plain, &caller),
        format!(
            "{}\n{}\n",
            plain.root.join(".zaf").display(),
            plain.root.join(".zaf/workspaces").display()
        )
    );

    // Both keys: the folders they name, under the project root.
    let moved = with_action(format!(
        "{manifest}\n[state]\nroot = \"var/zaf\"\n\n[workspaces]\npath = \"build/ws\"\n"
    ));
    assert_eq!(
        seen(&moved, &caller),
        format!(
            "{}\n{}\n",
            moved.root.join("var/zaf").display(),
            moved.root.join("build/ws").display()
        )
    );

    // Outside a project: a machine action gets neither, the caller's removed.
    let outside = tempfile::tempdir().expect("temp dir");
    write(
        &plain.home.join("actions"),
        "places",
        &action.replace("$ZAF_ROOT/seen", "$SEEN"),
    );
    fs::set_permissions(
        plain.home.join("actions/places"),
        fs::Permissions::from_mode(0o755),
    )
    .expect("mode");
    let seen_file = outside.path().join("seen");
    let mut command = plain.command_in(outside.path(), &["do", "places"]);
    command.envs(caller).env("SEEN", &seen_file);
    let ran = command.output().expect("run zaf");
    let (code, stdout, stderr) = outcome(&ran);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert_eq!(
        fs::read_to_string(&seen_file).expect("seen"),
        "unset\nunset\n"
    );
}

fn pack_dir() -> Option<PathBuf> {
    let pack = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../plugins/teams/actions");
    pack.is_dir().then_some(pack)
}

/// A git project takes `<name>.git` for an action marked `# zaf vcs: jj` (docs/zaf-actions.md §2,
/// design addendum Q5, D28), so each marked action of the pack has one. ways' own jj-only actions
/// under `.zaf/actions/` are out of reach: only the pack is read.
#[test]
fn every_jj_action_has_a_git_sibling() {
    let Some(pack) = pack_dir() else { return };
    let missing = jj_without_git(&pack);
    assert!(
        missing.is_empty(),
        "marked `# zaf vcs: jj` with no `<name>.git` beside them: {missing:?}"
    );
}

#[test]
fn every_git_action_has_a_sibling() {
    let Some(pack) = pack_dir() else { return };
    let orphans = git_without_sibling(&pack);
    assert!(
        orphans.is_empty(),
        "`.git` files with no sibling of the same name: {orphans:?}"
    );
}

#[test]
fn git_siblings_share_exit_codes() {
    let Some(pack) = pack_dir() else { return };
    let differing = git_with_other_codes(&pack);
    assert!(
        differing.is_empty(),
        "`.git` files whose exit-code lines differ from their sibling's: {differing:?}"
    );
}

/// The three checks name what they catch, on a pack built in a temporary folder.
#[test]
fn sibling_checks_name_what_they_catch() {
    let dir = std::env::temp_dir().join(format!("zaf-sibling-checks-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp folder");
    let action = |codes: &str, jj: bool| {
        format!(
            "#!/bin/sh\n# zaf description: x\n{codes}{}echo hi\n",
            if jj { "# zaf vcs: jj\n" } else { "" }
        )
    };
    let both = "# zaf 1: a\n# zaf 2: b\n";
    let put = |name: &str, text: String| fs::write(dir.join(name), text).expect("write");
    put("ok", action(both, true));
    put("ok.git", action(both, false));
    put("lonely", action(both, true));
    put("orphan.git", action(both, false));
    put("drift", action(both, true));
    put("drift.git", action("# zaf 1: a\n", false));
    put("plain", action(both, false));
    // A mention of jj outside the metadata line does not mark the action.
    put(
        "mention",
        "#!/bin/sh\n# zaf description: x\n# jj\necho vcs: jj\n".into(),
    );

    assert_eq!(jj_without_git(&dir), ["lonely"]);
    assert_eq!(git_without_sibling(&dir), ["orphan.git"]);
    assert_eq!(git_with_other_codes(&dir), ["drift.git"]);
    fs::remove_dir_all(&dir).expect("clean up");
}

/// Under a CI-only gate no review is ever posted on the forge, so the `review` phase ends when its
/// check exits 0 (docs/zaf-actions.md §5.1), in ways' copy and in the pack's alike.
#[test]
fn review_phase_ends_when_its_check_exits() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let ways_file = root.join(".zaf/actions/review");
    let pack_file = root.join("plugins/teams/actions/review");
    if !pack_file.is_file() {
        return;
    }
    let read = |file: &PathBuf| {
        let text = fs::read_to_string(file).unwrap_or_else(|error| panic!("{file:?}: {error}"));
        parse(file, &text).unwrap_or_else(|error| panic!("{error}"))
    };
    let (ways, pack) = (read(&ways_file), read(&pack_file));

    assert_eq!(ways.metadata.ends, Some(PhaseEnd::Exit), "ways' review");
    assert_eq!(
        pack.metadata.ends,
        Some(PhaseEnd::Exit),
        "the pack's review"
    );
    assert_eq!(pack.metadata.kind, ways.metadata.kind, "kind");
    assert_eq!(pack.metadata.on_fail, ways.metadata.on_fail, "on-fail");
    assert_eq!(
        pack.metadata.description, ways.metadata.description,
        "description"
    );
}

/// When `check pr` says BaseFails (exit 3), the `review` action exits 3 too, in ways' copy and in
/// the pack's alike, and still folds an exit it does not know into 2 (0.6.3 design E4, D13).
#[test]
fn review_passes_base_fails_on_as_three() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    if !root.join("plugins/teams/actions/review").is_file() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("zaf-review-three-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    write(
        &dir,
        "bin/zaf",
        "#!/bin/sh\nexit \"${FAKE_CHECK_EXIT:?}\"\n",
    );
    fs::set_permissions(dir.join("bin/zaf"), fs::Permissions::from_mode(0o755)).expect("chmod");
    let path = format!(
        "{}:{}",
        dir.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    for file in [".zaf/actions/review", "plugins/teams/actions/review"] {
        for (check, want) in [(0, 0), (1, 1), (2, 2), (3, 3), (7, 2)] {
            let output = Command::new(root.join(file))
                .arg("12")
                .env("ZAF_ROOT", &dir)
                .env("ZAF_PR", "5")
                .env("PATH", &path)
                .env("FAKE_CHECK_EXIT", check.to_string())
                .output()
                .expect("spawn");
            assert_eq!(outcome(&output).0, want, "{file}: check exits {check}");
        }
    }
    fs::remove_dir_all(&dir).expect("clean up");
}

/// The two Designer actions (docs/zaf-actions.md §7): `design` keeps the Engineer's terminal and is
/// the Engineer's alone; `review-epic` runs unattended under a declared bound and is no phase
/// action. Neither calls `gh`, and ways' copies are byte for byte the pack's.
#[test]
fn designer_actions_declare_their_terminal_and_mode() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let pack = root.join("plugins/teams/actions");
    if !pack.is_dir() {
        return;
    }
    let read = |name: &str| {
        let file = pack.join(name);
        let text = fs::read_to_string(&file).unwrap_or_else(|error| panic!("{name}: {error}"));
        let ways = fs::read_to_string(root.join(".zaf/actions").join(name))
            .unwrap_or_else(|error| panic!("ways' {name}: {error}"));
        assert_eq!(text, ways, "{name}: ways' copy is the pack's");
        assert!(
            !text
                .lines()
                .any(|line| line.split_whitespace().any(|word| word == "gh")),
            "{name} calls gh"
        );
        parse(&file, &text).unwrap_or_else(|error| panic!("{error}"))
    };

    let design = read("design").metadata;
    assert!(design.terminal, "design keeps the terminal");
    assert_eq!(design.mode, ActionMode::parse("700").expect("a mode"));
    assert_eq!((design.kind, design.ends), (None, None));

    let review = read("review-epic").metadata;
    assert!(!review.terminal, "review-epic runs unattended");
    assert_eq!(review.mode, ActionMode::DEFAULT);
    assert_eq!(review.timeout, Some(45));
    assert_eq!((review.kind, review.ends), (None, None));
    assert_eq!(review.codes.keys().copied().collect::<Vec<_>>(), [1, 2]);
}

/// A merge whose base conflicts starts `fix` (slice 8): `merge` declares `fix` as its `on-fail` and
/// tells its failures apart by code, and `sync-base`, which brings the base in for the programmer,
/// is a task action the implement and fix roles may run in every phase from `build` to `land`.
/// Ways' copies are byte for byte the pack's.
#[test]
fn merge_starts_fix_and_sync_base_is_the_programmers() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let pack = root.join("plugins/teams/actions");
    if !pack.is_dir() {
        return;
    }
    let read = |name: &str| {
        let file = pack.join(name);
        let text = fs::read_to_string(&file).unwrap_or_else(|error| panic!("{name}: {error}"));
        let ways = fs::read_to_string(root.join(".zaf/actions").join(name))
            .unwrap_or_else(|error| panic!("ways' {name}: {error}"));
        assert_eq!(text, ways, "{name}: ways' copy is the pack's");
        parse(&file, &text).unwrap_or_else(|error| panic!("{error}"))
    };

    let merge = read("merge").metadata;
    assert_eq!(merge.on_fail.as_ref().map(AsRef::as_ref), Some("fix"));
    assert_eq!(merge.codes.keys().copied().collect::<Vec<_>>(), [1, 2, 4]);
    assert!(
        merge.codes[&1].starts_with("conflicted"),
        "{:?}",
        merge.codes
    );

    let sync = read("sync-base").metadata;
    assert_eq!(sync.group, ["team", "release", "implement", "fix"]);
    assert_eq!(sync.mode, ActionMode::parse("750").expect("a mode"));
    assert_eq!(
        sync.phases
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["build", "check", "publish", "review", "land"]
    );
    assert_eq!((sync.kind, sync.ends), (None, None));
    // `sync-base` runs `merge-base` nested, under the fix or implement role it was called with.
    let merge_base = read("merge-base").metadata;
    assert_eq!(
        merge_base.group,
        ["team", "release", "implement", "fix", "merge"]
    );
    for name in ["fix", "slice-pr"] {
        read(name);
    }
}

/// The `commit` action's `--empty` option, in both copies. The tests sit in a module of the
/// file's name so `tools/run-test pack_actions::commit_empty_…` finds them.
mod pack_actions {
    use super::*;

    const COMMIT_SLICE: &str = "feature/v1-1-2";

    /// A jj workspace the way `workspace-open` leaves one (it records the base it was opened on),
    /// with one commit of work below an empty working copy.
    fn commit_slice() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().expect("temp dir");
        let dir = temp.path().join(".zaf/workspaces").join(COMMIT_SLICE);
        fs::create_dir_all(&dir).expect("workspace dir");
        let jj = |args: &[&str]| {
            let output = std::process::Command::new("jj")
                .args(["--no-pager", "--color=never"])
                .args(args)
                .current_dir(&dir)
                .envs(common::jj_home(&dir))
                .output()
                .expect("spawn jj");
            assert!(
                output.status.success(),
                "jj {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        jj(&["git", "init"]);
        jj(&["config", "set", "--repo", "user.name", "Test Author"]);
        jj(&[
            "config",
            "set",
            "--repo",
            "user.email",
            "author@example.com",
        ]);
        jj(&["config", "set", "--repo", "zaf.slice-base", "main"]);
        fs::write(dir.join("work.txt"), "work\n").expect("work");
        jj(&["commit", "-m", "The work"]);
        (temp, dir)
    }

    /// Runs one copy of `commit` on the slice, giving the exit code and what it printed.
    fn run_commit(copy: &str, temp: &tempfile::TempDir, args: &[&str]) -> (i32, String) {
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(copy)
            .join("commit");
        let output = std::process::Command::new("sh")
            .arg(&file)
            .args(args)
            .env("ZAF_ROOT", temp.path())
            .envs(places(temp.path()))
            .output()
            .expect("spawn sh");
        (
            output.status.code().expect("an exit code"),
            format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
        )
    }

    /// What jj prints of `template` for the revision `rev` of the workspace.
    fn commit_field(dir: &std::path::Path, rev: &str, template: &str) -> String {
        let output = std::process::Command::new("jj")
            .args([
                "--no-pager",
                "--color=never",
                "log",
                "--no-graph",
                "-r",
                rev,
            ])
            .args(["-T", template])
            .current_dir(dir)
            .envs(common::jj_home(dir))
            .output()
            .expect("spawn jj");
        assert!(output.status.success(), "jj log {rev}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    const COPIES: [&str; 2] = [".zaf/actions", "plugins/teams/actions"];

    // The git versions of `workspace-open`, `commit` and `workspace-drop`, run as scripts on a
    // throwaway repository with a bare `origin` holding `main`.

    const GIT_SLICE: &str = "feature/v1-1-2";

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Test Author",
                "-c",
                "user.email=a@example.com",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("spawn git");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// A clone of a bare origin that holds `main` with one file, and the clone's directory.
    fn git_slice_project() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().expect("temp dir");
        let origin = temp.path().join("origin.git");
        let root = temp.path().join("repo");
        git(
            temp.path(),
            &["init", "-q", "--bare", "-b", "main", "origin.git"],
        );
        git(temp.path(), &["init", "-q", "-b", "main", "repo"]);
        git(
            &root,
            &["remote", "add", "origin", &origin.to_string_lossy()],
        );
        fs::write(root.join(".gitignore"), ".zaf/workspaces/\n").expect("ignore");
        fs::write(root.join("notes.txt"), "one\n").expect("notes");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "Start"]);
        git(&root, &["push", "-q", "origin", "main"]);
        (temp, root)
    }

    /// Runs the pack's git version of `name`, giving the exit code and what it printed.
    fn run_git_action(
        root: &Path,
        name: &str,
        base: &str,
        vcs: &str,
        args: &[&str],
    ) -> (i32, String) {
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../plugins/teams/actions")
            .join(format!("{name}.git"));
        let output = std::process::Command::new("sh")
            .arg(&file)
            .args(args)
            .env("ZAF_ROOT", root)
            .envs(places(root))
            .env("ZAF_BASE", base)
            // The suite's own caller may name another program (a jj project's gate does).
            .env_remove("ZAF_VCS_PROGRAM")
            .env("ZAF_VCS", vcs)
            .env("GIT_AUTHOR_NAME", "Test Author")
            .env("GIT_AUTHOR_EMAIL", "a@example.com")
            .env("GIT_COMMITTER_NAME", "Test Author")
            .env("GIT_COMMITTER_EMAIL", "a@example.com")
            .output()
            .expect("spawn sh");
        (
            output.status.code().expect("an exit code"),
            format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
        )
    }

    fn open_git_slice(root: &Path) -> PathBuf {
        let (code, text) =
            run_git_action(root, "workspace-open", "main", "git", &[GIT_SLICE, "main"]);
        assert_eq!(code, 0, "{text}");
        let dir = root.join(".zaf/workspaces").join(GIT_SLICE);
        assert_eq!(text.trim(), dir.to_string_lossy());
        dir
    }

    #[test]
    fn git_workspace_open_from_origin_base() {
        let (_temp, root) = git_slice_project();
        let dir = open_git_slice(&root);

        assert_eq!(git(&dir, &["symbolic-ref", "--short", "HEAD"]), GIT_SLICE);
        assert_eq!(
            git(&dir, &["rev-parse", "HEAD"]),
            git(&root, &["rev-parse", "refs/remotes/origin/main"])
        );
        // A second open hands the workspace back as it stands.
        let (code, text) = run_git_action(&root, "workspace-open", "main", "git", &[GIT_SLICE]);
        assert_eq!(code, 0, "{text}");
        assert_eq!(text.trim(), dir.to_string_lossy());
    }

    #[test]
    fn git_workspace_open_ignores_a_stale_local_base() {
        let (temp, root) = git_slice_project();
        // Another clone moves origin/main on; the root's local main stays behind.
        let other = temp.path().join("other");
        git(
            temp.path(),
            &[
                "clone",
                "-q",
                &temp.path().join("origin.git").to_string_lossy(),
                "other",
            ],
        );
        fs::write(other.join("later.txt"), "later\n").expect("later");
        git(&other, &["add", "-A"]);
        git(&other, &["commit", "-q", "-m", "Go on"]);
        git(&other, &["push", "-q", "origin", "main"]);
        let stale = git(&root, &["rev-parse", "main"]);

        // Even a git config naming another base changes nothing: ZAF_BASE decides.
        git(&root, &["config", "zaf.slice-base", "elsewhere"]);
        let dir = open_git_slice(&root);

        let head = git(&dir, &["rev-parse", "HEAD"]);
        assert_eq!(head, git(&other, &["rev-parse", "HEAD"]));
        assert_ne!(head, stale);
        assert_eq!(git(&root, &["rev-parse", "main"]), stale);
    }

    #[test]
    fn git_commit_commits_new_and_edited_files() {
        let (_temp, root) = git_slice_project();
        let dir = open_git_slice(&root);
        fs::write(dir.join("notes.txt"), "one\ntwo\n").expect("edit");
        fs::write(dir.join("new.txt"), "new\n").expect("new");
        fs::create_dir_all(dir.join(".zaf/runs")).expect("zaf dir");
        fs::write(dir.join(".zaf/runs/state"), "x\n").expect("zaf state");

        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "The work"]);

        assert_eq!(code, 0, "{text}");
        let head = git(&dir, &["rev-parse", "HEAD"]);
        assert_eq!(text.trim(), head);
        assert_eq!(git(&dir, &["log", "-1", "--format=%s"]), "The work");
        let files = git(&dir, &["show", "--name-only", "--format=", "HEAD"]);
        assert_eq!(files.lines().collect::<Vec<_>>(), ["new.txt", "notes.txt"]);
        assert_eq!(git(&root, &["rev-parse", GIT_SLICE]), head);
    }

    #[test]
    fn git_commit_nothing_to_commit() {
        let (_temp, root) = git_slice_project();
        let dir = open_git_slice(&root);
        fs::write(dir.join("new.txt"), "new\n").expect("new");
        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "The work"]);
        assert_eq!(code, 0, "{text}");
        let head = git(&dir, &["rev-parse", "HEAD"]);

        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "Again"]);

        assert_eq!(code, 1, "{text}");
        assert!(text.contains("nothing to commit"), "{text}");
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), head);
    }

    #[test]
    fn git_workspace_drop_keeps_the_branch() {
        let (_temp, root) = git_slice_project();
        let dir = open_git_slice(&root);

        let (code, text) = run_git_action(&root, "workspace-drop", "main", "git", &[GIT_SLICE]);

        assert_eq!(code, 0, "{text}");
        assert!(!dir.exists(), "the folder is gone");
        assert!(
            !root.join(".zaf/workspaces/feature").exists(),
            "empty parents go"
        );
        assert!(!git(&root, &["worktree", "list"]).contains(GIT_SLICE));
        assert_eq!(
            git(&root, &["rev-parse", "--verify", GIT_SLICE]),
            git(&root, &["rev-parse", "main"])
        );
        // A second drop is quiet.
        let (code, text) = run_git_action(&root, "workspace-drop", "main", "git", &[GIT_SLICE]);
        assert_eq!(code, 0, "{text}");
    }

    /// Commits `file` with `text` on `origin`'s `main` from a second clone.
    fn advance_origin(temp: &Path, file: &str, text: &str) {
        let other = temp.join("other");
        if !other.exists() {
            git(
                temp,
                &[
                    "clone",
                    "-q",
                    &temp.join("origin.git").to_string_lossy(),
                    "other",
                ],
            );
        }
        fs::write(other.join(file), text).expect("write");
        git(&other, &["add", "-A"]);
        git(&other, &["commit", "-q", "-m", "Move the base"]);
        git(&other, &["push", "-q", "origin", "main"]);
    }

    fn merge_base(root: &Path, extra: &[&str]) -> (i32, String) {
        let mut args = vec![GIT_SLICE, "main"];
        args.extend_from_slice(extra);
        run_git_action(root, "merge-base", "main", "git", &args)
    }

    /// A slice with one commit of its own on `notes.txt`, and `origin/main` moved on over it.
    fn conflicting_pair() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let (temp, root) = git_slice_project();
        let dir = open_git_slice(&root);
        fs::write(dir.join("notes.txt"), "one\nslice\n").expect("slice edit");
        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "Slice"]);
        assert_eq!(code, 0, "{text}");
        advance_origin(temp.path(), "notes.txt", "one\nbase\n");
        (temp, root, dir)
    }

    #[test]
    fn git_merge_base_clean_merge() {
        let (temp, root) = git_slice_project();
        let dir = open_git_slice(&root);
        fs::write(dir.join("mine.txt"), "mine\n").expect("slice file");
        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "Slice"]);
        assert_eq!(code, 0, "{text}");
        advance_origin(temp.path(), "later.txt", "later\n");

        let (code, text) = merge_base(&root, &[]);

        assert_eq!(code, 0, "{text}");
        assert!(text.contains("merged main into"), "{text}");
        let origin_main = git(&dir, &["rev-parse", "refs/remotes/origin/main"]);
        let parents = git(&dir, &["rev-list", "--parents", "-n", "1", "HEAD"]);
        assert!(parents.contains(&origin_main), "{parents}");
        assert_eq!(parents.split(' ').count(), 3, "a merge commit: {parents}");
        assert!(dir.join("later.txt").is_file() && dir.join("mine.txt").is_file());
        assert_eq!(git(&dir, &["status", "--porcelain"]), "");

        // Again: the base has nothing the slice lacks.
        let head = git(&dir, &["rev-parse", "HEAD"]);
        let (code, text) = merge_base(&root, &[]);
        assert_eq!(code, 0, "{text}");
        assert!(text.contains("up to date"), "{text}");
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), head);

        // A call on another base or off a git project is refused.
        let (code, text) = run_git_action(&root, "merge-base", "main", "jj", &[GIT_SLICE, "main"]);
        assert_eq!(code, 2, "{text}");
        let (code, text) = run_git_action(&root, "merge-base", "main", "git", &[GIT_SLICE, "dev"]);
        assert_eq!(code, 2, "{text}");
    }

    #[test]
    fn git_merge_base_probe_leaves_the_workspace() {
        let (_temp, root, dir) = conflicting_pair();
        fs::write(dir.join("draft.txt"), "draft\n").expect("draft");
        let head = git(&dir, &["rev-parse", "HEAD"]);
        let status = git(&dir, &["status", "--porcelain"]);
        // The fetch moves the remote-tracking refs, as any fetch does; the branches stay.
        let local = [
            "for-each-ref",
            "--format=%(refname) %(objectname)",
            "refs/heads",
        ];
        let refs = git(&root, &local);

        let (code, text) = merge_base(&root, &["--probe"]);

        assert_eq!(code, 1, "{text}");
        assert!(text.contains("conflicts in:"), "{text}");
        assert!(text.contains("notes.txt"), "{text}");
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), head);
        assert_eq!(git(&dir, &["status", "--porcelain"]), status);
        assert_eq!(git(&root, &local), refs);
        let merging = git_in_status(&dir, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]);
        assert!(!merging, "no merge was started");
    }

    #[test]
    fn git_merge_base_probe_answers_clean() {
        let (temp, root) = git_slice_project();
        let dir = open_git_slice(&root);
        fs::write(dir.join("mine.txt"), "mine\n").expect("slice file");
        run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "Slice"]);
        advance_origin(temp.path(), "later.txt", "later\n");
        let head = git(&dir, &["rev-parse", "HEAD"]);

        let (code, text) = merge_base(&root, &["--probe"]);

        assert_eq!(code, 0, "{text}");
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), head);
        assert!(!dir.join("later.txt").exists());
    }

    #[test]
    fn git_merge_base_conflict_stays_in_progress() {
        let (_temp, root, dir) = conflicting_pair();
        let head = git(&dir, &["rev-parse", "HEAD"]);

        let (code, text) = merge_base(&root, &[]);

        assert_eq!(code, 1, "{text}");
        assert!(text.contains("conflicts in:"), "{text}");
        assert!(text.contains("notes.txt"), "{text}");
        let merge_head = git(&dir, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]);
        assert_eq!(
            merge_head,
            git(&dir, &["rev-parse", "refs/remotes/origin/main"])
        );
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), head);
        let notes = fs::read_to_string(dir.join("notes.txt")).expect("notes");
        assert!(notes.contains("<<<<<<<"), "{notes}");

        // Asked again before it is resolved, it refuses with the unmerged paths.
        let (code, text) = merge_base(&root, &["--keep"]);
        assert_eq!(code, 2, "{text}");
        assert!(text.contains("notes.txt"), "{text}");
    }

    /// A slice with a commit of its own on `notes.txt` and `other.txt`, `origin/main` moved on over
    /// both, and `merge-base --keep` stopped on the two conflicts.
    fn two_conflicts() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let (temp, root) = git_slice_project();
        fs::write(root.join("other.txt"), "one\n").expect("other");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "Other"]);
        git(&root, &["push", "-q", "origin", "main"]);
        let dir = open_git_slice(&root);
        fs::write(dir.join("notes.txt"), "one\nslice\n").expect("slice notes");
        fs::write(dir.join("other.txt"), "one\nslice\n").expect("slice other");
        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "Slice"]);
        assert_eq!(code, 0, "{text}");
        advance_origin(temp.path(), "notes.txt", "one\nbase\n");
        advance_origin(temp.path(), "other.txt", "one\nbase\n");
        let (code, text) = merge_base(&root, &["--keep"]);
        assert_eq!(code, 1, "{text}");
        assert!(
            text.contains("notes.txt") && text.contains("other.txt"),
            "{text}"
        );
        (temp, root, dir)
    }

    #[test]
    fn commit_git_refuses_conflict_markers_in_open_merge() {
        let (_temp, root, dir) = two_conflicts();
        // One of the two is resolved by hand; the other still holds its markers.
        fs::write(dir.join("notes.txt"), "one\nboth\n").expect("resolve");
        let index = git(&dir, &["ls-files", "--stage"]);
        let head = git(&dir, &["rev-parse", "HEAD"]);

        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "Merge"]);

        assert_eq!(code, 1, "{text}");
        assert!(text.contains("other.txt"), "{text}");
        assert!(!text.contains("notes.txt"), "{text}");
        assert_eq!(git(&dir, &["ls-files", "--stage"]), index, "nothing staged");
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), head);
        git(&dir, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]);

        // Staged by hand with its markers, the file is still refused.
        git(&dir, &["add", "other.txt"]);
        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "Merge"]);
        assert_eq!(code, 1, "{text}");
        assert!(text.contains("other.txt"), "{text}");
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), head);
    }

    #[test]
    fn commit_git_commits_resolved_merge() {
        let (_temp, root, dir) = two_conflicts();
        fs::write(dir.join("notes.txt"), "one\nboth\n").expect("resolve");
        fs::write(dir.join("other.txt"), "one\nboth\n").expect("resolve");

        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "Merge"]);

        assert_eq!(code, 0, "{text}");
        let head = git(&dir, &["rev-parse", "HEAD"]);
        assert_eq!(text.trim(), head);
        git(&dir, &["rev-parse", "--verify", "HEAD^2"]);
        assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    }

    #[test]
    fn git_merge_base_without_keep_refuses_uncommitted_work() {
        let (temp, root) = git_slice_project();
        let dir = open_git_slice(&root);
        advance_origin(temp.path(), "later.txt", "later\n");
        fs::write(dir.join("draft.txt"), "draft\n").expect("draft");

        let (code, text) = merge_base(&root, &[]);

        assert_eq!(code, 2, "{text}");
        assert!(text.contains("uncommitted work"), "{text}");
        assert!(!dir.join("later.txt").exists());
    }

    #[test]
    fn git_merge_base_keep_names_the_file_git_would_overwrite() {
        let (temp, root) = git_slice_project();
        let dir = open_git_slice(&root);
        advance_origin(temp.path(), "notes.txt", "one\nbase\n");
        fs::write(dir.join("notes.txt"), "one\ndraft\n").expect("draft");

        let (code, text) = merge_base(&root, &["--keep"]);

        assert_eq!(code, 2, "{text}");
        assert!(text.contains("notes.txt"), "{text}");
        assert_eq!(
            fs::read_to_string(dir.join("notes.txt")).expect("notes"),
            "one\ndraft\n"
        );
    }

    /// Whether `git args` succeeds in `dir`.
    fn git_in_status(dir: &Path, args: &[&str]) -> bool {
        std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .expect("spawn git")
            .status
            .success()
    }

    /// `sync-base` runs `merge-base --keep` through `zaf do`; a stand-in `zaf` on the path hands
    /// that call to the pack's git version, which is what a git project's `zaf do` resolves.
    #[test]
    fn git_sync_base_keeps_uncommitted_work() {
        let (temp, root) = git_slice_project();
        let dir = open_git_slice(&root);
        advance_origin(temp.path(), "later.txt", "later\n");
        fs::write(dir.join("notes.txt"), "one\ndraft\n").expect("edit");
        fs::write(dir.join("draft.txt"), "draft\n").expect("draft");

        let pack = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../plugins/teams/actions");
        let bin = temp.path().join("bin");
        fs::create_dir_all(&bin).expect("bin");
        let shim = bin.join("zaf");
        fs::write(
            &shim,
            format!(
                "#!/bin/sh\n[ \"$1 $2 $3\" = \"do --more merge-base\" ] || exit 125\nshift 3\nexec sh {}/merge-base.git \"$@\"\n",
                pack.display()
            ),
        )
        .expect("shim");
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).expect("mode");
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").expect("PATH"));

        let output = std::process::Command::new("sh")
            .arg(pack.join("sync-base"))
            .arg("2")
            .env("PATH", path)
            .env_remove("ZAF_VCS_PROGRAM")
            .env("ZAF_ROOT", &root)
            .envs(places(&root))
            .env("ZAF_SLICE", GIT_SLICE)
            .env("ZAF_BASE", "main")
            .env("ZAF_VCS", "git")
            .env("GIT_AUTHOR_NAME", "Test Author")
            .env("GIT_AUTHOR_EMAIL", "a@example.com")
            .env("GIT_COMMITTER_NAME", "Test Author")
            .env("GIT_COMMITTER_EMAIL", "a@example.com")
            .output()
            .expect("spawn sh");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        assert_eq!(output.status.code(), Some(0), "{text}");
        assert!(text.contains("merged main into"), "{text}");
        assert!(dir.join("later.txt").is_file());
        // The uncommitted work is still there, uncommitted, and nothing was pushed.
        assert_eq!(
            fs::read_to_string(dir.join("notes.txt")).expect("notes"),
            "one\ndraft\n"
        );
        assert_eq!(
            fs::read_to_string(dir.join("draft.txt")).expect("draft"),
            "draft\n"
        );
        let status = git(&dir, &["status", "--porcelain"]);
        assert!(
            status.contains("notes.txt") && status.contains("draft.txt"),
            "{status}"
        );
        git(&dir, &["rev-parse", "--verify", "HEAD^2"]);
    }

    /// Each git version declares the exit codes of its jj sibling, and refuses off a git project.
    #[test]
    fn git_siblings_share_exit_codes() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let pack = root.join("plugins/teams/actions");
        if !pack.is_dir() {
            return;
        }
        let read = |name: &str| {
            let file = pack.join(name);
            let text = fs::read_to_string(&file).unwrap_or_else(|error| panic!("{name}: {error}"));
            parse(&file, &text).unwrap_or_else(|error| panic!("{error}"))
        };
        for name in [
            "workspace-open",
            "commit",
            "workspace-drop",
            "merge-base",
            "papers-commit",
            "push",
            "slice-pr",
        ] {
            let (jj, git) = (read(name).metadata, read(&format!("{name}.git")).metadata);
            assert_eq!(
                git.codes.keys().collect::<Vec<_>>(),
                jj.codes.keys().collect::<Vec<_>>(),
                "{name}: exit codes"
            );
            assert_eq!(git.mode, jj.mode, "{name}: mode");
            assert_eq!(git.group, jj.group, "{name}: group");
            assert_eq!(git.phases, jj.phases, "{name}: phases");
        }

        let (_temp, project) = git_slice_project();
        for (name, args) in [
            ("workspace-open", vec![GIT_SLICE, "main"]),
            ("commit", vec![GIT_SLICE, "Msg"]),
            ("workspace-drop", vec![GIT_SLICE]),
            ("push", vec![GIT_SLICE]),
        ] {
            let (code, text) = run_git_action(&project, name, "main", "jj", &args);
            assert_eq!(code, 1, "{name}: {text}");
            let (code, text) = run_git_action(&project, name, "main", "git", &[]);
            assert_eq!(code, 1, "{name} usage: {text}");
        }
        assert!(!project.join(".zaf/workspaces").exists());
    }

    #[test]
    fn commit_copies_are_identical() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        if !root.join(COPIES[1]).is_dir() {
            return;
        }
        assert_eq!(
            fs::read(root.join(COPIES[0]).join("commit")).expect("ways' copy"),
            fs::read(root.join(COPIES[1]).join("commit")).expect("the pack's copy"),
        );
    }

    /// A pack git action and the project's copy of it, when the project keeps one, are the same bytes.
    #[test]
    fn action_copies_identical() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        if !root.join(COPIES[1]).is_dir() {
            return;
        }
        for name in ["commit.git", "slice-pr.git"] {
            let pack = fs::read(root.join(COPIES[1]).join(name)).expect("the pack's copy");
            if let Ok(ways) = fs::read(root.join(COPIES[0]).join(name)) {
                assert_eq!(ways, pack, "{name}: ways' copy is the pack's");
            }
        }
    }

    #[test]
    fn commit_empty_makes_one_empty_commit() {
        for copy in COPIES {
            let (temp, dir) = commit_slice();
            let work = commit_field(&dir, "@-", "commit_id");

            let (code, text) = run_commit(copy, &temp, &[COMMIT_SLICE, "Re-run CI", "--empty"]);

            assert_eq!(code, 0, "{copy}: {text}");
            // One new commit, empty, on the work, with the message; its id is handed back.
            let made = commit_field(&dir, "@-", "commit_id");
            assert_eq!(text.lines().next(), Some(made.as_str()), "{copy}");
            assert_ne!(made, work, "{copy}");
            assert_eq!(commit_field(&dir, "@-", "empty"), "true", "{copy}");
            assert_eq!(
                commit_field(&dir, "@-", "description"),
                "Re-run CI",
                "{copy}"
            );
            assert_eq!(commit_field(&dir, "@--", "commit_id"), work, "{copy}");
            // The bookmark follows it, and the working copy is a fresh empty one.
            assert_eq!(
                commit_field(&dir, COMMIT_SLICE, "commit_id"),
                made,
                "{copy}"
            );
            assert_eq!(commit_field(&dir, "@", "empty"), "true", "{copy}");
        }
    }

    #[test]
    fn commit_empty_refuses_on_an_empty_latest() {
        for copy in COPIES {
            let (temp, dir) = commit_slice();
            let (code, text) = run_commit(copy, &temp, &[COMMIT_SLICE, "Re-run CI", "--empty"]);
            assert_eq!(code, 0, "{copy}: {text}");
            let head = commit_field(&dir, "@-", "commit_id");

            let (code, text) = run_commit(copy, &temp, &[COMMIT_SLICE, "Again", "--empty"]);

            assert_eq!(code, 1, "{copy}: {text}");
            assert!(text.contains("already empty"), "{copy}: {text}");
            assert_eq!(commit_field(&dir, "@-", "commit_id"), head, "{copy}");
        }
    }

    #[test]
    fn commit_empty_refuses_with_uncommitted_work() {
        for copy in COPIES {
            let (temp, dir) = commit_slice();
            let work = commit_field(&dir, "@-", "commit_id");
            fs::write(dir.join("more.txt"), "more\n").expect("more work");

            let (code, text) = run_commit(copy, &temp, &[COMMIT_SLICE, "Re-run CI", "--empty"]);

            assert_eq!(code, 1, "{copy}: {text}");
            assert!(text.contains("uncommitted work"), "{copy}: {text}");
            assert_eq!(commit_field(&dir, "@-", "commit_id"), work, "{copy}");
        }
    }

    #[test]
    fn commit_without_empty_is_as_before() {
        for copy in COPIES {
            let (temp, dir) = commit_slice();
            let (code, text) = run_commit(copy, &temp, &[COMMIT_SLICE, "Nothing"]);
            assert_eq!(code, 1, "{copy}: {text}");
            assert!(text.contains("nothing to commit"), "{copy}: {text}");

            fs::write(dir.join("more.txt"), "more\n").expect("more work");
            let (code, text) = run_commit(copy, &temp, &[COMMIT_SLICE, "More"]);
            assert_eq!(code, 0, "{copy}: {text}");
            assert_eq!(commit_field(&dir, "@-", "empty"), "false", "{copy}");
        }
    }

    // `ci-rerun` (design-addendum D20, F22): it runs as a script in a project whose `zaf` is the
    // built one, over the fake `gh` as the forge, with the real `commit` and `push` actions on a
    // jj workspace that pushes to a bare git remote.

    /// A commit the forge can hold as the head while the workspace's latest is another.
    const OTHER_HEAD: &str = "0123456789abcdef0123456789abcdef01234567";

    /// A project whose forge answers `head` and `checks`, with `ci-rerun` as `copy` ships it, the
    /// shipped `commit` and `push`, and the slice's workspace pushed once to a bare remote.
    fn rerun_scene(copy: &str, checks: &str) -> (Project, PathBuf, PathBuf) {
        use std::process::Command;
        let mut project = Project::new(MANIFEST);
        // A stand-in `zaf check tree` answers from the file `passed` beside it: its text and exit
        // 0 when the file is there, exit 1 when not. The project's root holds no copy of the
        // workspace's commits, so the built one could not look them up; the rest is the built one.
        let tree_shim = project.temp.path().join("tree-shim");
        fs::create_dir_all(&tree_shim).expect("shim dir");
        let shim = format!(
            "#!/bin/sh\nif [ \"$1 $2\" = \"check tree\" ]; then\n    [ -f \"{dir}/passed\" ] && exec cat \"{dir}/passed\"\n    exit 1\nfi\nexec \"{zaf}\" \"$@\"\n",
            dir = tree_shim.display(),
            zaf = common::zaf_binary().display(),
        );
        write(&tree_shim, "zaf", &shim);
        fs::set_permissions(tree_shim.join("zaf"), fs::Permissions::from_mode(0o755))
            .expect("mode");
        project
            .on("pr checks *", checks)
            .env("PATH", &path_with_zaf(&[&tree_shim, &fixtures()]));
        // Any verb makes the missing homes and says so; do it now so the notice stays out of a run.
        let (code, stdout, stderr) = outcome(&project.zaf(&["do"]));
        assert_eq!(code, 0, "{stdout}{stderr}");
        let root = repository();
        for name in ["ci-rerun", "commit", "push"] {
            let text = fs::read_to_string(root.join(copy).join(name)).expect("the action");
            write(&project.root, &format!(".zaf/actions/{name}"), &text);
            fs::set_permissions(
                project.root.join(".zaf/actions").join(name),
                fs::Permissions::from_mode(0o750),
            )
            .expect("mode");
        }
        let remote = project.temp.path().join("remote.git");
        let made = Command::new("git")
            .args(["init", "--bare"])
            .arg(&remote)
            .output()
            .expect("git init");
        assert!(made.status.success(), "git init --bare");
        let dir = project.root.join(".zaf/workspaces").join(COMMIT_SLICE);
        fs::create_dir_all(&dir).expect("workspace dir");
        let jj = |args: &[&str]| {
            let output = Command::new("jj")
                .args(["--no-pager", "--color=never"])
                .args(args)
                .current_dir(&dir)
                .envs(common::jj_home(&dir))
                .output()
                .expect("spawn jj");
            assert!(
                output.status.success(),
                "jj {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        jj(&["git", "init"]);
        jj(&["config", "set", "--repo", "user.name", "Test Author"]);
        jj(&[
            "config",
            "set",
            "--repo",
            "user.email",
            "author@example.com",
        ]);
        jj(&["config", "set", "--repo", "zaf.slice-base", "main"]);
        jj(&["git", "remote", "add", "origin", &remote.to_string_lossy()]);
        fs::write(dir.join("work.txt"), "work\n").expect("work");
        jj(&["commit", "-m", "The work"]);
        jj(&["bookmark", "create", COMMIT_SLICE, "-r", "@-"]);
        let (code, text) = run_script(&project, "push", &[COMMIT_SLICE]);
        assert_eq!(code, 0, "{text}");
        // The forge holds the slice's latest commit as the pull request's head.
        forge_head(&mut project, &dir);
        (project, dir, remote)
    }

    /// The forge now answers the workspace's latest commit as the pull request's head.
    fn forge_head(project: &mut Project, dir: &Path) {
        let head = commit_field(dir, "@-", "commit_id");
        project.on_first("pr view *", &format!("{head}\n"));
    }

    /// Runs the project's copy of action `name` as a script with `target: task`'s environment.
    fn run_script(project: &Project, name: &str, args: &[&str]) -> (i32, String) {
        let file = project.root.join(".zaf/actions").join(name);
        let mut arguments = vec![file.to_string_lossy().into_owned()];
        arguments.extend(args.iter().map(|arg| (*arg).to_owned()));
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let output = project
            .command_of(Path::new("/bin/sh"), &project.root, &arguments)
            .env("ZAF_ROOT", &project.root)
            .envs(places(&project.root))
            .env("ZAF_SLICE", COMMIT_SLICE)
            .env("ZAF_PR", "7")
            .output()
            .expect("spawn sh");
        (
            output.status.code().expect("an exit code"),
            format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
        )
    }

    /// The commits on the remote's slice branch, and its tip.
    fn remote_branch(remote: &Path) -> (usize, String) {
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .arg("-C")
                .arg(remote)
                .args(args)
                .output()
                .expect("spawn git");
            assert!(output.status.success(), "git {args:?}");
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        };
        let branch = format!("refs/heads/{COMMIT_SLICE}");
        let count = git(&["rev-list", "--count", &branch]);
        (
            count.parse().expect("a count"),
            git(&["rev-parse", &branch]),
        )
    }

    const RED: &str = "fail\tzaf / test\thttps://example.test/job/1\npass\tzaf / lint\thttps://example.test/job/2\n";
    const GREEN: &str = "pass\tzaf / test\thttps://example.test/job/1\n";

    #[test]
    fn ci_rerun_copies_are_identical_and_say_what_changed() {
        let root = repository();
        if !root.join(COPIES[1]).is_dir() {
            return;
        }
        let text = fs::read_to_string(root.join(COPIES[1]).join("ci-rerun")).expect("pack copy");
        let ways = fs::read_to_string(root.join(COPIES[0]).join("ci-rerun")).expect("ways' copy");
        assert_eq!(text, ways, "ways' copy is the pack's");
        let parsed = parse(&root.join(COPIES[1]).join("ci-rerun"), &text)
            .unwrap_or_else(|error| panic!("{error}"));
        let metadata = parsed.metadata;
        assert_eq!(metadata.mode, ActionMode::parse("750").expect("a mode"));
        assert_eq!(metadata.group, ["fix"]);
        assert!(metadata.target.is_some(), "a task action");
        assert_eq!(metadata.codes.keys().copied().collect::<Vec<_>>(), [1, 2]);
        let after_block = text
            .lines()
            .find(|line| !line.starts_with("#!") && !line.starts_with("# zaf "))
            .expect("a body");
        assert!(after_block.starts_with("# changed:"), "{after_block}");
    }

    #[test]
    fn ci_rerun_runs_when_head_is_latest() {
        for copy in COPIES {
            let (project, dir, remote) = rerun_scene(copy, RED);
            let (before, _) = remote_branch(&remote);
            let head = commit_field(&dir, "@-", "commit_id");

            let (code, text) = run_script(&project, "ci-rerun", &["42"]);

            assert_eq!(code, 0, "{copy}: {text}");
            let (after, tip) = remote_branch(&remote);
            assert_eq!(after, before + 1, "{copy}: exactly one commit pushed");
            assert_eq!(tip, commit_field(&dir, "@-", "commit_id"), "{copy}");
            assert_eq!(commit_field(&dir, "@-", "empty"), "true", "{copy}");
            assert_eq!(
                commit_field(&dir, "@-", "description").trim(),
                format!("Re-run CI at {}", &head[..12]),
                "{copy}"
            );
        }
    }

    #[test]
    fn ci_rerun_refuses_with_no_failed_check() {
        for copy in COPIES {
            for checks in [GREEN, ""] {
                let (project, dir, remote) = rerun_scene(copy, checks);
                let before = remote_branch(&remote);
                let work = commit_field(&dir, "@-", "commit_id");

                let (code, text) = run_script(&project, "ci-rerun", &["42"]);

                assert_eq!(code, 1, "{copy}: {text}");
                assert!(text.contains("no check failed"), "{copy}: {text}");
                assert_eq!(remote_branch(&remote), before, "{copy}: nothing pushed");
                assert_eq!(commit_field(&dir, "@-", "commit_id"), work, "{copy}");
            }
        }
    }

    #[test]
    fn ci_rerun_refuses_a_passed_tree() {
        for copy in COPIES {
            // A failed check is on the pull request, yet the head's tree has passed: zaf says so.
            let (project, dir, remote) = rerun_scene(copy, RED);
            let passed = project.temp.path().join("tree-shim/passed");
            fs::write(&passed, "passed at 0123abc\n").expect("passed");
            let before = remote_branch(&remote);
            let work = commit_field(&dir, "@-", "commit_id");

            let (code, text) = run_script(&project, "ci-rerun", &["42"]);

            assert_eq!(code, 1, "{copy}: {text}");
            assert!(text.contains("passed at 0123abc"), "{copy}: {text}");
            assert_eq!(remote_branch(&remote), before, "{copy}: nothing pushed");
            assert_eq!(commit_field(&dir, "@-", "commit_id"), work, "{copy}");
            assert_eq!(
                commit_field(&dir, "@", "empty"),
                "true",
                "{copy}: no commit made"
            );
        }
    }

    #[test]
    fn ci_rerun_refusal_prints_its_reason_as_its_last_line() {
        for copy in COPIES {
            // No failed check.
            let (project, _, _) = rerun_scene(copy, GREEN);
            let (code, text) = run_script(&project, "ci-rerun", &["42"]);
            assert_eq!(code, 1, "{copy}: {text}");
            let last = text.trim_end().lines().last().expect("a line");
            assert!(last.contains("no check failed"), "{copy}: {text}");

            // The forge's head is not the workspace's latest.
            let (mut project, _, _) = rerun_scene(copy, RED);
            project.on_first("pr view *", &format!("{OTHER_HEAD}\n"));
            let (code, text) = run_script(&project, "ci-rerun", &["42"]);
            assert_eq!(code, 1, "{copy}: {text}");
            let last = text.trim_end().lines().last().expect("a line");
            assert!(last.contains("not the latest commit"), "{copy}: {text}");
        }
    }

    #[test]
    fn ci_rerun_refuses_empty_head() {
        for copy in COPIES {
            let (mut project, dir, remote) = rerun_scene(copy, RED);
            let (code, text) = run_script(&project, "ci-rerun", &["42"]);
            assert_eq!(code, 0, "{copy}: {text}");
            let pushed = remote_branch(&remote);
            let tip = commit_field(&dir, "@-", "commit_id");

            // The forge's head is now that empty commit: a second re-run is refused.
            forge_head(&mut project, &dir);
            let (code, text) = run_script(&project, "ci-rerun", &["42"]);

            assert_eq!(code, 1, "{copy}: {text}");
            assert!(text.contains("already empty"), "{copy}: {text}");
            assert_eq!(remote_branch(&remote), pushed, "{copy}: nothing pushed");
            assert_eq!(commit_field(&dir, "@-", "commit_id"), tip, "{copy}");
            assert_eq!(
                commit_field(&dir, "@", "empty"),
                "true",
                "{copy}: no commit made"
            );
        }
    }

    #[test]
    fn ci_rerun_refuses_head_not_latest() {
        for copy in COPIES {
            let (mut project, dir, remote) = rerun_scene(copy, RED);
            // The forge's head is a commit the workspace's latest is not, as after an empty
            // commit pushed by hand.
            project.on_first("pr view *", &format!("{OTHER_HEAD}\n"));
            let before = remote_branch(&remote);
            let tip = commit_field(&dir, "@-", "commit_id");

            let (code, text) = run_script(&project, "ci-rerun", &["42"]);

            assert_eq!(code, 1, "{copy}: {text}");
            assert!(text.contains("not the latest commit"), "{copy}: {text}");
            assert_eq!(remote_branch(&remote), before, "{copy}: nothing pushed");
            assert_eq!(commit_field(&dir, "@-", "commit_id"), tip, "{copy}");
            assert_eq!(
                commit_field(&dir, "@", "empty"),
                "true",
                "{copy}: no commit made"
            );
        }
    }

    // `fix` runs `ci-rerun` before its programmer (design-addendum D20, F22). The scene is the
    // re-run's, with `fix` beside it and a stand-in `zaf` that answers `brief`, `do slice-pr` and
    // `launch` (the programmer), runs the shipped `ci-rerun` for `do ci-rerun`, and leaves the
    // rest to the built one. Every call lands in one log.

    /// The fix scene and the log of the programmer's and the verbs' calls.
    fn fix_scene(copy: &str, checks: &str) -> (Project, PathBuf, PathBuf, PathBuf) {
        let (mut project, dir, remote) = rerun_scene(copy, checks);
        let text = fs::read_to_string(repository().join(copy).join("fix")).expect("fix");
        write(&project.root, ".zaf/actions/fix", &text);
        let shim_dir = project.temp.path().join("fix-shim");
        let log = project.temp.path().join("fix.log");
        // The rest goes to rerun_scene's stand-in, which answers `check tree` and hands on.
        let real = project.temp.path().join("tree-shim/zaf");
        let real = real.display();
        let zaf = format!(
            "#!/bin/sh\necho \"zaf $*\" >> '{log}'\ncase \"$*\" in\n    \"brief \"*) printf '%s\\n%s\\n' /nonexistent/pack 1; exit 0 ;;\n    \"do slice-pr \"*) exit 0 ;;\n    \"launch \"*) exit 0 ;;\n    \"do ci-rerun \"*) shift 2; exec /bin/sh \"$ZAF_ROOT/.zaf/actions/ci-rerun\" \"$@\" ;;\nesac\nexec '{real}' \"$@\"\n",
            log = log.display()
        );
        write(&shim_dir, "zaf", &zaf);
        fs::set_permissions(shim_dir.join("zaf"), fs::Permissions::from_mode(0o755)).expect("mode");
        project.env("PATH", &path_with_zaf(&[&shim_dir, &fixtures()]));
        (project, dir, remote, log)
    }

    /// The calls the stand-ins saw, one per line.
    fn fix_calls(log: &Path) -> Vec<String> {
        fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// How `fix` starts its programmer: through zaf's one launcher, as the `fix` role (0.6.1 D9).
    const LAUNCH_FIX: &str = "zaf launch fix --dir ";

    fn programmer_ran(calls: &[String]) -> bool {
        calls.iter().any(|call| call.starts_with(LAUNCH_FIX))
    }

    #[test]
    fn fix_copies_are_identical_and_say_what_changed() {
        let root = repository();
        if !root.join(COPIES[1]).is_dir() {
            return;
        }
        let text = fs::read_to_string(root.join(COPIES[1]).join("fix")).expect("pack copy");
        let ways = fs::read_to_string(root.join(COPIES[0]).join("fix")).expect("ways' copy");
        assert_eq!(text, ways, "ways' copy is the pack's");
        let parsed = parse(&root.join(COPIES[1]).join("fix"), &text)
            .unwrap_or_else(|error| panic!("{error}"));
        assert!(
            parsed.metadata.description.contains("CI runs again first"),
            "{}",
            parsed.metadata.description
        );
        let after_block = text
            .lines()
            .find(|line| !line.starts_with("#!") && !line.starts_with("# zaf "))
            .expect("a body");
        assert!(after_block.starts_with("# changed:"), "{after_block}");
    }

    #[test]
    fn fix_reruns_ci_before_its_programmer() {
        for copy in COPIES {
            let (project, dir, remote, log) = fix_scene(copy, RED);
            let (before, _) = remote_branch(&remote);

            let (code, text) = run_script(&project, "fix", &["42"]);

            assert_eq!(code, 0, "{copy}: {text}");
            let calls = fix_calls(&log);
            assert!(!programmer_ran(&calls), "{copy}: {calls:?}");
            assert!(
                !calls.iter().any(|call| call.starts_with("zaf brief")),
                "{copy}: {calls:?}"
            );
            let (after, tip) = remote_branch(&remote);
            assert_eq!(after, before + 1, "{copy}: exactly one commit pushed");
            assert_eq!(tip, commit_field(&dir, "@-", "commit_id"), "{copy}");
            assert_eq!(commit_field(&dir, "@-", "empty"), "true", "{copy}");
        }
    }

    #[test]
    fn fix_at_an_empty_head_starts_its_programmer() {
        for copy in COPIES {
            let (mut project, dir, remote, log) = fix_scene(copy, RED);
            let (code, text) = run_script(&project, "ci-rerun", &["42"]);
            assert_eq!(code, 0, "{copy}: {text}");
            let pushed = remote_branch(&remote);
            forge_head(&mut project, &dir);

            // The head is now an empty commit: this tree has had its one fresh run.
            let (code, text) = run_script(&project, "fix", &["42"]);

            assert_eq!(code, 0, "{copy}: {text}");
            assert_eq!(remote_branch(&remote), pushed, "{copy}: nothing pushed");
            let calls = fix_calls(&log);
            assert!(programmer_ran(&calls), "{copy}: {calls:?}");
            // The programmer's round is published with `slice-pr`, and no `ci-rerun` follows it.
            let at = |prefix: &str| calls.iter().position(|call| call.starts_with(prefix));
            assert!(at(LAUNCH_FIX) < at("zaf do slice-pr"), "{copy}: {calls:?}");
            assert_eq!(
                calls
                    .iter()
                    .filter(|call| call.starts_with("zaf do ci-rerun"))
                    .count(),
                1,
                "{copy}: {calls:?}"
            );
        }
    }

    #[test]
    fn fix_with_no_failed_check_starts_its_programmer() {
        for copy in COPIES {
            for checks in [GREEN, ""] {
                let (project, dir, remote, log) = fix_scene(copy, checks);
                let before = remote_branch(&remote);
                let work = commit_field(&dir, "@-", "commit_id");

                let (code, text) = run_script(&project, "fix", &["42"]);

                assert_eq!(code, 0, "{copy}: {text}");
                assert_eq!(remote_branch(&remote), before, "{copy}: nothing pushed");
                assert_eq!(commit_field(&dir, "@-", "commit_id"), work, "{copy}");
                let calls = fix_calls(&log);
                assert!(programmer_ran(&calls), "{copy}: {calls:?}");
            }
        }
    }

    #[test]
    fn fix_ends_with_2_when_ci_rerun_fails() {
        for copy in COPIES {
            let (mut project, _dir, remote, log) = fix_scene(copy, RED);
            // The forge is unreachable now: `ci-rerun` ends with 2, a backend that failed.
            project.fail_first("pr view *", "the forge is down");
            let before = remote_branch(&remote);

            let (code, text) = run_script(&project, "fix", &["42"]);

            assert_eq!(code, 2, "{copy}: {text}");
            assert_eq!(remote_branch(&remote), before, "{copy}: nothing pushed");
            let calls = fix_calls(&log);
            assert!(!programmer_ran(&calls), "{copy}: {calls:?}");
        }
    }

    const GIT_BASE: &str = "feature/1.0.0";

    const GIT_MANIFEST: &str = r#"[project]
name = "example"

[board]
kind = "github-issues"
repo = "example/tracker"

[forge]
kind = "github"
repo = "example/tracker"

[vcs]
kind = "git"
"#;

    fn git_in(dir: &Path, args: &[&str]) -> String {
        let mut full = vec![
            "-c",
            "user.name=Test Author",
            "-c",
            "user.email=author@example.com",
        ];
        full.extend_from_slice(args);
        run(dir, "git", &full)
    }

    /// A git project with `main` pushed to a bare `origin`, the fake forge naming `main`, and the
    /// pack's `base-open.git` in its actions folder.
    fn git_project() -> Project {
        let mut project = Project::new(GIT_MANIFEST);
        project
            .env("ZAF_VERSION", "1.0.0")
            .env("ZAF_BASE", GIT_BASE)
            .env("PATH", &path_with_zaf(&[&fixtures()]));
        project.on("api *", "main\n");
        let temp = project.temp.path().to_owned();
        let root = project.root.clone();
        run(&temp, "git", &["init", "-q", "--bare", "remote.git"]);
        git_in(&root, &["init", "-q", "-b", "main"]);
        let remote = temp.join("remote.git");
        git_in(
            &root,
            &["remote", "add", "origin", &remote.to_string_lossy()],
        );
        write(&root, ".gitignore", ".zaf/*\n!.zaf/actions/\n");
        write(&root, "notes.txt", "one\n");
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../plugins/teams/actions/base-open.git");
        let text =
            fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let actions = root.join(".zaf/actions");
        write(&actions, "base-open.git", &text);
        fs::set_permissions(
            actions.join("base-open.git"),
            fs::Permissions::from_mode(0o750),
        )
        .expect("mode");
        git_in(&root, &["add", "-A"]);
        git_in(&root, &["commit", "-qm", "Start the project"]);
        git_in(&root, &["push", "-q", "origin", "main"]);
        // Any verb makes the missing homes and says so; do it now so the notice stays out of a run.
        let (code, stdout, stderr) = outcome(&project.zaf(&["do"]));
        assert_eq!(code, 0, "{stdout}{stderr}");
        project
    }

    /// The action run by `sh`, as `zaf do` would, but with a stand-in `zaf` first on `PATH` that
    /// passes `check base` (the real verb is #2053's) and hands every other verb to the built zaf:
    /// `zaf do` puts the built zaf first, so the stand-in could not be reached through it.
    fn git_base_open(project: &Project) -> (i32, String, String) {
        let stand_in = project.temp.path().join("stand-in");
        fs::create_dir_all(&stand_in).expect("stand-in folder");
        write(
            &stand_in,
            "zaf",
            &format!(
                "#!/bin/sh\nif [ \"$1 $2\" = \"check base\" ]; then exit 0; fi\nexec \"{}\" \"$@\"\n",
                common::zaf_binary().display()
            ),
        );
        fs::set_permissions(stand_in.join("zaf"), fs::Permissions::from_mode(0o755)).expect("mode");
        let envs = project.command_in(&project.root, &[]);
        let mut command = Command::new("sh");
        command
            .arg(project.root.join(".zaf/actions/base-open.git"))
            .current_dir(&project.root)
            .stdin(std::process::Stdio::null());
        for (key, value) in envs.get_envs() {
            match value {
                Some(value) => command.env(key, value),
                None => command.env_remove(key),
            };
        }
        command.env("ZAF_ROOT", &project.root);
        command.env("PATH", path_with_zaf(&[&stand_in, &fixtures()]));
        outcome(&command.output().expect("sh"))
    }

    /// The commit a branch names in the bare remote, none when it holds no such branch.
    fn git_remote_ref(project: &Project, name: &str) -> Option<String> {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(project.temp.path().join("remote.git"))
            .args(["rev-parse", "--verify", "-q", &format!("refs/heads/{name}")])
            .output()
            .expect("git");
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    /// What a checkout is: its `HEAD`, its branch, its branches, and its status.
    fn checkout_state(project: &Project) -> Vec<String> {
        [
            "rev-parse HEAD",
            "branch --show-current",
            "branch --list",
            "status --porcelain",
        ]
        .iter()
        .map(|args| git_in(&project.root, &args.split(' ').collect::<Vec<_>>()))
        .collect()
    }

    #[test]
    fn git_base_open_makes_the_branch_on_origin() {
        let project = git_project();
        let main = git_remote_ref(&project, "main").expect("origin holds main");
        assert_eq!(git_remote_ref(&project, GIT_BASE), None);

        let (code, stdout, stderr) = git_base_open(&project);

        assert_eq!(code, 0, "{stdout}{stderr}");
        assert_eq!(stdout.trim(), format!("made {GIT_BASE}"));
        assert_eq!(git_remote_ref(&project, GIT_BASE), Some(main));
    }

    #[test]
    fn git_base_open_leaves_the_checkout() {
        let project = git_project();
        write(&project.root, "wip.txt", "wip\n");
        write(&project.root, "notes.txt", "changed\n");
        let before = checkout_state(&project);

        let (code, stdout, stderr) = git_base_open(&project);

        assert_eq!(code, 0, "{stdout}{stderr}");
        assert_eq!(checkout_state(&project), before);
        assert_eq!(
            fs::read_to_string(project.root.join("notes.txt")).expect("notes"),
            "changed\n"
        );
    }

    #[test]
    fn git_base_open_is_quiet_when_open() {
        let project = git_project();
        let (code, stdout, stderr) = git_base_open(&project);
        assert_eq!(code, 0, "{stdout}{stderr}");
        let made = git_remote_ref(&project, GIT_BASE).expect("made");

        let (code, stdout, stderr) = git_base_open(&project);

        assert_eq!(code, 0, "{stdout}{stderr}");
        assert_eq!(stdout.trim(), "", "a branch handed back prints nothing");
        assert_eq!(git_remote_ref(&project, GIT_BASE), Some(made));
    }

    #[test]
    fn git_base_open_refuses_unrelated_history() {
        let project = git_project();
        let temp = project.temp.path();
        let other = temp.join("unrelated");
        run(temp, "git", &["init", "-q", "-b", "alone", "unrelated"]);
        write(&other, "alone.txt", "a\n");
        git_in(&other, &["add", "alone.txt"]);
        git_in(&other, &["commit", "-qm", "A commit that lacks main"]);
        let remote = temp.join("remote.git");
        git_in(
            &other,
            &[
                "push",
                "-q",
                &remote.to_string_lossy(),
                &format!("HEAD:refs/heads/{GIT_BASE}"),
            ],
        );
        let before = git_remote_ref(&project, GIT_BASE);

        let (code, stdout, stderr) = git_base_open(&project);

        assert_eq!(code, 1, "{stdout}{stderr}");
        assert!(
            format!("{stdout}{stderr}").contains(GIT_BASE),
            "the refusal names the branch: {stdout}{stderr}"
        );
        assert_eq!(git_remote_ref(&project, GIT_BASE), before);
    }

    // The git version of `papers-commit`: a git project with `base-open` having opened the
    // integration branch and a release folder of two files in the working copy.

    const PAPERS_FOLDER: &str = ".teams/releases/1.0.0";

    fn papers_project() -> Project {
        let mut project = git_project();
        project.env("ZAF_RELEASE_DIR", PAPERS_FOLDER);
        let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../plugins/teams/actions/papers-commit.git");
        let text =
            fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let actions = project.root.join(".zaf/actions");
        write(&actions, "papers-commit.git", &text);
        fs::set_permissions(
            actions.join("papers-commit.git"),
            fs::Permissions::from_mode(0o750),
        )
        .expect("mode");
        let (code, stdout, stderr) = git_base_open(&project);
        assert_eq!(code, 0, "{stdout}{stderr}");
        write(
            &project.root,
            &format!("{PAPERS_FOLDER}/scope.md"),
            "scope\n",
        );
        write(
            &project.root,
            &format!("{PAPERS_FOLDER}/mocks/design.md"),
            "design\n",
        );
        project
    }

    fn git_papers_commit(project: &Project) -> (i32, String, String) {
        outcome(&project.zaf(&["do", "--more", "papers-commit"]))
    }

    fn remote_git(project: &Project, args: &[&str]) -> String {
        run(&project.temp.path().join("remote.git"), "git", args)
            .trim()
            .to_owned()
    }

    #[test]
    fn git_papers_commit_commits_only_the_folder() {
        let project = papers_project();
        write(&project.root, "notes.txt", "edited\n");
        let base = git_remote_ref(&project, GIT_BASE).expect("the branch is open");

        let (code, stdout, stderr) = git_papers_commit(&project);

        assert_eq!(code, 0, "{stdout}{stderr}");
        let made = git_remote_ref(&project, GIT_BASE).expect("the branch");
        assert_eq!(stdout.trim(), format!("committed {made}"));
        assert_eq!(
            remote_git(&project, &["rev-parse", &format!("{made}^")]),
            base
        );
        assert_eq!(
            remote_git(
                &project,
                &[
                    "diff-tree",
                    "-r",
                    "--no-commit-id",
                    "--name-status",
                    &base,
                    &made
                ]
            ),
            format!("A\t{PAPERS_FOLDER}/mocks/design.md\nA\t{PAPERS_FOLDER}/scope.md")
        );
        assert_eq!(
            remote_git(&project, &["show", &format!("{made}:notes.txt")]),
            "one"
        );
    }

    #[test]
    fn git_papers_commit_leaves_the_checkout_and_index() {
        let project = papers_project();
        write(&project.root, "notes.txt", "edited\n");
        git_in(&project.root, &["add", "notes.txt"]);
        write(&project.root, "wip.txt", "wip\n");
        let before = checkout_state(&project);
        let index = git_in(&project.root, &["ls-files", "--stage"]);

        let (code, stdout, stderr) = git_papers_commit(&project);

        assert_eq!(code, 0, "{stdout}{stderr}");
        assert_eq!(checkout_state(&project), before);
        assert_eq!(git_in(&project.root, &["ls-files", "--stage"]), index);
        assert_eq!(
            fs::read_to_string(project.root.join("notes.txt")).expect("notes"),
            "edited\n"
        );
    }

    #[test]
    fn git_papers_commit_is_quiet_when_current() {
        let project = papers_project();
        let (code, stdout, stderr) = git_papers_commit(&project);
        assert_eq!(code, 0, "{stdout}{stderr}");
        let made = git_remote_ref(&project, GIT_BASE).expect("made");

        let (code, stdout, stderr) = git_papers_commit(&project);

        assert_eq!(code, 0, "{stdout}{stderr}");
        assert_eq!(stdout.trim(), "", "nothing new prints nothing");
        assert_eq!(git_remote_ref(&project, GIT_BASE), Some(made));
    }

    #[test]
    fn git_papers_commit_takes_the_versions_file_along() {
        let project = papers_project();
        let versions = ".teams/releases/versions.toml";
        write(&project.root, versions, "# one\n");

        let (code, stdout, stderr) = git_papers_commit(&project);

        assert_eq!(code, 0, "{stdout}{stderr}");
        let first = git_remote_ref(&project, GIT_BASE).expect("made");
        assert_eq!(
            remote_git(&project, &["show", &format!("{first}:{versions}")]),
            "# one"
        );

        // A working copy without the file leaves the branch's one as it is.
        fs::remove_file(project.root.join(versions)).expect("remove");
        let (code, stdout, stderr) = git_papers_commit(&project);
        assert_eq!(code, 0, "{stdout}{stderr}");
        assert_eq!(stdout.trim(), "");
        assert_eq!(git_remote_ref(&project, GIT_BASE), Some(first));
    }

    #[test]
    fn git_papers_commit_refuses_without_the_base() {
        let project = papers_project();
        git_in(
            &project.root,
            &["push", "-q", "origin", &format!(":refs/heads/{GIT_BASE}")],
        );
        assert_eq!(git_remote_ref(&project, GIT_BASE), None);

        let (code, stdout, stderr) = git_papers_commit(&project);

        assert_eq!(code, 1, "{stdout}{stderr}");
        assert!(
            format!("{stdout}{stderr}").contains(GIT_BASE),
            "the refusal names the branch: {stdout}{stderr}"
        );
    }

    // The git versions of `push` and `slice-pr`, on a git project with a bare `origin` and the
    // fake forge, where task 2 of epic 1 is claimed and a pull request opens as number 7.

    const PR_BASE: &str = "feature/v1";
    const PR_SLICE: &str = "feature/v1-1-2";

    const CLAIMED: &str = r#"{"number":2,"title":"Export the list","body":"","labels":[{"name":"task"},{"name":"claimed"}],"parent":{"number":1},"state":"OPEN","comments":[{"body":"claimed by team instance 1 on #1 at 2027-01-15T08:00:00Z"}]}"#;

    fn pr_project() -> Project {
        let mut project = Project::new(GIT_MANIFEST);
        let temp = project.temp.path().to_owned();
        let root = project.root.clone();
        run(&temp, "git", &["init", "-q", "--bare", "remote.git"]);
        git_in(&root, &["init", "-q", "-b", "main"]);
        let remote = temp.join("remote.git");
        git_in(
            &root,
            &["remote", "add", "origin", &remote.to_string_lossy()],
        );
        write(&root, ".gitignore", ".zaf/*\n");
        write(&root, "notes.txt", "one\ntwo\n");
        git_in(&root, &["add", "-A"]);
        git_in(&root, &["commit", "-qm", "Start the project"]);
        git_in(&root, &["branch", PR_BASE]);
        git_in(&root, &["push", "-q", "origin", "main", PR_BASE]);

        project
            .on("issue list --label claimed *", "[{\"number\":2}]")
            .on("issue view 2 *", CLAIMED)
            .on(&format!("pr list --head {PR_SLICE} *"), "")
            .on(
                "pr create *",
                &format!("https://github.com/{REPO}/pull/7\n"),
            )
            .on("pr view 7 *", "abc\n")
            .env("ZAF_VERSION", "v1")
            // `commit` makes a commit: a runner has no global identity to do it under.
            .env("GIT_AUTHOR_NAME", "Test Author")
            .env("GIT_AUTHOR_EMAIL", "a@example.com")
            .env("GIT_COMMITTER_NAME", "Test Author")
            .env("GIT_COMMITTER_EMAIL", "a@example.com")
            .env("PATH", &path_with_zaf(&[&fixtures()]));
        // Any verb makes the missing homes and says so; do it now so the notice stays out of a run.
        let (code, stdout, stderr) = outcome(&project.zaf(&["do"]));
        assert_eq!(code, 0, "{stdout}{stderr}");

        let ways = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let actions = root.join(".zaf/actions");
        for (name, from) in [
            ("workspace-open.git", "plugins/teams/actions"),
            ("commit.git", "plugins/teams/actions"),
            ("push.git", "plugins/teams/actions"),
            ("slice-pr.git", "plugins/teams/actions"),
            ("pr-open", "plugins/teams/actions"),
            ("slice-open", ".zaf/actions"),
        ] {
            let file = ways.join(from).join(name);
            let text = fs::read_to_string(&file)
                .unwrap_or_else(|error| panic!("{}: {error}", file.display()));
            write(&actions, name, &text);
            fs::set_permissions(actions.join(name), fs::Permissions::from_mode(0o750))
                .expect("mode");
        }
        project
    }

    fn pr_action(project: &Project, args: &[&str]) -> (i32, String) {
        let mut command = vec!["do", "--more"];
        command.extend_from_slice(args);
        let (code, stdout, stderr) = outcome(&project.zaf(&command));
        (code, format!("{stdout}{stderr}"))
    }

    fn pr_open_slice(project: &Project) -> PathBuf {
        let (code, text) = pr_action(project, &["slice-open", "2"]);
        assert_eq!(code, 0, "{text}");
        project
            .root
            .canonicalize()
            .expect("canonical root")
            .join(".zaf/workspaces")
            .join(PR_SLICE)
    }

    fn last_line(text: &str) -> &str {
        text.lines()
            .rfind(|line| !line.trim().is_empty())
            .expect("a line")
    }

    fn pr_creates(project: &Project) -> usize {
        project
            .gh_calls()
            .iter()
            .filter(|call| call.starts_with("pr create"))
            .count()
    }

    #[test]
    fn git_slice_pr_opens_a_pull_request() {
        let project = pr_project();
        let dir = pr_open_slice(&project);
        write(&dir, "writer.csv", "a,b\n");

        let (code, text) = pr_action(&project, &["slice-pr", "2"]);

        assert_eq!(code, 0, "{text}");
        assert_eq!(last_line(&text), "7", "{text}");
        // What was left is committed under the title, and the branch is on origin at that commit.
        assert_eq!(
            git(&dir, &["log", "-1", "--format=%s"]),
            "Export the list (#2)"
        );
        let head = git(&dir, &["rev-parse", "HEAD"]);
        assert_eq!(git_remote_ref(&project, PR_SLICE), Some(head));
        let create = project
            .gh_calls()
            .into_iter()
            .find(|call| call.starts_with("pr create"))
            .expect("a pr create call");
        assert!(
            create.contains(&format!(
                "--head {PR_SLICE} --base {PR_BASE} --title Export the list (#2) --body Refs #2."
            )),
            "{create}"
        );
    }

    #[test]
    fn git_slice_pr_updates_the_same_pull_request() {
        let mut project = pr_project();
        let dir = pr_open_slice(&project);
        write(&dir, "writer.csv", "a,b\n");
        let (code, text) = pr_action(&project, &["slice-pr", "2"]);
        assert_eq!(code, 0, "{text}");
        let first = git(&dir, &["rev-parse", "HEAD"]);
        // From now on the forge has the pull request open for the branch, its head the first
        // commit, which the second run's push takes from it.
        project
            .on_first(
                &format!("pr list --head {PR_SLICE} *"),
                &format!("7\thttps://github.com/{REPO}/pull/7\n"),
            )
            .on_first("pr view 7 *", &format!("{first}\n"));
        write(&dir, "reader.csv", "c,d\n");

        let (code, text) = pr_action(&project, &["slice-pr", "2"]);

        assert_eq!(code, 0, "{text}");
        assert_eq!(last_line(&text), "7", "{text}");
        let head = git(&dir, &["rev-parse", "HEAD"]);
        assert_ne!(head, first);
        assert_eq!(git_remote_ref(&project, PR_SLICE), Some(head));
        // The branch moved forward from the first commit, and no second request was made.
        assert_eq!(git(&dir, &["rev-parse", "HEAD~1"]), first);
        assert_eq!(pr_creates(&project), 1);
    }

    #[test]
    fn git_push_refuses_a_non_forward_move() {
        let (temp, root) = git_slice_project();
        let dir = open_git_slice(&root);
        fs::write(dir.join("notes.txt"), "one\nmine\n").expect("edit");
        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "Mine"]);
        assert_eq!(code, 0, "{text}");

        // Another clone puts work on origin's branch that the slice does not hold.
        let other = temp.path().join("other");
        git(
            temp.path(),
            &[
                "clone",
                "-q",
                &temp.path().join("origin.git").to_string_lossy(),
                "other",
            ],
        );
        git(&other, &["checkout", "-q", "-b", GIT_SLICE]);
        fs::write(other.join("notes.txt"), "one\ntheirs\n").expect("edit");
        git(&other, &["commit", "-q", "-am", "Theirs"]);
        git(&other, &["push", "-q", "origin", GIT_SLICE]);
        let theirs = git(&other, &["rev-parse", "HEAD"]);

        let (code, text) = run_git_action(&root, "push", "main", "git", &[GIT_SLICE]);

        assert_eq!(code, 1, "{text}");
        assert!(text.contains("origin has work"), "{text}");
        let origin = temp.path().join("origin.git");
        assert_eq!(
            git(&origin, &["rev-parse", &format!("refs/heads/{GIT_SLICE}")]),
            theirs
        );

        // Origin's branch ahead of the slice's is a backward move: refused as well.
        git(&dir, &["fetch", "-q", "origin", GIT_SLICE]);
        git(&dir, &["reset", "-q", "--hard", "main"]);
        let (code, text) = run_git_action(&root, "push", "main", "git", &[GIT_SLICE]);
        assert_eq!(code, 1, "{text}");
        assert_eq!(
            git(&origin, &["rev-parse", &format!("refs/heads/{GIT_SLICE}")]),
            theirs
        );
    }

    #[test]
    fn git_push_moves_forward_and_is_quiet_when_there() {
        let (temp, root) = git_slice_project();
        let dir = open_git_slice(&root);
        let origin = temp.path().join("origin.git");
        let branch = format!("refs/heads/{GIT_SLICE}");
        fs::write(dir.join("notes.txt"), "one\ntwo\n").expect("edit");
        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "One"]);
        assert_eq!(code, 0, "{text}");
        let first = git(&dir, &["rev-parse", "HEAD"]);

        let (code, text) = run_git_action(&root, "push", "main", "git", &[GIT_SLICE]);
        assert_eq!(code, 0, "{text}");
        assert_eq!(text.lines().last(), Some(first.as_str()), "{text}");
        assert_eq!(git(&origin, &["rev-parse", &branch]), first);

        let (code, text) = run_git_action(&root, "push", "main", "git", &[GIT_SLICE]);
        assert_eq!(code, 0, "{text}");
        assert_eq!(text.trim(), first);

        fs::write(dir.join("notes.txt"), "one\ntwo\nthree\n").expect("edit");
        let (code, text) = run_git_action(&root, "commit", "main", "git", &[GIT_SLICE, "Two"]);
        assert_eq!(code, 0, "{text}");
        let second = git(&dir, &["rev-parse", "HEAD"]);
        let (code, text) = run_git_action(&root, "push", "main", "git", &[GIT_SLICE]);
        assert_eq!(code, 0, "{text}");
        assert_eq!(git(&origin, &["rev-parse", &branch]), second);

        // Uncommitted work is refused, and nothing moves.
        fs::write(dir.join("notes.txt"), "more\n").expect("edit");
        let (code, text) = run_git_action(&root, "push", "main", "git", &[GIT_SLICE]);
        assert_eq!(code, 1, "{text}");
        assert!(text.contains("uncommitted work"), "{text}");
    }

    /// A script at `dir/name` that appends its arguments, one call a line, to `log`, then runs
    /// `real` with them.
    fn recorder(dir: &Path, name: &str, log: &Path, real: &Path) -> PathBuf {
        write(
            dir,
            name,
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexec '{}' \"$@\"\n",
                log.display(),
                real.display()
            ),
        );
        let file = dir.join(name);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("mode");
        file
    }

    /// The calls a recorder logged, none when it never ran.
    fn recorded(log: &Path) -> Vec<String> {
        fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// `[vcs] program` names the git the pack's actions run: `push` goes through the stand-in it
    /// names, and the `git` first on `PATH` is never called for it.
    #[test]
    fn vcs_program_setting_takes_effect() {
        let mut project = pr_project();
        let dir = pr_open_slice(&project);
        write(&dir, "writer.csv", "a,b\n");
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "Export"]);
        let head = git(&dir, &["rev-parse", "HEAD"]);

        let real = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|folder| folder.join("git"))
            .find(|file| file.is_file())
            .expect("git on PATH");
        let temp = project.temp.path().to_owned();
        let stand_in = recorder(
            &temp.join("vcs"),
            "recorded-git",
            &temp.join("program.log"),
            &real,
        );
        let shadow = temp.join("shadow");
        recorder(&shadow, "git", &temp.join("path.log"), &real);
        write(
            &project.root,
            ".zaf.toml",
            &format!("{GIT_MANIFEST}program = \"{}\"\n", stand_in.display()),
        );
        project.env("PATH", &path_with_zaf(&[&shadow, &fixtures()]));

        let (code, text) = pr_action(&project, &["push", PR_SLICE]);

        assert_eq!(code, 0, "{text}");
        assert_eq!(last_line(&text), head, "{text}");
        assert_eq!(git_remote_ref(&project, PR_SLICE), Some(head));
        let program = recorded(&temp.join("program.log"));
        for call in ["ls-remote origin", "push --quiet origin"] {
            assert!(
                program.iter().any(|line| line.starts_with(call)),
                "the stand-in ran no `{call}`: {program:?}"
            );
        }
        let path = recorded(&temp.join("path.log"));
        assert!(
            !path
                .iter()
                .any(|line| line.starts_with("ls-remote") || line.starts_with("push")),
            "the git on PATH ran push's calls: {path:?}"
        );
    }

    /// A push the remote refuses ends with one line of `push`'s own: the command it ran, the
    /// remote it reached and the tool's message, here a stand-in git's.
    #[test]
    fn push_failure_names_command_remote_and_message() {
        let mut project = pr_project();
        let dir = pr_open_slice(&project);
        write(&dir, "writer.csv", "a,b\n");
        git(&dir, &["add", "-A"]);
        git(&dir, &["commit", "-q", "-m", "Export"]);

        let real = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|folder| folder.join("git"))
            .find(|file| file.is_file())
            .expect("git on PATH");
        let folder = project.temp.path().join("vcs");
        write(
            &folder,
            "refusing-git",
            &format!(
                "#!/bin/sh\nif [ \"$1\" = push ]; then\n    echo ' ! [remote rejected] the stand-in says no' >&2\n    echo 'error: the stand-in refuses every push' >&2\n    echo 'hint: nothing to do' >&2\n    exit 1\nfi\nexec '{}' \"$@\"\n",
                real.display()
            ),
        );
        let stand_in = folder.join("refusing-git");
        fs::set_permissions(&stand_in, fs::Permissions::from_mode(0o755)).expect("mode");
        write(
            &project.root,
            ".zaf.toml",
            &format!("{GIT_MANIFEST}program = \"{}\"\n", stand_in.display()),
        );
        project.env("PATH", &path_with_zaf(&[&fixtures()]));

        let (code, stdout, stderr) = outcome(&project.zaf(&["do", "push", PR_SLICE]));

        assert_eq!(code, 2, "{stdout}{stderr}");
        let line = "push: git push to origin: error: the stand-in refuses every push";
        assert!(
            stderr.lines().any(|printed| printed == line),
            "no `{line}` on stderr: {stderr}"
        );
        assert_eq!(git_remote_ref(&project, PR_SLICE), None);
    }

    /// The first git on `PATH`, the real one a stand-in hands its calls to.
    fn real_git() -> PathBuf {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|folder| folder.join("git"))
            .find(|file| file.is_file())
            .expect("git on PATH")
    }

    /// Names a stand-in git as the project's `[vcs] program`, with retries 3 and no wait between:
    /// it logs every call to `git.log` and refuses the first `refusals` calls of `ls-remote`, then
    /// hands each call to the real git. Returns the log.
    fn refusing_ls_remote(project: &mut Project, refusals: usize) -> PathBuf {
        let temp = project.temp.path().to_owned();
        let folder = temp.join("vcs");
        let log = temp.join("git.log");
        let count = temp.join("refused");
        write(
            &folder,
            "flaky-git",
            &format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{log}'\nif [ \"$1\" = ls-remote ]; then\n    n=$(cat '{count}' 2>/dev/null || echo 0)\n    if [ \"$n\" -lt {refusals} ]; then\n        echo $((n + 1)) > '{count}'\n        echo 'fatal: the stand-in limits ls-remote' >&2\n        exit 128\n    fi\nfi\nexec '{real}' \"$@\"\n",
                log = log.display(),
                count = count.display(),
                real = real_git().display(),
            ),
        );
        let stand_in = folder.join("flaky-git");
        fs::set_permissions(&stand_in, fs::Permissions::from_mode(0o755)).expect("mode");
        write(
            &project.root,
            ".zaf.toml",
            &format!(
                "{GIT_MANIFEST}program = \"{}\"\nretries = 3\nretry_wait_seconds = 0\n",
                stand_in.display()
            ),
        );
        project.env("PATH", &path_with_zaf(&[&fixtures()]));
        log
    }

    /// The calls of `ls-remote` a stand-in logged.
    fn ls_remotes(log: &Path) -> usize {
        recorded(log)
            .iter()
            .filter(|call| call.starts_with("ls-remote"))
            .count()
    }

    /// A refused `ls-remote` is run again up to `[vcs] retries` times: refused twice then answered,
    /// `push` pushes; refused four times, one try and three retries, it fails and pushes nothing.
    #[test]
    fn push_retries_a_refused_ls_remote() {
        for (refusals, code) in [(2, 0), (4, 2)] {
            let mut project = pr_project();
            let dir = pr_open_slice(&project);
            write(&dir, "writer.csv", "a,b\n");
            git(&dir, &["add", "-A"]);
            git(&dir, &["commit", "-q", "-m", "Export"]);
            let head = git(&dir, &["rev-parse", "HEAD"]);
            let log = refusing_ls_remote(&mut project, refusals);

            let (got, text) = pr_action(&project, &["push", PR_SLICE]);

            assert_eq!(got, code, "refused {refusals} times: {text}");
            if code == 0 {
                assert_eq!(last_line(&text), head, "{text}");
                assert_eq!(git_remote_ref(&project, PR_SLICE), Some(head));
                assert_eq!(ls_remotes(&log), 3, "{:?}", recorded(&log));
            } else {
                let line = "push: git ls-remote to origin: fatal: the stand-in limits ls-remote";
                assert!(text.lines().any(|printed| printed == line), "{text}");
                assert_eq!(git_remote_ref(&project, PR_SLICE), None);
                assert_eq!(ls_remotes(&log), 4, "{:?}", recorded(&log));
            }
        }
    }

    /// Before the task has a pull request, `slice-pr`'s push asks origin with `ls-remote`, and a
    /// refused one is retried like `push`'s own.
    #[test]
    fn slice_pr_retries_a_refused_ls_remote_before_a_pull_request() {
        let mut project = pr_project();
        let dir = pr_open_slice(&project);
        write(&dir, "writer.csv", "a,b\n");
        let log = refusing_ls_remote(&mut project, 2);

        let (code, text) = pr_action(&project, &["slice-pr", "2"]);

        assert_eq!(code, 0, "{text}");
        assert_eq!(last_line(&text), "7", "{text}");
        let head = git(&dir, &["rev-parse", "HEAD"]);
        assert_eq!(git_remote_ref(&project, PR_SLICE), Some(head));
        assert_eq!(ls_remotes(&log), 3, "{:?}", recorded(&log));
        assert_eq!(pr_creates(&project), 1);
    }

    /// With the task's pull request open, `slice-pr` asks the forge for its head (`zaf forge head`)
    /// and never runs `ls-remote`, which the stand-in would refuse every time.
    #[test]
    fn slice_pr_after_open_asks_the_forge_not_ls_remote() {
        let mut project = pr_project();
        let dir = pr_open_slice(&project);
        write(&dir, "writer.csv", "a,b\n");
        let (code, text) = pr_action(&project, &["slice-pr", "2"]);
        assert_eq!(code, 0, "{text}");
        let first = git(&dir, &["rev-parse", "HEAD"]);
        // The pull request is open, its head the first commit.
        project
            .on_first(
                &format!("pr list --head {PR_SLICE} *"),
                &format!("7\thttps://github.com/{REPO}/pull/7\n"),
            )
            .on_first("pr view 7 *", &format!("{first}\n"));
        let log = refusing_ls_remote(&mut project, 1000);
        write(&dir, "reader.csv", "c,d\n");
        let views = |project: &Project| {
            project
                .gh_calls()
                .iter()
                .filter(|call| call.starts_with("pr view 7"))
                .count()
        };
        let before = views(&project);

        let (code, text) = pr_action(&project, &["slice-pr", "2"]);

        assert_eq!(code, 0, "{text}");
        assert_eq!(last_line(&text), "7", "{text}");
        let head = git(&dir, &["rev-parse", "HEAD"]);
        assert_ne!(head, first);
        assert_eq!(git_remote_ref(&project, PR_SLICE), Some(head));
        assert!(
            views(&project) > before,
            "the forge was not asked for the head"
        );
        assert_eq!(ls_remotes(&log), 0, "{:?}", recorded(&log));
        assert_eq!(pr_creates(&project), 1);
    }

    #[test]
    fn git_slice_pr_refuses_unmerged_paths() {
        let project = pr_project();
        let dir = pr_open_slice(&project);
        write(&dir, "notes.txt", "one\nmine\n");
        git_in(&dir, &["commit", "-qam", "Mine"]);
        // The base moves on the same line, and the merge of it stops with a conflict.
        let temp = project.temp.path();
        let other = temp.join("other");
        git_in(
            temp,
            &[
                "clone",
                "-q",
                &temp.join("remote.git").to_string_lossy(),
                "other",
            ],
        );
        git_in(&other, &["checkout", "-q", PR_BASE]);
        write(&other, "notes.txt", "one\ntheirs\n");
        git_in(&other, &["commit", "-qam", "Theirs"]);
        git_in(&other, &["push", "-q", "origin", PR_BASE]);
        git_in(&dir, &["fetch", "-q", "origin"]);
        let merge = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Test Author",
                "-c",
                "user.email=a@example.com",
            ])
            .args(["merge", "--no-edit", &format!("origin/{PR_BASE}")])
            .current_dir(&dir)
            .output()
            .expect("git merge");
        assert!(!merge.status.success(), "the merge conflicts");

        let (code, text) = pr_action(&project, &["slice-pr", "2"]);

        assert_eq!(code, 1, "{text}");
        assert!(text.contains("notes.txt"), "{text}");
        // Nothing was pushed, committed or opened, and the merge is still open.
        assert_eq!(git_remote_ref(&project, PR_SLICE), None);
        assert_eq!(pr_creates(&project), 0);
        assert!(!text.contains("zaf do push"), "{text}");
        git_in(&dir, &["rev-parse", "--verify", "-q", "MERGE_HEAD"]);
    }

    #[test]
    fn slice_pr_git_refuses_markers_in_head() {
        let project = pr_project();
        let dir = pr_open_slice(&project);
        write(&dir, "notes.txt", "one\nmine\n");
        git_in(&dir, &["commit", "-qam", "Mine"]);
        let temp = project.temp.path();
        let other = temp.join("other");
        git_in(
            temp,
            &[
                "clone",
                "-q",
                &temp.join("remote.git").to_string_lossy(),
                "other",
            ],
        );
        git_in(&other, &["checkout", "-q", PR_BASE]);
        write(&other, "notes.txt", "one\ntheirs\n");
        git_in(&other, &["commit", "-qam", "Theirs"]);
        git_in(&other, &["push", "-q", "origin", PR_BASE]);
        git_in(&dir, &["fetch", "-q", "origin"]);
        let merge = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Test Author",
                "-c",
                "user.email=a@example.com",
            ])
            .args(["merge", "--no-edit", &format!("origin/{PR_BASE}")])
            .current_dir(&dir)
            .output()
            .expect("git merge");
        assert!(!merge.status.success(), "the merge conflicts");
        // The merge is committed over its markers, by hand.
        git_in(&dir, &["add", "-A"]);
        git_in(&dir, &["commit", "-qm", "Merge the base"]);
        git_in(&dir, &["rev-parse", "--verify", "HEAD^2"]);

        let (code, text) = pr_action(&project, &["slice-pr", "2"]);

        assert_eq!(code, 1, "{text}");
        assert!(text.contains("notes.txt"), "{text}");
        assert_eq!(git_remote_ref(&project, PR_SLICE), None);
        assert_eq!(pr_creates(&project), 0);

        // Resolved and committed again, the slice publishes.
        write(&dir, "notes.txt", "one\nboth\n");
        git_in(&dir, &["commit", "-qam", "Resolve"]);
        let (code, text) = pr_action(&project, &["slice-pr", "2"]);
        assert_eq!(code, 0, "{text}");
    }

    // `implement` takes the workspace an earlier run opened, whatever the project's VCS (design
    // addendum D28). It runs as a script with a stand-in `zaf` that logs each call, `launch` (the
    // programmer) among them.

    const IMPLEMENT_SLICE: &str = "feature/1-2-42";

    /// Runs the pack's `implement 42` with `vcs` as `ZAF_VCS` when given, and gives the exit code,
    /// the calls the stand-ins saw and what it printed.
    fn run_implement(copy: &str, root: &Path, vcs: Option<&str>) -> (i32, Vec<String>, String) {
        run_implement_with(copy, root, vcs, "")
    }

    /// [`run_implement`], with `slice_pr` as one more arm of the stand-in zaf's `case`, for its
    /// `do --more slice-pr` call.
    fn run_implement_with(
        copy: &str,
        root: &Path,
        vcs: Option<&str>,
        slice_pr: &str,
    ) -> (i32, Vec<String>, String) {
        run_phase_action("implement", copy, root, vcs, slice_pr)
    }

    /// The pack's `name 42` run as [`run_implement_with`] runs `implement`: `slice_pr` is one more arm of
    /// the stand-in zaf's `case`.
    fn run_phase_action(
        name: &str,
        copy: &str,
        root: &Path,
        vcs: Option<&str>,
        slice_pr: &str,
    ) -> (i32, Vec<String>, String) {
        let shims = tempfile::tempdir().expect("temp dir");
        let log = shims.path().join("calls.log");
        let zaf = format!(
            "#!/bin/sh\necho \"zaf $*\" >> '{log}'\ncase \"$*\" in\n    \"brief \"*) printf '%s\\n%s\\n' /nonexistent/pack 1 ;;\n    \"do --more slice-open\"*) echo opened-another ;;\n{slice_pr}\nesac\nexit 0\n",
            log = log.display()
        );
        write(shims.path(), "zaf", &zaf);
        fs::set_permissions(shims.path().join("zaf"), fs::Permissions::from_mode(0o755))
            .expect("mode");
        let script = repository().join(copy).join(name);
        let path = format!(
            "{}:{}",
            shims.path().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut command = std::process::Command::new("/bin/sh");
        command
            .arg(&script)
            .arg("42")
            .current_dir(root)
            .env("PATH", path)
            .env("ZAF_ROOT", root)
            .envs(places(root))
            .env("ZAF_SLICE", IMPLEMENT_SLICE)
            .env_remove("ZAF_VCS");
        if let Some(vcs) = vcs {
            command.env("ZAF_VCS", vcs);
        }
        let output = command.output().expect("spawn sh");
        let calls = fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        (
            output.status.code().expect("an exit code"),
            calls,
            format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
        )
    }

    /// `work` takes the claimed task through the programmer to a commit in its slice and stops: it
    /// claims, opens the slice, launches the programmer and commits, and calls neither `push`,
    /// `pr-open` nor `slice-pr` (0.6.3 D61). A slice the programmer left with nothing to commit is
    /// fine; a refused or failed commit is not.
    #[test]
    fn work_commits_and_pushes_nothing() {
        let committed = "    \"do --more commit\"*) exit 0 ;;";
        let nothing = "    \"do --more commit\"*) echo 'nothing to commit for x' >&2; exit 1 ;;";
        let refused = "    \"do --more commit\"*) echo 'slice is not open' >&2; exit 1 ;;";
        let failed = "    \"do --more commit\"*) echo 'jj refused' >&2; exit 2 ;;";
        for copy in COPIES {
            for vcs in [Some("git"), None] {
                let (_temp, root) = git_slice_project();
                let dir = root.join(".zaf/workspaces").join(IMPLEMENT_SLICE);
                if vcs.is_some() {
                    open_git_slice_named(&root, IMPLEMENT_SLICE);
                }

                let (code, calls, text) = run_phase_action("work", copy, &root, vcs, committed);

                assert_eq!(code, 0, "{copy} {vcs:?}: {text}");
                let position = |what: &str| calls.iter().position(|call| call.contains(what));
                assert!(
                    calls
                        .first()
                        .is_some_and(|call| call.starts_with("zaf board claim 42")),
                    "{copy} {vcs:?}: {calls:?}"
                );
                assert_eq!(
                    opened_a_slice(&calls),
                    vcs.is_none(),
                    "{copy} {vcs:?}: {calls:?}"
                );
                let launch = position("zaf launch implement --dir ");
                let commit = position(&format!("zaf do --more commit {IMPLEMENT_SLICE} "));
                assert!(
                    launch.is_some() && commit.is_some() && launch < commit,
                    "{copy} {vcs:?}: the programmer runs, then the commit: {calls:?}"
                );
                if vcs.is_some() {
                    assert!(
                        calls.iter().any(
                            |call| call.contains(&format!("--dir {} --prompt ", dir.display()))
                        ),
                        "{copy} {vcs:?}: the programmer runs in the open workspace: {calls:?}"
                    );
                }
                for pushed in ["push", "pr-open", "slice-pr"] {
                    assert!(
                        position(pushed).is_none(),
                        "{copy} {vcs:?}: work calls {pushed}: {calls:?}"
                    );
                }

                // A programmer that committed everything leaves nothing to commit: still done.
                let (code, _, text) = run_phase_action("work", copy, &root, vcs, nothing);
                assert_eq!(code, 0, "{copy} {vcs:?}: {text}");

                // Any other refusal is a refusal, and a failed commit a backend that failed.
                let (code, _, text) = run_phase_action("work", copy, &root, vcs, refused);
                assert_eq!(code, 1, "{copy} {vcs:?}: {text}");
                assert!(text.contains("slice is not open"), "{copy}: {text}");
                let (code, _, text) = run_phase_action("work", copy, &root, vcs, failed);
                assert_eq!(code, 2, "{copy} {vcs:?}: {text}");
            }
        }
    }

    #[test]
    fn work_ends_exit_and_leaves_implement_as_it_was() {
        for copy in COPIES {
            let file = repository().join(copy).join("work");
            let text = fs::read_to_string(&file).expect("action");
            let parsed = parse(&file, &text).unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(parsed.metadata.ends, Some(PhaseEnd::Exit), "{copy}");
            assert!(why_line_of(&text), "{copy}: no `# changed:` line");
        }
        let root = repository();
        assert_eq!(
            fs::read_to_string(root.join(COPIES[0]).join("work")).expect("ways"),
            fs::read_to_string(root.join(COPIES[1]).join("work")).expect("pack"),
            "ways' copy is the pack's"
        );
    }

    fn opened_a_slice(calls: &[String]) -> bool {
        calls.iter().any(|call| call.contains("slice-open"))
    }

    #[test]
    fn implement_takes_an_open_git_worktree() {
        for copy in COPIES {
            let (_temp, root) = git_slice_project();
            let dir = open_git_slice_named(&root, IMPLEMENT_SLICE);
            assert!(dir.join(".git").is_file(), "a worktree's .git is a file");

            let (code, calls, text) = run_implement(copy, &root, Some("git"));

            assert_eq!(code, 0, "{copy}: {text}");
            assert!(!opened_a_slice(&calls), "{copy}: {calls:?}");
            // The programmer starts through zaf's one launcher, in the workspace (0.6.1 D9).
            let launch = calls
                .iter()
                .find(|call| call.starts_with("zaf launch "))
                .unwrap_or_else(|| panic!("{copy}: the programmer ran: {calls:?}"));
            assert!(
                launch.starts_with(&format!(
                    "zaf launch implement --dir {} --prompt ",
                    dir.display()
                )),
                "{copy}: {launch}"
            );
            assert!(
                launch.contains(&format!("Workspace: {}.", dir.display())),
                "{copy}: {launch}"
            );
            assert!(!launch.contains("--model"), "{copy}: {launch}");
        }
    }

    #[test]
    fn implement_opens_a_git_slice_when_none_is_open() {
        let (_temp, root) = git_slice_project();

        let (code, calls, text) = run_implement(COPIES[1], &root, Some("git"));

        assert_eq!(code, 0, "{text}");
        assert!(opened_a_slice(&calls), "{calls:?}");
    }

    #[test]
    fn implement_jj_workspace_unchanged() {
        for copy in COPIES {
            for vcs in [None, Some("jj")] {
                let (_temp, root) = git_slice_project();
                let dir = root.join(".zaf/workspaces").join(IMPLEMENT_SLICE);
                fs::create_dir_all(dir.join(".jj")).expect("a jj workspace");

                let (code, calls, text) = run_implement(copy, &root, vcs);

                assert_eq!(code, 0, "{copy} {vcs:?}: {text}");
                assert!(!opened_a_slice(&calls), "{copy} {vcs:?}: {calls:?}");
                assert!(
                    calls
                        .iter()
                        .any(|call| call.contains(&format!("Workspace: {}.", dir.display()))),
                    "{copy} {vcs:?}: {calls:?}"
                );

                // With no workspace a jj project opens one, as before.
                fs::remove_dir_all(&dir).expect("remove");
                let (code, calls, text) = run_implement(copy, &root, vcs);
                assert_eq!(code, 0, "{copy} {vcs:?}: {text}");
                assert!(opened_a_slice(&calls), "{copy} {vcs:?}: {calls:?}");
            }
        }
    }

    /// Neither action calls jj or carries the mark #490 gave a jj action.
    /// `slice-pr` opened pull request 7 and a check after it failed, so it ended 3 (ruling #1729):
    /// `implement` ends 3 too, not 2, naming the pull request and what is left to verify. The same
    /// failure with no pull request open still ends 2. Both actions declare 3 with its meaning, the
    /// one `zaf do` prints in its `FAIL` line.
    #[test]
    fn implement_with_open_pr_does_not_end_two() {
        let open = "    \"do --more slice-pr\"*) echo 'the pushed head is not on the remote'; echo 7; \
                    echo 'FAIL slice-pr 3' >&2; exit 3 ;;";
        let unopened = "    \"do --more slice-pr\"*) echo 'gh refused'; \
                        echo 'FAIL slice-pr 2' >&2; exit 2 ;;";
        for copy in COPIES {
            let (_temp, root) = git_slice_project();
            open_git_slice_named(&root, IMPLEMENT_SLICE);

            let (code, _, text) = run_implement_with(copy, &root, Some("git"), open);

            assert_eq!(code, 3, "{copy}: {text}");
            let said = "implement: pull request #7 is open; left to verify: ";
            assert!(
                text.lines()
                    .any(|line| line.starts_with(said) && line.len() > said.len()),
                "{copy}: no `{said}<what>` line: {text}"
            );
            assert!(
                text.contains("the pushed head is not on the remote"),
                "{copy}: slice-pr's log is passed on: {text}"
            );

            let (code, _, text) = run_implement_with(copy, &root, Some("git"), unopened);

            assert_eq!(code, 2, "{copy}: {text}");
            assert!(!text.contains("is open"), "{copy}: {text}");
            assert!(text.contains("gh refused"), "{copy}: {text}");

            for (name, meaning) in [
                (
                    "implement",
                    "the pull request is open and a later check failed; what is left to verify is printed",
                ),
                (
                    "slice-pr",
                    "the pull request is open and a later check failed; its number is the last line",
                ),
            ] {
                let file = repository().join(copy).join(name);
                let text = fs::read_to_string(&file).expect("action");
                let parsed = parse(&file, &text).unwrap_or_else(|error| panic!("{error}"));
                assert_eq!(
                    parsed.metadata.codes.get(&3).map(String::as_str),
                    Some(meaning),
                    "{copy}/{name}"
                );
            }
        }
    }

    /// Runs the pack's `publish <arg>` with a stand-in `zaf` that logs each call and answers
    /// `slice-pr` as `slice_pr` says, and gives the exit code, the calls and what it printed.
    fn run_publish(copy: &str, arg: &str, slice_pr: &str) -> (i32, Vec<String>, String) {
        let shims = tempfile::tempdir().expect("temp dir");
        let log = shims.path().join("calls.log");
        let zaf = format!(
            "#!/bin/sh\necho \"zaf $*\" >> '{log}'\ncase \"$*\" in\n{slice_pr}\nesac\nexit 0\n",
            log = log.display()
        );
        write(shims.path(), "zaf", &zaf);
        fs::set_permissions(shims.path().join("zaf"), fs::Permissions::from_mode(0o755))
            .expect("mode");
        let root = tempfile::tempdir().expect("temp dir");
        let path = format!(
            "{}:{}",
            shims.path().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let output = std::process::Command::new("/bin/sh")
            .arg(repository().join(copy).join("publish"))
            .arg(arg)
            .current_dir(root.path())
            .env("PATH", path)
            .env("ZAF_ROOT", root.path())
            .output()
            .expect("spawn sh");
        let calls = fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        (
            output.status.code().expect("an exit code"),
            calls,
            format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
        )
    }

    /// `publish` (0.6.3 D61) is a zaf action that ends `pr-open` and does one thing: it runs
    /// `slice-pr` for the task. It claims nothing, opens no slice and starts no model; a refusal
    /// ends it 1, a backend 2, and a pull request open with a later check failed 3.
    #[test]
    fn publish_opens_the_pull_request() {
        let opened = "    \"do --more slice-pr\"*) echo 7 ;;";
        for copy in COPIES {
            let file = repository().join(copy).join("publish");
            let text = fs::read_to_string(&file).expect("action");
            let parsed = parse(&file, &text).unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(parsed.metadata.kind, Some(ActionKind::Zaf), "{copy}: kind");
            assert_eq!(parsed.metadata.ends, Some(PhaseEnd::PrOpen), "{copy}: ends");

            let (code, calls, text) = run_publish(copy, "42", opened);
            assert_eq!(code, 0, "{copy}: {text}");
            assert_eq!(calls, ["zaf do --more slice-pr 42"], "{copy}");

            let (code, calls, _) = run_publish(copy, "#42", opened);
            assert_eq!(code, 0, "{copy}");
            assert_eq!(calls, ["zaf do --more slice-pr 42"], "{copy}");

            let left = "    \"do --more slice-pr\"*) echo 'the pushed head is not on the remote'; \
                        echo 7; exit 3 ;;";
            let (code, _, text) = run_publish(copy, "42", left);
            assert_eq!(code, 3, "{copy}: {text}");
            assert!(
                text.contains("publish: pull request #7 is open; left to verify: "),
                "{copy}: {text}"
            );
            assert!(
                text.contains("the pushed head is not on the remote"),
                "{text}"
            );

            let refused = "    \"do --more slice-pr\"*) echo 'nothing to publish'; exit 1 ;;";
            let (code, _, text) = run_publish(copy, "42", refused);
            assert_eq!(code, 1, "{copy}: {text}");
            assert!(text.contains("nothing to publish"), "{copy}: {text}");

            let failed = "    \"do --more slice-pr\"*) echo 'gh refused'; exit 2 ;;";
            let (code, _, text) = run_publish(copy, "42", failed);
            assert_eq!(code, 2, "{copy}: {text}");

            let never_ran = "    \"do --more slice-pr\"*) exit 125 ;;";
            let (code, _, _) = run_publish(copy, "42", never_ran);
            assert_eq!(
                code, 2,
                "{copy}: a step that never ran is a backend failure"
            );

            let (code, calls, _) = run_publish(copy, "forty-two", opened);
            assert_eq!(code, 1, "{copy}");
            assert!(calls.is_empty(), "{copy}: {calls:?}");
        }
    }

    #[test]
    fn implement_and_slice_merge_hold_no_jj_mark_and_run_no_jj() {
        for copy in COPIES {
            for name in ["implement", "slice-merge"] {
                let file = repository().join(copy).join(name);
                let text = fs::read_to_string(&file).expect("action");
                assert!(!text.contains("# zaf vcs:"), "{copy}/{name}: a vcs mark");
                for line in text
                    .lines()
                    .filter(|line| !line.trim_start().starts_with('#'))
                {
                    assert!(
                        !line.split_whitespace().any(|word| word == "jj"),
                        "{copy}/{name}: {line}"
                    );
                }
            }
        }
    }

    #[test]
    fn implement_copies_are_identical_and_say_what_changed() {
        let root = repository();
        let pack = fs::read_to_string(root.join(COPIES[1]).join("implement")).expect("pack");
        let ways = fs::read_to_string(root.join(COPIES[0]).join("implement")).expect("ways");
        assert_eq!(pack, ways, "ways' copy is the pack's");
        assert!(why_line_of(&pack), "no `# changed:` line after the block");
    }

    fn why_line_of(text: &str) -> bool {
        text.lines()
            .find(|line| !line.starts_with("#!") && !line.starts_with("# zaf "))
            .is_some_and(|line| line.starts_with("# changed:"))
    }

    fn open_git_slice_named(root: &Path, slice: &str) -> PathBuf {
        let (code, text) = run_git_action(root, "workspace-open", "main", "git", &[slice, "main"]);
        assert_eq!(code, 0, "{text}");
        root.join(".zaf/workspaces").join(slice)
    }

    // In a git project `slice-merge` merges at `ZAF_HEAD` and drops the worktree with the git
    // version of `workspace-drop`, which the built zaf resolves for that name.

    #[test]
    fn git_slice_merge_merges_at_zaf_head() {
        let mut scene = scene_in(git_project());
        scene.forge_head(LAND);
        let root = scene.project.root.clone();
        let dir = root.join(".zaf/workspaces/feature/1-2-42");
        git_in(
            &root,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "feature/1-2-42",
                &dir.to_string_lossy(),
                "main",
            ],
        );
        let drop =
            fs::read_to_string(repository().join("plugins/teams/actions/workspace-drop.git"))
                .expect("workspace-drop.git");
        write(&root, ".zaf/actions/workspace-drop.git", &drop);
        fs::set_permissions(
            root.join(".zaf/actions/workspace-drop.git"),
            fs::Permissions::from_mode(0o750),
        )
        .expect("mode");
        // The stand-in answers `clean` too, so the real one runs: take that rule out. It finds the
        // task's slice by its records and asks the forge, which says the pull request merged;
        // `pr-merge` reads the state with `--jq` and finds it open.
        let shim = scene.project.temp.path().join("shim/zaf");
        let text = fs::read_to_string(&shim).expect("shim");
        write(
            &scene.project.temp.path().join("shim"),
            "zaf",
            &text.replace(" | \"clean\"*", ""),
        );
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).expect("mode");
        write(&root.join(".zaf/slices"), "42", &dir.to_string_lossy());
        write(&root.join(".zaf/slices"), "42.pr", "7");
        scene
            .project
            .on_first("pr view 7 --json state *", r#"{"state":"MERGED"}"#)
            .on_first("pr view 7 --json state --jq *", "OPEN\n");

        let (code, stdout, stderr) = outcome(&scene.run(Some(LAND)));

        assert_eq!(code, 0, "{stdout}{stderr}");
        // The merge named ZAF_HEAD, and `clean` asked the forge whether it merged after it.
        let calls = scene.project.gh_calls();
        let merge = calls
            .iter()
            .position(|call| *call == Scene::merge_call(LAND))
            .unwrap_or_else(|| panic!("{calls:?}"));
        let asked = calls
            .iter()
            .rposition(|call| call.starts_with("pr view 7 --json state --repo"))
            .unwrap_or_else(|| panic!("{calls:?}"));
        assert!(merge < asked, "{calls:?}");
        assert!(
            scene
                .calls()
                .iter()
                .any(|call| call.starts_with("board done 42")),
            "{:?}",
            scene.calls()
        );
        assert!(!dir.exists(), "the worktree is removed");
        assert!(
            !git_in(&root, &["worktree", "list", "--porcelain"]).contains("1-2-42"),
            "the worktree is pruned"
        );
        // The branch stays, as a drop leaves it.
        git_in(
            &root,
            &["rev-parse", "--verify", "refs/heads/feature/1-2-42"],
        );
    }

    use std::collections::BTreeSet;

    // `store-sync` and `deliver` (0.6.1 design D3, D7): zaf's own place of isolated mode, with the
    // team's remote, the Engineer's checkout of it, the store (a bare clone of the checkout whose
    // one remote, `source`, is the checkout) and zaf's clone of the store.

    /// The places of one isolated project.
    struct Isolated {
        _temp: tempfile::TempDir,
        team: PathBuf,
        checkout: PathBuf,
        store: PathBuf,
        repo: PathBuf,
    }

    /// The pack's two copies of an isolated action: the jj one and its git twin.
    const TWINS: [&str; 2] = ["", ".git"];

    /// The team's `main` holds one commit, the checkout is its clone, the store a bare clone of the
    /// checkout and zaf's clone a clone of the store: a jj colocated one for the jj copy (`twin` ""),
    /// a plain git one for the `.git` copy.
    fn isolated(twin: &str) -> Isolated {
        let temp = tempfile::tempdir().expect("temp dir");
        let top = temp.path();
        let team = top.join("team.git");
        let checkout = top.join("checkout");
        let store = top.join("store.git");
        let repo = top.join("repo");
        git(top, &["init", "-q", "--bare", "-b", "main", "team.git"]);
        git(top, &["clone", "-q", &team.to_string_lossy(), "checkout"]);
        fs::write(checkout.join("notes.txt"), "one\n").expect("notes");
        git(&checkout, &["add", "-A"]);
        git(&checkout, &["commit", "-q", "-m", "Start"]);
        git(&checkout, &["push", "-q", "origin", "main"]);
        git(
            top,
            &[
                "clone",
                "-q",
                "--bare",
                "--local",
                &checkout.to_string_lossy(),
                "store.git",
            ],
        );
        git(&store, &["remote", "rename", "origin", "source"]);
        git(top, &["clone", "-q", &store.to_string_lossy(), "repo"]);
        if twin.is_empty() {
            let output = Command::new("jj")
                .args(["--no-pager", "--color=never", "git", "init", "--colocate"])
                .current_dir(&repo)
                .envs(common::jj_home(&repo))
                .output()
                .expect("spawn jj");
            assert!(
                output.status.success(),
                "jj git init: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        Isolated {
            _temp: temp,
            team,
            checkout,
            store,
            repo,
        }
    }

    impl Isolated {
        /// Runs the pack's `name` (with `twin` appended) from zaf's clone, the integration branch
        /// `ZAF_BASE` set when one is given, giving the exit code and what it printed.
        fn run(&self, name: &str, twin: &str, base: Option<&str>, args: &[&str]) -> (i32, String) {
            let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../plugins/teams/actions")
                .join(format!("{name}{twin}"));
            let mut command = Command::new("sh");
            command
                .arg(&file)
                .args(args)
                .env("ZAF_ROOT", &self.repo)
                .env("ZAF_VCS", if twin.is_empty() { "jj" } else { "git" })
                .env_remove("ZAF_BASE");
            if let Some(base) = base {
                command.env("ZAF_BASE", base);
            }
            let output = command.output().expect("spawn sh");
            (
                output.status.code().expect("an exit code"),
                format!(
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                ),
            )
        }

        /// Commits `text` to `notes.txt` on the team's `main` from a second clone, then fetches it
        /// into the checkout: the checkout's `origin/main` moves, its `main` does not.
        fn advance_team(&self, text: &str) {
            let top = self.team.parent().expect("top");
            let other = top.join("other");
            if !other.exists() {
                git(top, &["clone", "-q", &self.team.to_string_lossy(), "other"]);
            }
            git(&other, &["pull", "-q", "origin", "main"]);
            fs::write(other.join("notes.txt"), text).expect("write");
            git(&other, &["commit", "-q", "-am", "The team moves on"]);
            git(&other, &["push", "-q", "origin", "main"]);
            git(&self.checkout, &["fetch", "-q", "origin"]);
        }

        /// Every ref of a repository with its commit, one line each.
        fn refs(dir: &Path) -> String {
            git(dir, &["for-each-ref", "--format=%(objectname) %(refname)"])
        }

        /// A new commit on the store's integration branch `branch`, made in zaf's clone and pushed
        /// to the store as the build's merges would leave it; its id.
        fn integrate(&self, branch: &str, file: &str) -> String {
            fs::write(self.repo.join(file), format!("{file}\n")).expect("write");
            git(&self.repo, &["add", file]);
            git(&self.repo, &["commit", "-q", "-m", file]);
            git(
                &self.repo,
                &["push", "-q", "origin", &format!("HEAD:refs/heads/{branch}")],
            );
            git(&self.repo, &["rev-parse", "HEAD"])
        }
    }

    #[test]
    fn store_sync_takes_origin_main_when_present() {
        for twin in TWINS {
            let place = isolated(twin);
            place.advance_team("one\nteam\n");
            let team_refs = Isolated::refs(&place.team);
            let wanted = git(&place.checkout, &["rev-parse", "refs/remotes/origin/main"]);
            assert_ne!(
                wanted,
                git(&place.checkout, &["rev-parse", "refs/heads/main"])
            );

            // The checkout had a feature branch out when the store was made, so the store's
            // HEAD named it; the sync names the base's branch the store's default.
            git(
                &place.store,
                &["symbolic-ref", "HEAD", "refs/heads/feature/wip"],
            );
            let (code, text) = place.run("store-sync", twin, None, &[]);
            assert_eq!((code, text.trim()), (0, "main"), "{twin}: {text}");
            assert_eq!(git(&place.store, &["rev-parse", "refs/heads/main"]), wanted);
            assert_eq!(
                git(&place.store, &["symbolic-ref", "HEAD"]),
                "refs/heads/main",
                "{twin}: the local forge answers the base"
            );
            assert_eq!(
                Isolated::refs(&place.team),
                team_refs,
                "nothing reaches the team"
            );

            // Again, with nothing new: the same branch, quietly.
            let (code, text) = place.run("store-sync", twin, None, &[]);
            assert_eq!((code, text.trim()), (0, "main"), "{twin}: {text}");

            // A checkout with no `origin/main` gives its own `main`.
            let place = isolated(twin);
            git(
                &place.checkout,
                &["update-ref", "-d", "refs/remotes/origin/main"],
            );
            fs::write(place.checkout.join("notes.txt"), "one\nlocal\n").expect("write");
            git(&place.checkout, &["commit", "-q", "-am", "Local work"]);
            let (code, text) = place.run("store-sync", twin, None, &[]);
            assert_eq!((code, text.trim()), (0, "main"), "{twin}: {text}");
            assert_eq!(
                git(&place.store, &["rev-parse", "refs/heads/main"]),
                git(&place.checkout, &["rev-parse", "refs/heads/main"])
            );
        }
    }

    #[test]
    fn store_sync_takes_the_named_base() {
        for twin in TWINS {
            let place = isolated(twin);
            git(&place.checkout, &["switch", "-q", "-c", "develop"]);
            fs::write(place.checkout.join("develop.txt"), "develop\n").expect("write");
            git(&place.checkout, &["add", "develop.txt"]);
            git(&place.checkout, &["commit", "-q", "-m", "Develop"]);
            git(&place.checkout, &["switch", "-q", "main"]);
            place.advance_team("one\nteam\n");
            let store_main = git(&place.store, &["rev-parse", "refs/heads/main"]);

            // A branch of the checkout lands under its own name, and main stays as it was.
            let (code, text) = place.run("store-sync", twin, None, &["develop"]);
            assert_eq!((code, text.trim()), (0, "develop"), "{twin}: {text}");
            assert_eq!(
                git(&place.store, &["rev-parse", "refs/heads/develop"]),
                git(&place.checkout, &["rev-parse", "refs/heads/develop"])
            );
            assert_eq!(
                git(&place.store, &["rev-parse", "refs/heads/main"]),
                store_main
            );
            // The named base is the store's default branch, the one the local forge answers.
            assert_eq!(
                git(&place.store, &["symbolic-ref", "HEAD"]),
                "refs/heads/develop",
                "{twin}"
            );

            // A remote-tracking ref lands without its remote part.
            let (code, text) = place.run("store-sync", twin, None, &["origin/main"]);
            assert_eq!((code, text.trim()), (0, "main"), "{twin}: {text}");
            assert_eq!(
                git(&place.store, &["rev-parse", "refs/heads/main"]),
                git(&place.checkout, &["rev-parse", "refs/remotes/origin/main"])
            );
            assert_eq!(
                git(&place.store, &["symbolic-ref", "HEAD"]),
                "refs/heads/main",
                "{twin}"
            );

            // A base the checkout lacks, and one that is no ref name, are refused.
            let before = Isolated::refs(&place.store);
            let (code, text) = place.run("store-sync", twin, None, &["nowhere"]);
            assert_eq!(code, 1, "{twin}: {text}");
            let (code, text) = place.run("store-sync", twin, None, &["bad..name"]);
            assert_eq!(code, 1, "{twin}: {text}");

            // The store's branch never moves backward or sideways.
            git(&place.checkout, &["switch", "-q", "develop"]);
            git(&place.checkout, &["reset", "-q", "--hard", "main"]);
            git(&place.checkout, &["switch", "-q", "main"]);
            let (code, text) = place.run("store-sync", twin, None, &["develop"]);
            assert_eq!(code, 1, "{twin}: {text}");
            assert_eq!(
                Isolated::refs(&place.store),
                before,
                "the store stays as it was"
            );
            assert_eq!(
                git(&place.store, &["symbolic-ref", "HEAD"]),
                "refs/heads/main",
                "{twin}: a refused sync leaves the default branch as it was"
            );
        }
    }

    #[test]
    fn deliver_action_pushes_one_branch_into_the_checkout() {
        for twin in TWINS {
            let place = isolated(twin);
            let team_refs = Isolated::refs(&place.team);
            let checkout_refs = Isolated::refs(&place.checkout);
            let head = place.integrate("feature/0.9", "one.txt");

            let (code, text) = place.run("deliver", twin, Some("feature/0.9"), &["team/0.9"]);
            assert_eq!((code, text.trim()), (0, head.as_str()), "{twin}: {text}");
            let lines = |text: &str| -> BTreeSet<String> { text.lines().map(Into::into).collect() };
            assert_eq!(
                lines(&Isolated::refs(&place.checkout)),
                lines(&format!("{checkout_refs}\n{head} refs/heads/team/0.9")),
                "{twin}: the checkout gains the one branch and nothing else"
            );
            assert_eq!(
                Isolated::refs(&place.team),
                team_refs,
                "nothing reaches the team"
            );

            // Again at the same commit: quiet.
            let (code, text) = place.run("deliver", twin, Some("feature/0.9"), &["team/0.9"]);
            assert_eq!((code, text.trim()), (0, head.as_str()), "{twin}: {text}");

            // A commit more is a forward move.
            let next = place.integrate("feature/0.9", "two.txt");
            let (code, text) = place.run("deliver", twin, Some("feature/0.9"), &["team/0.9"]);
            assert_eq!((code, text.trim()), (0, next.as_str()), "{twin}: {text}");
            assert_eq!(
                git(&place.checkout, &["rev-parse", "refs/heads/team/0.9"]),
                next
            );

            // No integration branch, or no usable name, delivers nothing.
            let before = Isolated::refs(&place.checkout);
            let (code, text) = place.run("deliver", twin, Some("feature/1.0"), &["team/1.0"]);
            assert_eq!(code, 1, "{twin}: {text}");
            let (code, text) = place.run("deliver", twin, Some("feature/0.9"), &["-x"]);
            assert_eq!(code, 1, "{twin}: {text}");
            let (code, text) = place.run("deliver", twin, None, &["team/0.9"]);
            assert_eq!(code, 1, "{twin}: {text}");
            assert_eq!(Isolated::refs(&place.checkout), before);
        }
    }

    #[test]
    fn deliver_action_refuses_a_non_fast_forward() {
        for twin in TWINS {
            let place = isolated(twin);
            place.integrate("feature/0.9", "one.txt");
            let (code, text) = place.run("deliver", twin, Some("feature/0.9"), &["team/0.9"]);
            assert_eq!(code, 0, "{twin}: {text}");

            // The Engineer commits on the delivered branch in the checkout.
            git(&place.checkout, &["switch", "-q", "team/0.9"]);
            fs::write(place.checkout.join("mine.txt"), "mine\n").expect("write");
            git(&place.checkout, &["add", "mine.txt"]);
            git(&place.checkout, &["commit", "-q", "-m", "The Engineer's"]);
            git(&place.checkout, &["switch", "-q", "main"]);
            place.integrate("feature/0.9", "two.txt");
            let before = Isolated::refs(&place.checkout);

            let (code, text) = place.run("deliver", twin, Some("feature/0.9"), &["team/0.9"]);
            assert_eq!(code, 1, "{twin}: {text}");
            assert!(text.contains("backward or sideways"), "{twin}: {text}");
            assert_eq!(
                Isolated::refs(&place.checkout),
                before,
                "the checkout stays as it was"
            );

            // A branch the checkout made on its own, unrelated to the integration branch, too.
            git(&place.checkout, &["branch", "-q", "team/1.0", "main"]);
            git(&place.checkout, &["switch", "-q", "team/1.0"]);
            fs::write(place.checkout.join("other.txt"), "other\n").expect("write");
            git(&place.checkout, &["add", "other.txt"]);
            git(&place.checkout, &["commit", "-q", "-m", "Other"]);
            git(&place.checkout, &["switch", "-q", "main"]);
            let before = Isolated::refs(&place.checkout);
            let (code, text) = place.run("deliver", twin, Some("feature/0.9"), &["team/1.0"]);
            assert_eq!(code, 1, "{twin}: {text}");
            assert_eq!(Isolated::refs(&place.checkout), before);
        }
    }

    // Every branch zaf makes follows `[branches]` and `[isolated] branch` (0.6.1 D25): a build's
    // branch-making actions run through `zaf do` on a fake project, isolated and not, with jj and
    // with git, and every branch that appears anywhere is one of the three the settings name.
    // The pull request's text in isolated mode (D17) is read off the same run.

    /// The branch settings the scene runs under: none of them zaf's defaults, so an action that
    /// wrote a branch name of its own is caught.
    const BRANCHES: &str =
        "[branches]\nintegration = \"int/{version}\"\ntask = \"work/{version}/{epic}-{task}\"\n";
    /// The three names the settings give version `v1`, epic 1 and task 2.
    const INTEGRATION: &str = "int/v1";
    const TASK_BRANCH: &str = "work/v1/1-2";
    const DELIVERED: &str = "team/v1";

    /// The actions a build makes branches with, and those they call, both twins where the pack
    /// has two; zaf takes the one of the project's VCS.
    const BRANCH_ACTIONS: [&str; 16] = [
        "base-open",
        "base-open.git",
        "workspace-open",
        "workspace-open.git",
        "commit",
        "commit.git",
        "push",
        "push.git",
        "pr-open",
        "slice-open",
        "slice-pr",
        "slice-pr.git",
        "store-sync",
        "store-sync.git",
        "deliver",
        "deliver.git",
    ];

    /// One build's places: the project (zaf's clone in isolated mode) and the repositories that
    /// hold branches, each with a name to report it by.
    struct BranchScene {
        project: Project,
        vcs: &'static str,
        isolated: bool,
        /// Bare or plain git repositories beside the project: the remote, or the store, the
        /// checkout and the team's remote.
        others: Vec<(&'static str, PathBuf)>,
    }

    /// A project of `vcs` (`jj` or `git`), isolated or not, ready to build `v1`: its default
    /// branch `main` on its remote (the store in isolated mode), the branch actions in place and
    /// a fake `gh` that knows task 2 of epic 1, claimed.
    fn branch_scene(vcs: &'static str, isolated: bool) -> BranchScene {
        let mut project = Project::new("");
        let top = project.temp.path().to_owned();
        let root = project.root.clone();
        let mut others = Vec::new();
        if isolated {
            // The team's remote, the Engineer's checkout of it, and the store, a bare clone of
            // the checkout whose one remote, `source`, is the checkout (D2).
            git(&top, &["init", "-q", "--bare", "-b", "main", "team.git"]);
            git(&top, &["clone", "-q", "team.git", "checkout"]);
            let checkout = top.join("checkout");
            fs::write(checkout.join("notes.txt"), "one\n").expect("notes");
            git(&checkout, &["add", "-A"]);
            git(&checkout, &["commit", "-q", "-m", "Start"]);
            git(&checkout, &["push", "-q", "origin", "main"]);
            git(
                &top,
                &["clone", "-q", "--bare", "--local", "checkout", "store.git"],
            );
            git(
                &top.join("store.git"),
                &["remote", "rename", "origin", "source"],
            );
            others.push(("store", top.join("store.git")));
            others.push(("checkout", checkout));
            others.push(("team", top.join("team.git")));
            // zaf's clone of the store, made in the project's folder.
            git(&root, &["init", "-q", "-b", "main"]);
            let store = top.join("store.git");
            git(
                &root,
                &["remote", "add", "origin", &store.to_string_lossy()],
            );
            git(&root, &["fetch", "-q", "origin"]);
            git(&root, &["reset", "-q", "--hard", "origin/main"]);
            git(&root, &["branch", "-q", "--set-upstream-to", "origin/main"]);
            fs::write(root.join(".git/info/exclude"), ".zaf.toml\n.zaf/\n").expect("exclude");
        } else {
            git(&top, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
            git(&root, &["init", "-q", "-b", "main"]);
            let remote = top.join("remote.git");
            git(
                &root,
                &["remote", "add", "origin", &remote.to_string_lossy()],
            );
            fs::write(root.join(".gitignore"), ".zaf/*\n.zaf.toml\n").expect("ignore");
            fs::write(root.join("notes.txt"), "one\n").expect("notes");
            git(&root, &["add", "-A"]);
            git(&root, &["commit", "-q", "-m", "Start"]);
            git(&root, &["push", "-q", "-u", "origin", "main"]);
            others.push(("remote", remote));
        }
        if vcs == "jj" {
            for args in [
                &["git", "init", "--colocate"][..],
                &["config", "set", "--repo", "user.name", "Test Author"],
                &["config", "set", "--repo", "user.email", "a@example.com"],
            ] {
                let output = Command::new("jj")
                    .args(["--no-pager", "--color=never"])
                    .args(args)
                    .current_dir(&root)
                    .envs(common::jj_home(&root))
                    .output()
                    .expect("spawn jj");
                assert!(
                    output.status.success(),
                    "jj {args:?}: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
            }
        }
        // Isolated mode is the board on disk and the local forge (D2); the board on disk holds
        // what the fake `gh` answers otherwise: task 2 of epic 1, claimed.
        let (isolation, board, forge) = if isolated {
            let source = top.join("checkout");
            let tickets = root.join(".zaf/board/tickets");
            let header = "+++\nauthor = \"zuri\"\nat = 2027-01-15T08:00:00Z\n";
            for (file, text) in [
                (
                    "1/0001-open.md",
                    format!(
                        "{header}title = \"The epic\"\nlabels = [\"epic\"]\n+++\nRelease: v1\n"
                    ),
                ),
                (
                    "2/0001-open.md",
                    format!(
                        "{header}type = \"Task\"\ntitle = \"Export the list\"\nepic = 1\n\
                         labels = [\"task\", \"ready\"]\n+++\n"
                    ),
                ),
                (
                    "2/0002-claim.md",
                    format!("{header}holder = \"team instance 1 on #1\"\n+++\n"),
                ),
            ] {
                let path = tickets.join(file);
                fs::create_dir_all(path.parent().expect("a ticket")).expect("the ticket");
                fs::write(path, text).expect("a change");
            }
            (
                format!(
                    "[isolated]\nsource = \"{}\"\nbranch = \"team/{{version}}\"\n",
                    source.display()
                ),
                "[board]\nkind = \"local\"\nlogin = \"zuri\"\n".to_owned(),
                "[forge]\nkind = \"local\"\n".to_owned(),
            )
        } else {
            (
                String::new(),
                "[board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n".to_owned(),
                "[forge]\nkind = \"github\"\nrepo = \"example/tracker\"\n".to_owned(),
            )
        };
        fs::write(
            root.join(".zaf.toml"),
            format!(
                "[project]\nname = \"example\"\n\n{board}\n{forge}\n[vcs]\nkind = \"{vcs}\"\n\n\
                 {BRANCHES}\n{isolation}"
            ),
        )
        .expect("manifest");

        let slice_list = format!("pr list --head {TASK_BRANCH} *");
        project
            .on("issue list --label claimed *", "[{\"number\":2}]")
            .on("issue view 2 *", CLAIMED)
            .on("api repos/* --jq .default_branch", "main\n")
            .on(&slice_list, "")
            .on(
                "pr create *",
                &format!("https://github.com/{REPO}/pull/7\n"),
            )
            .on("pr view 7 *", "abc\n")
            .env("ZAF_VERSION", "v1")
            .env("GIT_AUTHOR_NAME", "Test Author")
            .env("GIT_AUTHOR_EMAIL", "a@example.com")
            .env("GIT_COMMITTER_NAME", "Test Author")
            .env("GIT_COMMITTER_EMAIL", "a@example.com")
            .env("PATH", &path_with_zaf(&[&fixtures()]));
        // Any verb makes the missing homes and says so; do it now so the notice stays out of a run.
        let (code, stdout, stderr) = outcome(&project.zaf(&["do"]));
        assert_eq!(code, 0, "{stdout}{stderr}");
        let pack = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../plugins/teams/actions");
        let actions = root.join(".zaf/actions");
        for name in BRANCH_ACTIONS {
            let text = fs::read_to_string(pack.join(name))
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            write(&actions, name, &text);
            fs::set_permissions(actions.join(name), fs::Permissions::from_mode(0o750))
                .expect("mode");
        }
        BranchScene {
            project,
            vcs,
            isolated,
            others,
        }
    }

    impl BranchScene {
        /// `zaf do --more <args>`: the exit code and the whole log.
        fn run(&self, args: &[&str]) -> (i32, String) {
            let mut command = vec!["do", "--more"];
            command.extend_from_slice(args);
            let (code, stdout, stderr) = outcome(&self.project.zaf(&command));
            (code, format!("{stdout}{stderr}"))
        }

        /// Runs `args` and asserts it succeeded.
        fn step(&self, args: &[&str]) -> String {
            let (code, text) = self.run(args);
            assert_eq!(code, 0, "{} {}: {args:?}: {text}", self.vcs, self.mode());
            text
        }

        fn mode(&self) -> &'static str {
            if self.isolated {
                "isolated"
            } else {
                "not isolated"
            }
        }

        /// Every branch of every place, as `<place>: <branch>`: jj's bookmarks and git's branches
        /// in the project, and the branches of each repository beside it.
        fn branches(&self) -> BTreeSet<String> {
            let root = &self.project.root;
            let mut found = BTreeSet::new();
            let mut add = |place: &str, text: String| {
                for name in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
                    found.insert(format!("{place}: {name}"));
                }
            };
            add(
                "project",
                git(
                    root,
                    &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
                ),
            );
            if self.vcs == "jj" {
                let output = Command::new("jj")
                    .args(["--no-pager", "--color=never", "--ignore-working-copy"])
                    .args([
                        "bookmark",
                        "list",
                        "-T",
                        "if(remote, \"\", name ++ \"\\n\")",
                    ])
                    .current_dir(root)
                    .output()
                    .expect("spawn jj");
                assert!(output.status.success(), "jj bookmark list");
                add(
                    "project",
                    String::from_utf8_lossy(&output.stdout).into_owned(),
                );
            }
            for (place, dir) in &self.others {
                add(
                    place,
                    git(
                        dir,
                        &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
                    ),
                );
            }
            found
        }
    }

    #[test]
    fn every_branch_zaf_makes_follows_branches() {
        let allowed = [INTEGRATION, TASK_BRANCH, DELIVERED];
        for vcs in ["jj", "git"] {
            for isolated in [false, true] {
                let scene = branch_scene(vcs, isolated);
                let label = format!("{vcs}, {}", scene.mode());
                let before = scene.branches();

                // A build's start: the store takes the checkout's base, then the integration
                // branch opens.
                if isolated {
                    scene.step(&["store-sync"]);
                }
                scene.step(&["base-open"]);
                // A task: its slice opens, its work is published and a pull request opened.
                let text = scene.step(&["slice-open", "2"]);
                let workspace = PathBuf::from(
                    text.lines()
                        .rfind(|line| !line.trim().is_empty())
                        .expect("a path")
                        .trim(),
                );
                fs::write(workspace.join("writer.csv"), "a,b\n").expect("work");
                scene.step(&["slice-pr", "2"]);
                // In isolated mode the local forge merges it and the build is delivered under
                // `[isolated] branch`.
                if isolated {
                    let (code, stdout, stderr) =
                        outcome(&scene.project.zaf(&["forge", "merge", "1", "--squash"]));
                    assert_eq!(code, 0, "{label}: {stdout}{stderr}");
                    scene.step(&["deliver", DELIVERED]);
                }

                let made: Vec<String> = scene.branches().difference(&before).cloned().collect();
                let strays: Vec<&String> = made
                    .iter()
                    .filter(|entry| {
                        let name = entry
                            .split_once(": ")
                            .map_or(entry.as_str(), |(_, name)| name);
                        !allowed.contains(&name)
                    })
                    .collect();
                assert!(
                    strays.is_empty(),
                    "{label}: branches outside `[branches]` and `[isolated] branch`: {strays:?} (made: {made:?})"
                );
                // The run made each branch it should, so the check above was not vacuous.
                let store = if isolated { "store" } else { "remote" };
                for expected in [
                    format!("{store}: {INTEGRATION}"),
                    format!("{store}: {TASK_BRANCH}"),
                ] {
                    assert!(
                        made.contains(&expected),
                        "{label}: {expected} missing from {made:?}"
                    );
                }
                if isolated {
                    let delivered = format!("checkout: {DELIVERED}");
                    assert!(
                        made.contains(&delivered),
                        "{label}: {delivered} missing from {made:?}"
                    );
                    assert!(
                        !made.iter().any(|entry| entry.starts_with("team: ")),
                        "{label}: nothing reaches the team: {made:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn isolated_pr_text_names_no_ticket() {
        for vcs in ["git", "jj"] {
            let scene = branch_scene(vcs, true);
            scene.step(&["store-sync"]);
            scene.step(&["base-open"]);
            let text = scene.step(&["slice-open", "2"]);
            let workspace = PathBuf::from(
                text.lines()
                    .rfind(|line| !line.trim().is_empty())
                    .expect("a path")
                    .trim(),
            );
            fs::write(workspace.join("writer.csv"), "a,b\n").expect("work");
            scene.step(&["slice-pr", "2"]);

            // The local forge's record holds the title and body as the isolated defaults render
            // them: the task's title, and no number of zaf's board.
            let record = fs::read_to_string(scene.project.root.join(".zaf/forge/prs/1.toml"))
                .expect("the pull request's record");
            let record: toml::Table = record.parse().expect("a record");
            assert_eq!(record["title"].as_str(), Some("Export the list"), "{vcs}");
            let body = record["body"].as_str().expect("a body");
            assert!(
                !body.contains('#') && !body.contains("Refs"),
                "{vcs}: {body:?}"
            );

            // The squash merge's message is that text, so the delivered branch names no ticket.
            let (code, stdout, stderr) =
                outcome(&scene.project.zaf(&["forge", "merge", "1", "--squash"]));
            assert_eq!(code, 0, "{vcs}: {stdout}{stderr}");
            let store = scene.project.temp.path().join("store.git");
            let message = git(&store, &["log", "-1", "--format=%B", INTEGRATION]);
            assert_eq!(message.trim(), "Export the list", "{vcs}");
        }
    }
}

// `slice-merge` merges only at `ZAF_HEAD` (design-addendum D18, F20): the head it names is the one
// Land was derived at, so the forge, which pins the merge to it, refuses a head pushed after. It
// runs as a script with a stand-in `zaf` that answers the steps the merge does not test (the base
// probe, the board, the workspace) and passes `pr-merge` on to the built zaf over the fake `gh`,
// which plays the forge.

/// Land was derived at this head.
const LAND: &str = "0123456789abcdef0123456789abcdef01234567";
/// The head the pull request holds after a push that came later.
const PUSHED: &str = "89abcdef0123456789abcdef0123456789abcdef";

const MANIFEST: &str = r#"[project]
name = "example"

[board]
kind = "github-issues"
repo = "example/tracker"

[forge]
kind = "github"
repo = "example/tracker"
"#;

fn repository() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

struct Scene {
    project: Project,
    log: PathBuf,
}

/// A project with ways' `pr-merge`, and a `zaf` first on `PATH` that records each call and answers
/// all but `pr-merge` itself, which the built zaf runs.
fn scene() -> Scene {
    scene_in(Project::new(MANIFEST))
}

/// The scene over a project of the caller's making, a git one for instance.
fn scene_in(mut project: Project) -> Scene {
    let shim_dir = project.temp.path().join("shim");
    let log = project.temp.path().join("shim.log");
    let real = common::zaf_binary().display();
    let shim = format!(
        "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in\n    \"do --more merge-base\"* | \"board done\"* | \"clean\"*) exit 0 ;;\nesac\nexec '{real}' \"$@\"\n",
        log.display()
    );
    write(&shim_dir, "zaf", &shim);
    fs::set_permissions(shim_dir.join("zaf"), fs::Permissions::from_mode(0o755)).expect("mode");
    project.env("PATH", &path_with_zaf(&[&shim_dir, &fixtures()]));
    // Any verb makes the missing homes and says so; do it now so the notice stays out of a run.
    let (code, stdout, stderr) = outcome(&project.zaf(&["do"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    let text = fs::read_to_string(repository().join(".zaf/actions/pr-merge")).expect("action");
    write(&project.root, ".zaf/actions/pr-merge", &text);
    fs::set_permissions(
        project.root.join(".zaf/actions/pr-merge"),
        fs::Permissions::from_mode(0o750),
    )
    .expect("mode");
    Scene { project, log }
}

impl Scene {
    /// The forge holds `head` as the pull request's head: it merges a pinned head only when it is
    /// that one.
    fn forge_head(&mut self, head: &str) {
        let pinned = format!("pr merge 7 --merge --match-head-commit {head} --repo {REPO}");
        self.project
            .on("pr view *", "OPEN\n")
            .on(&pinned, "")
            .fail_on(
                "pr merge *",
                "Head branch was modified. Review and try again.",
            );
    }

    /// `slice-merge 42` as the pack ships it, with `zaf_head` as `ZAF_HEAD` when given.
    fn run(&self, zaf_head: Option<&str>) -> Output {
        let script = repository().join("plugins/teams/actions/slice-merge");
        let mut command = self.project.command_of(
            Path::new("/bin/sh"),
            &self.project.root,
            &[&script.to_string_lossy(), "42"],
        );
        command
            .env("ZAF_ROOT", &self.project.root)
            .env("ZAF_SLICE", "feature/1-2-42")
            .env("ZAF_BASE", "feature/1")
            .env("ZAF_PR", "7")
            .env_remove("ZAF_HEAD");
        if let Some(head) = zaf_head {
            command.env("ZAF_HEAD", head);
        }
        command.output().expect("run slice-merge")
    }

    /// The calls the stand-in `zaf` saw, one per line.
    fn calls(&self) -> Vec<String> {
        fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn merge_call(head: &str) -> String {
        format!("pr merge 7 --merge --match-head-commit {head} --repo {REPO}")
    }
}

#[test]
fn slice_merge_merges_at_zaf_head() {
    let mut scene = scene();
    scene.forge_head(LAND);

    let (code, stdout, stderr) = outcome(&scene.run(Some(LAND)));

    assert_eq!(code, 0, "{stdout}{stderr}");
    assert_eq!(
        scene.project.gh_calls().last(),
        Some(&Scene::merge_call(LAND))
    );
    let calls = scene.calls();
    assert!(
        calls.iter().any(|call| call.starts_with("board done 42")),
        "{calls:?}"
    );
    assert!(calls.iter().any(|call| call == "clean 42"), "{calls:?}");
}

#[test]
fn slice_merge_refuses_a_head_pushed_after_land() {
    let mut scene = scene();
    // Land was derived at LAND; the pull request has moved on to PUSHED.
    scene.forge_head(PUSHED);

    let (code, stdout, stderr) = outcome(&scene.run(Some(LAND)));

    assert_eq!(code, 1, "{stdout}{stderr}");
    // The merge named ZAF_HEAD, not the pushed head, and nothing after it ran.
    assert_eq!(
        scene.project.gh_calls().last(),
        Some(&Scene::merge_call(LAND))
    );
    let calls = scene.calls();
    assert!(
        !calls.iter().any(|call| call.starts_with("board done")),
        "{calls:?}"
    );
    assert!(
        !calls.iter().any(|call| call.starts_with("clean")),
        "{calls:?}"
    );
}

#[test]
fn slice_merge_refuses_without_zaf_head() {
    let mut scene = scene();
    scene.forge_head(PUSHED);

    let (code, stdout, stderr) = outcome(&scene.run(None));

    assert_eq!(code, 1, "{stdout}{stderr}");
    assert!(stderr.contains("ZAF_HEAD"), "{stderr}");
    // Nothing ran: no probe, no merge, no board, no workspace.
    assert_eq!(scene.calls(), Vec::<String>::new());
    assert_eq!(scene.project.gh_calls(), Vec::<String>::new());
}

/// Both copies are one file, which says what changed right after its `# zaf` block, and its `1`
/// line names `ZAF_HEAD`.
#[test]
fn slice_merge_copies_are_identical_and_say_what_changed() {
    let root = repository();
    let pack = root.join("plugins/teams/actions/slice-merge");
    if !pack.is_file() {
        return;
    }
    let text = fs::read_to_string(&pack).expect("the pack's copy");
    let ways = fs::read_to_string(root.join(".zaf/actions/slice-merge")).expect("ways' copy");
    assert_eq!(text, ways, "ways' copy is the pack's");
    let parsed = parse(&pack, &text).unwrap_or_else(|error| panic!("{error}"));
    assert!(
        parsed.metadata.codes[&1].contains("ZAF_HEAD"),
        "{:?}",
        parsed.metadata.codes
    );
    let after_block = text
        .lines()
        .find(|line| !line.starts_with("#!") && !line.starts_with("# zaf "))
        .expect("a body");
    assert!(
        after_block.starts_with("# changed:"),
        "no `# changed:` line right after the `# zaf` block"
    );
}

/// The `# changed:` line right after an action's `# zaf` block, the one `zaf update` reads as the why.
fn why_line(text: &str) -> Option<&str> {
    text.lines()
        .find(|line| !line.starts_with("#!") && !line.starts_with("# zaf "))
        .filter(|line| line.starts_with("# changed:"))
}

/// Whether an action says why it differs from its tagged copy: it equals that copy, or its why line
/// is one the tagged copy lacked.
fn says_why(tagged: &str, current: &str) -> bool {
    tagged == current
        || why_line(current).is_some_and(|why| !tagged.lines().any(|line| line == why))
}

#[test]
fn says_why_wants_a_new_changed_line_of_a_changed_action() {
    let tagged = "#!/bin/sh\n# zaf 1: x\n# changed: old\nbody\n";
    assert!(says_why(tagged, tagged), "equal needs none");
    let new = "#!/bin/sh\n# zaf 1: x\n# changed: new\nbody2\n";
    assert!(says_why(tagged, new));
    let stale = "#!/bin/sh\n# zaf 1: x\n# changed: old\nbody2\n";
    assert!(!says_why(tagged, stale), "an old line says nothing new");
    let none = "#!/bin/sh\n# zaf 1: x\nbody2\n";
    assert!(!says_why(tagged, none));
    let late = "#!/bin/sh\n# zaf 1: x\nbody2\n# changed: late\n";
    assert!(
        !says_why(tagged, late),
        "zaf update reads only the line after the block"
    );
}

/// Every pack action that differs from its copy at the last release tag carries a `# changed:` line
/// that copy lacked (`zaf update` shows it as the why); an action new since the tag needs none.
/// Release tags are `zaf-vX.Y.Z`; the nearest one reachable from HEAD is the last release. With no
/// tag reachable the test fails: a checkout without tags would otherwise pass it unchecked.
#[test]
fn every_changed_action_says_why() {
    let root = repository();
    let pack = root.join("plugins/teams/actions");
    if !pack.is_dir() {
        return;
    }
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .output()
            .expect("run git")
    };
    let described = git(&["describe", "--tags", "--abbrev=0", "--match", "*v[0-9]*"]);
    assert!(
        described.status.success(),
        "no release tag (v*) is reachable from HEAD: the tags are missing, fetch them \
         (git fetch --tags); {}",
        String::from_utf8_lossy(&described.stderr)
    );
    let tag = String::from_utf8_lossy(&described.stdout).trim().to_owned();

    let mut unexplained = Vec::new();
    for entry in fs::read_dir(&pack).expect("the pack's actions folder reads") {
        let name = entry
            .expect("entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        let shown = git(&["show", &format!("{tag}:plugins/teams/actions/{name}")]);
        if !shown.status.success() {
            continue; // new since the tag
        }
        let tagged = String::from_utf8_lossy(&shown.stdout).into_owned();
        let current =
            fs::read_to_string(pack.join(&name)).unwrap_or_else(|error| panic!("{name}: {error}"));
        if !says_why(&tagged, &current) {
            unexplained.push(name);
        }
    }
    unexplained.sort();
    assert!(
        unexplained.is_empty(),
        "changed since {tag} with no new `# changed:` line right after the `# zaf` block: \
         {unexplained:?}"
    );
}

/// The four sections of `understanding.md`, in order (0.6.4 design D8, I2).
const UNDERSTANDING_SECTIONS: [&str; 4] = [
    "What I understood",
    "Paths suggested",
    "Deliverables",
    "Changes",
];

/// The `teams:understanding` skill's folder, holding its SKILL.md and template; `None` outside ways.
fn understanding_skill() -> Option<PathBuf> {
    let dir = repository().join("plugins/teams/skills/understanding");
    dir.is_dir().then_some(dir)
}

/// The skill is `teams:understanding`, names the record's four sections and the Deliverable line,
/// and keeps a dropped Deliverable marked rather than renumbered (0.6.4 design D7, D8, I2).
#[test]
fn understanding_skill_names_the_record_sections() {
    let Some(dir) = understanding_skill() else {
        return;
    };
    let text = fs::read_to_string(dir.join("SKILL.md")).expect("the skill's SKILL.md reads");
    assert!(
        text.starts_with("---\nname: understanding\n"),
        "the skill is named understanding"
    );
    for section in UNDERSTANDING_SECTIONS {
        assert!(
            text.contains(&format!("**{section}:**")),
            "the skill names the section {section}"
        );
    }
    for needle in [
        "`- **DL<n>.** <the Engineer's words>`",
        "(dropped)",
        "never renumbered",
        "understanding-template.md",
        "the tool `begin`",
        "ZAF_DELIVERABLE",
    ] {
        assert!(text.contains(needle), "the skill says {needle}");
    }
}

/// The template holds the four sections in order, and its Deliverables section holds a line in the
/// shape zaf reads, with nothing in backticks (0.6.4 design D8, I2).
#[test]
fn understanding_template_holds_a_deliverables_section() {
    let Some(dir) = understanding_skill() else {
        return;
    };
    let text = fs::read_to_string(dir.join("understanding-template.md"))
        .expect("the skill's template reads");
    let headings: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("## "))
        .collect();
    assert_eq!(headings, UNDERSTANDING_SECTIONS, "the template's sections");

    let deliverables: Vec<&str> = text
        .split("\n## Deliverables\n")
        .nth(1)
        .expect("a Deliverables section")
        .split("\n## ")
        .next()
        .expect("its body")
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    assert!(
        deliverables
            .iter()
            .any(|line| line.starts_with("- **DL1.** ")),
        "a Deliverable line `- **DL1.** <words>`: {deliverables:?}"
    );
    assert!(
        deliverables.iter().all(|line| !line.contains('`')),
        "nothing in backticks under Deliverables: {deliverables:?}"
    );
}

/// What the pack's and the project's `action` hand `claude` in its phase, given `env` alone beside
/// `ZAF_ROOT`, `ZAF_PHASE` and `PATH`; none for a copy that is not there.
fn phase_prompts(action: &str, env: &[(&str, &str)]) -> Vec<String> {
    let temp = tempfile::tempdir().expect("tempdir");
    write(temp.path(), "claude", "#!/bin/sh\nprintf '%s\\n' \"$@\"\n");
    fs::set_permissions(
        temp.path().join("claude"),
        fs::Permissions::from_mode(0o755),
    )
    .expect("chmod");
    let path = format!("{}:/usr/bin:/bin", temp.path().display());
    ["plugins/teams/actions", ".zaf/actions"]
        .iter()
        .map(|folder| repository().join(folder).join(action))
        .filter(|file| file.is_file())
        .map(|file| {
            let ran = Command::new("sh")
                .arg(&file)
                .env_clear()
                .env("PATH", &path)
                .env("ZAF_ROOT", temp.path())
                .env("ZAF_PHASE", action)
                .envs(env.iter().copied())
                .output()
                .expect("the action runs");
            assert!(ran.status.success(), "{file:?}: {ran:?}");
            String::from_utf8_lossy(&ran.stdout).into_owned()
        })
        .collect()
}

/// The `understanding`, `objectives` and `design` phase headers name the release as shown, its key
/// and its version or none (0.6.6 design D9, D30, I4).
#[test]
fn phase_header_names_the_release_its_key_and_its_version() {
    let id = "0192f0c1-2b3a-7c4d-8e5f-60718293a4b5";
    /// The variables given, then the release as shown, its key and its version.
    type Case<'a> = (&'a [(&'a str, &'a str)], [&'a str; 3]);
    let cases: [Case; 4] = [
        (
            &[
                ("ZAF_RELEASE", id),
                ("ZAF_RELEASE_LABEL", "Steadier $build"),
            ],
            ["Steadier $build", id, "none"],
        ),
        (
            &[
                ("ZAF_RELEASE", id),
                ("ZAF_RELEASE_LABEL", "Steadier build"),
                ("ZAF_VERSION", "0.6.7"),
            ],
            ["0.6.7 Steadier build", id, "0.6.7"],
        ),
        (
            &[("ZAF_RELEASE", "0.6.5"), ("ZAF_VERSION", "0.6.5")],
            ["0.6.5", "0.6.5", "0.6.5"],
        ),
        (&[("ZAF_RELEASE", id)], [id, id, "none"]),
    ];
    for action in ["understanding", "objectives", "design"] {
        for (env, [shown, key, version]) in cases {
            for prompt in phase_prompts(action, env) {
                let lines: Vec<&str> = prompt
                    .lines()
                    .skip_while(|line| !line.starts_with("Phase: "))
                    .skip(1)
                    .take(3)
                    .collect();
                assert_eq!(
                    lines,
                    [
                        format!("Release: {shown}"),
                        format!("Release key: {key}"),
                        format!("Version: {version}"),
                    ],
                    "{action}: {prompt}"
                );
            }
        }
    }
}

/// The `design` phase header files epics with `--version` set to the release's key, which is not
/// its number (0.6.6 design D30).
#[test]
fn design_header_files_epics_with_the_key() {
    let id = "0192f0c1-2b3a-7c4d-8e5f-60718293a4b5";
    for env in [
        &[("ZAF_RELEASE", id)][..],
        &[("ZAF_RELEASE", id), ("ZAF_VERSION", "0.6.7")],
    ] {
        for prompt in phase_prompts("design", env) {
            let filing = format!("'zaf epic file --version {id} --title <title>'");
            assert!(prompt.contains(&filing), "{filing}: {prompt}");
        }
    }
}

/// The flag line a later phase writes on a Deliverable it cannot serve (0.6.4 design D13, I3).
const FLAG_LINE: &str = "Unclear: DL<n>: <why>";

/// The `design` action's phase header names `understanding.md` and the flag line, a line of its
/// own that holds the design's signature (0.6.4 design D6, D13).
#[test]
fn design_header_names_the_understanding_and_the_flag_line() {
    let file = repository().join("plugins/teams/actions/design");
    let Ok(text) = fs::read_to_string(&file) else {
        return;
    };
    let header = text
        .split("if [ -n \"$ZAF_PHASE\" ]; then")
        .nth(1)
        .and_then(|rest| rest.split("\nelif ").next())
        .expect("the design action has a phase header");
    for needle in [
        "understanding.md",
        FLAG_LINE,
        "a line of its own",
        "no signature",
        "the Engineer reopens Understanding",
    ] {
        assert!(header.contains(needle), "the design header says {needle}");
    }
}

/// The designer agent only flags a Deliverable it cannot design and leaves the Understanding to the
/// Engineer to reopen (0.6.4 design D12, D13).
#[test]
fn designer_agent_only_flags_a_deliverable() {
    let file = repository().join("plugins/teams/agents/designer.md");
    let Ok(text) = fs::read_to_string(&file) else {
        return;
    };
    let rule = text
        .lines()
        .find(|line| line.contains(FLAG_LINE))
        .expect("the designer agent names the flag line");
    for needle in [
        "only flag",
        "a line of its own",
        "do not change the Understanding",
        "The Engineer reopens Understanding",
    ] {
        assert!(rule.contains(needle), "the designer agent says {needle}");
    }
}

/// The `objectives` action's phase header, from its `if [ -n "$ZAF_PHASE" ]` to its `else`.
fn objectives_header() -> Option<String> {
    let text = fs::read_to_string(repository().join("plugins/teams/actions/objectives")).ok()?;
    let header = text
        .split("if [ -n \"$ZAF_PHASE\" ]; then")
        .nth(1)
        .and_then(|rest| rest.split("\nelse").next())
        .expect("the objectives action has a phase header");
    Some(header.to_string())
}

/// The `objectives` action's phase header gives the input the action was given, `ZAF_PHASE_INPUT`,
/// or none: a folder with no `understanding.md` is not told of one (0.6.5 design D20).
#[test]
fn objectives_header_gives_the_input_it_was_given() {
    let action = repository().join("plugins/teams/actions/objectives");
    if !action.is_file() {
        return;
    }
    let temp = tempfile::tempdir().expect("tempdir");
    let claude = temp.path().join("claude");
    fs::write(&claude, "#!/bin/sh\nprintf '%s\\n' \"$@\"\n").expect("write a stand-in");
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).expect("chmod");
    let path = format!(
        "{}:{}",
        temp.path().display(),
        std::env::var("PATH").expect("PATH")
    );

    for (given, line) in [
        (
            Some("/a release/understanding.md"),
            "Input: /a release/understanding.md",
        ),
        (None, "Input: none"),
    ] {
        let mut command = Command::new("sh");
        command
            .arg(&action)
            .env_clear()
            .env("PATH", &path)
            .env("ZAF_ROOT", temp.path())
            .env("ZAF_PHASE", "objectives");
        if let Some(input) = given {
            command.env("ZAF_PHASE_INPUT", input);
        }
        let ran = command.output().expect("the action runs");
        assert!(ran.status.success(), "{ran:?}");
        let prompt = String::from_utf8_lossy(&ran.stdout);
        let inputs: Vec<&str> = prompt
            .lines()
            .filter(|found| found.starts_with("Input:"))
            .collect();
        assert_eq!(inputs, [line], "{prompt}");
    }
}

/// The `objectives` action's phase header says no question, QA challenge or pre-filled answer
/// settles a how, and sends each to Questions for the design (0.6.4 design D10).
#[test]
fn objectives_header_sends_every_how_to_the_design() {
    let Some(header) = objectives_header() else {
        return;
    };
    let rule = header
        .lines()
        .find(|line| line.contains("settles a how"))
        .expect("the objectives header has a line on a how");
    for needle in [
        "No question, QA challenge or pre-filled answer settles a how",
        "Questions for the design",
    ] {
        assert!(rule.contains(needle), "the objectives header says {needle}");
    }
}

/// The objectives template's Objectives table has a Serves column, and its Out of scope section
/// names a Deliverable left for later (0.6.4 design D10, D11).
#[test]
fn objectives_template_has_a_serves_column() {
    let dir = repository().join("plugins/teams/skills/objectives");
    let Ok(text) = fs::read_to_string(dir.join("objectives-template.md")) else {
        return;
    };
    let objectives = text
        .split("\n## Objectives\n")
        .nth(1)
        .and_then(|rest| rest.split("\n## ").next())
        .expect("an Objectives section");
    let head = objectives
        .lines()
        .find(|line| line.starts_with("| # |"))
        .expect("the Objectives table's head");
    let cells: Vec<&str> = head.split('|').map(str::trim).collect();
    assert!(cells.contains(&"Serves"), "a Serves column: {head}");
    assert!(
        objectives
            .lines()
            .any(|line| line.starts_with("| O1 |") && line.contains("DL1")),
        "the O1 row names a Deliverable: {objectives}"
    );
    let out = text
        .split("\n## Out of scope\n")
        .nth(1)
        .and_then(|rest| rest.split("\n## ").next())
        .expect("an Out of scope section");
    assert!(
        out.contains("Deliverable left for later") && out.contains("DL<n>"),
        "Out of scope names a Deliverable left for later: {out}"
    );
}

/// The objectives skill names Deliverables in each objective's Serves column, in an Out of scope row
/// for one left for later, and in a small release's `scope.md` rows (0.6.4 design D9, D10).
#[test]
fn objectives_skill_names_deliverables_in_scope_rows() {
    let dir = repository().join("plugins/teams/skills/objectives");
    let Ok(text) = fs::read_to_string(dir.join("SKILL.md")) else {
        return;
    };
    let small = text
        .lines()
        .find(|line| line.contains("**A small release**"))
        .expect("the skill has a small release line");
    for needle in [
        "scope.md",
        "`S<n>` row names the Deliverables",
        "Out of scope",
    ] {
        assert!(
            small.contains(needle),
            "the small release line says {needle}"
        );
    }
    let serves = text
        .lines()
        .find(|line| line.contains("Serves column"))
        .expect("the skill names the Serves column");
    for needle in ["Deliverables", "DL<n>", "Out of scope row naming it"] {
        assert!(serves.contains(needle), "the Serves line says {needle}");
    }
}

/// Runs the pack's `understanding` action with `env` (and `ZAF_ROOT` a fresh folder) against a
/// stand-in `claude` that records its arguments, and hands back those arguments; none outside the
/// ways repository.
fn understanding_run(env: &[(&str, &str)]) -> Option<Vec<String>> {
    let action = pack_dir()?.join("understanding");
    let temp = tempfile::tempdir().expect("temp dir");
    let stand_in = temp.path().join("bin");
    let root = temp.path().join("project");
    fs::create_dir_all(&root).expect("project folder");
    write(
        &stand_in,
        "claude",
        "#!/bin/sh\nfor arg in \"$@\"; do printf '%s\\n\\036\\n' \"$arg\"; done > \"$PWD/claude.args\"\n",
    );
    fs::set_permissions(stand_in.join("claude"), fs::Permissions::from_mode(0o755)).expect("mode");
    let mut command = Command::new("sh");
    command
        .arg(&action)
        .current_dir(temp.path())
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", stand_in.display()))
        .env("ZAF_ROOT", &root)
        .envs(env.iter().copied())
        .stdin(std::process::Stdio::null());
    let (code, _, stderr) = outcome(&command.output().expect("sh"));
    assert_eq!(code, 0, "the understanding action ran: {stderr}");
    let text =
        fs::read_to_string(root.join("claude.args")).expect("claude ran at the project root");
    Some(
        text.split("\n\u{1e}\n")
            .filter(|arg| !arg.is_empty())
            .map(str::to_owned)
            .collect(),
    )
}

/// The phase environment of a release's Understanding (0.6.4 design D7).
const UNDERSTANDING_PHASE: [(&str, &str); 3] = [
    ("ZAF_PHASE", "understanding"),
    ("ZAF_VERSION", "0.6.4"),
    ("ZAF_RELEASE_DIR", "/r/.teams/releases/0.6.4"),
];

/// The `understanding` action opens the Designer on `/teams:understanding <v>` in the Engineer's own
/// profile, at the project root, and its phase header names the phase, the version, the release
/// folder and `understanding.md` (0.6.4 design D7).
#[test]
fn understanding_action_opens_the_understanding_skill() {
    let Some(args) = understanding_run(&[("ZAF_VERSION", "0.6.4")]) else {
        return;
    };
    assert_eq!(
        args,
        ["--agent", "teams:designer", "/teams:understanding 0.6.4"]
    );

    let args = understanding_run(&UNDERSTANDING_PHASE).expect("the pack is here");
    assert_eq!(args[..2], ["--agent", "teams:designer"]);
    let prompt = &args[2];
    for line in [
        "Phase: understanding",
        "Version: 0.6.4",
        "Release folder: /r/.teams/releases/0.6.4",
        "Output that must exist: understanding.md in the release folder.",
    ] {
        assert!(
            prompt.lines().any(|l| l == line),
            "the header says {line}: {prompt}"
        );
    }
    assert!(
        prompt.ends_with("\n/teams:understanding 0.6.4"),
        "the skill opens after the header: {prompt}"
    );

    let file = pack_dir().expect("the pack is here").join("understanding");
    let text = fs::read_to_string(&file).expect("the action reads");
    let parsed = parse(&file, &text).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        parsed.metadata.mode,
        ActionMode::parse("700").expect("a mode")
    );
    assert!(
        text.contains("\n# zaf terminal: yes\n"),
        "it runs on the terminal"
    );
}

/// The `understanding` header says zaf takes the signature, and that `zaf begin ready` runs only on
/// the Engineer's word, which the Designer may ask for (0.6.4 design D7, objectives Q3).
#[test]
fn understanding_header_says_ready_only_on_the_engineers_word() {
    let Some(args) = understanding_run(&UNDERSTANDING_PHASE) else {
        return;
    };
    let prompt = &args[2];
    for needle in [
        "zaf takes the Engineer's signature",
        "write no sign-off",
        "Run 'zaf begin ready' only when the Engineer says the interview is done",
        "you may ask the Engineer whether it is",
    ] {
        assert!(
            prompt.contains(needle),
            "the header says {needle}: {prompt}"
        );
    }
    assert!(
        !prompt.contains("When you judge the document done"),
        "the Designer never judges the interview done itself: {prompt}"
    );
    assert!(
        !prompt.contains("Deliverable:"),
        "no Deliverable is named without ZAF_DELIVERABLE: {prompt}"
    );
}

/// Reopened on one Deliverable (`ZAF_DELIVERABLE`), the `understanding` header names it and keeps
/// the session to it unless the Engineer widens it (0.6.4 design D12).
#[test]
fn understanding_header_names_the_reopened_deliverable() {
    let mut env = UNDERSTANDING_PHASE.to_vec();
    env.push(("ZAF_DELIVERABLE", "DL3"));
    let Some(args) = understanding_run(&env) else {
        return;
    };
    let prompt = &args[2];
    assert!(
        prompt.lines().any(|line| line == "Deliverable: DL3"),
        "the header names DL3: {prompt}"
    );
    assert!(
        prompt.contains("change that Deliverable alone unless the Engineer widens it"),
        "the header keeps the session to DL3: {prompt}"
    );
}

/// The `understanding` header asks for a `Label:` line of its own under the document's title
/// (design D34, I11).
#[test]
fn understanding_header_asks_for_a_label_line() {
    let Some(args) = understanding_run(&UNDERSTANDING_PHASE) else {
        return;
    };
    let prompt = &args[2];
    let line = "Under the document's title, write one line of its own, 'Label: <label>', \
                the label 1 to 48 printable characters starting with a letter.";
    assert!(
        prompt.lines().any(|l| l == line),
        "the header asks for a Label line: {prompt}"
    );
}

/// The pack carries `understanding`, and ways' own `.zaf/actions/` holds the same file, as it does
/// `objectives` (0.6.4 design D7).
#[test]
fn pack_carries_the_understanding_action() {
    let Some(pack) = pack_dir() else {
        return;
    };
    assert!(NAMES.contains(&"understanding"));
    assert!(ENGINEER_SESSIONS.contains(&"understanding"));
    let file = pack.join("understanding");
    let mode = fs::metadata(&file)
        .expect("the pack carries understanding")
        .permissions()
        .mode();
    assert_ne!(mode & 0o111, 0, "understanding is executable");
    let ours = fs::read_to_string(repository().join(".zaf/actions/understanding"))
        .expect("ways' .zaf/actions/ holds understanding");
    assert_eq!(
        fs::read_to_string(&file).expect("the pack's reads"),
        ours,
        "ways' copy is the pack's"
    );
}

/// The objectives skill names the Changes section of `understanding.md` as the only reach of a
/// session on an existing `objectives.md` (0.6.4 design D9).
#[test]
fn objectives_skill_limits_a_reopen_to_the_changes_section() {
    let dir = repository().join("plugins/teams/skills/objectives");
    let Ok(text) = fs::read_to_string(dir.join("SKILL.md")) else {
        return;
    };
    let rule = text
        .lines()
        .find(|line| line.contains("only reach of the session"))
        .expect("the skill has a line on a reopen's reach");
    for needle in [
        "existing `objectives.md`",
        "`## Changes` section",
        "`understanding.md`",
        "Change only the Objectives, In scope and Out of scope rows those lines reach",
    ] {
        assert!(rule.contains(needle), "the reopen line says {needle}");
    }
}

/// The objectives skill, on a reopen, reads only the Changes made after the objectives' signature
/// (0.6.5 design D20).
#[test]
fn objectives_skill_reads_only_changes_after_the_signature() {
    let dir = repository().join("plugins/teams/skills/objectives");
    let Ok(text) = fs::read_to_string(dir.join("SKILL.md")) else {
        return;
    };
    let rule = text
        .lines()
        .find(|line| line.contains("only reach of the session"))
        .expect("the skill has a line on a reopen's reach");
    for needle in [
        "made after the objectives were signed",
        "`signed:`",
        "`signoff.md`",
        "an older line is already in the objectives",
        "dated the day of that signature",
    ] {
        assert!(rule.contains(needle), "the reopen line says {needle}");
    }
}

/// The pack's pages give the counts and lists of what the pack holds, and the actions page names
/// its phase sessions (0.6.5 design D20).
#[test]
fn pack_pages_count_what_the_pack_holds() {
    let Ok(pack) = fs::read_to_string(repository().join("plugins/teams/NODE.inf.json")) else {
        return;
    };
    let read = |path: &str| {
        fs::read_to_string(repository().join(path))
            .unwrap_or_else(|error| panic!("{path}: {error}"))
    };
    let skills_page = read("plugins/teams/skills/NODE.inf.json");
    let readme = read("plugins/teams/README.md");

    let skills: Vec<String> = fs::read_dir(repository().join("plugins/teams/skills"))
        .expect("the skills folder reads")
        .map(|entry| entry.expect("entry"))
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(skills.len(), 6, "the counts in words below say six");
    assert!(pack.contains("six slash commands"), "the pack's node");
    assert!(pack.contains("six routines"), "the pack's node");
    assert!(
        skills_page.contains("Six slash commands"),
        "the skills' node"
    );
    assert!(skills_page.contains("understanding"), "the skills' node");
    for skill in &skills {
        assert!(
            skills_page.contains(&format!("\"{skill}/\"")),
            "the skills' node lists {skill}"
        );
        assert!(
            readme.contains(&format!("`/teams:{skill}`")),
            "the README lists {skill}"
        );
    }

    let count = format!("the {} standard actions", NAMES.len());
    assert!(pack.contains(&count), "the pack's node says {count}");

    let stages = readme
        .split("\n## A release in five stages\n")
        .nth(1)
        .and_then(|rest| rest.split("\n## ").next())
        .expect("the README's stages section");
    let rows = stages
        .lines()
        .filter(|line| {
            line.strip_prefix("| ")
                .is_some_and(|row| row.starts_with(|c: char| c.is_ascii_digit()))
        })
        .count();
    assert_eq!(rows, 5, "the stages table");
    assert!(stages.contains("all five stages done"), "the end screen");
    assert!(!stages.contains("four stages"), "no four stages");

    let actions = read("docs/zaf-actions.md");
    for action in ["objectives", "understanding"] {
        assert!(
            actions
                .lines()
                .any(|line| line.starts_with(&format!("| `{action}` |"))),
            "the actions page has a row for {action}"
        );
    }
    let begin = actions
        .lines()
        .find(|line| line.starts_with("| `begin --version <v>` |"))
        .expect("the actions page's begin row");
    assert!(!begin.contains("window-open"), "the begin row");
}
