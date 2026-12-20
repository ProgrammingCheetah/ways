use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

use super::*;
use crate::adapters::container::CliRuntime;
use crate::domain::{ContainerName, ContainerSpec, DocumentSignature, ImageRef};
use crate::fakes::FakeContainerRuntime;

const VERSION: &str = "0.5.2";
const BRANCH: &str = "feature/0.5.2";
const FOLDER: &str = ".teams/releases/0.5.2";
const ID: &str = "019b3f2a-7c10-7abc-8def-0123456789ab";
/// The two names of `VERSION`, a release numbered before labels: its number is its key.
fn names() -> (ReleaseVersion, ReleaseNumber) {
    (
        ReleaseVersion::from(VERSION),
        ReleaseNumber::parse(VERSION).expect("a number"),
    )
}

const MANIFEST: &str = "[project]\nname = \"example\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n[vcs]\nkind = \"jj\"\n";

struct Project {
    temp: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
}

fn run(dir: &Path, program: &str, args: &[&str]) -> String {
    let output = Command::new(program)
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn");
    assert!(
        output.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn jj(dir: &Path, args: &[&str]) -> String {
    let mut full = vec!["--no-pager", "--color=never"];
    full.extend_from_slice(args);
    run(dir, "jj", &full)
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(path, text).expect("write");
}

fn executable(path: &Path, text: &str) {
    write(path, text);
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o750)).expect("mode");
}

/// The teams pack's action `name`, copied into the project's actions folder as shipped.
fn install(project: &Project, name: &str) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crate sits in the repository")
        .join("plugins/teams/actions")
        .join(name);
    let text = std::fs::read_to_string(&file).expect("the shipped action");
    executable(&project.root.join(".zaf/actions").join(name), &text);
}

/// A jj project with the default branch pushed to a bare remote, signed objectives and design in
/// its release folder, and the two shipped actions.
fn project(remote: bool) -> Project {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("repo");
    let home = temp.path().join("home");
    std::fs::create_dir_all(&home).expect("home");
    jj(temp.path(), &["git", "init", "repo"]);
    jj(
        &root,
        &["config", "set", "--repo", "user.name", "Test Author"],
    );
    jj(
        &root,
        &["config", "set", "--repo", "user.email", "a@example.com"],
    );
    // `base-open` asks `zaf forge default-branch`: a `zaf` that says `main`, first on the actions'
    // path, stands for the forge.
    let bin = temp.path().join("bin");
    executable(&bin.join("zaf"), "#!/bin/sh\necho main\n");
    let search = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .expect("search path");
    write(
        &root.join(".zaf.toml"),
        &format!(
            "{MANIFEST}\n[env]\nPATH = \"{}\"\n",
            search.to_string_lossy()
        ),
    );
    write(&root.join(".gitignore"), ".zaf/*\n!.zaf/actions/\n");
    write(&root.join("notes.txt"), "one\n");
    let project = Project { temp, root, home };
    install(&project, "base-open");
    install(&project, "papers-commit");
    if remote {
        let bare = project.temp.path().join("remote.git");
        run(
            project.temp.path(),
            "git",
            &["init", "-q", "--bare", "remote.git"],
        );
        jj(
            &project.root,
            &["git", "remote", "add", "origin", &bare.to_string_lossy()],
        );
    }
    jj(&project.root, &["commit", "-m", "Start the project"]);
    jj(&project.root, &["bookmark", "create", "main", "-r", "@-"]);
    if remote {
        jj(&project.root, &["git", "push", "--bookmark", "main"]);
    }
    sign(&project, "understanding.md", "# Understanding\n");
    sign(&project, "objectives.md", "# Objectives\n");
    sign(&project, "design.md", "# Design\n");
    project
}

fn sign(project: &Project, name: &str, body: &str) {
    write(
        &project.root.join(FOLDER).join(name),
        &DocumentSignature::sign(body, UNIX_EPOCH),
    );
}

fn start_of(project: &Project) -> Result<Started, BuildError> {
    let composition =
        Composition::load_with_home(&project.root, Some(&project.home)).expect("the manifest");
    start_with_home(&composition, VERSION, &project.home)
}

