//! A labelled release, end to end (0.6.6 design, D25, call 13): a release stored under its ID,
//! with a label and a number in its `release.toml`, goes from its build's start through its plan
//! to its release pull request. The papers are read by the key, the build by the number: the
//! integration branch is `feature/<number>`, the plan reads its `existing` paths there, the epics
//! are found by the key on their `Release:` line, and the release pull request opens from the
//! number's branch.
//!
//! A jj repository with a bare `origin` holds the project; the teams pack's own `base-open`,
//! `papers-commit` and `release-open` run as shipped. A stand-in `zaf` on the manifest's `PATH` is
//! the forge: it names `main` the default branch, passes the base check and opens pull request 41,
//! writing down what it was asked. The board is the in-memory fake.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

mod common;
use common::{jj, no_zaf_link_folder, run};

use semver::Version;
use zaf::app::build::{self, ReleasePullRequest, Released};
use zaf::app::plan::file::file;
use zaf::app::spawn::built::{is_built, open_release};
use zaf::app::spawn::scheduler::run_start;
use zaf::app::spawn::start_record::{self, StartEnd};
use zaf::cli::spawn_start::pre_start_refusal;
use zaf::composition::Composition;
use zaf::domain::plan::read::PlanGraph;
use zaf::domain::{
    CHALLENGER_ROLE, DocumentSignature, Instance, ReleaseNumber, ReleaseVersion, Signature,
    TicketId, with_release,
};
use zaf::fakes::FakeBoard;
use zaf::ports::{Board, BranchName, PrNumber};

/// The release's key: an ID, which is never a number.
const KEY: &str = "019b0000-0000-7000-8000-000000000001";
/// The number its `release.toml` gives.
const NUMBER: &str = "0.6.7";
/// The integration branch made from the number.
const BRANCH: &str = "feature/0.6.7";
const EPIC: u64 = 7;
const LINK: &str = "https://forge.example/pulls/41";

const MANIFEST: &str = "[project]\nname = \"example\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n[vcs]\nkind = \"jj\"\n";

/// The design: one area, one name a task provides, and one that already exists in the project.
const DESIGN: &str = "# Design\n\n```toml vocabulary\n[areas]\n\"a\" = \"the part\"\n\n\
    [names.\"a.api\"]\nsignature = \"fn a()\"\n\n\
    [names.\"notes\"]\nno_signature = true\nexisting = \"notes.txt\"\n```\n";

/// The plan a planner writes for the epic: one task.
const PLAN: &str = "Task: Build A\nNode: A\nGoal: a works\nScope: the part\nOut of scope: the rest\n\
    Interfaces: none\nDesign pages: D1\nAcceptance:\n- it works\nTests: it_works\n\
    Security trigger: no\nModel: sonnet\nSize: S\nWrites: a\nProvides: a.api\nNeeds: none\n";

struct Project {
    temp: tempfile::TempDir,
    root: PathBuf,
    home: PathBuf,
}

impl Project {
    fn composition(&self) -> Composition {
        Composition::load_with_home(&self.root, Some(&self.home)).expect("the manifest")
    }

