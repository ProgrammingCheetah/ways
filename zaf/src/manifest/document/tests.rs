use std::path::{Path, PathBuf};

use super::*;
use crate::app::release::ReleaseFolder;
use crate::composition::Composition;
use crate::domain::{Profile, Release, ReleaseNumber, ReleaseVersion, RuntimeKind, VersionState};
use crate::manifest::{
    BranchPattern, CheckTarget, CommandLine, Effort, EnvRelease, ForgeUrl, HomeKind, HomeLink,
    ModelName, ProjectName, RepoName, Rung, RunnerName,
};

const MINIMAL: &str = r#"
[project]
name = "bookshelf"

[board]
kind = "github-issues"
repo = "example/bookshelf-board"
"#;

const FULL: &str = r#"
[project]
name = "bookshelf"

[requires]
zaf = "2.0.0"
toolkit = "toolkit-v2.0.0"
assistant = ">=2.1"
jj = "*"

[board]
kind = "github-issues"
repo = "example/bookshelf-board"

[vcs]
kind = "jj"

[forge]
kind = "github"
repo = "example/bookshelf"

[design]
kind = "git-sibling"
repo = "example/bookshelf-design"
path = "../bookshelf-design"
index = "docs/index.md"

[workspaces]
path = "build/workspaces"

[state]
root = "build/zaf"
home = "/srv/zaf-home"

[branches]
integration = "release/{version}"
task = "release/{version}-{task}"

[gate]
full = "just gate"
light = "just gate-light"
tests = "cargo test -p {crate} {name}"

[runners.reviewer]
command = "review-cli -p {prompt} --add-dir {dir}"

[roles.programmer]
model = "small-model"
effort = "medium"
profile = "lean"
turns = 40

[check]
ci_grace_seconds = 45

[check.pr]
steps = ["ci", "bot:reviewer", "runner:reviewer:critique"]

[ask]
ladder = ["local", "haiku", "sonnet"]
max = 3

[spawn]
slots = 2
guard = [60, 80, 90]

[isolation]
kind = "process"

[forbidden]
commands = ["rm -rf /"]
"#;

fn load(text: &str) -> Result<Manifest, ManifestError> {
    text.parse::<Manifest>()
}

fn with(extra: &str) -> String {
    format!("{MINIMAL}\n{extra}")
}

/// A project dir holding the given `(file, text)` pairs, and an empty zaf home beside it.
fn layered(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("repo");
    let home = temp.path().join("zaf-home");
    std::fs::create_dir_all(&home).expect("home");
    for (name, text) in files {
        let file = root.join(name);
        std::fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
        std::fs::write(file, text).expect("write");
    }
    (temp, root, home)
}

fn load_layers(files: &[(&str, &str)], machine: Option<&str>) -> Result<Manifest, ManifestError> {
    let (_temp, root, home) = layered(files);
    if let Some(text) = machine {
        std::fs::write(home.join("config.toml"), text).expect("machine config");
    }
    Manifest::load_layers(&root, Some(&home))
}

const BOARD: &str = "[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

#[test]
fn manifest_layers_combine_with_root_winning() {
    let root = "[project]\nname = \"from-root\"\n[spawn]\nslots = 2\n";
    let folder = format!(
        "[project]\nname = \"from-folder\"\n{BOARD}[spawn]\nslots = 5\n[vcs]\nkind = \"jj\"\n"
    );
    // Each file alone loads.
    let alone = load_layers(&[(".zaf/config.toml", &folder)], None).expect("folder alone");
    assert_eq!(alone.project.name.as_ref(), "from-folder");
    let solo = format!("[project]\nname = \"solo\"\n{BOARD}");
    let alone = load_layers(&[(".zaf.toml", &solo)], None).expect("root alone");
    assert_eq!(alone.project.name.as_ref(), "solo");
    // Together they combine property by property; the root wins a conflict.
    let both = load_layers(&[(".zaf.toml", root), (".zaf/config.toml", &folder)], None)
        .expect("both load");
    assert_eq!(both.project.name.as_ref(), "from-root");
    assert_eq!(both.spawn.slots, 2);
    assert!(
        both.vcs.is_some(),
        "a property only the folder file sets survives"
    );
    assert_eq!(
        both.board.repo.as_ref().expect("repo").as_ref(),
        "example/b"
    );
}

#[test]
fn manifest_array_is_replaced() {
    let root = "[spawn]\nguard = [50]\n";
    let folder = format!("[project]\nname = \"p\"\n{BOARD}[spawn]\nguard = [10, 20, 30]\n");
    let manifest =
        load_layers(&[(".zaf.toml", root), (".zaf/config.toml", &folder)], None).expect("loads");
    assert_eq!(manifest.spawn.guard, vec![50]);
}

#[test]
fn machine_config_sits_below_the_project() {
    let machine = format!("{BOARD}[spawn]\nslots = 7\nguard = [90]\n");
    let project = "[project]\nname = \"p\"\n[spawn]\nslots = 3\n";
    let manifest = load_layers(&[(".zaf.toml", project)], Some(&machine)).expect("loads");
    assert_eq!(manifest.spawn.slots, 3, "the project wins a conflict");
    assert_eq!(
        manifest.spawn.guard,
        vec![90],
        "the machine fills what the project leaves out"
    );
    assert_eq!(
        manifest.board.repo.as_ref().expect("repo").as_ref(),
        "example/b"
    );
    // Without a machine file the same project is missing its board.
    assert!(load_layers(&[(".zaf.toml", project)], None).is_err());
}

#[test]
fn merged_manifest_missing_board_is_an_error() {
    let project = "[project]\nname = \"p\"\n";
    let error = load_layers(&[(".zaf.toml", project)], None).expect_err("no board anywhere");
    let text = error.to_string();
    assert!(text.contains("board"), "{text}");
    assert!(text.contains(".zaf.toml"), "{text}");
    let error = load_layers(&[(".zaf.toml", BOARD)], None).expect_err("no project anywhere");
    assert!(error.to_string().contains("project"), "{error}");
    // [project] and [board] may come from different layers.
    let folder = "[project]\nname = \"p\"\n";
    assert!(load_layers(&[(".zaf.toml", BOARD), (".zaf/config.toml", folder)], None).is_ok());
}

#[test]
fn a_release_tag_pattern_holds_the_version() {
    let ok = format!("[project]\nname = \"p\"\n{BOARD}[release]\ntag = \"v{{version}}\"\n");
    let manifest = load_layers(&[(".zaf.toml", &ok)], None).expect("loads");
    assert_eq!(manifest.release.tag.as_deref(), Some("v{version}"));
    let bad = format!("[project]\nname = \"p\"\n{BOARD}[release]\ntag = \"v1\"\n");
    let error = load_layers(&[(".zaf.toml", &bad)], None).expect_err("no placeholder");
    assert!(error.to_string().contains("tag"), "{error}");
}

#[test]
fn legacy_manifest_still_loads() {
    let legacy = format!("[project]\nname = \"old\"\n{BOARD}");
    let manifest = load_layers(&[("ZAF.toml", &legacy)], None).expect("loads");
    assert_eq!(manifest.project.name.as_ref(), "old");
}

#[test]
fn legacy_beside_new_is_an_error() {
    let text = format!("[project]\nname = \"p\"\n{BOARD}");
    for new in [".zaf.toml", ".zaf/config.toml"] {
        let error = load_layers(&[("ZAF.toml", &text), (new, &text)], None)
            .expect_err("the retired name never mixes with a new one");
        assert!(
            matches!(error, ManifestError::LegacyBesideNew { .. }),
            "{error}"
        );
        let message = error.to_string();
        assert!(message.contains("ZAF.toml"), "{message}");
        assert!(message.contains(new), "{message}");
    }
}