/// The commit `refs/heads/<name>` of the bare remote, none without it.
fn remote_ref(project: &Project, name: &str) -> Option<String> {
    let output = Command::new("git")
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

/// An action of the project that replaces the shipped one: it prints `text` and exits `code`, and
/// leaves a line in `ran` for each run.
fn stub(project: &Project, name: &str, code: u8, text: &str) {
    executable(
        &project.root.join(".zaf/actions").join(name),
        &format!(
            "#!/bin/sh\n# zaf description: a stub\n# zaf 1: refused\n# zaf 2: failed\n# zaf mode: 750\necho {name} >> \"$ZAF_ROOT/ran\"\necho '{text}'\nexit {code}\n"
        ),
    );
}

fn ran(project: &Project) -> String {
    std::fs::read_to_string(project.root.join("ran")).unwrap_or_default()
}

/// A release stored under an ID: its signed papers in the ID's folder, with `release.toml`
/// holding `release_file`, and both actions replaced by one that writes what it was run with.
fn labelled(release_file: &str) -> (Project, PathBuf) {
    let project = project(true);
    let folder = project.root.join(".teams/releases").join(ID);
    write(&folder.join("release.toml"), release_file);
    for (name, body) in [
        ("objectives.md", "# Objectives\n"),
        ("design.md", "# Design\n"),
    ] {
        write(
            &folder.join(name),
            &DocumentSignature::sign(body, UNIX_EPOCH),
        );
    }
    for name in ["base-open", "papers-commit"] {
        executable(
            &project.root.join(".zaf/actions").join(name),
            "#!/bin/sh\n# zaf description: a stub\n# zaf 1: refused\n# zaf 2: failed\n# zaf mode: 750\nprintf '%s\\n' \"$ZAF_VERSION\" \"$ZAF_RELEASE\" \"$ZAF_RELEASE_DIR\" \"$ZAF_BASE\" \"$SEEN\" >>\"$ZAF_ROOT/ran\"\n",
        );
    }
    let manifest = project.root.join(".zaf.toml");
    let text = std::fs::read_to_string(&manifest).expect("manifest");
    write(
        &manifest,
        &format!("{text}SEEN = \"{{version}} {{release}}\"\n"),
    );
    (project, folder)
}

#[test]
fn build_start_runs_with_the_number_and_the_keys_folder() {
    let (project, folder) = labelled("number = \"0.6.7\"\n");
    with_container(&project);
    let runtime = FakeContainerRuntime::default();

    let started =
        start_on(&composition_of(&project), ID, &project.home, Some(&runtime)).expect("started");

    assert_eq!(started.branch, BranchName::from("feature/0.6.7"));
    let dir = folder.display();
    let run = format!("0.6.7\n{ID}\n{dir}\nfeature/0.6.7\n0.6.7 {ID}\n");
    assert_eq!(ran(&project), run.repeat(2), "both actions");
    assert_eq!(runtime.running()[0].0.name.as_str(), "zaf-example-0.6.7");
}

#[test]
fn labelled_release_open_runs_with_the_number_and_the_key_folder() {
    let (project, folder) = labelled("label = \"Steadier build\"\nnumber = \"0.6.7\"\n");
    with_container(&project);
    executable(
        &project.root.join(".zaf/actions/release-open"),
        "#!/bin/sh\n# zaf description: a stub\n# zaf 1: refused\n# zaf 2: failed\n# zaf mode: 750\nprintf '%s\\n' \"$1\" \"$ZAF_VERSION\" \"$ZAF_RELEASE\" \"$ZAF_RELEASE_DIR\" \"$ZAF_BASE\" >>\"$ZAF_ROOT/ran\"\necho 41\necho https://forge.example/pulls/41\n",
    );
    let runtime = FakeContainerRuntime::default();
    runtime.leave(&left("zaf-example-0.6.7"));
    let number = ReleaseNumber::parse("0.6.7").expect("a number");

    let opened = open_release_on(
        &composition_of(&project),
        &ReleaseVersion::from(ID),
        &number,
        &project.home,
        Some(&runtime),
    )
    .expect("opened");

    assert!(
        matches!(&opened, Released::PullRequest(pull_request) if pull_request.number == PrNumber::from(41)),
        "{opened:?}"
    );
    // The action is given the number, with the number's branch and the key's folder.
    let dir = folder.display();
    assert_eq!(
        ran(&project),
        format!("0.6.7\n0.6.7\n{ID}\n{dir}\nfeature/0.6.7\n")
    );
    assert!(
        runtime.running().is_empty(),
        "the container named by the number ended"
    );
}

#[test]
fn release_without_a_number_starts_no_work() {
    let (project, _) = labelled("label = \"Steadier build\"\n");
    let composition = composition_of(&project);
    let why = "Steadier build has no number yet: give it one in Waiting on You";

    // The start `b`, `zaf spawn start` and `zaf begin`'s build all reach.
    let error = start_with_home(&composition, ID, &project.home).expect_err("refused");
    // The hub's watch asks before it starts anything.
    let watch = crate::cli::spawn_start::pre_start_refusal(&composition, ID);

    assert!(
        matches!(&error, BuildError::Refused(text) if text == why),
        "{error:?}"
    );
    assert_eq!(watch.as_deref(), Some(why));
    assert_eq!(ran(&project), "", "no action ran");
}

#[test]
fn release_without_a_number_still_runs_its_phases() {
    let (project, _) = labelled("label = \"Steadier build\"\n");

    // What `zaf begin` asks before it runs a phase.
    let why = crate::cli::spawn_start::archived_refusal(&composition_of(&project), ID);

    assert_eq!(why, None);
}

#[test]
fn build_start_refuses_an_unsigned_design() {
    let project = project(true);
    write(&project.root.join(FOLDER).join("design.md"), "# Design\n");

    let error = start_of(&project).expect_err("refused");

    assert!(
        matches!(&error, BuildError::Unsigned { document } if document == "design.md"),
        "{error:?}"
    );
    assert!(
        error
            .sentence(VERSION)
            .contains("zaf begin --version 0.5.2")
    );
    assert_eq!(remote_ref(&project, BRANCH), None);
}

#[test]
fn build_start_refuses_edited_objectives() {
    let project = project(true);
    let path = project.root.join(FOLDER).join("objectives.md");
    let text = std::fs::read_to_string(&path).expect("read");
    write(&path, &format!("{text}An edit after signing.\n"));

    let error = start_of(&project).expect_err("refused");

    assert!(
        matches!(&error, BuildError::Unsigned { document } if document == "objectives.md"),
        "{error:?}"
    );
    assert_eq!(remote_ref(&project, BRANCH), None);
}

#[test]
fn build_start_refuses_without_a_remote() {
    let project = project(false);
    stub(&project, "base-open", 0, "made nothing");
    stub(&project, "papers-commit", 0, "committed nothing");

    assert_eq!(start_of(&project), Err(BuildError::NoRemote));
    assert_eq!(ran(&project), "", "no action ran");
}

#[test]
fn build_start_opens_and_commits() {
    let project = project(true);

    let started = start_of(&project).expect("started");

    assert_eq!(started.branch, BranchName::from(BRANCH));
    assert!(started.made);
    let commit = started.commit.expect("a commit");
    assert_eq!(remote_ref(&project, BRANCH), Some(commit));
}

#[test]
fn build_start_again_changes_nothing() {
    let project = project(true);
    let first = start_of(&project).expect("started");
    let head = remote_ref(&project, BRANCH);

    let again = start_of(&project).expect("started again");

    assert_eq!(again.branch, BranchName::from(BRANCH));
    assert!(!again.made, "the branch is handed back");
    assert_eq!(again.commit, None);
    assert_eq!(remote_ref(&project, BRANCH), head);
    assert_eq!(first.commit, head);
}

#[test]
fn build_start_maps_an_action_refusal() {
    let project = project(true);
    stub(
        &project,
        "base-open",
        1,
        "the repository has no default branch",
    );

    let error = start_of(&project).expect_err("refused");

    assert_eq!(
        error,
        BuildError::Refused("the repository has no default branch".to_owned())
    );
    assert_eq!(ran(&project), "base-open\n", "the second action never ran");
}

#[test]
fn build_start_maps_an_action_failure() {
    let project = project(true);
    stub(&project, "base-open", 2, "the fetch failed");

    let error = start_of(&project).expect_err("failed");

    assert!(
        matches!(&error, BuildError::Backend(text) if text.contains("exit 2")),
        "{error:?}"
    );
}

#[test]
fn build_start_missing_base_open_is_a_refusal() {
    let project = project(true);
    std::fs::remove_file(project.root.join(".zaf/actions/base-open")).expect("remove");
    stub(&project, "papers-commit", 0, "committed nothing");

    let error = start_of(&project).expect_err("refused");

    assert_eq!(
        error,
        BuildError::Refused(
            "base-open is missing: run `zaf update` again; it installs the new actions".to_owned()
        )
    );
    assert_eq!(ran(&project), "", "papers-commit is not run");
    assert_eq!(remote_ref(&project, BRANCH), None);
}

#[test]
fn build_start_missing_papers_commit_is_a_refusal() {
    let project = project(true);
    std::fs::remove_file(project.root.join(".zaf/actions/papers-commit")).expect("remove");

    let error = start_of(&project).expect_err("refused");

    assert_eq!(
        error,
        BuildError::Refused(
            "papers-commit is missing: run `zaf update` again; it installs the new actions"
                .to_owned()
        )
    );
}

#[test]
fn build_start_a_failed_action_is_a_backend_failure() {
    let project = project(true);
    stub(&project, "papers-commit", 2, "the commit failed");

    let error = start_of(&project).expect_err("failed");

    assert!(
        matches!(&error, BuildError::Backend(text) if text.contains("exit 2")),
        "{error:?}"
    );
}

/// A project whose `[state] home` holds its machine-tier actions starts its build and opens its
/// release from there, never from the machine's zaf home (0.6.1 D8): [`start`] and
/// [`open_release`] look where the composition says.
#[test]
fn build_start_and_release_take_their_actions_from_the_state_home() {
    let project = project(true);
    let own = project.temp.path().join("project-home");
    for name in ["base-open", "papers-commit"] {
        let to = own.join("actions").join(name);
        std::fs::create_dir_all(to.parent().expect("parent")).expect("mkdir");
        std::fs::rename(project.root.join(".zaf/actions").join(name), &to).expect("moved");
    }
    executable(
        &own.join("actions/release-open"),
        "#!/bin/sh\n# zaf description: a stub\n# zaf 1: refused\n# zaf 2: failed\n# zaf mode: 750\necho 41\necho https://forge.example/pulls/41\n",
    );
    let manifest = project.root.join(".zaf.toml");
    let text = std::fs::read_to_string(&manifest).expect("manifest");
    let home = toml::Value::String(own.to_string_lossy().into_owned());
    write(&manifest, &format!("{text}\n[state]\nhome = {home}\n"));
    let composition = composition_of(&project);

    let started = start(&composition, VERSION).expect("started from the state home's actions");
    assert!(started.made);
    assert_eq!(remote_ref(&project, BRANCH), started.commit);

    let (key, number) = names();
    let released = open_release(&composition, &key, &number).expect("released");
    assert!(
        matches!(&released, Released::PullRequest(opened) if opened.number == PrNumber::from(41)),
        "{released:?}"
    );
}

fn open_of(project: &Project) -> Result<ReleasePullRequest, BuildError> {
    let composition =
        Composition::load_with_home(&project.root, Some(&project.home)).expect("the manifest");
    let (key, number) = names();
    open_release_with_home(&composition, &key, &number, &project.home).map(
        |released| match released {
            Released::PullRequest(pull_request) => pull_request,
            Released::Delivered(delivered) => {
                panic!("a project not isolated delivered {delivered:?}")
            }
        },
    )
}

#[test]
fn build_open_release_hands_back_number_and_link() {
    let project = project(true);
    stub(
        &project,
        "release-open",
        0,
        "41\nhttps://forge.example/pulls/41",
    );

    let opened = open_of(&project).expect("opened");

    assert_eq!(opened.number, PrNumber::from(41));
    assert_eq!(
        opened.link.as_deref(),
        Some("https://forge.example/pulls/41")
    );
}

#[test]
fn build_open_release_refused_keeps_its_sentence() {
    let project = project(true);
    stub(
        &project,
        "release-open",
        1,
        "the integration branch is not on the remote",
    );

    assert_eq!(
        open_of(&project),
        Err(BuildError::Refused(
            "the integration branch is not on the remote".to_owned()
        ))
    );
}

#[test]
fn open_release_skips_trailing_blank_lines() {
    let project = project(true);
    stub(
        &project,
        "release-open",
        0,
        "Nothing changed.\n41\nhttps://forge.example/pulls/41\n\n  \n",
    );

    let opened = open_of(&project).expect("opened");

    assert_eq!(opened.number, PrNumber::from(41));
    assert_eq!(
        opened.link.as_deref(),
        Some("https://forge.example/pulls/41")
    );
}

#[test]
fn open_release_without_a_number_is_a_backend_failure() {
    for printed in [
        "no number here",
        "Nothing changed.\nhttps://forge.example/pulls/41",
        "https://forge.example/pulls/41\n41",
        "41\nNothing changed.\nhttps://forge.example/pulls/41",
        "41",
    ] {
        let project = project(true);
        stub(&project, "release-open", 0, printed);

        let error = open_of(&project).expect_err(printed);

        assert!(
            matches!(&error, BuildError::Backend(text) if text.contains("gave no pull request number")),
            "{printed:?}: {error:?}"
        );
    }
}

/// A team's git checkout pushed to the team's bare remote, zaf's own place made from it by
/// `zaf setup --isolated`, the shipped git actions and signed papers in zaf's clone, and an
/// untracked `CLAUDE.md` in the checkout.
struct IsolatedProject {
    temp: tempfile::TempDir,
    checkout: PathBuf,
    made: crate::app::isolate::Isolated,
    home: PathBuf,
}

impl IsolatedProject {
    fn new() -> Self {
        Self::on(None, |_| {})
    }

    /// [`Self::new`] with `[isolated] base` set to `base`, and `prepare` run in the checkout once
    /// `main` is pushed and before zaf's place is made.
    fn on(base: Option<&str>, prepare: impl FnOnce(&Path)) -> Self {
        let temp = tempfile::tempdir().expect("temp dir");
        let checkout = temp.path().join("project");
        let home = temp.path().join("home");
        std::fs::create_dir_all(&home).expect("home");
        let team = temp.path().join("team.git");
        run(temp.path(), "git", &["init", "-q", "--bare", "team.git"]);
        run(temp.path(), "git", &["init", "-q", "-b", "main", "project"]);
        for (key, value) in [
            ("user.name", "Test Author"),
            ("user.email", "a@example.com"),
        ] {
            run(&checkout, "git", &["config", key, value]);
        }
        write(&checkout.join("notes.txt"), "one\n");
        run(&checkout, "git", &["add", "notes.txt"]);
        run(
            &checkout,
            "git",
            &["commit", "-q", "-m", "Start the project"],
        );
        run(
            &checkout,
            "git",
            &["remote", "add", "origin", &team.to_string_lossy()],
        );
        run(&checkout, "git", &["push", "-q", "origin", "main"]);
        write(&checkout.join("CLAUDE.md"), "# The team's instructions\n");
        prepare(&checkout);

        let made = crate::app::isolate::isolate_with_home(&checkout, None, Some(&home))
            .expect("zaf's place is made");
        let project = Self {
            temp,
            checkout,
            made,
            home,
        };
        let bin = project.temp.path().join("bin");
        // The local forge's default branch is the store's HEAD; this `zaf` answers it so.
        executable(
            &bin.join("zaf"),
            &format!(
                "#!/bin/sh\ngit -C '{}' symbolic-ref --short HEAD\n",
                project.made.store.display()
            ),
        );
        let search = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        )))
        .expect("search path");
        // setup's own `[isolated]`, beside the board on disk and the local forge, and a `zaf` first
        // on the path that answers the forge's default branch.
        let source = toml::Value::String(project.checkout.to_string_lossy().into_owned());
        let base = base.map_or_else(String::new, |base| {
            format!("base = {}\n", toml::Value::String(base.to_owned()))
        });
        write(
            &project.made.repo.join(".zaf.toml"),
            &format!(
                "[project]\nname = \"example\"\n\n[board]\nkind = \"local\"\n\n[forge]\nkind = \"local\"\n\n[vcs]\nkind = \"git\"\n\n[isolated]\nsource = {source}\n{base}\n[env]\nPATH = \"{}\"\n",
                search.to_string_lossy()
            ),
        );
        for name in ["store-sync.git", "base-open.git", "papers-commit.git"] {
            let file = Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .expect("the crate sits in the repository")
                .join("plugins/teams/actions")
                .join(name);
            let text = std::fs::read_to_string(&file).expect("the shipped action");
            executable(&project.made.repo.join(".zaf/actions").join(name), &text);
        }
        let folder = project.made.repo.join(".zaf/releases").join(VERSION);
        write(
            &folder.join("objectives.md"),
            &DocumentSignature::sign("# Objectives\n", UNIX_EPOCH),
        );
        write(
            &folder.join("design.md"),
            &DocumentSignature::sign("# Design\n", UNIX_EPOCH),
        );
        project
    }

    fn start(&self) -> Result<Started, BuildError> {
        let composition =
            Composition::load_with_home(&self.made.repo, Some(&self.home)).expect("the manifest");
        start_with_home(&composition, VERSION, &self.home)
    }

    /// Every ref of a bare repository and the commit it is at.
    fn refs(git_dir: &Path) -> String {
        run(
            git_dir,
            "git",
            &["for-each-ref", "--format=%(refname) %(objectname)"],
        )
    }
}