    /// The commit `refs/heads/<name>` of the bare remote, none without it.
    fn remote_ref(&self, name: &str) -> Option<String> {
        let output = Command::new("git")
            .arg("-C")
            .arg(self.temp.path().join("remote.git"))
            .args(["rev-parse", "--verify", "-q", &format!("refs/heads/{name}")])
            .output()
            .expect("git");
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    /// What the stand-in forge was asked to open, one line per pull request.
    fn opened(&self) -> String {
        fs::read_to_string(self.temp.path().join("opened")).unwrap_or_default()
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

fn executable(path: &Path, text: &str) {
    write(path, text);
    fs::set_permissions(path, fs::Permissions::from_mode(0o750)).expect("mode");
}

/// The teams pack's action `name`, copied into the project's actions folder as shipped.
fn install(root: &Path, name: &str) {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crate sits in the repository")
        .join("plugins/teams/actions")
        .join(name);
    let text = fs::read_to_string(&file).expect("the shipped action");
    executable(&root.join(".zaf/actions").join(name), &text);
}

/// The stand-in `zaf` the actions call: the forge's default branch is `main`, the base check
/// passes, and `forge open` writes down what it was asked and hands back pull request 41.
fn stand_in_zaf(opened: &Path) -> String {
    format!(
        "#!/bin/sh\ncase \"$1 $2\" in\n\
         \"forge default-branch\") echo main ;;\n\
         \"check base\") echo passed ;;\n\
         \"forge open\") printf '%s\\n' \"$*\" >> '{}'; echo 41; echo {LINK} ;;\n\
         *) echo \"unexpected: $*\" >&2; exit 2 ;;\nesac\n",
        opened.display()
    )
}

/// A jj project with `main` pushed to a bare `origin`, the three shipped actions, and the
/// labelled release `KEY` numbered `NUMBER`: its signed papers in the key's folder.
fn project() -> Project {
    project_with("")
}

/// [`project`], its manifest ending with `extra`.
fn project_with(extra: &str) -> Project {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("repo");
    let home = temp.path().join("home");
    fs::create_dir_all(&home).expect("home");
    // The actions run inside this test's process: with no folder for a `zaf` link to the running
    // binary, the stand-in is the `zaf` they find.
    no_zaf_link_folder(&home);
    jj(temp.path(), &["git", "init", "repo"]);
    jj(
        &root,
        &["config", "set", "--repo", "user.name", "Test Author"],
    );
    jj(
        &root,
        &["config", "set", "--repo", "user.email", "a@example.com"],
    );
    let bin = temp.path().join("bin");
    executable(&bin.join("zaf"), &stand_in_zaf(&temp.path().join("opened")));
    let search = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .expect("search path");
    write(
        &root.join(".zaf.toml"),
        &format!(
            "{MANIFEST}\n[env]\nPATH = \"{}\"\n{extra}",
            search.to_string_lossy()
        ),
    );
    write(&root.join(".gitignore"), ".zaf/*\n!.zaf/actions/\n");
    write(&root.join("notes.txt"), "one\n");
    for name in ["base-open", "papers-commit", "release-open"] {
        install(&root, name);
    }
    run(temp.path(), "git", &["init", "-q", "--bare", "remote.git"]);
    let remote = temp.path().join("remote.git");
    jj(
        &root,
        &["git", "remote", "add", "origin", &remote.to_string_lossy()],
    );
    jj(&root, &["commit", "-m", "Start the project"]);
    jj(&root, &["bookmark", "create", "main", "-r", "@-"]);
    jj(&root, &["git", "push", "--bookmark", "main"]);

    let folder = root.join(".teams/releases").join(KEY);
    write(
        &folder.join("release.toml"),
        &format!("label = \"Steadier build\"\nnumber = \"{NUMBER}\"\n"),
    );
    for (name, body) in [
        ("understanding.md", "# Understanding\n"),
        ("objectives.md", "# Objectives\n"),
        ("design.md", DESIGN),
    ] {
        write(
            &folder.join(name),
            &DocumentSignature::sign(body, UNIX_EPOCH),
        );
    }
    Project { temp, root, home }
}

/// The board: one epic of the release, its first line the key, signed.
fn board() -> FakeBoard {
    let board = FakeBoard::default();
    let epic = TicketId::from(EPIC);
    let body = with_release(KEY, "Goal: build the release.");
    board.add_epic(epic, "The release");
    board.set_body(epic, &body);
    board
        .sign(epic, &Signature::of(&body.as_str().into(), UNIX_EPOCH))
        .expect("signed");
    board
}

#[test]
fn labelled_release_plans_builds_and_opens_its_release_pr() {
    let project = project();
    let composition = project.composition();
    let board = board();
    let key = ReleaseVersion::from(KEY);
    let number = ReleaseNumber::parse(NUMBER).expect("a number");

    // The build starts from the key's papers, on the branch made from the number.
    let started = build::start(&composition, KEY).expect("the build starts");
    assert_eq!(started.branch, BranchName::from(BRANCH));
    assert_eq!(project.remote_ref(BRANCH), started.commit);
    assert_eq!(project.remote_ref(&format!("feature/{KEY}")), None);

    // The plan reads the design's `existing` paths at the number's branch, and files its task.
    let vcs = composition.vcs().expect("the version control");
    let filed = file(
        &project.root,
        composition.manifest(),
        &board,
        vcs.as_ref(),
        TicketId::from(EPIC),
        PLAN.as_bytes(),
        None,
    )
    .expect("the plan is filed");
    assert_eq!(filed.filed.len(), 1);

    // The challenger passes the graph, and the task is done: the release is built, read by its
    // key; its number names no epic.
    let epic = board.epic(TicketId::from(EPIC)).expect("the epic");
    let challenger = Instance {
        role: CHALLENGER_ROLE.into(),
        epic: TicketId::from(EPIC),
        number: 1.into(),
    };
    let hash = PlanGraph::read(&epic, &[]).hash();
    board.report_as(
        TicketId::from(EPIC),
        zaf::fakes::OWN_LOGIN,
        &challenger,
        &format!("pass\n\ngraph sha256:{hash}"),
    );
    for (_, task) in &filed.filed {
        board.close(*task);
    }
    let epics = board.epics().expect("the epics");
    assert!(is_built(&epics, &key));
    assert!(!is_built(&epics, &ReleaseVersion::from(NUMBER)));

    // The release pull request opens for the number, from the number's branch.
    let opened = open_release(&composition, &key, &number, Some(&project.home)).expect("opened");
    assert_eq!(opened.version, Version::new(0, 6, 7));
    assert_eq!(
        opened.released,
        Released::PullRequest(ReleasePullRequest {
            number: PrNumber::from(41),
            link: Some(LINK.to_owned()),
        })
    );
    assert_eq!(
        project.opened(),
        format!(
            "forge open --link -- {BRANCH} Release {NUMBER} The release pull request of {NUMBER}, opened by zaf.\n"
        )
    );
}

/// The end of the manifest the labelled release's base is checked with: `[env]`'s `BUILD` names
/// the release by its number and its key, and the gate runs `line`.
fn gated(line: &str) -> String {
    format!("BUILD = \"{{version}} {{release}}\"\n\n[gate]\nfull = '{line}'\n")
}

#[test]
fn labelled_release_starts_through_its_base_check_on_its_numbers_branch() {
    // The gate passes on the integration branch's tree, which holds `notes.txt`, when it is run
    // for the number and the key.
    let green = format!("test -e notes.txt && test \"$BUILD\" = \"{NUMBER} {KEY}\"");
    let project = project_with(&gated(&green));
    let composition = project.composition();
    let key = ReleaseVersion::from(KEY);
    let number = ReleaseNumber::parse(NUMBER).expect("a number");
    let me = zaf::adapters::process::this().expect("this process");

    // The scheduler's own start, as `zaf spawn --watch` runs it: the papers by the key, the base
    // on the number's branch, through the gate.
    let started = run_start(&composition, &key, Some(&number), &me).expect("the build starts");

    assert_eq!(started.branch, BranchName::from(BRANCH));
    let record = start_record::read(&composition.state_dir()).expect("the start's record");
    assert_eq!(record.version, key);
    assert_eq!(record.end, Some(StartEnd::Up));

    // A red base is refused before a start, by the number the hub gives or by the key, and the
    // command the refusal names takes the key.
    let path = project.root.join(".zaf.toml");
    let manifest = fs::read_to_string(&path).expect("the manifest");
    write(
        &path,
        &manifest.replace(&format!("full = '{green}'"), "full = 'false'"),
    );
    let composition = project.composition();
    for name in [NUMBER, KEY] {
        let why = pre_start_refusal(&composition, name).expect("a red base is refused");
        assert!(why.starts_with("red base:"), "{name}: {why}");
        assert!(why.contains(&format!("the base of {NUMBER};")), "{why}");
        assert!(
            why.contains(&format!("zaf check base --version {KEY} ")),
            "{why}"
        );
    }
}