#[test]
fn manifest_error_names_its_file() {
    let good = format!("[project]\nname = \"p\"\n{BOARD}");
    // A syntax error names the one file.
    let error = load_layers(&[(".zaf.toml", "[project\n")], None).expect_err("syntax");
    let message = error.to_string();
    assert!(message.contains(".zaf.toml"), "{message}");
    assert!(
        !message.contains("ZAF.toml"),
        "never the file that was not read: {message}"
    );
    // A syntax error in the lower file names that file, not the root.
    let error = load_layers(
        &[(".zaf.toml", &good), (".zaf/config.toml", "x = = 1")],
        None,
    )
    .expect_err("syntax");
    let message = error.to_string();
    assert!(message.contains(".zaf/config.toml"), "{message}");
    // A rule broken in the merge names the files combined.
    let broken = format!("{good}[spawn]\nslots = 0\n");
    let error = load_layers(&[(".zaf.toml", &broken), (".zaf/config.toml", &good)], None)
        .expect_err("slots");
    let message = error.to_string();
    assert!(
        message.contains(".zaf.toml") && message.contains(".zaf/config.toml"),
        "{message}"
    );
    assert!(!message.contains("ZAF.toml"), "{message}");
    // The machine's file is named when it was part of the merge.
    let error = load_layers(&[(".zaf.toml", &broken)], Some(BOARD)).expect_err("slots");
    assert!(error.to_string().contains("config.toml"), "{error}");
    // The retired file is named as itself.
    let error = load_layers(&[("ZAF.toml", "[project\n")], None).expect_err("syntax");
    assert!(error.to_string().contains("ZAF.toml"), "{error}");
    // A missing file is a read error that names it.
    let (_temp, root, _home) = layered(&[]);
    let error = Manifest::load(&root.join("ZAF.toml")).expect_err("absent");
    assert!(matches!(error, ManifestError::Read { .. }), "{error}");
    assert!(error.to_string().contains("ZAF.toml"), "{error}");
}