#[test]
fn isolated_build_start_pushes_nothing_to_the_team_remote() {
    let project = IsolatedProject::new();
    let team = project.temp.path().join("team.git");
    let before = IsolatedProject::refs(&team);
    stub_in(&project.made.repo, "papers-commit.git");

    let started = project.start().expect("started");

    assert_eq!(started.branch, BranchName::from(BRANCH));
    assert!(started.made);
    assert_eq!(started.commit, None, "no papers are committed");
    assert_eq!(
        IsolatedProject::refs(&team),
        before,
        "the team's remote is as it was"
    );
    let store = IsolatedProject::refs(&project.made.store);
    assert!(
        store.contains(&format!("refs/heads/{BRANCH} ")),
        "the integration branch is opened in the store: {store}"
    );
    assert!(
        !project.made.repo.join("ran").exists(),
        "papers-commit never ran"
    );
    let status = run(&project.made.repo, "git", &["status", "--porcelain"]);
    assert!(
        !status.contains(".zaf"),
        "the papers stay in the excluded .zaf/: {status}"
    );
}

/// The build opens on the base `store-sync` lands, whatever branch the checkout had out when zaf's
/// place was made (D3: the local forge answers the base).
#[test]
fn isolated_start_opens_the_build_on_the_base_not_the_checkouts_branch() {
    let commit = |checkout: &Path, file: &str| {
        write(&checkout.join(file), "work\n");
        run(checkout, "git", &["add", file]);
        run(checkout, "git", &["commit", "-q", "-m", file]);
    };
    for base in [None, Some("develop")] {
        let project = IsolatedProject::on(base, |checkout| {
            run(checkout, "git", &["switch", "-q", "-c", "develop"]);
            commit(checkout, "develop.txt");
            // The Engineer has a feature branch out when zaf's place is made.
            run(checkout, "git", &["switch", "-q", "-c", "feature/wip"]);
            commit(checkout, "wip.txt");
        });
        stub_in(&project.made.repo, "papers-commit.git");

        project.start().expect("started");

        let wanted = base.unwrap_or("main");
        let head_of = |dir: &Path, name: &str| {
            run(dir, "git", &["rev-parse", &format!("refs/heads/{name}")])
                .trim()
                .to_owned()
        };
        assert_eq!(
            head_of(&project.made.store, BRANCH),
            head_of(&project.checkout, wanted),
            "{base:?}: the build opens on {wanted}"
        );
        let records = project.temp.path().join("records");
        let forge = crate::adapters::local_forge::LocalForge::open(&project.made.store, &records)
            .expect("the local forge opens");
        assert_eq!(
            crate::ports::Forge::default_branch(&forge),
            Ok(BranchName::from(wanted)),
            "{base:?}: the local forge answers the base"
        );
    }
}

