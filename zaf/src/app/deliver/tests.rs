use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;
use crate::domain::{ReleaseNumber, ReleaseVersion, TicketId, with_release};
use crate::fakes::FakeBoard;

const VERSION: &str = "0.6.1";
const BRANCH: &str = "feature/0.6.1";

/// Runs git in `dir` with no user config and a test identity, failing the test when it fails; its
/// stdout. CI has no identity of its own, so a commit needs this one.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=zaf test",
            "-c",
            "user.email=test@zaf.invalid",
        ])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(path, text).expect("write");
}

fn executable(path: &Path, text: &str) {
    write(path, text);
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o750)).expect("mode");
}

/// A team's git checkout pushed to the team's bare remote, zaf's own place made from it by
/// `zaf setup --isolated`, the shipped git `store-sync` and `deliver` in zaf's clone, a gate that
/// fails only on a tree holding `broken`, and the integration branch opened in the store.
struct Isolated {
    temp: tempfile::TempDir,
    checkout: PathBuf,
    made: crate::app::isolate::Isolated,
    home: PathBuf,
}

impl Isolated {
    fn new(carry: &[&str]) -> Self {
        let temp = tempfile::tempdir().expect("temp dir");
        let checkout = temp.path().join("project");
        let home = temp.path().join("home");
        std::fs::create_dir_all(&home).expect("home");
        git(temp.path(), &["init", "-q", "--bare", "team.git"]);
        git(temp.path(), &["init", "-q", "-b", "main", "project"]);
        write(&checkout.join("notes.txt"), "one\n");
        git(&checkout, &["add", "notes.txt"]);
        git(&checkout, &["commit", "-q", "-m", "Start the project"]);
        let team = temp.path().join("team.git");
        git(
            &checkout,
            &["remote", "add", "origin", &team.to_string_lossy()],
        );
        git(&checkout, &["push", "-q", "origin", "main"]);
        write(&checkout.join("CLAUDE.md"), "# The team's instructions\n");

        let made = crate::app::isolate::isolate_with_home(&checkout, None, Some(&home))
            .expect("zaf's place is made");
        let source = toml::Value::String(checkout.to_string_lossy().into_owned());
        let carry: Vec<String> = carry
            .iter()
            .map(|path| toml::Value::String((*path).to_owned()).to_string())
            .collect();
        let path = std::env::var("PATH").unwrap_or_default();
        write(
            &made.repo.join(".zaf.toml"),
            &format!(
                "[project]\nname = \"example\"\n\n[board]\nkind = \"local\"\n\n[forge]\nkind = \"local\"\n\n[vcs]\nkind = \"git\"\n\n[gate]\nfull = \"! test -e broken\"\n\n[isolated]\nsource = {source}\ncarry = [{}]\n\n[env]\nPATH = {}\n",
                carry.join(", "),
                toml::Value::String(path),
            ),
        );
        for name in ["store-sync", "deliver"] {
            let file = Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .expect("the crate sits in the repository")
                .join("plugins/teams/actions")
                .join(format!("{name}.git"));
            let text = std::fs::read_to_string(&file).expect("the shipped action");
            executable(
                &made.repo.join(".zaf/actions").join(format!("{name}.git")),
                &text,
            );
        }
        let project = Self {
            temp,
            checkout,
            made,
            home,
        };
        git(&project.made.repo, &["checkout", "-q", "-b", BRANCH]);
        git(&project.made.repo, &["push", "-q", "origin", BRANCH]);
        project
    }

    /// Commits `files` on the integration branch in zaf's clone, ignored ones too, and pushes it
    /// to the store, as the local forge's merges leave it.
    fn land(&self, files: &[(&str, &str)]) {
        let repo = &self.made.repo;
        for (path, text) in files {
            write(&repo.join(path), text);
            git(repo, &["add", "-f", path]);
        }
        git(repo, &["commit", "-q", "-m", "A task lands"]);
        git(repo, &["push", "-q", "origin", BRANCH]);
    }