#[test]
fn actions_timeout_defaults_to_30() {
    assert_eq!(load(MINIMAL).expect("loads").actions.timeout_minutes, 30);
    let manifest = load(&with("[actions]\ntimeout_minutes = 45\n")).expect("loads");
    assert_eq!(manifest.actions.timeout_minutes, 45);
    let error = load(&with("[actions]\ntimeout_minutes = 0\n")).expect_err("zero");
    assert!(
        matches!(
            error,
            ManifestError::Invalid {
                section: "actions",
                key: "timeout_minutes",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn a_machine_layer_absent_is_not_a_failure() {
    let good = format!("[project]\nname = \"p\"\n{BOARD}");
    let (_temp, root, _home) = layered(&[(".zaf.toml", &good)]);
    assert!(Manifest::load_layers(&root, None).is_ok());
    let missing = root.join("no-such-home");
    assert!(Manifest::load_layers(&root, Some(&missing)).is_ok());
}

#[test]
fn project_and_board_alone_load_with_the_pack_defaults() {
    let manifest = load(MINIMAL).expect("the minimal manifest loads");
    assert_eq!(manifest.project.name, ProjectName::from("bookshelf"));
    assert_eq!(
        manifest.board.repo,
        Some(RepoName::from("example/bookshelf-board"))
    );
    assert!(manifest.requires.is_empty());
    assert_eq!(manifest.vcs, None);
    assert_eq!(manifest.forge, None);
    assert_eq!(manifest.gate, None);
    assert_eq!(manifest.design.kind, DesignKind::None);
    assert_eq!(manifest.workspaces.path, PathBuf::from(".zaf/workspaces"));
    assert_eq!(manifest.state.root, PathBuf::from(".zaf"));
    assert_eq!(manifest.state.home, None);
    assert_eq!(
        manifest.branches.integration,
        BranchPattern::from("feature/{version}")
    );
    assert_eq!(
        manifest.branches.task,
        BranchPattern::from("feature/{version}-{epic}-{task}")
    );
    assert!(manifest.runners.is_empty());
    assert!(manifest.check.targets.is_empty());
    assert_eq!(manifest.check.ci_grace_seconds, 120);
    assert_eq!(
        manifest.ask.ladder,
        [Rung::from("haiku"), Rung::from("sonnet")]
    );
    assert_eq!(manifest.ask.max, 5);
    assert_eq!(manifest.ask.cache_hours, 24);
    assert_eq!(manifest.style, None);
    assert_eq!(manifest.spawn.slots, 1);
    assert_eq!(manifest.spawn.guard, [70, 85, 95]);
    assert_eq!(manifest.isolation, None);
    assert!(manifest.forbidden.commands.is_empty());
    let role_names: Vec<&str> = manifest.roles.keys().map(AsRef::as_ref).collect();
    assert_eq!(
        role_names,
        [
            "bookkeeper",
            "challenger",
            "fast",
            "planning",
            "pretty",
            "programmer",
            "team"
        ]
    );
    let team = &manifest.roles[&RoleName::from("team")];
    assert_eq!(team.profile, Profile::Build);
    assert_eq!(team.batch, Some(4));
    let planning = &manifest.roles[&RoleName::from("planning")];
    assert_eq!((planning.profile, planning.turns), (Profile::Build, 80));
    assert_eq!(manifest.roles[&RoleName::from("challenger")].turns, 60);
}

#[test]
fn every_section_reads() {
    let manifest = load(FULL).expect("the full manifest loads");
    assert_eq!(manifest.requires.len(), 4);
    assert_eq!(manifest.design.kind, DesignKind::GitSibling);
    assert_eq!(
        manifest.gate.map(|gate| gate.light),
        Some(Some(CommandLine::from("just gate-light")))
    );
    assert_eq!(manifest.check.targets[&CheckTarget::Pr].steps.len(), 3);
    assert_eq!(manifest.check.ci_grace_seconds, 45);
    assert_eq!(manifest.ask.max, 3);
    assert_eq!(
        manifest.isolation.map(|isolation| isolation.kind),
        Some(IsolationKind::Process)
    );
    assert_eq!(manifest.workspaces.path, PathBuf::from("build/workspaces"));
    assert_eq!(manifest.state.root, PathBuf::from("build/zaf"));
    assert_eq!(manifest.state.home, Some(PathBuf::from("/srv/zaf-home")));
    let programmer = &manifest.roles[&RoleName::from("programmer")];
    assert_eq!(programmer.model, ModelName::from("small-model"));
    assert_eq!(programmer.effort, Effort::Medium);
    assert!(
        manifest.roles.contains_key(&RoleName::from("team")),
        "an unnamed pack role is filled in"
    );
}

#[test]
fn requires_versions_parse() {
    let manifest = load(FULL).expect("the full manifest loads");
    let tag = &manifest.requires[&ToolName::from("toolkit")];
    let expected_tag = "toolkit-v2.0.0".parse::<Requirement>().expect("a tag");
    assert_eq!(tag, &expected_tag);
    assert!(matches!(
        manifest.requires[&ToolName::from("jj")],
        Requirement::Version(_)
    ));
    assert!(matches!(
        manifest.requires[&ToolName::from("assistant")],
        Requirement::Version(_)
    ));
    let bad = with("[requires]\nzaf = \"latest\"\n");
    let message = load(&bad).expect_err("a bad requirement fails").to_string();
    assert!(
        message.contains("latest"),
        "the error names the value: {message}"
    );
}

#[test]
fn profiles_home_refuses_an_unknown_value() {
    let manifest = load(&with("")).expect("loads");
    assert_eq!(
        manifest.profiles.home,
        HomeKind::User,
        "the user's by default"
    );
    assert!(manifest.profiles.home_links.is_empty());
    let manifest = load(&with(
        "[profiles]\nhome = \"own\"\nhome_links = [\".cargo\", \".local/bin\"]\n",
    ))
    .expect("an own home loads");
    assert_eq!(manifest.profiles.home, HomeKind::Own);
    let links: Vec<&Path> = manifest
        .profiles
        .home_links
        .iter()
        .map(HomeLink::as_path)
        .collect();
    assert_eq!(links, [Path::new(".cargo"), Path::new(".local/bin")]);

    let message = load(&with("[profiles]\nhome = \"shared\"\n"))
        .expect_err("a home zaf does not know refuses the manifest")
        .to_string();
    assert!(
        message.contains("home") && message.contains("shared"),
        "the error names the key and the value: {message}"
    );
    for link in [
        "",
        ".",
        "/etc",
        "../other",
        ".cargo/../..",
        ".claude",
        ".claude/CLAUDE.md",
        ".gitconfig",
    ] {
        let message = load(&with(&format!(
            "[profiles]\nhome = \"own\"\nhome_links = [\"{link}\"]\n"
        )))
        .expect_err("a link zaf cannot honour refuses the manifest")
        .to_string();
        assert!(
            message.contains("home_links"),
            "the error names the key for `{link}`: {message}"
        );
    }
}

#[test]
fn container_section_refuses_an_unknown_runtime() {
    let message = load(&with(
        "[container]\nruntime = \"lxc\"\nimage = \"alpine:3\"\n",
    ))
    .expect_err("a runtime zaf does not know refuses the manifest")
    .to_string();
    assert!(
        message.contains("runtime") && message.contains("lxc"),
        "the error names the key and the value: {message}"
    );
    let message = load(&with("[container]\nruntime = \"docker\"\n"))
        .expect_err("a missing image refuses the manifest")
        .to_string();
    assert!(
        message.contains("image"),
        "the error names the key: {message}"
    );
    let manifest = load(&with("[container]\nimage = \"alpine:3\"\n")).expect("loads");
    assert_eq!(
        manifest.container.map(|container| container.runtime),
        Some(RuntimeKind::Podman),
        "podman when no runtime is named"
    );
    assert_eq!(load(MINIMAL).expect("loads").container, None);
}

#[test]
fn an_unknown_key_is_an_error_that_names_it() {
    let unknown_in_section = MINIMAL.replace(
        "kind = \"github-issues\"",
        "kind = \"github-issues\"\ncolour = \"blue\"",
    );
    let message = load(&unknown_in_section)
        .expect_err("an unknown key fails")
        .to_string();
    assert!(
        message.contains("colour"),
        "the error names the key: {message}"
    );
    let unknown_section = with("[extras]\nanything = 1\n");
    let message = load(&unknown_section)
        .expect_err("an unknown section fails")
        .to_string();
    assert!(
        message.contains("extras"),
        "the error names the section: {message}"
    );
    let unknown_check_target = with("[check.nightly]\nsteps = []\n");
    let message = load(&unknown_check_target)
        .expect_err("an unknown target fails")
        .to_string();
    assert!(
        message.contains("nightly"),
        "the error names the target: {message}"
    );
}

#[test]
fn the_ci_grace_parses_beside_the_targets_and_defaults_to_120() {
    let alone = load(&with("[check]\nci_grace_seconds = 7\n")).expect("the grace alone loads");
    assert_eq!(alone.check.ci_grace_seconds, 7);
    assert!(alone.check.targets.is_empty());
    let beside = load(&with(
        "[check]\nci_grace_seconds = 0\n[check.pr]\nsteps = [\"ci\"]\n",
    ))
    .expect("the grace beside a target loads");
    assert_eq!(beside.check.ci_grace_seconds, 0);
    assert_eq!(beside.check.targets[&CheckTarget::Pr].steps, ["ci"]);
    let target_only = load(&with("[check.pr]\nsteps = [\"ci\"]\n")).expect("a target alone loads");
    assert_eq!(target_only.check.ci_grace_seconds, 120);
    let negative = with("[check]\nci_grace_seconds = -1\n");
    assert!(load(&negative).is_err(), "a negative grace is refused");
}

#[test]
fn project_and_board_are_required() {
    let without_board = "[project]\nname = \"bookshelf\"\n";
    let message = load(without_board).expect_err("no board fails").to_string();
    assert!(message.contains("board"), "{message}");
    let without_project = "[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";
    let message = load(without_project)
        .expect_err("no project fails")
        .to_string();
    assert!(message.contains("project"), "{message}");
}

#[test]
fn a_kind_needs_its_keys() {
    let board_without_repo = "[project]\nname = \"b\"\n[board]\nkind = \"github-issues\"\n";
    assert!(matches!(
        load(board_without_repo),
        Err(ManifestError::MissingKey {
            section: "board",
            key: "repo",
            ..
        })
    ));
    let repo_dir_without_path = with("[design]\nkind = \"repo-dir\"\n");
    assert!(matches!(
        load(&repo_dir_without_path),
        Err(ManifestError::MissingKey {
            section: "design",
            key: "path",
            ..
        })
    ));
    let unknown_kind = with("[vcs]\nkind = \"tarball\"\n");
    let message = load(&unknown_kind)
        .expect_err("an unknown kind fails")
        .to_string();
    assert!(message.contains("tarball"), "{message}");
}

#[test]
fn manifest_refuses_workspaces_outside_the_manifest_folder() {
    for outside in [
        "..",
        "../bookshelf-workspaces",
        "slices/../../elsewhere",
        ".",
        "a/..",
    ] {
        let text = with(&format!("[workspaces]\npath = \"{outside}\"\n"));
        let error = load(&text).expect_err(outside);
        assert!(
            matches!(
                error,
                ManifestError::Invalid {
                    section: "workspaces",
                    key: "path",
                    ..
                }
            ),
            "{outside}: {error:?}"
        );
        let said = error.to_string();
        assert!(
            said.contains("below the manifest's folder") && said.contains(outside),
            "{said}"
        );
    }
    let absolute = with("[workspaces]\npath = \"/home/someone/workspaces\"\n");
    assert!(matches!(
        load(&absolute),
        Err(ManifestError::AbsolutePath {
            section: "workspaces",
            ..
        })
    ));
    for below in ["slices", "./slices", ".zaf/workspaces", "a/../slices"] {
        let text = with(&format!("[workspaces]\npath = \"{below}\"\n"));
        let manifest = load(&text).unwrap_or_else(|error| panic!("{below}: {error}"));
        assert_eq!(manifest.workspaces.path, PathBuf::from(below));
    }
}

#[test]
fn a_state_path_zaf_cannot_honour_is_refused() {
    for (key, value) in [
        ("root", ""),
        ("root", "~/zaf-state"),
        ("home", ""),
        ("home", "~/.zaf"),
    ] {
        let text = with(&format!("[state]\n{key} = \"{value}\"\n"));
        let error = load(&text).expect_err(value);
        assert!(
            matches!(error, ManifestError::Invalid { section: "state", key: found, .. } if found == key),
            "{key} = {value:?}: {error:?}"
        );
    }
    let unknown = with("[state]\nfolder = \"x\"\n");
    assert!(load(&unknown).is_err(), "an unknown [state] key is refused");
    for (root, home) in [
        ("var/zaf", "zaf-home"),
        (".", "home"),
        ("../shared-state", "../zaf-home"),
        ("/srv/zaf-state", "/srv/zaf-home"),
    ] {
        let text = with(&format!("[state]\nroot = \"{root}\"\nhome = \"{home}\"\n"));
        let manifest = load(&text).unwrap_or_else(|error| panic!("{root}: {error}"));
        assert_eq!(manifest.state.root, PathBuf::from(root));
        assert_eq!(manifest.state.home, Some(PathBuf::from(home)));
    }
}

#[test]
fn machine_paths_and_out_of_range_values_are_rejected() {
    let absolute = with("[workspaces]\npath = \"/home/someone/workspaces\"\n");
    assert!(matches!(
        load(&absolute),
        Err(ManifestError::AbsolutePath {
            section: "workspaces",
            ..
        })
    ));
    let shared_branch = with("[branches]\ntask = \"feature/{version}\"\n");
    assert!(matches!(
        load(&shared_branch),
        Err(ManifestError::Invalid { key: "task", .. })
    ));
    let descending_guard = with("[spawn]\nguard = [90, 80]\n");
    assert!(matches!(
        load(&descending_guard),
        Err(ManifestError::Invalid { key: "guard", .. })
    ));
    let no_slots = with("[spawn]\nslots = 0\n");
    assert!(matches!(
        load(&no_slots),
        Err(ManifestError::Invalid { key: "slots", .. })
    ));
    let too_many_questions = with("[ask]\nmax = 6\n");
    assert!(matches!(
        load(&too_many_questions),
        Err(ManifestError::Invalid { key: "max", .. })
    ));
    let empty_ladder = with("[ask]\nladder = []\n");
    assert!(matches!(
        load(&empty_ladder),
        Err(ManifestError::Invalid { key: "ladder", .. })
    ));
}

#[test]
fn a_partial_section_keeps_the_defaults_it_leaves_out() {
    let only_slots = with("[spawn]\nslots = 3\n");
    let manifest = load(&only_slots).expect("loads");
    assert_eq!(manifest.spawn.slots, 3);
    assert_eq!(manifest.spawn.guard, [70, 85, 95]);
}

#[test]
fn a_zero_interval_fails() {
    let zero = with("[spawn]\ntick_minutes = 0\n");
    let error = load(&zero).expect_err("a watch with no interval");
    assert!(
        matches!(
            error,
            ManifestError::Invalid {
                section: "spawn",
                key: "tick_minutes",
                ..
            }
        ),
        "{error}"
    );
    // From any project layer, not only the one file `load` reads.
    let folder = format!("[project]\nname = \"p\"\n{BOARD}[spawn]\ntick_minutes = 0\n");
    let error = load_layers(&[(".zaf/config.toml", &folder)], None).expect_err("folder");
    assert!(error.to_string().contains("tick_minutes"), "{error}");
}

#[test]
fn the_tick_interval_defaults_to_five_minutes_and_reads_from_the_project_layers() {
    assert_eq!(load(MINIMAL).expect("loads").spawn.tick_minutes, 5);
    let set = load(&with("[spawn]\ntick_minutes = 2\n")).expect("loads");
    assert_eq!(set.spawn.tick_minutes, 2);
    assert_eq!(
        set.spawn.slots, 1,
        "the rest of the section keeps its defaults"
    );

    let root = "[project]\nname = \"p\"\n[spawn]\ntick_minutes = 3\n";
    let folder = format!("[project]\nname = \"p\"\n{BOARD}[spawn]\ntick_minutes = 7\n");
    let folder_only = load_layers(&[(".zaf/config.toml", &folder)], None).expect("folder");
    assert_eq!(folder_only.spawn.tick_minutes, 7);
    let both = load_layers(&[(".zaf.toml", root), (".zaf/config.toml", &folder)], None)
        .expect("both load");
    assert_eq!(both.spawn.tick_minutes, 3, "the root file wins a conflict");
}

#[test]
fn style_cache_hours_and_runner_timeout_read_and_default() {
    let declared = with(
        "[style]\npath = \"docs/style.md\"\n[ask]\ncache_hours = 6\n\
         [runners.reviewer]\ncommand = \"review\"\ntimeout_minutes = 10\n\
         [runners.plain]\ncommand = \"plain\"\n",
    );
    let manifest = load(&declared).expect("loads");
    assert_eq!(
        manifest.style.map(|style| style.path),
        Some(PathBuf::from("docs/style.md"))
    );
    assert_eq!(manifest.ask.cache_hours, 6);
    assert_eq!(
        manifest.ask.max, 5,
        "a partial [ask] keeps its other defaults"
    );
    assert_eq!(
        manifest.runners[&RunnerName::from("reviewer")].timeout_minutes,
        10
    );
    assert_eq!(
        manifest.runners[&RunnerName::from("plain")].timeout_minutes,
        45
    );
}

#[test]
fn the_new_keys_are_checked() {
    let absolute = with("[style]\npath = \"/home/someone/style.md\"\n");
    assert!(matches!(
        load(&absolute),
        Err(ManifestError::AbsolutePath {
            section: "style",
            ..
        })
    ));
    let no_path = with("[style]\n");
    assert!(load(&no_path).is_err(), "[style] needs its path");
    let no_time = with("[runners.slow]\ncommand = \"x\"\ntimeout_minutes = 0\n");
    assert!(matches!(
        load(&no_time),
        Err(ManifestError::Invalid {
            key: "timeout_minutes",
            ..
        })
    ));
    let unknown = with("[style]\npath = \"s.md\"\nformat = \"md\"\n");
    assert!(load(&unknown).is_err(), "unknown keys still fail");
}

#[test]
fn a_design_path_is_relative_to_the_project_and_a_sibling_defaults_to_the_repo_name() {
    let root = Path::new("/work/bookshelf");
    let design = |text: &str| load(&with(text)).expect("loads").design;
    let beside = design(
        "[design]\nkind = \"git-sibling\"\nrepo = \"example/bookshelf-design\"\npath = \"../bookshelf-design\"\n",
    );
    assert_eq!(
        beside.dir(root),
        Some(PathBuf::from("/work/bookshelf/../bookshelf-design"))
    );
    let defaulted =
        design("[design]\nkind = \"git-sibling\"\nrepo = \"example/bookshelf-design.git\"\n");
    assert_eq!(
        defaulted.dir(root),
        Some(PathBuf::from("/work/bookshelf-design"))
    );
    let inside = load(&with("[design]\nkind = \"repo-dir\"\npath = \"docs\"\n"))
        .expect("loads")
        .design;
    assert_eq!(
        inside.dir(root),
        Some(PathBuf::from("/work/bookshelf/docs"))
    );
    assert_eq!(DesignSection::default().dir(root), None);
}

#[test]
fn the_pack_comes_from_a_path_or_a_tag_never_both() {
    let none = load(MINIMAL).expect("loads");
    assert_eq!(none.pack, None);
    let path = load(&with("[pack]\npath = \"plugins/kit\"\n")).expect("loads");
    let pack = path.pack.expect("declared");
    assert_eq!(
        pack.dir(Path::new("/work/project")),
        Some(PathBuf::from("/work/project/plugins/kit"))
    );
    let tag = load(&with("[pack]\ntag = \"kit--v1.2.0\"\n")).expect("loads");
    assert_eq!(
        tag.pack.expect("declared").tag.as_deref(),
        Some("kit--v1.2.0")
    );
    for text in ["[pack]\n", "[pack]\npath = \"p\"\ntag = \"t\"\n"] {
        assert!(
            matches!(
                load(&with(text)),
                Err(ManifestError::Invalid {
                    section: "pack",
                    ..
                })
            ),
            "{text}"
        );
    }
    assert!(matches!(
        load(&with("[pack]\npath = \"/abs/kit\"\n")),
        Err(ManifestError::AbsolutePath {
            section: "pack",
            ..
        })
    ));
    assert!(load(&with("[pack]\nbranch = \"x\"\n")).is_err());
}

/// A release made from 0.6.6 on: keyed by its ID, with `number` once given.
fn labelled_release(number: Option<&str>) -> Release {
    Release {
        key: ReleaseVersion::from("019b2f00-0000-7000-8000-000000000000"),
        id: None,
        label: None,
        number: number.map(|text| ReleaseNumber::parse(text).expect("a number")),
        made: None,
        released_at: None,
        state: VersionState::Active,
    }
}

const RELEASE_PATTERNS: &str =
    "[env]\nBASE = \"feature/{version}\"\nPAPERS = \"papers/{release}\"\nPLAIN = \"x\"\n";

#[test]
fn env_version_pattern_is_the_number_and_release_pattern_the_key() {
    let manifest = load(&with(RELEASE_PATTERNS)).expect("loads");
    let release = labelled_release(Some("0.6.7"));
    let resolved = manifest
        .env
        .resolve(Path::new("/p"), EnvRelease::from(&release));
    assert_eq!(resolved["BASE"], "feature/0.6.7");
    assert_eq!(
        resolved["PAPERS"],
        "papers/019b2f00-0000-7000-8000-000000000000"
    );
}

#[test]
fn env_value_naming_version_is_unset_for_an_unnumbered_release() {
    let manifest = load(&with(RELEASE_PATTERNS)).expect("loads");
    let release = labelled_release(None);
    let resolved = manifest
        .env
        .resolve(Path::new("/p"), EnvRelease::from(&release));
    assert!(!resolved.contains_key("BASE"), "{resolved:?}");
    assert_eq!(
        resolved["PAPERS"],
        "papers/019b2f00-0000-7000-8000-000000000000"
    );
    assert_eq!(resolved["PLAIN"], "x");
}

#[test]
fn env_table_parses_string_pairs() {
    // Without an [env] table nothing changes.
    let none = load(MINIMAL).expect("loads");
    assert!(none.env.is_empty());
    let resolved = none.env.resolve(Path::new("/p"), EnvRelease::default());
    assert!(resolved.is_empty());
    // String pairs parse, and the placeholders resolve to the root and the version.
    let manifest = load(&with(
        "[env]\nCARGO_TARGET_DIR = \"{root}/.cache/target\"\nBASE = \"feature/{version}\"\nPLAIN = \"x\"\nBRACES = \"{a} {root}{root} {\"\n",
    ))
    .expect("loads");
    assert_eq!(manifest.env.vars().len(), 4);
    assert_eq!(manifest.env.vars()["PLAIN"], "x");
    assert_eq!(manifest.env.vars()["BASE"], "feature/{version}");
    let resolved = manifest.env.resolve(
        Path::new("/work/proj"),
        EnvRelease::of_version(Some("0.2.0")),
    );
    assert_eq!(resolved["CARGO_TARGET_DIR"], "/work/proj/.cache/target");
    assert_eq!(resolved["BASE"], "feature/0.2.0");
    assert_eq!(resolved["PLAIN"], "x");
    assert_eq!(
        resolved["BRACES"], "{a} /work/proj/work/proj {",
        "other braces stay as written"
    );
    // A root holding a placeholder is not resolved a second time.
    let manifest = load(&with("[env]\nA = \"{root}\"\nB = \"{version}\"\n")).expect("loads");
    let resolved = manifest.env.resolve(
        Path::new("/odd/{version}"),
        EnvRelease::of_version(Some("1")),
    );
    assert_eq!(resolved["A"], "/odd/{version}");
    // Names a process cannot carry are refused.
    for name in ["\"A=B\"", "\"1A\"", "\"A-B\"", "\"\"", "\"A B\""] {
        let error = load(&with(&format!("[env]\n{name} = \"x\"\n"))).expect_err("bad name");
        assert!(error.to_string().contains("not a variable name"), "{error}");
    }
    let error = load(&with("[env]\nA = \"x\\u0000y\"\n")).expect_err("NUL");
    assert!(error.to_string().contains("NUL"), "{error}");
}

#[test]
fn env_table_rejects_a_non_string() {
    for (value, kind) in [
        ("1", "integer"),
        ("true", "boolean"),
        ("1.5", "float"),
        ("[\"a\"]", "array"),
        ("{ a = \"b\" }", "table"),
    ] {
        let error = load(&with(&format!("[env]\nFINE = \"x\"\nCACHE = {value}\n")))
            .expect_err("a non-string is a manifest error");
        let message = error.to_string();
        assert!(message.contains("CACHE"), "names the key: {message}");
        assert!(message.contains(kind), "names the type: {message}");
        assert!(!message.contains("FINE"), "{message}");
    }
    // The same through the layers, naming the files combined.
    let text = format!("[project]\nname = \"p\"\n{BOARD}[env]\nN = 3\n");
    let error = load_layers(&[(".zaf.toml", &text)], None).expect_err("integer");
    let message = error.to_string();
    assert!(
        message.contains('N') && message.contains(".zaf.toml"),
        "{message}"
    );
}

#[test]
fn env_table_merges_across_layers() {
    let machine = format!("{BOARD}[env]\nA = \"machine\"\nB = \"machine\"\nC = \"machine\"\n");
    let folder = "[project]\nname = \"p\"\n[env]\nB = \"folder\"\nC = \"folder\"\nD = \"{root}\"\n";
    let root = "[env]\nC = \"root\"\n";
    let manifest = load_layers(
        &[(".zaf.toml", root), (".zaf/config.toml", folder)],
        Some(&machine),
    )
    .expect("loads");
    let vars = manifest.env.vars();
    assert_eq!(vars["A"], "machine", "a key only the machine sets survives");
    assert_eq!(vars["B"], "folder", "the project folder beats the machine");
    assert_eq!(vars["C"], "root", "the root file wins a key");
    assert_eq!(vars["D"], "{root}");
    assert_eq!(vars.len(), 4, "merged key by key, not table by table");
}

#[test]
fn env_refuses_claude_config_dir() {
    for name in ["CLAUDE_CONFIG_DIR", "claude_config_dir"] {
        let error = load(&with(&format!("[env]\n{name} = \"/elsewhere\"\n")))
            .expect_err("the profile home is zaf's to set");
        let message = error.to_string();
        assert!(message.contains(name), "names the variable: {message}");
        assert!(message.contains("zaf sets"), "says zaf sets it: {message}");
        assert!(message.contains("each profile"), "{message}");
    }
    // Through the layers too.
    let folder = "[project]\nname = \"p\"\n[env]\nCLAUDE_CONFIG_DIR = \"/x\"\n";
    assert!(load_layers(&[(".zaf/config.toml", folder)], Some(BOARD)).is_err());
    // Other names, and names that merely hold it, are read as before.
    let manifest = load(&with(
        "[env]\nCLAUDE_CONFIG_DIR_BACKUP = \"x\"\nCLAUDE_CODE_X = \"y\"\n",
    ))
    .expect("loads");
    assert_eq!(manifest.env.vars().len(), 2);
}

#[test]
fn env_table_cannot_set_any_zaf_name() {
    for name in [
        "ZAF_INSTANCE",
        "ZAF_VERSION",
        "ZAF_ROOT",
        "ZAF_SLICE",
        "ZAF_FUTURE_THING",
        "ZAF_",
        "zaf_instance",
    ] {
        let error = load(&with(&format!("[env]\n{name} = \"x\"\n")))
            .expect_err("a ZAF_ name is a manifest error");
        let message = error.to_string();
        assert!(message.contains(name), "names the key: {message}");
        assert!(message.contains("ZAF_"), "{message}");
    }
    // A layer cannot slip one in under another's table.
    let folder = "[project]\nname = \"p\"\n[env]\nZAF_INSTANCE = \"x\"\n";
    assert!(
        load_layers(
            &[
                (".zaf.toml", "[env]\nOK = \"1\"\n"),
                (".zaf/config.toml", folder)
            ],
            Some(BOARD)
        )
        .is_err()
    );
    // Names that merely hold ZAF are fine.
    let manifest = load(&with("[env]\nMY_ZAF_CACHE = \"x\"\nZAFFER = \"y\"\n")).expect("loads");
    assert_eq!(manifest.env.vars().len(), 2);
}

#[test]
fn a_projects_board_needs_its_project_and_reads_its_optional_keys() {
    let without_project =
        "[project]\nname = \"b\"\n[board]\nkind = \"github-projects\"\nrepo = \"example/b\"\n";
    assert!(matches!(
        load(without_project),
        Err(ManifestError::MissingKey {
            section: "board",
            key: "project",
            ..
        })
    ));
    let full = "[project]\nname = \"b\"\n[board]\nkind = \"github-projects\"\nrepo = \"example/b\"\n\
                project = 4\nowner = \"example-org\"\nstate_field = \"Stage\"\n";
    let manifest = load(full).expect("a projects board loads");
    assert_eq!(manifest.board.kind, BoardKind::GithubProjects);
    assert_eq!(manifest.board.project, Some(4));
    assert_eq!(manifest.board.owner.as_deref(), Some("example-org"));
    assert_eq!(manifest.board.state_field.as_deref(), Some("Stage"));
}

fn names(list: &[ActionName]) -> Vec<&str> {
    list.iter().map(ActionName::as_str).collect()
}

#[test]
fn pack_carries_build_and_build_fast() {
    let manifest =
        load(&with("[phases]\nTask = \"build\"\nBug = \"build-fast\"\n")).expect("loads");
    let task = manifest.phase_list("Task", None).expect("build");
    assert_eq!(
        names(&task),
        ["work", "pretty", "publish", "ci", "review", "merge"]
    );
    let bug = manifest.phase_list("Bug", None).expect("build-fast");
    assert_eq!(
        names(&bug),
        ["work", "pretty", "fast", "publish", "ci", "review", "merge"]
    );
}

#[test]
fn pretty_and_fast_roles_have_pack_defaults() {
    let manifest = load(&with("")).expect("loads");
    let programmer = manifest
        .roles
        .get(&RoleName::from("programmer"))
        .expect("programmer");
    for name in ["pretty", "fast"] {
        assert_eq!(
            manifest.roles.get(&RoleName::from(name)),
            Some(programmer),
            "{name}"
        );
    }
}

#[test]
fn a_type_has_its_phase_list() {
    let manifest = load(&with(
        "[phases]\nTask = [\"implement\", \"ci\", \"merge\"]\n",
    ))
    .expect("loads");
    let list = manifest.phase_list("Task", None).expect("a list for Task");
    assert_eq!(names(&list), ["implement", "ci", "merge"]);
    assert_eq!(manifest.phase_list("Bug", None), None, "no list for Bug");
    assert!(load(MINIMAL).expect("loads").phases.is_empty());
}

const STRATEGIES: &str = "[strategies]\nbuild = [\"work\", \"pretty\", \"publish\", \"ci\", \"review\", \"merge\"]\n\
    build-fast = [\"work\", \"pretty\", \"fast\", \"publish\", \"ci\", \"review\", \"merge\"]\n";

#[test]
fn phases_name_a_strategy() {
    let manifest = load(&with(&format!(
        "{STRATEGIES}[phases]\nTask = \"build\"\nBug = \"build-fast\"\n"
    )))
    .expect("loads");
    assert_eq!(
        names(&manifest.phase_list("Task", None).expect("Task")),
        ["work", "pretty", "publish", "ci", "review", "merge"]
    );
    assert_eq!(
        names(&manifest.phase_list("Bug", None).expect("Bug")),
        ["work", "pretty", "fast", "publish", "ci", "review", "merge"]
    );
}

#[test]
fn phases_still_read_a_list() {
    let manifest = load(&with(&format!(
        "{STRATEGIES}[phases]\nTask = \"build\"\nBug = [\"fix\", \"ci\"]\n"
    )))
    .expect("loads");
    assert_eq!(
        names(&manifest.phase_list("Bug", None).expect("Bug")),
        ["fix", "ci"]
    );
}

#[test]
fn version_maps_a_type_to_another_strategy() {
    let manifest = load(&with(&format!(
        "{STRATEGIES}[phases]\nTask = \"build\"\nBug = \"build\"\n\
         [versions.\"0.7.0\".phases]\nTask = \"build-fast\"\n"
    )))
    .expect("loads");
    let version = ReleaseVersion::from("0.7.0");
    let other = ReleaseVersion::from("0.6.9");
    let fast = manifest.phase_list("Task", Some(&version)).expect("Task");
    assert!(fast.iter().any(|name| name.as_str() == "fast"));
    let plain = manifest.phase_list("Task", Some(&other)).expect("Task");
    assert!(!plain.iter().any(|name| name.as_str() == "fast"));
    let bug = manifest.phase_list("Bug", Some(&version)).expect("Bug");
    assert!(
        !bug.iter().any(|name| name.as_str() == "fast"),
        "a type the version leaves out keeps [phases]"
    );
}

/// The project loaded with one release folder labelled `Steadier build`, keyed `ID`, and
/// these `[versions]` tables.
fn load_with_labelled_release(tables: &str) -> Result<Manifest, ManifestError> {
    let text = with(&format!("{STRATEGIES}[phases]\nTask = \"build\"\n{tables}"));
    let (_temp, root, _) = layered(&[(".zaf.toml", &text)]);
    let loaded = Composition::load_with_home(&root, None).expect("loads before the release");
    let folder = ReleaseFolder::of(&root, loaded.manifest(), ID);
    folder.ensure().expect("a release folder");
    std::fs::write(
        folder.path().join("release.toml"),
        "label = \"Steadier build\"\n",
    )
    .expect("the release file");
    Composition::load_with_home(&root, None).map(|composition| composition.manifest().clone())
}

const ID: &str = "01a3185c-5000-7bab-abab-abababababab";

#[test]
fn versions_table_takes_a_release_by_its_label() {
    let manifest = load_with_labelled_release(
        "[versions.\"steadier build\".phases]\nTask = \"build-fast\"\n\
         [versions.\"0.7.0\".phases]\nTask = \"build-fast\"\n",
    )
    .expect("loads");
    for name in [ID, "0.7.0"] {
        let list = manifest
            .phase_list("Task", Some(&ReleaseVersion::from(name)))
            .expect("Task");
        assert!(
            list.iter().any(|action| action.as_str() == "fast"),
            "{name}"
        );
    }
}

#[test]
fn two_versions_tables_of_one_release_are_refused() {
    let error = load_with_labelled_release(&format!(
        "[versions.\"Steadier build\".phases]\nTask = \"build-fast\"\n\
         [versions.\"{ID}\".phases]\nTask = \"build\"\n"
    ))
    .expect_err("one release, two tables");
    assert!(
        matches!(error, ManifestError::VersionTabledTwice { .. }),
        "{error}"
    );
}

#[test]
fn manifest_refuses_an_unknown_strategy() {
    let error = load(&with("[phases]\nTask = \"missing\"\n")).expect_err("unknown");
    assert!(
        matches!(error, ManifestError::UnknownStrategy { .. }),
        "{error}"
    );
    let text = error.to_string();
    assert!(text.contains("`missing`"), "{text}");
    assert!(text.contains("`Task`"), "{text}");
    let in_version = "[phases]\nTask = \"build\"\n[versions.\"0.7.0\".phases]\nTask = \"x\"\n";
    let text = load(&with(in_version)).expect_err("unknown").to_string();
    assert!(text.contains("[versions.\"0.7.0\".phases]"), "{text}");
    // The pack's strategies are there without a [strategies] table.
    load(&with("[phases]\nTask = \"build-fast\"\n")).expect("the pack's");
}

#[test]
fn manifest_refuses_pretty_after_publish() {
    let late = "[strategies]\nlate = [\"work\", \"publish\", \"pretty\", \"ci\"]\n";
    let error = load(&with(late)).expect_err("pretty after publish");
    assert!(
        matches!(error, ManifestError::ReviewAfterPublish { .. }),
        "{error}"
    );
    let text = error.to_string();
    assert!(text.contains("`late`"), "{text}");
    assert!(text.contains("`pretty`"), "{text}");
    assert!(text.contains("`publish`"), "{text}");
    let after_implement = "[phases]\nTask = [\"implement\", \"fast\", \"merge\"]\n";
    let error = load(&with(after_implement)).expect_err("fast after implement");
    assert!(
        matches!(error, ManifestError::ReviewAfterPublish { .. }),
        "{error}"
    );
    let before = "[phases]\nTask = [\"work\", \"pretty\", \"fast\", \"publish\"]\n";
    load(&with(before)).expect("before publish");
}

#[test]
fn manifest_refuses_an_empty_strategy() {
    let error = load(&with("[strategies]\nnone = []\n")).expect_err("empty");
    assert!(
        matches!(error, ManifestError::EmptyPhaseList { .. }),
        "{error}"
    );
    let text = error.to_string();
    assert!(text.contains("[strategies] `none`"), "{text}");
}

#[test]
fn manifest_refuses_an_action_twice_in_a_strategy() {
    let twice = "[strategies]\ntwice = [\"work\", \"ci\", \"work\"]\n";
    let error = load(&with(twice)).expect_err("twice");
    assert!(
        matches!(error, ManifestError::PhaseListedTwice { .. }),
        "{error}"
    );
    let text = error.to_string();
    assert!(text.contains("`twice`"), "{text}");
    assert!(text.contains("`work`"), "{text}");
}

#[test]
fn a_version_list_is_checked_as_a_list() {
    let error = load(&with(
        "[phases]\nTask = [\"ci\"]\n[versions.\"1.0.0\".phases]\nTask = []\n",
    ))
    .expect_err("empty");
    assert!(
        matches!(error, ManifestError::EmptyPhaseList { .. }),
        "{error}"
    );
}

#[test]
fn an_empty_list_fails() {
    let error = load(&with("[phases]\nTask = [\"implement\"]\nBug = []\n")).expect_err("empty");
    assert!(
        matches!(error, ManifestError::EmptyPhaseList { .. }),
        "{error}"
    );
    assert!(
        error.to_string().contains("`Bug`"),
        "names the type: {error}"
    );
}

#[test]
fn a_name_twice_fails() {
    let error = load(&with("[phases]\nBug = [\"fix\", \"ci\", \"fix\"]\n")).expect_err("twice");
    assert!(
        matches!(error, ManifestError::PhaseListedTwice { .. }),
        "{error}"
    );
    let text = error.to_string();
    assert!(text.contains("`fix`") && text.contains("`Bug`"), "{text}");
    // The same name in two types' lists is no repeat.
    load(&with("[phases]\nTask = [\"ci\"]\nBug = [\"ci\"]\n")).expect("one list each");
}

#[test]
fn a_higher_layer_replaces_a_list() {
    let root = "[phases]\nTask = [\"build\", \"merge\"]\n";
    let folder = format!(
        "[project]\nname = \"p\"\n{BOARD}[phases]\nTask = [\"implement\", \"ci\", \"merge\"]\nBug = [\"fix\"]\n"
    );
    let manifest =
        load_layers(&[(".zaf.toml", root), (".zaf/config.toml", &folder)], None).expect("loads");
    assert_eq!(
        names(&manifest.phase_list("Task", None).expect("Task")),
        ["build", "merge"],
        "the root's list replaces the folder's whole list, never merged"
    );
    assert_eq!(
        names(&manifest.phase_list("Bug", None).expect("Bug")),
        ["fix"],
        "a type only the lower layer lists keeps its list"
    );
}

/// A project file that sets the slots to 2 and the guard thresholds, for the local layer to
/// lay over.
fn project_file() -> String {
    format!("[project]\nname = \"p\"\n{BOARD}[spawn]\nslots = 2\nguard = [60, 80, 90]\n")
}

/// The failure of loading `local` as `.zaf/local.toml` over the project file, as text.
fn local_refusal(local: &str) -> String {
    let project = project_file();
    load_layers(&[(".zaf.toml", &project), (".zaf/local.toml", local)], None)
        .expect_err(local)
        .to_string()
}

#[test]
fn local_toml_overrides_the_project_slots() {
    let project = project_file();
    let folder = "[spawn]\nslots = 3\n";
    let manifest = load_layers(
        &[
            (".zaf.toml", &project),
            (".zaf/config.toml", folder),
            (".zaf/local.toml", "[spawn]\nslots = 4\n"),
        ],
        None,
    )
    .expect("loads");
    assert_eq!(manifest.spawn.slots, 4, "the local file is the top layer");
    assert_eq!(
        manifest.spawn.guard,
        [60, 80, 90],
        "what local leaves out stays"
    );
}

#[test]
fn local_toml_refuses_other_settings() {
    for (local, key) in [
        ("[forbidden]\ncommands = [\"x\"]\n", "[forbidden]"),
        ("[requires]\njj = \"*\"\n", "[requires]"),
        ("[spawn]\nguard = [1, 2, 3]\n", "[spawn] guard"),
        ("[spawn]\nslots = 4\nguard = [1, 2, 3]\n", "[spawn] guard"),
        ("[runners.x]\ncommand = \"x\"\n", "[runners]"),
        ("[project]\nname = \"other\"\n", "[project]"),
        ("[gate]\nfull = \"true\"\n", "[gate] full"),
        ("[auth]\ntoken_env = \"X\"\n[env]\nA = \"b\"\n", "[env]"),
        ("[report]\nother = 1\n", "[report] other"),
        ("[forbidden]\n", "[forbidden]"),
        ("stray = 1\n", "stray"),
    ] {
        let message = local_refusal(local);
        assert!(
            message.contains(&format!(
                ".zaf/local.toml may set only [spawn] slots, [gate] slot and its own tables; \
                 it sets {key}"
            )),
            "{local}: {message}"
        );
    }
}

#[test]
fn local_toml_refuses_the_machine_budget() {
    // The machine budget, reserve and size table are #414's and #434's: not yet allowed here.
    for (local, key) in [
        ("[spawn]\nbudget = 5\n", "[spawn] budget"),
        ("[spawn]\nreserve = 10\n", "[spawn] reserve"),
        ("[spawn.sizes]\nS = 1\n", "[spawn] sizes"),
    ] {
        let message = local_refusal(local);
        assert!(message.contains(&format!("it sets {key}")), "{message}");
        assert!(message.contains(".zaf/local.toml"), "{message}");
    }
}

#[test]
fn local_toml_keeps_the_weekly_budget() {
    let project = project_file();
    let with_local = load_layers(
        &[
            (".zaf.toml", &project),
            (".zaf/local.toml", "[budget]\nweekly_usd = 100\n"),
        ],
        None,
    )
    .expect("a weekly budget loads");
    let without = load_layers(&[(".zaf.toml", &project)], None).expect("loads");
    assert_eq!(with_local, without, "[budget] never reaches the manifest");
}

#[test]
fn local_toml_keeps_its_own_tables() {
    let project = project_file();
    let local = "[budget]\nweekly_usd = 100\n\
                 [report.prices]\nclaude-opus-5-5 = [8.0, 10.0, 0.4, 40.0]\n\
                 [auth]\ntoken_env = \"ZAF_TOKEN\"\n\
                 [spawn]\nslots = 6\n";
    let manifest = load_layers(&[(".zaf.toml", &project), (".zaf/local.toml", local)], None)
        .expect("its own tables load");
    assert_eq!(manifest.spawn.slots, 6);
    let without = load_layers(&[(".zaf.toml", &project)], None).expect("loads");
    assert_eq!(
        Manifest {
            spawn: without.spawn.clone(),
            ..manifest
        },
        without,
        "only the slots moved"
    );
}

#[test]
fn no_local_toml_loads_as_before() {
    let project = project_file();
    let manifest = load_layers(&[(".zaf.toml", &project)], None).expect("loads");
    assert_eq!(manifest.spawn.slots, 2);
    assert_eq!(manifest.spawn.guard, [60, 80, 90]);
    // An empty local file changes nothing either.
    let empty = load_layers(&[(".zaf.toml", &project), (".zaf/local.toml", "")], None)
        .expect("an empty local file loads");
    assert_eq!(empty, manifest);
}

#[test]
fn a_forgejo_board_needs_its_url_and_repo_and_reads_its_token_variable() {
    let head = "[project]\nname = \"b\"\n[board]\nkind = \"forgejo-issues\"\n";
    let without_url = format!("{head}repo = \"example/b\"\n");
    assert!(matches!(
        load(&without_url),
        Err(ManifestError::MissingKey {
            section: "board",
            key: "url",
            ..
        })
    ));
    let without_repo = format!("{head}url = \"http://forgejo.test:3000\"\n");
    assert!(matches!(
        load(&without_repo),
        Err(ManifestError::MissingKey {
            section: "board",
            key: "repo",
            ..
        })
    ));
    let not_web = format!("{head}repo = \"example/b\"\nurl = \"forgejo.test\"\n");
    let error = load(&not_web).expect_err("not a web URL");
    assert!(error.to_string().contains("http://"), "{error}");

    let defaulted = format!("{head}repo = \"example/b\"\nurl = \"http://forgejo.test:3000\"\n");
    let manifest = load(&defaulted).expect("a Forgejo board loads");
    assert_eq!(manifest.board.kind, BoardKind::ForgejoIssues);
    assert_eq!(
        manifest.board.url.as_ref().map(ForgeUrl::as_str),
        Some("http://forgejo.test:3000")
    );
    assert_eq!(manifest.board.token_env().as_str(), "FORGEJO_TOKEN");
    let named = format!("{defaulted}token_env = \"MY_FORGEJO\"\n");
    let manifest = load(&named).expect("a named token variable loads");
    assert_eq!(manifest.board.token_env().as_str(), "MY_FORGEJO");
}

/// 0.6.1 D4: a board on disk needs no repository, no URL and no token.
#[test]
fn a_local_board_needs_no_repo_and_no_token() {
    let manifest = load("[project]\nname = \"b\"\n[board]\nkind = \"local\"\nlogin = \"alice\"\n")
        .expect("a local board loads");
    assert_eq!(manifest.board.kind, BoardKind::Local);
    assert_eq!(manifest.board.repo, None);
    assert_eq!(manifest.board.login.as_str(), "alice");
}

#[test]
fn a_board_lists_its_trusted_logins() {
    let none = load(&with("")).expect("loads");
    assert!(none.board.trusted_logins.is_empty());
    let listed = "[project]\nname = \"b\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\ntrusted_logins = [\"alice\", \"bob\"]\n";
    let manifest = load(listed).expect("loads");
    assert_eq!(manifest.board.trusted_logins, ["alice", "bob"]);
}

#[test]
fn board_login_defaults_to_the_os_user() {
    let defaulted = load(&with("")).expect("loads");
    assert_eq!(defaulted.board.login, crate::manifest::sections::os_user());
    let id = std::process::Command::new("id")
        .arg("-un")
        .output()
        .expect("id runs");
    // A uid with no entry in the user database has no name for `id` to give.
    if id.status.success() {
        let user = String::from_utf8(id.stdout).expect("a UTF-8 name");
        assert_eq!(defaulted.board.login.as_str(), user.trim());
    }
    let named = "[project]\nname = \"b\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\nlogin = \"alice\"\n";
    let manifest = load(named).expect("a named login loads");
    assert_eq!(manifest.board.login.as_str(), "alice");
}

#[test]
fn forge_workflows_takes_relative_folders_and_refuses_what_cannot_be_read() {
    let forge = |workflows: &str| {
        with(&format!(
            "[forge]\nkind = \"github\"\nrepo = \"example/b\"\nworkflows = {workflows}\n"
        ))
    };
    let manifest = load(&forge("[\"ci/flows/\", \".ci\"]")).expect("relative folders load");
    let folders = manifest.forge.expect("a forge").workflow_folders();
    assert_eq!(
        folders,
        Some(vec![
            crate::domain::RepoPath::from("ci/flows"),
            crate::domain::RepoPath::from(".ci"),
        ])
    );
    let left_out = load(&with("[forge]\nkind = \"github\"\nrepo = \"example/b\"\n"))
        .expect("a forge without workflows loads");
    assert_eq!(left_out.forge.expect("a forge").workflow_folders(), None);
    assert!(matches!(
        load(&forge("[]")),
        Err(ManifestError::Invalid {
            section: "forge",
            key: "workflows",
            ..
        })
    ));
    for (bad, why) in [
        ("/ci", "relative to the repository root"),
        ("C:/ci", "relative to the repository root"),
        ("\\\\ci", "relative to the repository root"),
        ("../ci", "stay inside the repository"),
        ("ci/../../x", "stay inside the repository"),
        ("", "a folder below the repository root"),
        ("./ci", "each folder once"),
        ("ci//flows", "each folder once"),
        ("ci flows", "letters, digits"),
        ("ci?x=1", "letters, digits"),
    ] {
        let error = load(&forge(&format!("[\"{bad}\"]"))).expect_err(bad);
        assert!(error.to_string().contains(why), "{bad}: {error}");
    }
}

#[test]
fn a_forgejo_forge_parses_with_the_same_keys() {
    let forge = with(
        "[forge]\nkind = \"forgejo\"\nrepo = \"example/b\"\nurl = \"https://forgejo.test\"\ntoken_env = \"FJ\"\n",
    );
    let manifest = load(&forge).expect("a Forgejo forge loads");
    let section = manifest.forge.expect("a forge");
    assert_eq!(section.kind, ForgeKind::Forgejo);
    assert_eq!(section.token_env().as_str(), "FJ");
    let without_url = with("[forge]\nkind = \"forgejo\"\nrepo = \"example/b\"\n");
    assert!(matches!(
        load(&without_url),
        Err(ManifestError::MissingKey {
            section: "forge",
            key: "url",
            ..
        })
    ));
}

#[test]
fn a_github_manifest_reads_no_forgejo_keys() {
    let manifest =
        load(&with("[forge]\nkind = \"github\"\nrepo = \"example/b\"\n")).expect("loads");
    assert_eq!(manifest.board.kind, BoardKind::GithubIssues);
    assert_eq!(manifest.board.url, None);
    assert_eq!(manifest.board.token_env, None);
    let forge = manifest.forge.expect("a forge");
    assert_eq!(forge.kind, ForgeKind::Github);
    assert_eq!(forge.url, None);
}

fn load_merge(extra: &str) -> Result<Manifest, ManifestError> {
    Manifest::from_table(format!("{MINIMAL}\n{extra}").parse().expect("toml"))
}

#[test]
fn merge_per_tick_reads_eight() {
    let manifest = load_merge("[merge]\nper_tick = 8\n").expect("loads");
    assert_eq!(manifest.merge.per_tick, 8);
}

#[test]
fn merge_per_tick_defaults_to_one() {
    assert_eq!(load_merge("").expect("loads").merge.per_tick, 1);
    assert_eq!(load_merge("[merge]\n").expect("loads").merge.per_tick, 1);
}

#[test]
fn merge_per_tick_refuses_zero() {
    let message = load_merge("[merge]\nper_tick = 0\n")
        .expect_err("zero")
        .to_string();
    assert!(
        message.contains("[merge]")
            && message.contains("per_tick")
            && message.contains("at least 1"),
        "{message}"
    );
}

const HOME_BUG_REPORT: &str = r#"
[actions.bug-report]
kind = "forgejo"
url = "https://forge.example"
repo = "example/home"
token_env = "BUG_TOKEN"
"#;

fn settings_of(manifest: &Manifest, action: &str) -> Vec<(String, String)> {
    manifest
        .actions
        .settings(action)
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

fn pair(key: &str, value: &str) -> (String, String) {
    (key.to_owned(), value.to_owned())
}

#[test]
fn action_settings_load_from_the_home() {
    let manifest = load_layers(&[(".zaf.toml", MINIMAL)], Some(HOME_BUG_REPORT)).expect("loads");
    assert_eq!(
        settings_of(&manifest, "bug-report"),
        vec![
            pair("kind", "forgejo"),
            pair("repo", "example/home"),
            pair("token_env", "BUG_TOKEN"),
            pair("url", "https://forge.example"),
        ]
    );
    assert!(settings_of(&manifest, "other").is_empty());
}

#[test]
fn project_overrides_one_action_setting() {
    let project = with("[actions.bug-report]\nrepo = \"example/project\"\n");
    let manifest = load_layers(&[(".zaf.toml", &project)], Some(HOME_BUG_REPORT)).expect("loads");
    assert_eq!(
        settings_of(&manifest, "bug-report"),
        vec![
            pair("kind", "forgejo"),
            pair("repo", "example/project"),
            pair("token_env", "BUG_TOKEN"),
            pair("url", "https://forge.example"),
        ]
    );
}

#[test]
fn timeout_sits_beside_action_settings() {
    let text =
        with("[actions]\ntimeout_minutes = 45\n[actions.bug-report]\nrepo = \"example/b\"\n");
    let manifest = load(&text).expect("loads");
    assert_eq!(manifest.actions.timeout_minutes, 45);
    assert_eq!(
        settings_of(&manifest, "bug-report"),
        vec![pair("repo", "example/b")]
    );
    let zero = with("[actions]\ntimeout_minutes = 0\n[actions.bug-report]\nrepo = \"example/b\"\n");
    let message = load(&zero).expect_err("zero").to_string();
    assert!(
        message.contains("[actions]") && message.contains("timeout_minutes"),
        "{message}"
    );
}

#[test]
fn non_string_action_setting_is_refused() {
    let number = with("[actions.bug-report]\nretries = 3\n");
    let message = load(&number).expect_err("integer").to_string();
    assert!(
        message.contains("[actions.bug-report]")
            && message.contains("retries")
            && message.contains("string"),
        "{message}"
    );
    let bare = with("[actions]\nbug-report = \"x\"\n");
    let message = load(&bare).expect_err("not a table").to_string();
    assert!(message.contains("bug-report"), "{message}");
    let bad_name = with("[actions.\"a b\"]\nkey = \"x\"\n");
    let message = load(&bad_name).expect_err("name").to_string();
    assert!(message.contains("a b"), "{message}");
}

#[test]
fn a_token_env_the_scheduler_drops_is_refused_at_load() {
    for name in ["ZAF_TOKEN", "CLAUDE_TOKEN", "CLAUDECODE"] {
        let board = format!("{MINIMAL}token_env = \"{name}\"\n");
        let forge = with(&format!(
            "[forge]\nkind = \"github\"\nrepo = \"example/b\"\ntoken_env = \"{name}\"\n"
        ));
        for (section, text) in [("board", board), ("forge", forge)] {
            let error = load(&text).expect_err(name);
            assert!(
                matches!(
                    error,
                    ManifestError::Invalid { section: s, key: "token_env", .. } if s == section
                ),
                "{section} {name}: {error}"
            );
            assert!(
                error.to_string().contains(&scheduler_drop_rule()),
                "the refusal names the rule: {error}"
            );
        }
    }
    for name in ["ZAF_HOME", "FORGEJO_TOKEN", "MY_ZAF_TOKEN"] {
        let text = format!("{MINIMAL}token_env = \"{name}\"\n");
        load(&text).unwrap_or_else(|error| panic!("{name} loads: {error}"));
    }
}

mod bookkeeper;
mod isolated;
mod local_ci;
mod pr_templates;