#[test]
fn isolated_start_copies_claude_md_again() {
    let project = IsolatedProject::new();
    let copy = project.made.repo.join("CLAUDE.md");
    assert_eq!(
        std::fs::read_to_string(&copy).expect("setup's copy"),
        "# The team's instructions\n"
    );
    write(
        &project.checkout.join("CLAUDE.md"),
        "# The team's instructions, edited\n",
    );
    write(&project.checkout.join("CLAUDE.local.md"), "# Mine\n");

    project.start().expect("started");

    assert_eq!(
        std::fs::read_to_string(&copy).expect("the copy"),
        "# The team's instructions, edited\n",
        "the checkout's edit reaches the build"
    );
    assert_eq!(
        std::fs::read_to_string(project.made.repo.join("CLAUDE.local.md")).expect("copied"),
        "# Mine\n"
    );
    let status = run(&project.made.repo, "git", &["status", "--porcelain"]);
    assert!(
        !status.contains("CLAUDE"),
        "the copies are excluded: {status}"
    );
}

/// An action `name` in `root`'s actions folder that leaves `ran` at the root when it runs.
fn stub_in(root: &Path, name: &str) {
    executable(
        &root.join(".zaf/actions").join(name),
        "#!/bin/sh\n# zaf description: a stub\n# zaf 1: refused\n# zaf 2: failed\n# zaf mode: 750\ntouch \"$ZAF_ROOT/ran\"\necho committed nothing\n",
    );
}

