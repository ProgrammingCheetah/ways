use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::domain::{ContainerId, ContainerSpec, Profile, RoleName};
use crate::manifest::{EnvVarName, ForgeUrl, ModelName, RepoName, RunnerName};
use crate::ports::{GateVerdict, PortError, RunRequest};

use super::*;

fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zaf-composition-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("create a scratch dir");
    dir
}

#[test]
fn loads_the_manifest_from_the_project_root() {
    let root = scratch_dir("load");
    let manifest_text = "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";
    fs::write(root.join(MANIFEST_FILE), manifest_text).expect("write the manifest");
    let composition = Composition::load_with_home(&root, None).expect("loads");
    assert_eq!(composition.manifest().project.name.as_ref(), "bookshelf");
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn a_missing_manifest_is_a_read_error() {
    let root = scratch_dir("missing");
    assert!(matches!(
        Composition::load_with_home(&root, None),
        Err(ManifestError::Read { .. })
    ));
    fs::remove_dir_all(&root).expect("clean up");
}

fn write_manifest(root: &Path, text: &str) {
    fs::write(root.join(MANIFEST_FILE), text).expect("write the manifest");
}

const FULL: &str = "[project]\nname = \"bookshelf\"\n\
[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n\
[vcs]\nkind = \"jj\"\n\
[forge]\nkind = \"github\"\nrepo = \"example/b\"\n\
[design]\nkind = \"repo-dir\"\npath = \"docs/design\"\n\
[gate]\nfull = \"true\"\n\
[runners.local]\ncommand = \"cat\"\n";

#[test]
fn every_declared_port_is_built_from_its_kind() {
    let root = scratch_dir("full");
    write_manifest(&root, FULL);
    let composition = Composition::load_with_home(&root, None).expect("loads");
    assert!(composition.board().is_ok());
    assert!(composition.vcs().is_ok());
    assert!(
        composition.forge().is_ok(),
        "the forge repo falls back to the board's"
    );
    assert!(
        composition.ci_filter().is_ok(),
        "the CI filter is built from [forge] as the forge is"
    );
    assert!(composition.design().expect("builds").is_some());
    assert!(composition.gate().is_ok());
    assert!(composition.runner(&RunnerName::from("local")).is_ok());
    assert_eq!(composition.state_dir(), root.join(STATE_DIR));
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn a_local_forge_loads_over_the_store_beside_the_project() {
    let place = tempfile::tempdir().expect("a folder");
    let root = place.path().join("repo");
    fs::create_dir(&root).expect("the project");
    // A local forge is isolated mode's, beside the board on disk.
    let checkout = place.path().join("checkout");
    fs::create_dir_all(checkout.join(".git")).expect("a checkout");
    write_manifest(
        &root,
        &format!(
            "[project]\nname = \"bookshelf\"\n[board]\nkind = \"local\"\n\
             [forge]\nkind = \"local\"\n[isolated]\nsource = {}\n",
            toml::Value::String(checkout.to_string_lossy().into_owned())
        ),
    );
    let composition = Composition::load_with_home(&root, None).expect("a local forge loads");
    assert_eq!(composition.store_dir(), place.path().join(STORE_DIR));
    assert_eq!(
        composition.forge_records_dir(),
        root.join(STATE_DIR).join(FORGE_RECORDS_DIR)
    );
    assert!(
        matches!(
            composition.forge(),
            Err(CompositionError::Open { port: "Forge", .. })
        ),
        "no store yet"
    );
    let made = std::process::Command::new("git")
        .args(["init", "--quiet", "--bare", "--initial-branch=main"])
        .arg(composition.store_dir())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .status()
        .expect("git runs");
    assert!(made.success());
    let forge = composition.forge().expect("the local forge opens");
    assert_eq!(
        forge.default_branch(),
        Ok(crate::ports::BranchName::from("main"))
    );
}

#[test]
fn git_manifest_builds_git_vcs() {
    let root = scratch_dir("git-vcs");
    write_manifest(
        &root,
        "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n[vcs]\nkind = \"git\"\n",
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let vcs = composition.vcs().expect("builds");
    // The GitVcs reads the slice: a directory with no workspace is NotFound, as with jj.
    assert!(matches!(
        vcs.latest_commit(&root),
        Err(PortError::NotFound(_))
    ));
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn an_undeclared_port_is_absent_not_a_crash() {
    let root = scratch_dir("minimal");
    write_manifest(
        &root,
        "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n",
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    assert!(matches!(
        composition.vcs(),
        Err(CompositionError::Absent { port: "Vcs", .. })
    ));
    assert!(matches!(
        composition.forge(),
        Err(CompositionError::Absent { port: "Forge", .. })
    ));
    assert!(matches!(
        composition.ci_filter(),
        Err(CompositionError::Absent {
            port: "CiFilter",
            ..
        })
    ));
    assert!(matches!(
        composition.gate(),
        Err(CompositionError::Absent { port: "Gate", .. })
    ));
    assert!(composition.design().expect("none is fine").is_none());
    assert!(matches!(
        composition.runner(&RunnerName::from("gemini")),
        Err(CompositionError::NoRunner(name)) if name.as_ref() == "gemini"
    ));
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn discover_walks_up_to_the_manifest() {
    let root = scratch_dir("discover");
    write_manifest(&root, FULL);
    let deep = root.join("src").join("inner");
    fs::create_dir_all(&deep).expect("create nested dirs");
    let composition = Composition::discover_with_home(&deep, None).expect("finds the root");
    assert_eq!(composition.root(), root.as_path());
    let elsewhere = scratch_dir("nowhere");
    assert!(matches!(
        Composition::discover_with_home(&elsewhere, None),
        Err(CompositionError::NoProject { .. })
    ));
    fs::remove_dir_all(&root).expect("clean up");
    fs::remove_dir_all(&elsewhere).expect("clean up");
}

fn write_at(dir: &Path, name: &str, text: &str) {
    let file = dir.join(name);
    fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
    fs::write(file, text).expect("write");
}

#[test]
fn zaf_home_is_not_a_project() {
    let temp = tempfile::tempdir().expect("temp dir");
    let dir = temp.path().join("dir");
    let home = dir.join(".zaf");
    write_at(&home, "config.toml", FULL);
    let below = dir.join("src");
    fs::create_dir_all(&below).expect("mkdir");
    assert!(
        matches!(
            Composition::discover_with_home(&below, Some(&home)),
            Err(CompositionError::NoProject { .. })
        ),
        "the home's config.toml is the machine's, not a project's"
    );
    // The same file with another home is a project's manifest.
    let found = Composition::discover_with_home(&below, None).expect("a project");
    assert_eq!(found.root(), dir.as_path());
    // A real project manifest in that directory still makes it a project.
    write_at(&dir, ".zaf.toml", "[project]\nname = \"p\"\n");
    let found = Composition::discover_with_home(&below, Some(&home)).expect("a project");
    assert_eq!(found.root(), dir.as_path());
}

#[test]
fn workspace_copy_resolves_to_the_root() {
    for file in [".zaf.toml", ".zaf/config.toml", "ZAF.toml"] {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path().join("repo");
        let home = temp.path().join("zaf-home");
        let copy = root.join(".zaf/workspaces/feature/0.2.0-1-2");
        write_at(&root, file, FULL);
        write_at(&copy, file, FULL);
        let inside = copy.join("src");
        fs::create_dir_all(&inside).expect("mkdir");
        let found = Composition::discover_with_home(&inside, Some(&home)).expect("finds a root");
        assert_eq!(found.root(), root.as_path(), "a copy of {file}");
    }
}

#[test]
fn a_project_folder_file_and_a_root_file_are_one_project() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("repo");
    write_at(&root, ".zaf.toml", "[project]\nname = \"p\"\n");
    write_at(&root, ".zaf/config.toml", HEAD);
    let found = Composition::discover_with_home(&root, None).expect("loads");
    assert_eq!(found.root(), root.as_path());
    assert_eq!(found.manifest().project.name.as_ref(), "p");
}

#[test]
fn legacy_beside_new_is_refused_by_discover_and_load() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("repo");
    write_at(&root, "ZAF.toml", FULL);
    write_at(&root, ".zaf.toml", FULL);
    let inside = root.join("src");
    fs::create_dir_all(&inside).expect("mkdir");
    let load = Composition::load_with_home(&root, None).expect_err("refused");
    assert!(matches!(load, ManifestError::LegacyBesideNew { .. }));
    let found = Composition::discover_with_home(&inside, None).expect_err("refused");
    let message = found.to_string();
    assert!(
        message.contains("ZAF.toml") && message.contains(".zaf.toml"),
        "{message}"
    );
}

#[test]
fn no_project_text_names_the_files_it_looked_for() {
    let temp = tempfile::tempdir().expect("temp dir");
    let error = Composition::discover_with_home(temp.path(), None).expect_err("none");
    let message = error.to_string();
    assert!(
        message.contains(".zaf.toml") && message.contains(".zaf/config.toml"),
        "{message}"
    );
}

#[test]
fn verbs_still_resolve_the_home() {
    let os = |text: &str| Some(std::ffi::OsString::from(text));
    assert_eq!(
        zaf_home_from(os("/x/zaf"), os("/u")),
        Some(PathBuf::from("/x/zaf"))
    );
    assert_eq!(
        zaf_home_from(None, os("/u")),
        Some(PathBuf::from("/u/.zaf"))
    );
    assert_eq!(
        zaf_home_from(os(""), os("/u")),
        Some(PathBuf::from("/u/.zaf"))
    );
    assert_eq!(zaf_home_from(None, None), None);
    assert_eq!(zaf_home_from(os(""), os("")), None);
}

#[test]
fn composition_tests_ignore_the_machine_home() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("project");
    let home = temp.path().join("zaf-home");
    fs::create_dir_all(&root).expect("mkdir");
    write_manifest(
        &root,
        "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n",
    );
    // A machine config that changes a manifest value: it adds the vcs the project lacks.
    write_at(&home, "config.toml", "[vcs]\nkind = \"jj\"\n");

    let with_home = Composition::load_with_home(&root, Some(&home)).expect("loads");
    assert!(
        with_home.vcs().is_ok(),
        "the machine layer is read when given"
    );

    // The tests pass no home, so the same file changes nothing for them.
    let without = Composition::load_with_home(&root, None).expect("loads");
    assert!(matches!(
        without.vcs(),
        Err(CompositionError::Absent { port: "Vcs", .. })
    ));
}

const HEAD: &str =
    "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

fn request(dir: &Path) -> RunRequest {
    RunRequest {
        role: RoleName::from("keeper"),
        profile: Profile::Lean,
        prompt: String::new(),
        dir: dir.to_owned(),
        env: std::collections::BTreeMap::new(),
        holder_file: None,
    }
}

#[test]
fn a_runner_with_a_model_has_its_command_filled_and_its_timeout_from_the_manifest() {
    let root = scratch_dir("model");
    write_manifest(
        &root,
        &format!(
            "{HEAD}[runners.claude]\ncommand = \"echo model={{model}}\"\ntimeout_minutes = 10\n\
             [runners.local]\ncommand = \"echo {{model}}\"\n"
        ),
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let claude = RunnerName::from("claude");
    let haiku = composition
        .runner_with_model(&claude, &ModelName::from("haiku"))
        .expect("builds");
    assert_eq!(
        haiku.run(&request(&root)).expect("runs").transcript,
        "model=haiku\n"
    );
    let plain = composition
        .runner(&RunnerName::from("local"))
        .expect("builds");
    assert_eq!(
        plain.run(&request(&root)).expect("runs").transcript,
        "{model}\n",
        "`runner` leaves the placeholder alone"
    );
    let built = composition
        .process_runner(&claude, Some(&ModelName::from("haiku")), None)
        .expect("builds");
    let expected = ProcessRunner::new(
        CommandLine::from("echo model=haiku"),
        Duration::from_secs(600),
    );
    assert_eq!(built, expected, "timeout_minutes = 10");
    let default = composition
        .process_runner(&RunnerName::from("local"), None, None)
        .expect("builds");
    assert_eq!(
        default,
        ProcessRunner::new(
            CommandLine::from("echo {model}"),
            Duration::from_secs(45 * 60)
        ),
        "the timeout defaults to 45 minutes"
    );
    assert!(matches!(
        composition.runner_with_model(&RunnerName::from("gemini"), &ModelName::from("x")),
        Err(CompositionError::NoRunner(_))
    ));
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn the_shell_runs_lines_at_the_project_root() {
    let root = scratch_dir("shell");
    write_manifest(&root, HEAD);
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let shell = composition.shell();
    let run = shell.run(&CommandLine::from("cat ZAF.toml")).expect("runs");
    assert_eq!(run.verdict, GateVerdict::Passed);
    assert!(run.output.starts_with("[project]"), "{}", run.output);
    let failed = shell.run(&CommandLine::from("exit 3")).expect("runs");
    assert_eq!(failed.verdict, GateVerdict::Failed);
    fs::remove_dir_all(&root).expect("clean up");
}

/// What a gate run and a named test print of the variables the environment tests look at.
const SHOW_ENV: &str = "echo \"board=${BOARD_TOKEN-none} forge=${FORGE_TOKEN-none} \
     kept=${KEPT-none} other=${OTHER-none} set=${SET-none} table=${FROM_ENV-none}\"";

/// A project whose board and forge read their tokens from `BOARD_TOKEN` and `FORGE_TOKEN`, with
/// a gate that prints what it sees, and `extra` after it.
fn gate_manifest(extra: &str) -> String {
    format!(
        "[project]\nname = \"bookshelf\"\n\
         [board]\nkind = \"github-issues\"\nrepo = \"example/b\"\ntoken_env = \"BOARD_TOKEN\"\n\
         [forge]\nkind = \"github\"\nrepo = \"example/b\"\ntoken_env = \"FORGE_TOKEN\"\n\
         [gate]\nfull = '{SHOW_ENV}'\n{extra}"
    )
}

/// zaf's own environment as a test hands it over: both tokens, and the shell's `PATH`.
fn own_with_tokens() -> BTreeMap<String, String> {
    [
        ("PATH", std::env::var("PATH").unwrap_or_default()),
        ("BOARD_TOKEN", "b".to_owned()),
        ("FORGE_TOKEN", "f".to_owned()),
        ("KEPT", "k".to_owned()),
        ("OTHER", "o".to_owned()),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value))
    .collect()
}

/// What the gate and the named tests print, run in `root` with `own` and `env`.
fn gate_and_tests_see(
    composition: &Composition,
    root: &Path,
    own: &BTreeMap<String, String>,
    env: &BTreeMap<String, String>,
) -> (String, String) {
    let gate = composition
        .gate_in_from(root, own.clone(), env)
        .expect("a gate");
    let gate_run = gate
        .run(crate::ports::GateLevel::Full)
        .expect("the gate runs");
    assert_eq!(gate_run.verdict, GateVerdict::Passed, "{}", gate_run.output);
    let tests = composition.tests_shell_in_from(root, own.clone(), env);
    let tests_run = tests
        .run(&CommandLine::from(SHOW_ENV))
        .expect("the named test runs");
    assert_eq!(
        tests_run.verdict,
        GateVerdict::Passed,
        "{}",
        tests_run.output
    );
    (gate_run.output, tests_run.output)
}

#[test]
fn gate_env_holds_no_token() {
    let root = scratch_dir("gate-no-token");
    // Neither zaf's own environment, nor `[env]`, nor a table brings a token back.
    for extra in [
        "",
        "[env]\nBOARD_TOKEN = \"again\"\n",
        "[environment.gate]\nclean = true\nkeep = [\"PATH\", \"BOARD_TOKEN\"]\n\
         set = { FORGE_TOKEN = \"again\" }\n",
    ] {
        write_manifest(&root, &gate_manifest(extra));
        let composition = Composition::load_with_home(&root, None).expect("loads");
        let env = composition.project_env(None).expect("[env] resolves");
        let (gate, tests) = gate_and_tests_see(&composition, &root, &own_with_tokens(), &env);
        for seen in [&gate, &tests] {
            assert!(
                seen.starts_with("board=none forge=none "),
                "a token reached a gate run with {extra:?}: {seen}"
            );
        }
    }
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn environment_gate_clean_takes_effect() {
    let root = scratch_dir("gate-clean");
    let table = "[env]\nFROM_ENV = \"t\"\n\
         [environment.gate]\nclean = true\nkeep = [\"PATH\", \"KEPT\"]\nset = { SET = \"s\" }\n";
    write_manifest(&root, &gate_manifest(table));
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let env = composition.project_env(None).expect("[env] resolves");
    let (gate, tests) = gate_and_tests_see(&composition, &root, &own_with_tokens(), &env);
    let clean = "board=none forge=none kept=k other=none set=s table=t\n";
    assert_eq!(gate, clean, "the gate");
    assert_eq!(tests, clean, "a named test");

    // Not clean, `unset` takes a name out and the rest of zaf's own passes.
    write_manifest(
        &root,
        &gate_manifest("[environment.gate]\nunset = [\"KEPT\"]\n"),
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let (gate, tests) =
        gate_and_tests_see(&composition, &root, &own_with_tokens(), &BTreeMap::new());
    let unset = "board=none forge=none kept=none other=o set=none table=none\n";
    assert_eq!(gate, unset, "the gate");
    assert_eq!(tests, unset, "a named test");
    fs::remove_dir_all(&root).expect("clean up");
}

/// A design folder with one decided page, so a read through the port proves where it is.
fn write_design(dir: &Path) {
    fs::create_dir_all(dir).expect("design dir");
    fs::write(dir.join("index.md"), "- 1001 decided — Export\n").expect("index");
    fs::write(dir.join("1001-export.md"), "# Export\n").expect("page");
}

fn reads_page(composition: &Composition) -> bool {
    let design = composition.design().expect("builds").expect("declared");
    design.page(&"1001".parse().expect("page id")).is_ok()
}

#[test]
fn a_sibling_design_path_is_relative_to_the_project_root() {
    let parent = scratch_dir("sibling");
    let root = parent.join("project");
    fs::create_dir_all(&root).expect("project dir");
    write_manifest(
        &root,
        &format!(
            "{HEAD}[design]\nkind = \"git-sibling\"\nrepo = \"example/the-design\"\npath = \"../elsewhere\"\n"
        ),
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    assert!(!reads_page(&composition), "nothing there yet");
    write_design(&parent.join("the-design"));
    assert!(
        !reads_page(&composition),
        "the repo name is not used when a path is given"
    );
    write_design(&parent.join("elsewhere"));
    assert!(
        reads_page(&composition),
        "`../elsewhere` lands beside the project"
    );
    fs::remove_dir_all(&parent).expect("clean up");
}

#[test]
fn a_sibling_design_without_a_path_is_beside_the_project_under_the_repo_name() {
    let parent = scratch_dir("sibling-default");
    let root = parent.join("project");
    fs::create_dir_all(&root).expect("project dir");
    write_manifest(
        &root,
        &format!("{HEAD}[design]\nkind = \"git-sibling\"\nrepo = \"example/the-design.git\"\n"),
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    assert!(!reads_page(&composition));
    write_design(&parent.join("the-design"));
    assert!(reads_page(&composition));
    fs::remove_dir_all(&parent).expect("clean up");
}

#[test]
fn a_manifest_copied_into_a_slice_workspace_still_resolves_to_the_project_root() {
    let parent = scratch_dir("slice-default");
    write_manifest(&parent, HEAD);
    let slice = parent.join(".zaf/workspaces/slice-7");
    let nested = slice.join("src/inner");
    fs::create_dir_all(&nested).expect("slice dirs");
    write_manifest(&slice, HEAD);
    let found = Composition::discover_with_home(&nested, None).expect("finds the root");
    assert_eq!(found.root(), parent.as_path());
    fs::remove_dir_all(&parent).expect("clean up");
}

#[test]
fn a_custom_workspaces_path_is_honoured_by_discovery() {
    let parent = scratch_dir("slice-custom");
    let root = parent.join("project");
    let slice = root.join("slices/k");
    fs::create_dir_all(&slice).expect("slice dir");
    write_manifest(&root, &format!("{HEAD}[workspaces]\npath = \"slices\"\n"));
    write_manifest(&slice, HEAD);
    let found = Composition::discover_with_home(&slice, None).expect("finds the root");
    assert_eq!(found.root(), root.as_path());
    fs::remove_dir_all(&parent).expect("clean up");
}

#[test]
fn a_slice_dir_joins_the_root_the_workspaces_path_and_the_slice_name() {
    let slice = SliceName::from("feature/0.1.1-37-46");
    let default = scratch_dir("slice-dir-default");
    write_manifest(&default, HEAD);
    let composition = Composition::load_with_home(&default, None).expect("loads");
    assert_eq!(
        composition.slice_dir(&slice),
        default.join(".zaf/workspaces/feature/0.1.1-37-46")
    );
    let custom = scratch_dir("slice-dir-custom");
    write_manifest(&custom, &format!("{HEAD}[workspaces]\npath = \"slices\"\n"));
    let composition = Composition::load_with_home(&custom, None).expect("loads");
    assert_eq!(
        composition.slice_dir(&slice),
        custom.join("slices/feature/0.1.1-37-46")
    );
    fs::remove_dir_all(&default).expect("clean up");
    fs::remove_dir_all(&custom).expect("clean up");
}

#[test]
fn state_root_moves_runs_workspaces_and_profiles() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("project");
    let machine = temp.path().join("machine-home");
    fs::create_dir_all(&root).expect("project dir");
    let slice = SliceName::from("feature/0.6.1-1413-1628");

    // Unset: the state folder is `<root>/.zaf` and the home is the machine's.
    write_manifest(&root, HEAD);
    let default = Composition::load_with_home(&root, Some(&machine)).expect("loads");
    assert_eq!(default.state_dir(), root.join(".zaf"));
    assert_eq!(default.home_dir(), machine);
    // A machine with no zaf home: the project's own folder under its state, never the state
    // folder itself, whose config.toml and actions are the project's.
    let homeless = Composition::load_with_home(&root, None).expect("loads");
    assert_eq!(homeless.home_dir(), root.join(".zaf/home"));

    // Relative to the manifest's folder: the state, the profiles and the home move; the
    // workspaces keep following `[workspaces] path`.
    write_manifest(
        &root,
        &format!("{HEAD}[state]\nroot = \"var/zaf\"\nhome = \"../project-home\"\n"),
    );
    let moved = Composition::load_with_home(&root, Some(&machine)).expect("loads");
    assert_eq!(moved.state_dir(), root.join("var/zaf"));
    assert_eq!(
        moved.profile_dir(Profile::Build),
        root.join("var/zaf/profiles/build")
    );
    assert_eq!(moved.home_dir(), root.join("../project-home"));
    assert_eq!(
        moved.slice_dir(&slice),
        root.join(".zaf/workspaces/feature/0.6.1-1413-1628")
    );
    let homeless = Composition::load_with_home(&root, None).expect("loads");
    assert_eq!(
        homeless.home_dir(),
        root.join("../project-home"),
        "[state] home wins over a missing machine home"
    );

    // Absolute: both stand as written, and a custom workspaces path still rules the workspaces.
    let state = temp.path().join("elsewhere/state");
    let home = temp.path().join("elsewhere/home");
    write_manifest(
        &root,
        &format!(
            "{HEAD}[state]\nroot = \"{}\"\nhome = \"{}\"\n[workspaces]\npath = \"slices\"\n",
            state.display(),
            home.display()
        ),
    );
    let absolute = Composition::load_with_home(&root, Some(&machine)).expect("loads");
    assert_eq!(absolute.state_dir(), state);
    assert_eq!(
        absolute.profile_dir(Profile::Lean),
        state.join("profiles/lean")
    );
    assert_eq!(absolute.home_dir(), home);
    assert_eq!(
        absolute.slice_dir(&slice),
        root.join("slices/feature/0.6.1-1413-1628")
    );
}

#[test]
fn a_manifest_outside_the_workspaces_path_is_its_own_root() {
    let parent = scratch_dir("nested-project");
    write_manifest(&parent, HEAD);
    let inner = parent.join("vendor/inner");
    fs::create_dir_all(&inner).expect("inner dir");
    write_manifest(&inner, HEAD);
    let found = Composition::discover_with_home(&inner, None).expect("finds the nearest");
    assert_eq!(found.root(), inner.as_path());
    fs::remove_dir_all(&parent).expect("clean up");
}

#[test]
fn a_broken_root_manifest_is_an_error_from_a_workspace() {
    // Not TOML at all, and TOML the typed manifest refuses: the default and a custom workspaces
    // path. The root's error comes from the root and from every directory of a workspace below it,
    // never the workspace copy's own healthy manifest standing in for the project.
    let cases = [
        (
            "broken-toml",
            ".zaf/workspaces",
            "[project\nname = \n".to_owned(),
        ),
        (
            "broken-type",
            ".zaf/workspaces",
            "[project]\nname = 7\n".to_owned(),
        ),
        (
            "broken-custom",
            "slices",
            "[project]\nname = 7\n[workspaces]\npath = \"slices\"\n".to_owned(),
        ),
    ];
    for (name, workspaces, broken) in cases {
        let root = scratch_dir(name);
        write_manifest(&root, &broken);
        let slice = root.join(workspaces).join("feature/0.2.0-1-2");
        let nested = slice.join("src/inner");
        fs::create_dir_all(&nested).expect("slice dirs");
        write_manifest(&slice, HEAD);
        for start in [&root, &slice, &nested] {
            let found = Composition::discover_with_home(start, None);
            assert!(
                matches!(found, Err(CompositionError::Manifest(_))),
                "{name} from {}: {:?}",
                start.display(),
                found.map(|found| found.root().to_owned())
            );
        }
        fs::remove_dir_all(&root).expect("clean up");
    }
}

#[test]
fn a_broken_manifest_outside_the_workspaces_path_does_not_break_the_project_below() {
    let parent = scratch_dir("broken-outer");
    write_manifest(&parent, "[project\nname = \n");
    let inner = parent.join("vendor/inner");
    fs::create_dir_all(&inner).expect("inner dir");
    write_manifest(&inner, HEAD);
    let found = Composition::discover_with_home(&inner, None).expect("the inner project");
    assert_eq!(found.root(), inner.as_path());
    fs::remove_dir_all(&parent).expect("clean up");
}

#[test]
fn a_role_runner_carries_its_profile_dir_its_model_and_its_effort() {
    let root = scratch_dir("role");
    // A stand-in for the model CLI: it prints what it was given and where its home is.
    write_manifest(
        &root,
        &format!(
            "{HEAD}[runners.claude]\n\
             command = \"printf '%s|%s|%s' {{model}} {{effort}} \\\"$CLAUDE_CONFIG_DIR\\\"\"\n\
             [roles.team]\nmodel = \"opus\"\neffort = \"xhigh\"\nprofile = \"build\"\nturns = 5\n"
        ),
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let team = RoleName::from("team");
    let home = root.join(".zaf/profiles/build");
    assert_eq!(composition.profile_dir(Profile::Build), home);
    let runner = composition.runner_for_role(&team).expect("builds");
    let request = RunRequest {
        role: team.clone(),
        profile: Profile::Build,
        ..request(&root)
    };
    assert_eq!(
        runner.run(&request).expect("runs").transcript,
        format!("opus|xhigh|{}", home.display())
    );
    let (line, env) = composition.role_launch(&request).expect("describes");
    assert_eq!(line, "printf '%s|%s|%s' opus xhigh \"$CLAUDE_CONFIG_DIR\"");
    assert_eq!(
        env,
        std::collections::BTreeMap::from([(
            "CLAUDE_CONFIG_DIR".to_owned(),
            home.display().to_string()
        )])
    );
    assert!(matches!(
        composition.runner_for_role(&RoleName::from("nobody")),
        Err(CompositionError::NoRole(_))
    ));
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn challenger_launch_disallows_the_shell_and_the_web() {
    let root = scratch_dir("role-challenger");
    let role = "model = \"opus\"\neffort = \"high\"\nprofile = \"build\"\nturns = 5\n";
    write_manifest(
        &root,
        &format!(
            "{HEAD}[runners.claude]\n\
             command = \"claude -p {{prompt}} --model {{model}} --add-dir {{root}}\"\n\
             [roles.challenger]\n{role}[roles.planning]\n{role}"
        ),
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let launch = |name: &str| {
        let request = RunRequest {
            role: RoleName::from(name),
            profile: Profile::Build,
            ..request(&root)
        };
        composition.role_launch(&request).expect("describes").0
    };
    let challenger = launch("challenger");
    let words: Vec<&str> = challenger.split(' ').collect();
    let at = words
        .iter()
        .position(|word| *word == "--disallowedTools")
        .expect("the flag is on the line");
    assert_eq!(
        words[at + 1..],
        [
            "Agent",
            "Edit",
            "Write",
            "NotebookEdit",
            "Bash",
            "WebFetch",
            "WebSearch"
        ]
    );
    assert!(launch("planning").ends_with(" --disallowedTools Agent Edit Write NotebookEdit"));
    fs::remove_dir_all(&root).expect("clean up");
}

/// The ticket's acceptance (#1888, 0.6.2 D4): the Bookkeeper's launch makes only the read tools
/// available and starts zaf's server alone, and it carries none of the challenger's blocklist.
#[test]
fn bookkeeper_launch_line_allows_only_reads_and_zaf() {
    let root = scratch_dir("role-bookkeeper");
    let role = "model = \"fable\"\neffort = \"high\"\nprofile = \"build\"\nturns = 5\n";
    write_manifest(
        &root,
        &format!(
            "{HEAD}[runners.claude]\n\
             command = \"claude -p {{prompt}} --model {{model}} --add-dir {{root}}\"\n\
             [roles.bookkeeper]\n{role}[roles.planning]\n{role}"
        ),
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let launch = |name: &str| {
        let request = RunRequest {
            role: RoleName::from(name),
            profile: Profile::Build,
            ..request(&root)
        };
        composition.role_launch(&request).expect("describes").0
    };
    let line = launch("bookkeeper");
    assert!(
        line.ends_with(
            " --tools Read,Grep,Glob --strict-mcp-config --mcp-config \
             '{\"mcpServers\":{\"zaf\":{\"type\":\"stdio\",\"command\":\"zaf\",\"args\":[\"mcp\"]}}}'"
        ),
        "{line}"
    );
    assert!(!line.contains("--disallowedTools"), "{line}");
    // The config the shell hands claude names zaf's server and nothing else.
    let quoted = line.rsplit(" --mcp-config ").next().expect("the flag");
    let config: serde_json::Value =
        serde_json::from_str(quoted.trim_matches('\'')).expect("the config is JSON");
    let servers = config["mcpServers"].as_object().expect("a server map");
    assert_eq!(servers.keys().collect::<Vec<_>>(), ["zaf"]);
    let planning = launch("planning");
    for flag in ["--tools", "--strict-mcp-config", "--mcp-config"] {
        assert!(!planning.contains(flag), "{planning}");
    }
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn bookkeeper_launch_is_refused_where_the_tool_limit_might_not_land_on_claude() {
    let root = scratch_dir("role-bookkeeper-refused");
    let role = "model = \"fable\"\neffort = \"high\"\nprofile = \"build\"\nturns = 5\n";
    write_manifest(
        &root,
        &format!(
            "{HEAD}[runners.claude]\ncommand = \"claude -p {{prompt}} | tee run.log\"\n\
             [roles.bookkeeper]\n{role}"
        ),
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let request = RunRequest {
        role: RoleName::from("bookkeeper"),
        profile: Profile::Build,
        ..request(&root)
    };
    let Err(error) = composition.role_launch(&request) else {
        panic!("a piped command should be refused for the bookkeeper");
    };
    let said = error.to_string();
    assert!(said.contains("bookkeeper's tool limit (--tools"), "{said}");
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn challenger_launch_is_refused_where_the_tool_limit_might_not_land_on_claude() {
    let role = "model = \"opus\"\neffort = \"high\"\nprofile = \"build\"\nturns = 5\n";
    for (case, command) in [
        ("pipe", "claude -p {prompt} | tee run.log"),
        ("redirect", "claude -p {prompt} 2>> run.log"),
        ("and", "claude -p {prompt} && notify-send done"),
        ("then", "claude -p {prompt}; true"),
        ("wrapper", "sh -c 'claude -p {prompt}'"),
        ("subshell", "(claude -p {prompt})"),
        ("comment", "claude -p {prompt} # the runner"),
    ] {
        let root = scratch_dir(&format!("role-challenger-refused-{case}"));
        write_manifest(
            &root,
            &format!(
                "{HEAD}[runners.claude]\ncommand = \"{command}\"\n\
                 [roles.challenger]\n{role}[roles.team]\n{role}"
            ),
        );
        let composition = Composition::load_with_home(&root, None).expect("loads");
        let launch = |name: &str| {
            let request = RunRequest {
                role: RoleName::from(name),
                profile: Profile::Build,
                ..request(&root)
            };
            composition.role_launch(&request)
        };
        let Err(error) = launch("challenger") else {
            panic!("{command:?} should be refused for the challenger");
        };
        assert!(
            matches!(error, CompositionError::ToolLimitMisplaced { .. }),
            "{command}: {error:?}"
        );
        let said = error.to_string();
        assert!(said.contains("[runners.claude]"), "{said}");
        assert!(said.contains("--disallowedTools"), "{said}");
        assert!(
            composition
                .runner_for_role(&RoleName::from("challenger"))
                .is_err(),
            "{command}"
        );
        // A role with no limit is not refused.
        assert!(launch("team").is_ok(), "{command}");
        fs::remove_dir_all(&root).expect("clean up");
    }
}

#[test]
fn challenger_launch_takes_a_plain_wrapper_before_claude() {
    let root = scratch_dir("role-challenger-wrapper");
    let role = "model = \"opus\"\neffort = \"high\"\nprofile = \"build\"\nturns = 5\n";
    write_manifest(
        &root,
        &format!(
            "{HEAD}[runners.claude]\n\
             command = \"nice -n 5 claude -p {{prompt}} --model {{model}} --add-dir {{root}}\"\n\
             [roles.challenger]\n{role}"
        ),
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let request = RunRequest {
        role: RoleName::from("challenger"),
        profile: Profile::Build,
        ..request(&root)
    };
    let (line, _) = composition.role_launch(&request).expect("describes");
    assert!(
        line.ends_with(" --disallowedTools Agent Edit Write NotebookEdit Bash WebFetch WebSearch"),
        "{line}"
    );
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn a_role_without_the_claude_runner_has_no_runner() {
    let root = scratch_dir("role-no-runner");
    write_manifest(&root, HEAD);
    let composition = Composition::load_with_home(&root, None).expect("loads");
    assert!(matches!(
        composition.runner_for_role(&RoleName::from("team")),
        Err(CompositionError::NoRunner(name)) if name.as_ref() == ROLE_RUNNER
    ));
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn a_runner_command_carries_the_project_root_single_quoted() {
    let root = scratch_dir("root-placeholder");
    write_manifest(
        &root,
        &format!("{HEAD}[runners.claude]\ncommand = \"printf '%s|%s' {{root}} {{dir}}\"\n"),
    );
    let run_dir = root.join("run");
    fs::create_dir_all(&run_dir).expect("run dir");
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let runner = composition
        .runner(&RunnerName::from("claude"))
        .expect("builds");
    assert_eq!(
        runner.run(&request(&run_dir)).expect("runs").transcript,
        format!("{}|{}", composition.root().display(), run_dir.display())
    );
}

#[test]
fn a_legacy_manifest_has_a_notice_that_says_to_run_setup_and_a_new_one_has_none() {
    let temp = tempfile::tempdir().expect("temp dir");
    let legacy = temp.path().join("legacy");
    write_at(&legacy, "ZAF.toml", FULL);
    let composition = Composition::load_with_home(&legacy, None).expect("loads");
    let notice = composition.legacy_notice().expect("a notice");
    assert!(
        notice.contains("zaf setup") && notice.contains("ZAF.toml") && !notice.contains('\n'),
        "{notice}"
    );
    assert!(legacy.join("ZAF.toml").is_file(), "reading never moves it");

    let current = temp.path().join("current");
    write_at(&current, ".zaf.toml", FULL);
    let composition = Composition::load_with_home(&current, None).expect("loads");
    assert_eq!(composition.legacy_notice(), None);
}

#[test]
fn a_forgejo_board_and_forge_are_built_and_the_forge_beside_the_board_asks_doctor_less() {
    let root = scratch_dir("forgejo");
    // A token variable no machine sets, so the checks below fail before any call is made.
    write_manifest(
        &root,
        "[project]\nname = \"bookshelf\"\n\
         [board]\nkind = \"forgejo-issues\"\nrepo = \"example/b\"\nurl = \"http://forgejo.test\"\n\
         token_env = \"TEST_UNSET_FORGEJO_TOKEN\"\n\
         [forge]\nkind = \"forgejo\"\nrepo = \"example/b\"\nurl = \"http://forgejo.test/\"\n\
         token_env = \"TEST_UNSET_FORGEJO_TOKEN\"\n",
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    assert!(composition.board().is_ok());
    assert!(composition.ci_filter().is_ok());
    let forge = composition.forge().expect("the Forgejo forge is built");
    // Beside the board, the forge's doctor check is the one the board's lack: pull requests.
    let checks = forge.access();
    assert_eq!(checks.len(), 1, "{checks:?}");
    assert_eq!(checks[0].what, "token");
    assert_eq!(
        checks[0].detail,
        "`TEST_UNSET_FORGEJO_TOKEN` is not set: export a Forgejo access token in it, with read and write on the repository's issues and pull requests"
    );
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn two_doors_share_a_repository_only_on_the_same_instance_repository_and_token_variable() {
    let door = |url: &str, repo: &str, var: &str| {
        ForgejoApi::new(
            ForgeUrl::from(url),
            RepoName::from(repo),
            EnvVarName::from(var),
            None,
        )
    };
    let board = door("http://forgejo.test", "example/b", "FORGEJO_TOKEN");
    assert!(shares(
        &board,
        &door("HTTP://Forgejo.test/", "example/b", "FORGEJO_TOKEN")
    ));
    assert!(!shares(
        &board,
        &door("http://other.test", "example/b", "FORGEJO_TOKEN")
    ));
    assert!(!shares(
        &board,
        &door("http://forgejo.test", "example/c", "FORGEJO_TOKEN")
    ));
    assert!(!shares(
        &board,
        &door("http://forgejo.test", "example/b", "FORGE_TOKEN")
    ));
}

/// A scene for the fake `curl` in `tests/fixtures/forgejo/`: every instance pages 50 items and
/// every repository's lists are empty.
fn fake_forgejo_scene() -> tempfile::TempDir {
    let scene = tempfile::tempdir().expect("scene directory");
    fs::write(scene.path().join("page"), "{\"max_response_items\": 50}").expect("page response");
    fs::write(scene.path().join("empty"), "[]").expect("empty response");
    fs::write(
        scene.path().join("rules"),
        "GET */api/v1/settings/api\t200\tpage\nGET */api/v1/repos/*\t200\tempty\n",
    )
    .expect("rules");
    scene
}

/// A door to `repo` on `url`, built as the composition builds one, calling the fake `curl` of
/// `scene`.
fn paged_door(composition: &Composition, url: &str, repo: &str, scene: &Path) -> ForgejoApi {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/forgejo");
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let search_path =
        std::env::join_paths(std::iter::once(fixtures).chain(std::env::split_paths(&inherited)))
            .expect("search path");
    let api = ForgejoApi::new(
        ForgeUrl::from(url),
        RepoName::from(repo),
        EnvVarName::from("FORGEJO_TOKEN"),
        Some(crate::adapters::forgejo::ForgejoToken::from("secret-token")),
    );
    composition
        .paged(api)
        .env("PATH", search_path)
        .env("FAKE_CURL_DIR", scene)
}

/// The URLs the scene's `settings/api` reads went to, in order.
fn page_size_reads(scene: &Path) -> Vec<String> {
    let mut files: Vec<_> = fs::read_dir(scene.join("calls"))
        .expect("calls")
        .map(|entry| entry.expect("call").path())
        .filter(|path| path.extension().is_none())
        .collect();
    files.sort();
    files
        .iter()
        .filter_map(|file| {
            let recorded = fs::read_to_string(file).expect("recorded call");
            let url = recorded.split_terminator('\0').next_back()?.to_owned();
            url.ends_with("/settings/api").then_some(url)
        })
        .collect()
}

fn list_all(api: &ForgejoApi, endpoint: &str) {
    api.list::<serde_json::Value>(endpoint).expect("lists");
}

#[test]
fn page_size_read_once_for_board_and_forge() {
    let root = scratch_dir("page-once");
    write_manifest(
        &root,
        "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n",
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let scene = fake_forgejo_scene();
    let board = paged_door(
        &composition,
        "http://forgejo.test",
        "example/b",
        scene.path(),
    );
    let forge = paged_door(
        &composition,
        "HTTP://Forgejo.test/",
        "example/b",
        scene.path(),
    );
    list_all(&board, "issues");
    list_all(&forge, "pulls");
    list_all(&board, "labels");
    assert_eq!(
        page_size_reads(scene.path()),
        vec!["http://forgejo.test/api/v1/settings/api"]
    );
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn page_size_read_per_host() {
    let root = scratch_dir("page-hosts");
    write_manifest(
        &root,
        "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n",
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    let scene = fake_forgejo_scene();
    let board = paged_door(&composition, "http://board.test", "example/b", scene.path());
    let forge = paged_door(&composition, "http://forge.test", "example/b", scene.path());
    let other = paged_door(&composition, "http://board.test", "example/c", scene.path());
    list_all(&board, "issues");
    list_all(&forge, "pulls");
    list_all(&other, "issues");
    list_all(&board, "labels");
    list_all(&forge, "labels");
    assert_eq!(
        page_size_reads(scene.path()),
        vec![
            "http://board.test/api/v1/settings/api",
            "http://forge.test/api/v1/settings/api",
            "http://board.test/api/v1/settings/api",
        ]
    );
    fs::remove_dir_all(&root).expect("clean up");
}

/// The program the composition's container runtime runs, read from the command it builds for an
/// exec; none when the composition has no runtime.
fn container_program(manifest: &str) -> Option<String> {
    let root = tempfile::tempdir().expect("a scratch dir");
    write_manifest(root.path(), manifest);
    let composition = Composition::load_with_home(root.path(), None).expect("loads");
    composition.container_runtime().map(|runtime| {
        let command = runtime.exec(
            &crate::domain::ContainerId::from("c1"),
            root.path(),
            &[],
            &["true".to_owned()],
        );
        // The file name only: `exec` resolves the program on zaf's own PATH where it is there.
        Path::new(command.get_program())
            .file_name()
            .expect("a program name")
            .to_string_lossy()
            .into_owned()
    })
}

#[test]
fn container_section_parses_and_takes_effect() {
    let base = "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";
    assert_eq!(
        container_program(&format!(
            "{base}[container]\nruntime = \"docker\"\nimage = \"alpine:3\"\ncaches = [\"cargo\"]\n"
        ))
        .as_deref(),
        Some("docker"),
        "docker makes the composition's runtime run docker"
    );
    assert_eq!(
        container_program(&format!("{base}[container]\nimage = \"alpine:3\"\n")).as_deref(),
        Some("podman"),
        "podman when the section names no runtime"
    );
    assert_eq!(container_program(base), None, "no [container], no runtime");
}

/// A workspace outside the project's `[workspaces]` path holds a manifest of its own: walking
/// up stops at it, but the root a brokered verb was told is the project's.
#[test]
fn brokered_verb_finds_the_root_from_a_workspace_with_its_own_manifest() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("repo");
    let workspace = temp.path().join("elsewhere/slice");
    write_at(&root, ".zaf.toml", FULL);
    write_at(&workspace, ".zaf.toml", FULL);

    let walked = Composition::discover_with_home(&workspace, None).expect("a project");
    assert_eq!(
        walked.root(),
        workspace.as_path(),
        "the walk stops at its own"
    );

    let told = Composition::discover_told(Some(root.clone().into_os_string())).expect("a project");
    assert_eq!(told.root(), root.as_path());
}

/// The fake runtime shared with the test, so it reads the calls after the run.
struct SharedRuntime(std::rc::Rc<crate::fakes::FakeContainerRuntime>);

impl ContainerRuntime for SharedRuntime {
    fn signal(
        &self,
        id: &ContainerId,
        group: crate::domain::ProcessGroup,
        sig: crate::domain::StopSignal,
    ) -> Result<(), PortError> {
        self.0.signal(id, group, sig)
    }

    fn ensure(&self, spec: &ContainerSpec) -> Result<ContainerId, PortError> {
        self.0.ensure(spec)
    }

    fn exec(
        &self,
        id: &ContainerId,
        dir: &Path,
        env: &[(String, String)],
        argv: &[String],
    ) -> std::process::Command {
        self.0.exec(id, dir, env, argv)
    }

    fn end(&self, id: &ContainerId) -> Result<(), PortError> {
        self.0.end(id)
    }
}

const CONTAINER_VERSION: &str = "0.6.3";

/// A project with `[container]`, and the environment zaf runs in, naming the build's version.
fn container_project(name: &str) -> (Composition, PathBuf, BTreeMap<String, String>) {
    let root = scratch_dir(name);
    write_manifest(
        &root,
        &gate_manifest("[container]\nimage = \"zaf-dev:1\"\n"),
    );
    let composition = Composition::load_with_home(&root, None).expect("loads");
    // The build's start made the bind sources, which the fake demands as podman does.
    crate::app::container::prepared_spec(&composition, CONTAINER_VERSION).expect("the sources");
    let mut own = own_with_tokens();
    own.insert(VERSION_VAR.to_owned(), CONTAINER_VERSION.to_owned());
    (composition, root, own)
}

/// What the runtime saw: the container ensured, then one exec of `sh -c` in `root` whose
/// environment holds no token.
fn assert_ran_inside(
    composition: &Composition,
    runtime: &crate::fakes::FakeContainerRuntime,
    root: &Path,
) {
    use crate::fakes::ContainerCall;
    let calls = runtime.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(
        calls[0],
        ContainerCall::Ensure(container_spec(composition, CONTAINER_VERSION))
    );
    let ContainerCall::Exec { dir, env, argv, .. } = &calls[1] else {
        panic!("an exec: {calls:?}");
    };
    assert_eq!(dir, root);
    assert_eq!(&argv[..2], ["sh", "-c"].map(str::to_owned));
    assert!(
        env.iter()
            .any(|(name, value)| name == "KEPT" && value == "k")
    );
    assert!(
        env.iter().all(|(name, _)| !name.ends_with("_TOKEN")),
        "{env:?}"
    );
}

#[test]
fn zaf_test_runs_inside_the_container() {
    let (composition, root, own) = container_project("tests-in-container");
    let runtime = std::rc::Rc::new(crate::fakes::FakeContainerRuntime::default());
    let shell = composition.tests_shell_via(
        &root,
        own,
        &BTreeMap::new(),
        Some(Box::new(SharedRuntime(runtime.clone()))),
    );

    let run = shell
        .run(&CommandLine::from("echo kept=$KEPT"))
        .expect("the named test runs");

    assert_eq!(run.verdict, GateVerdict::Passed, "{}", run.output);
    assert!(run.output.contains("kept=k"), "{}", run.output);
    assert_ran_inside(&composition, &runtime, &root);
}

#[test]
fn check_task_gate_runs_inside_the_container() {
    let (composition, root, own) = container_project("gate-in-container");
    let runtime = std::rc::Rc::new(crate::fakes::FakeContainerRuntime::default());
    let gate = composition
        .gate_in_via(
            &root,
            own,
            &BTreeMap::new(),
            Some(Box::new(SharedRuntime(runtime.clone()))),
        )
        .expect("a gate");

    let run = gate
        .run(crate::ports::GateLevel::Full)
        .expect("the gate runs");

    assert_eq!(run.verdict, GateVerdict::Passed, "{}", run.output);
    assert!(run.output.contains("kept=k"), "{}", run.output);
    assert_ran_inside(&composition, &runtime, &root);
}

#[test]
fn a_container_with_no_build_version_runs_nothing() {
    let (composition, root, mut own) = container_project("no-version");
    own.remove(VERSION_VAR);
    let runtime = std::rc::Rc::new(crate::fakes::FakeContainerRuntime::default());
    let shell = composition.tests_shell_via(
        &root,
        own,
        &BTreeMap::new(),
        Some(Box::new(SharedRuntime(runtime.clone()))),
    );

    let refused = shell.run(&CommandLine::from("true"));

    assert!(
        matches!(refused, Err(PortError::Unavailable(_))),
        "{refused:?}"
    );
    assert!(runtime.calls().is_empty());
}