    /// Commits `path` on the checkout's main and pushes it to the team, so `origin/main` has it.
    fn team_commits(&self, path: &str, text: &str) {
        write(&self.checkout.join(path), text);
        git(&self.checkout, &["add", path]);
        git(&self.checkout, &["commit", "-q", "-m", "The team moves on"]);
        git(&self.checkout, &["push", "-q", "origin", "main"]);
    }

    fn deliver(&self, board: Option<&dyn Board>) -> Result<Delivered, DeliverRefusal> {
        let composition =
            Composition::load_with_home(&self.made.repo, Some(&self.home)).expect("the manifest");
        deliver_asking(&composition, VERSION, &self.home, board)
    }

    /// Every ref of a repository and the commit it is at, one per line.
    fn refs(dir: &Path) -> Vec<String> {
        git(dir, &["for-each-ref", "--format=%(refname) %(objectname)"])
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn store_head(&self) -> String {
        git(
            &self.made.store,
            &["rev-parse", &format!("refs/heads/{BRANCH}")],
        )
        .trim()
        .to_owned()
    }
}

/// A board with one epic of the version, #10, and one of another, #5.
fn board() -> FakeBoard {
    let board = FakeBoard::default();
    board.add_epic(TicketId::from(5), "Another release");
    board.set_body(TicketId::from(5), &with_release("0.6.0", "Older."));
    board.add_epic(TicketId::from(10), "Isolated mode");
    board.set_body(TicketId::from(10), &with_release(VERSION, "Isolated."));
    board
}

#[test]
fn delivery_refuses_a_conflict_with_main() {
    let project = Isolated::new(&[]);
    project.land(&[("notes.txt", "ours\n")]);
    project.team_commits("notes.txt", "theirs\n");
    let before = Isolated::refs(&project.checkout);

    let refused = project.deliver(None).expect_err("a conflict is refused");

    assert_eq!(
        refused,
        DeliverRefusal::Conflict(vec![RepoPath::from("notes.txt")])
    );
    assert_eq!(
        Isolated::refs(&project.checkout),
        before,
        "nothing is delivered"
    );
}

#[test]
fn delivery_refuses_zaf_files_not_carried() {
    let project = Isolated::new(&[".zaf/actions/carried"]);
    let manifest =
        std::fs::read_to_string(project.made.repo.join(".zaf.toml")).expect("the manifest");
    project.land(&[
        ("src/work.txt", "the work\n"),
        (".zaf.toml", &manifest),
        (".zaf/actions/carried", "#!/bin/sh\n"),
        (".zaf/runs/left", "a run\n"),
        ("CLAUDE.md", "# The team's instructions\n"),
        ("docs/.zaf.toml", "not zaf's\n"),
    ]);
    let before = Isolated::refs(&project.checkout);

    let refused = project.deliver(None).expect_err("zaf's files are refused");

    assert_eq!(
        refused,
        DeliverRefusal::ZafFiles(vec![
            RepoPath::from(".zaf.toml"),
            RepoPath::from(".zaf/runs/left"),
            RepoPath::from("CLAUDE.md"),
        ])
    );
    assert_eq!(
        Isolated::refs(&project.checkout),
        before,
        "nothing is delivered"
    );
}

#[test]
fn delivery_refuses_a_failed_gate_on_the_merged_tree() {
    let project = Isolated::new(&[]);
    project.land(&[("src/work.txt", "the work\n")]);
    // The integration branch alone is green; the merged tree holds the team's `broken`.
    project.team_commits("broken", "a break on main\n");
    let before = Isolated::refs(&project.checkout);

    let refused = project.deliver(None).expect_err("a red gate is refused");

    assert_eq!(refused, DeliverRefusal::Gate);
    assert_eq!(Isolated::refs(&project.checkout), before);
}

/// The zaf-files check costs one diff and the gate a full run, so zaf's files are refused before
/// the gate runs: a change that holds both is refused for the files, and no CI checkout is made.
#[test]
fn delivery_refuses_zaf_files_before_it_runs_the_gate() {
    let project = Isolated::new(&[]);
    project.land(&[
        ("src/work.txt", "the work\n"),
        (".zaf/runs/left", "a run\n"),
    ]);
    project.team_commits("broken", "a break on main\n");

    let refused = project.deliver(None).expect_err("refused");

    assert_eq!(
        refused,
        DeliverRefusal::ZafFiles(vec![RepoPath::from(".zaf/runs/left")])
    );
    let composition =
        Composition::load_with_home(&project.made.repo, Some(&project.home)).expect("manifest");
    let checkouts = crate::app::local_ci::checkouts_dir(&composition);
    assert!(!checkouts.exists(), "the gate never ran: {checkouts:?}");
}

#[test]
fn delivery_leaves_one_branch_in_the_checkout() {
    let project = Isolated::new(&[]);
    project.land(&[("src/work.txt", "the work\n")]);
    project.team_commits("other.txt", "the team's own\n");
    let team = project.temp.path().join("team.git");
    let team_before = Isolated::refs(&team);
    let before = Isolated::refs(&project.checkout);

    let delivered = project.deliver(None).expect("delivered");

    let head = project.store_head();
    assert_eq!(
        delivered,
        Delivered {
            branch: BranchName::from(BRANCH),
            head: CommitId::from(head.as_str()),
        }
    );
    let after = Isolated::refs(&project.checkout);
    let added: Vec<&String> = after.iter().filter(|line| !before.contains(line)).collect();
    let gone: Vec<&String> = before.iter().filter(|line| !after.contains(line)).collect();
    assert_eq!(
        added,
        vec![&format!("refs/heads/{BRANCH} {head}")],
        "one branch, at the integration branch's head"
    );
    assert!(gone.is_empty(), "no ref of the checkout moved: {gone:?}");
    assert_eq!(
        Isolated::refs(&team),
        team_before,
        "nothing reaches the team"
    );

    // Again, with nothing new: the same branch, quietly.
    assert_eq!(project.deliver(None).expect("again"), delivered);
}

#[test]
fn delivery_refuses_to_move_the_checkouts_branch_sideways() {
    let project = Isolated::new(&[]);
    project.land(&[("src/work.txt", "the work\n")]);
    project.team_commits("other.txt", "the team's own\n");
    git(&project.checkout, &["branch", BRANCH]);
    let before = Isolated::refs(&project.checkout);

    let refused = project
        .deliver(None)
        .expect_err("a sideways move is refused");

    assert_eq!(refused, DeliverRefusal::NotFastForward);
    assert_eq!(Isolated::refs(&project.checkout), before);
}

#[test]
fn delivery_failure_raises_one_question() {
    let project = Isolated::new(&[]);
    project.land(&[("notes.txt", "ours\n")]);
    project.team_commits("notes.txt", "theirs\n");
    let board = board();

    project.deliver(Some(&board)).expect_err("refused");
    project.deliver(Some(&board)).expect_err("refused again");

    let questions = board.questions().expect("questions");
    assert_eq!(questions.len(), 1, "one question: {questions:?}");
    let question = &questions[0];
    assert_eq!(
        NewQuestion::raised_on(question.body.as_str()),
        Some(TicketId::from(10)),
        "raised on the version's epic"
    );
    let text = question.body.as_str();
    assert!(
        text.contains(&format!("Delivery of {VERSION} stopped"))
            && text.contains("conflict on notes.txt"),
        "the question names what failed: {text}"
    );
}

#[test]
fn a_refused_delivery_waits_while_its_question_is_open() {
    let project = Isolated::new(&[]);
    project.land(&[("notes.txt", "ours\n")]);
    project.team_commits("notes.txt", "theirs\n");
    let board = board();
    board
        .open_question(&NewQuestion {
            on: TicketId::from(10),
            text: "Which lock?".to_owned(),
            door: false,
        })
        .expect("another question");
    assert!(!waits(&board, VERSION), "no delivery has been refused yet");

    project.deliver(Some(&board)).expect_err("refused");

    assert!(waits(&board, VERSION));
    assert!(!waits(&board, "0.6.0"), "another version's delivery");
}

#[test]
fn delivery_of_a_project_not_isolated_is_refused_and_asks_nothing() {
    let project = Isolated::new(&[]);
    write(
        &project.made.repo.join(".zaf.toml"),
        "[project]\nname = \"example\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n[vcs]\nkind = \"git\"\n",
    );
    let board = board();

    let refused = project.deliver(Some(&board)).expect_err("refused");

    assert!(
        matches!(refused, DeliverRefusal::Port(PortError::Rejected(_))),
        "{refused:?}"
    );
    assert!(board.questions().expect("questions").is_empty());
}

/// The scheduler's release step and the hub's watch take [`crate::app::spawn::built::open_release`];
/// `zaf begin` at the built stage takes [`crate::app::build::open_release`], which hands its home
/// to `open_release_with_home`. In isolated mode each delivers, and `release-open` never runs.
#[test]
fn every_release_caller_delivers_in_isolated_mode() {
    use crate::app::build::{Released, open_release_with_home};
    use crate::app::schedule::scheduler::built_line;
    use crate::app::spawn::built;

    let project = Isolated::new(&[]);
    project.land(&[("src/work.txt", "the work\n")]);
    let ran = project.temp.path().join("release-open ran");
    executable(
        &project.made.repo.join(".zaf/actions/release-open"),
        &format!(
            "#!/bin/sh\ntouch '{}'\necho 9\necho https://forge.example/pulls/9\n",
            ran.display()
        ),
    );
    let composition =
        Composition::load_with_home(&project.made.repo, Some(&project.home)).expect("the manifest");
    let delivered = Released::Delivered(Delivered {
        branch: BranchName::from(BRANCH),
        head: CommitId::from(project.store_head().as_str()),
    });

    // The scheduler's loop and the hub's watch.
    let number = crate::domain::ReleaseNumber::parse(VERSION).expect("a number");
    let key = ReleaseVersion::from(VERSION);
    let opened = built::open_release(&composition, &key, &number, Some(&project.home))
        .expect("the scheduler and the hub deliver");
    assert_eq!(opened.released, delivered);
    assert_eq!(
        built_line(&opened.version, &opened.released),
        format!(
            "zaf built {VERSION}: delivered {BRANCH} at {}",
            project.store_head()
        )
    );

    // `zaf begin` at the built stage, again with nothing new: the same branch.
    let begun = open_release_with_home(&composition, &key, &number, &project.home)
        .expect("zaf begin delivers");
    assert_eq!(begun, delivered);

    assert!(!ran.exists(), "release-open never runs in isolated mode");
    let checkout_head = git(
        &project.checkout,
        &["rev-parse", &format!("refs/heads/{BRANCH}")],
    );
    assert_eq!(checkout_head.trim(), project.store_head(), "delivered");
}

#[test]
fn isolated_delivery_takes_the_number_for_its_branch_and_the_key_for_its_folder() {
    const KEY: &str = "019b0000-0000-7000-8000-000000000001";
    let project = Isolated::new(&[]);
    // A release folder that is the version's own, so what is kept out names which text filled it.
    let manifest = project.made.repo.join(".zaf.toml");
    let text = std::fs::read_to_string(&manifest).expect("the manifest");
    write(
        &manifest,
        &format!("{text}\n[release]\nfolder = \"{{version}}\"\n"),
    );
    let key = ReleaseVersion::from(KEY);
    let number = ReleaseNumber::parse(VERSION).expect("a number");
    let board = FakeBoard::default();
    board.add_epic(TicketId::from(5), "Named by the number");
    board.set_body(TicketId::from(5), &with_release(VERSION, "Other."));
    board.add_epic(TicketId::from(10), "Named by the key");
    board.set_body(TicketId::from(10), &with_release(KEY, "Keyed."));
    let composition =
        Composition::load_with_home(&project.made.repo, Some(&project.home)).expect("the manifest");
    let deliver = || release_asking(&composition, &key, &number, &project.home, Some(&board));

    project.land(&[("src/work.txt", "the work\n")]);
    let delivered = deliver().expect("delivered");
    assert_eq!(delivered.branch, BranchName::from(BRANCH), "the number");
    assert_eq!(delivered.head.as_str(), project.store_head());

    let kept = format!("{KEY}/design.md");
    project.land(&[
        (&kept, "a paper\n"),
        (&format!("{VERSION}/notes"), "ours\n"),
    ]);
    assert_eq!(
        deliver().expect_err("the key's folder is zaf's"),
        DeliverRefusal::ZafFiles(vec![RepoPath::from(kept.as_str())])
    );
    assert!(waits(&board, KEY), "asked on the epic that names the key");
    let questions = board.questions().expect("questions");
    assert_eq!(
        NewQuestion::raised_on(questions[0].body.as_str()),
        Some(TicketId::from(10))
    );
}

/// The build's release step in isolated mode (`zaf begin`, the scheduler and the hub all reach
/// it): a labelled release is delivered by [`deliver_release`], the branch by its number and the
/// release folder by its key.
#[test]
fn isolated_labelled_release_is_delivered_by_its_key() {
    use crate::app::build::{BuildError, Released, open_release_with_home};

    const KEY: &str = "019b0000-0000-7000-8000-000000000001";
    let project = Isolated::new(&[]);
    // A release folder that is the version's own, so what is kept out names which text filled it.
    let manifest = project.made.repo.join(".zaf.toml");
    let text = std::fs::read_to_string(&manifest).expect("the manifest");
    write(
        &manifest,
        &format!("{text}\n[release]\nfolder = \"{{version}}\"\n"),
    );
    let composition =
        Composition::load_with_home(&project.made.repo, Some(&project.home)).expect("the manifest");
    let key = ReleaseVersion::from(KEY);
    let number = ReleaseNumber::parse(VERSION).expect("a number");
    let open = || open_release_with_home(&composition, &key, &number, &project.home);

    project.land(&[("src/work.txt", "the work\n")]);
    let delivered = open().expect("delivered");
    assert!(
        matches!(&delivered, Released::Delivered(delivered) if delivered.branch == BranchName::from(BRANCH)),
        "the number's branch: {delivered:?}"
    );

    let kept = format!("{KEY}/design.md");
    project.land(&[
        (&kept, "a paper\n"),
        (&format!("{VERSION}/notes"), "ours\n"),
    ]);
    let refusal = DeliverRefusal::ZafFiles(vec![RepoPath::from(kept.as_str())]);
    assert_eq!(
        open().expect_err("the key's folder is zaf's"),
        BuildError::Refused(format!("nothing was delivered: {refusal}"))
    );
}

#[test]
fn zaf_files_keep_the_release_folder_root_out() {
    let rules = ZafFiles {
        release_root: clean(".teams/releases"),
        copied: Vec::new(),
        carry: vec![clean(".teams/releases/0.6.1/design.md")],
    };
    assert!(rules.forbids(&RepoPath::from(".teams/releases/0.6.0/scope.md")));
    assert!(!rules.forbids(&RepoPath::from(".teams/releases/0.6.1/design.md")));
    assert!(!rules.forbids(&RepoPath::from(".teams/releasesX/a")));
    assert!(rules.forbids(&RepoPath::from("ZAF.toml")));
    assert!(!rules.forbids(&RepoPath::from("src/ZAF.toml")));
}