/// The project's manifest with `[container]` set.
fn with_container(project: &Project) {
    let manifest = project.root.join(".zaf.toml");
    let text = std::fs::read_to_string(&manifest).expect("manifest");
    write(
        &manifest,
        &format!("{text}\n[container]\nimage = \"alpine\"\n"),
    );
}

/// A spec of the build's container named `name`, as a fake runtime is left running with.
fn left(name: &str) -> ContainerSpec {
    ContainerSpec {
        name: ContainerName::from(name),
        image: ImageRef::from("alpine"),
        mounts: Vec::new(),
        caches: Vec::new(),
    }
}

fn composition_of(project: &Project) -> Composition {
    Composition::load_with_home(&project.root, Some(&project.home)).expect("the manifest")
}

#[test]
fn build_start_starts_the_container() {
    let project = project(true);
    with_container(&project);
    let runtime = FakeContainerRuntime::default();

    start_on(
        &composition_of(&project),
        VERSION,
        &project.home,
        Some(&runtime),
    )
    .expect("started");

    let running = runtime.running();
    assert_eq!(running.len(), 1, "{running:?}");
    assert_eq!(running[0].0.name.as_str(), "zaf-example-0.5.2");
    assert_eq!(running[0].0.image.as_str(), "alpine");
    assert!(remote_ref(&project, BRANCH).is_some(), "the build opened");
}

/// A build with no local forge (the case that found #1848's finding 4): the folders its mounts
/// name are not there yet, and the start makes each before `ensure`, which the fake refuses
/// otherwise, as podman does.
#[test]
fn build_starts_with_no_local_forge_in_container_mode() {
    let project = project(true);
    with_container(&project);
    let runtime = FakeContainerRuntime::default();
    let composition = composition_of(&project);
    assert!(composition.manifest().isolated.is_none(), "no local forge");
    assert!(!composition.workspaces_dir().exists(), "nothing made yet");

    start_on(&composition, VERSION, &project.home, Some(&runtime)).expect("started");

    let running = runtime.running();
    assert_eq!(running.len(), 1, "{running:?}");
    for mount in &running[0].0.mounts {
        assert!(mount.host.exists(), "{mount:?}");
    }
    assert!(composition.workspaces_dir().is_dir());
    assert!(
        composition
            .state_dir()
            .join("container/profiles/build")
            .is_dir(),
        "the profile's copy is made"
    );
}

#[test]
fn build_start_again_keeps_its_container() {
    let project = project(true);
    with_container(&project);
    let runtime = FakeContainerRuntime::default();
    let composition = composition_of(&project);

    start_on(&composition, VERSION, &project.home, Some(&runtime)).expect("started");
    let first = runtime.running();
    start_on(&composition, VERSION, &project.home, Some(&runtime)).expect("started again");

    assert_eq!(runtime.running(), first, "one container per build");
}

#[test]
fn build_start_refuses_when_the_container_does_not_start() {
    let project = project(true);
    with_container(&project);
    let missing = project.temp.path().join("no-such-runtime");
    let runtime = CliRuntime::with_program(&missing);

    let error = start_on(
        &composition_of(&project),
        VERSION,
        &project.home,
        Some(&runtime),
    )
    .expect_err("refused");

    assert!(
        matches!(&error, BuildError::Refused(text)
            if text.starts_with("the build's container did not start: ")
                && text.contains("no-such-runtime")),
        "{error:?}"
    );
}

#[test]
fn build_start_without_a_container_section_starts_none() {
    let project = project(true);
    let composition = composition_of(&project);

    assert!(composition.container_runtime().is_none());
    start_with_home(&composition, VERSION, &project.home).expect("started");
}

#[test]
fn build_finish_ends_the_container() {
    let project = project(true);
    with_container(&project);
    stub(
        &project,
        "release-open",
        0,
        "41\nhttps://forge.example/pulls/41",
    );
    let runtime = FakeContainerRuntime::default();
    runtime.leave(&left("zaf-example-0.5.2"));

    let (key, number) = names();
    let opened = open_release_on(
        &composition_of(&project),
        &key,
        &number,
        &project.home,
        Some(&runtime),
    )
    .expect("opened");

    assert!(
        matches!(&opened, Released::PullRequest(pull_request) if pull_request.number == PrNumber::from(41)),
        "{opened:?}"
    );
    assert!(runtime.running().is_empty(), "{:?}", runtime.running());
}

#[test]
fn build_finish_refused_keeps_the_container() {
    let project = project(true);
    with_container(&project);
    stub(&project, "release-open", 1, "not yet");
    let runtime = FakeContainerRuntime::default();
    runtime.leave(&left("zaf-example-0.5.2"));

    let (key, number) = names();
    let refused = open_release_on(
        &composition_of(&project),
        &key,
        &number,
        &project.home,
        Some(&runtime),
    );

    assert_eq!(refused, Err(BuildError::Refused("not yet".to_owned())));
    assert_eq!(runtime.running().len(), 1, "the build goes on");
    assert!(runtime.calls().is_empty());
}

#[test]
fn a_failed_delivery_check_is_a_refusal_and_a_port_a_backend() {
    assert_eq!(
        refused(DeliverRefusal::Gate),
        BuildError::Refused("nothing was delivered: the gate failed on the merged tree".to_owned())
    );
    assert_eq!(
        refused(DeliverRefusal::Port(crate::ports::PortError::Backend(
            "git broke".to_owned()
        ))),
        BuildError::Backend("backend failed: git broke".to_owned())
    );
}

#[test]
fn spawn_start_refuses_while_understanding_is_due() {
    let project = project(true);
    write(
        &project.root.join(FOLDER).join("understanding.md"),
        "# Understanding\n",
    );
    std::fs::remove_file(project.root.join(FOLDER).join("objectives.md")).expect("remove");

    let error = start_of(&project).expect_err("refused");

    assert!(
        matches!(&error, BuildError::Unsigned { document } if document == "understanding.md"),
        "{error:?}"
    );
    assert_eq!(remote_ref(&project, BRANCH), None);
}

#[test]
fn spawn_start_refuses_stale_objectives() {
    let project = project(true);
    let later = UNIX_EPOCH + std::time::Duration::from_secs(60);
    write(
        &project.root.join(FOLDER).join("understanding.md"),
        &DocumentSignature::sign("# Understanding\n", later),
    );

    let error = start_of(&project).expect_err("refused");

    assert!(
        matches!(&error, BuildError::Unsigned { document } if document == "objectives.md"),
        "{error:?}"
    );
    assert_eq!(remote_ref(&project, BRANCH), None);
}

fn versions_of(version: &str) -> Vec<crate::domain::ReleaseVersion> {
    vec![crate::domain::ReleaseVersion::from(version)]
}

/// The text of `path` at the remote's `branch`, none when the branch or the file is not there.
fn on_branch(project: &Project, branch: &str, path: &str) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(project.temp.path().join("remote.git"))
        .args(["show", &format!("refs/heads/{branch}:{path}")])
        .output()
        .expect("git");
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn design_is_on_the_branch(project: &Project) {
    let design =
        std::fs::read_to_string(project.root.join(FOLDER).join("design.md")).expect("read");
    assert_eq!(
        on_branch(project, BRANCH, &format!("{FOLDER}/design.md")),
        Some(design)
    );
}

#[test]
fn start_after_a_dead_schedulers_lock_puts_the_papers_on_the_branch() {
    // A start that died before it opened the branch: the tick finds neither branch nor papers.
    let project = project(true);
    let composition =
        Composition::load_with_home(&project.root, Some(&project.home)).expect("the manifest");
    assert_eq!(remote_ref(&project, BRANCH), None);

    let failed = crate::app::spawn::papers::place_missing(&composition, &versions_of(VERSION));

    assert!(failed.is_empty(), "{failed:?}");
    assert!(remote_ref(&project, BRANCH).is_some(), "the branch is open");
    design_is_on_the_branch(&project);
}

#[test]
fn papers_signed_again_reach_the_branch_at_the_next_tick() {
    let project = project(true);
    start_of(&project).expect("started");
    let head = remote_ref(&project, BRANCH);
    let composition =
        Composition::load_with_home(&project.root, Some(&project.home)).expect("the manifest");
    let quiet = crate::app::spawn::papers::place_missing(&composition, &versions_of(VERSION));
    assert!(quiet.is_empty(), "{quiet:?}");
    assert_eq!(
        remote_ref(&project, BRANCH),
        head,
        "placed papers change nothing"
    );

    sign(&project, "design.md", "# Design, signed again\n");
    let failed = crate::app::spawn::papers::place_missing(&composition, &versions_of(VERSION));

    assert!(failed.is_empty(), "{failed:?}");
    assert_ne!(
        remote_ref(&project, BRANCH),
        head,
        "a new commit holds them"
    );
    design_is_on_the_branch(&project);
}
