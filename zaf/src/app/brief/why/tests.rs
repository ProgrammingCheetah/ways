use super::*;

fn conflicted() -> FailedRun {
    FailedRun {
        phase: ActionName::from("merge"),
        head: Some("3f2a1c0".to_owned()),
        exit: Some(1),
        meaning: Some("conflicted: the base conflicts with the slice".to_owned()),
        checks: Vec::new(),
        asked: Vec::new(),
        output: Some(
            "FAIL merge: exit 1, conflicted, log x\nthe base conflicts with the slice in: notes.txt\n"
                .to_owned(),
        ),
        logs: Vec::new(),
    }
}

#[test]
fn a_failed_merge_names_its_exit_its_meaning_and_what_it_printed() {
    let why = WhyThisRun {
        conflict: None,
        failed: Some(conflicted()),
        rulings: Vec::new(),
    };
    let text = why.render();
    assert!(text.starts_with("## Why this run\n\n"), "{text}");
    assert!(
        text.contains(
            "Phase `merge` failed at 3f2a1c0: exit 1, conflicted: the base conflicts with the slice.\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("```\nFAIL merge: exit 1, conflicted, log x\nthe base conflicts with the slice in: notes.txt\n```"),
        "{text}"
    );
    assert!(
        text.contains("### Rulings since the last model run\n\n— none\n"),
        "{text}"
    );
}

#[test]
fn a_red_check_and_a_ruled_question_are_named() {
    let why = WhyThisRun {
        conflict: None,
        failed: Some(FailedRun {
            phase: ActionName::from("review"),
            head: None,
            exit: None,
            meaning: None,
            checks: vec!["build".to_owned(), "lint".to_owned()],
            asked: vec![TicketId::from(45)],
            output: None,
            logs: Vec::new(),
        }),
        rulings: vec![Ruling {
            question: TicketId::from(45),
            text: "Should the export quote every field?".to_owned(),
            ruling: "Yes: quote every field, and test it.".to_owned(),
        }],
    };
    let text = why.render();
    assert!(
        text.contains("Phase `review` failed with no pull request head.\n"),
        "{text}"
    );
    assert!(text.contains("Failed checks: build, lint.\n"), "{text}");
    assert!(text.contains("Its run raised #45, ruled since"), "{text}");
    assert!(!text.contains("What its run printed last"), "{text}");
    assert!(
        text.contains(
            "#45 Should the export quote every field?\nruling: Yes: quote every field, and test it.\n"
        ),
        "{text}"
    );
}

#[test]
fn nothing_failed_still_carries_the_rulings_and_an_unread_one_says_why() {
    let why = WhyThisRun {
        conflict: None,
        failed: None,
        rulings: Vec::new(),
    };
    assert!(
        why.render().contains("No phase has failed"),
        "{}",
        why.render()
    );
    assert_eq!(
        WhyThisRun::unread("pull request #9: not found"),
        "## Why this run\n\nzaf could not read why this run was started: pull request #9: not found\n\n"
    );
}

fn red_check_section(mergeable: Option<bool>) -> String {
    WhyThisRun {
        conflict: Conflict::of(
            mergeable,
            TicketId::from(443),
            Some("feature/0.5.3".to_owned()),
        ),
        failed: Some(FailedRun {
            phase: ActionName::from("review"),
            head: Some("3f2a1c0".to_owned()),
            exit: None,
            meaning: None,
            checks: vec!["build".to_owned()],
            asked: Vec::new(),
            output: None,
            logs: Vec::new(),
        }),
        rulings: Vec::new(),
    }
    .render()
}

#[test]
fn why_names_conflict_with_base() {
    let text = red_check_section(Some(false));
    assert!(
        text.starts_with(
            "## Why this run\n\nThe pull request does not merge into `feature/0.5.3`: \
             run `zaf do sync-base 443` first.\n\nPhase `review` failed at 3f2a1c0.\n"
        ),
        "{text}"
    );
}

#[test]
fn why_unchanged_when_mergeable() {
    let text = red_check_section(Some(true));
    assert!(
        text.starts_with("## Why this run\n\nPhase `review` failed at 3f2a1c0.\n"),
        "{text}"
    );
    assert!(!text.contains("sync-base"), "{text}");
}

#[test]
fn why_unchanged_when_mergeable_unknown() {
    let text = red_check_section(None);
    assert_eq!(text, red_check_section(Some(true)));
    assert!(!text.contains("sync-base"), "{text}");
}

/// A project on disk with a task whose pull request has a red check `ci`, read through
/// `why_this_run`.
mod scene {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::app::schedule::record;
    use crate::domain::schedule::HeadEnd;
    use crate::domain::{
        CheckName, CommitId, InstanceNumber, RulingRecord, TaskSize, Ticket, TicketState,
    };
    use crate::fakes::{FakeBoard, FakeForge, PrRequest};
    use crate::manifest::Manifest;
    use crate::ports::{
        BaseName, Board, Check, CheckBucket, CheckLink, CheckLog, CheckRun, CheckState, Holder,
        JobId, NewQuestion, SliceName,
    };

    const MANIFEST: &str = "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"github-issues\"\n\
                            repo = \"example/bookshelf-board\"\n\n[phases]\n\
                            Task = [\"implement\", \"ci\", \"merge\"]\n";
    const TASK: u64 = 7;
    const EPIC: u64 = 2;

    fn time(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    fn write(file: &Path, text: &str) {
        fs::create_dir_all(file.parent().expect("parent")).expect("mkdir");
        fs::write(file, text).expect("write");
    }

    pub struct Scene {
        _dir: tempfile::TempDir,
        root: PathBuf,
        home: PathBuf,
        pub state_dir: PathBuf,
        board: FakeBoard,
        forge: FakeForge,
        manifest: Manifest,
    }

    impl Scene {
        pub fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let root = fs::canonicalize(dir.path())
                .expect("real path")
                .join("project");
            let home = root.parent().expect("parent").join("home");
            fs::create_dir_all(&home).expect("home");
            let board = FakeBoard::default();
            board.add_challenged_epic(TicketId::from(EPIC), "Issue 2");
            board.add_ticket(Ticket {
                id: TicketId::from(TASK),
                epic: Some(TicketId::from(EPIC)),
                title: "Issue 7".into(),
                body: "Goal: do it\nOwned paths: src/\nInterfaces: none\nDesign pages: none\n\
                       Acceptance:\n  - it works\nTests: it_works\nSecurity trigger: no\n\
                       Model: sonnet\nSize: S\nBlocked by: —\n"
                    .into(),
                state: Some(TicketState::Claimed),
                url: "".into(),
                kind: None,
            });
            let scene = Self {
                state_dir: root.join(".zaf"),
                _dir: dir,
                root,
                home,
                board,
                forge: FakeForge::default(),
                manifest: MANIFEST.parse().expect("manifest parses"),
            };
            for (name, kind, ends, on_fail) in [
                ("implement", "model", "pr-open", ""),
                ("ci", "wait", "ci-done", "# zaf on-fail: fix\n"),
                ("fix", "model", "exit", ""),
                ("merge", "zaf", "merged", ""),
            ] {
                let file = scene.root.join(".zaf/actions").join(name);
                write(
                    &file,
                    &format!(
                        "#!/bin/sh\n# zaf description: {name}\n# zaf 1: failed\n\
                         # zaf kind: {kind}\n# zaf ends: {ends}\n{on_fail}exit 0\n"
                    ),
                );
                fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("chmod");
            }
            scene
        }

        /// The task's pull request, recorded, changing a file, with its check `ci` red.
        pub fn red_pr(&self, link: &str) {
            let pr = self
                .forge
                .open_pr(&PrRequest {
                    slice: SliceName::from("slice-7"),
                    base: BaseName::from("base"),
                    title: "Title".to_owned(),
                    body: String::new(),
                })
                .expect("open pr");
            self.forge.set_head(pr, Some("h1")).expect("head");
            self.forge.set_opened_at(pr, time(5)).expect("opened");
            self.forge
                .set_changed_files(pr, &["src/lib.rs"])
                .expect("files");
            self.forge
                .set_checks(
                    pr,
                    vec![Check {
                        name: CheckName::from("ci"),
                        state: CheckState::Failed,
                        finished_at: Some(time(30)),
                    }],
                )
                .expect("checks");
            self.forge
                .set_check_runs(
                    pr,
                    vec![CheckRun {
                        bucket: CheckBucket::Fail,
                        name: CheckName::from("ci"),
                        link: Some(CheckLink::from(link)),
                    }],
                )
                .expect("runs");
            write(&self.root.join(".zaf/slices/7.pr"), &pr.get().to_string());
        }

        /// An ended run of `action` that started at `at`, as instance `number`; with `brief`, the
        /// brief it built is in its instance's folder under `runs`.
        pub fn ended_run(&self, action: &str, number: u32, at: u64, brief: bool) {
            let action = ActionName::from(action);
            let instance = Instance {
                role: action.to_string().into(),
                epic: TicketId::from(EPIC),
                number: InstanceNumber::from(number),
            };
            let old = CommitId::from("h0");
            let folder = record::open(
                &self.state_dir.join(record::PHASES_DIR),
                &record::Opening {
                    task: TicketId::from(TASK),
                    action: &action,
                    head: Some(&old),
                    size: TaskSize::S,
                    instance: &instance,
                    inline: None,
                },
            )
            .expect("opened");
            record::end(&folder, 0, &HeadEnd::Left(Some(old.clone())), &|| {}).expect("ended");
            fs::File::options()
                .write(true)
                .open(folder.join(record::TASK_FILE))
                .expect("task file")
                .set_modified(time(at))
                .expect("started at");
            if brief {
                write(
                    &self
                        .state_dir
                        .join("runs")
                        .join(Instance::slug_of(&instance.to_string()))
                        .join("brief-7.md"),
                    "# Brief\n",
                );
            }
        }

        /// A question on the task, ruled and closed at `at`.
        pub fn ruled_question(&self, number: u64, at: u64) {
            let asked = NewQuestion {
                on: TicketId::from(TASK),
                text: "Which way?".to_owned(),
                door: false,
            };
            self.board.add_question(Ticket {
                id: TicketId::from(number),
                epic: None,
                title: asked.title().into(),
                body: asked.body().into(),
                state: None,
                url: "".into(),
                kind: None,
            });
            self.board
                .record_ruling(TicketId::from(number), &RulingRecord::engineer("That way."))
                .expect("ruled");
            self.board.close_at(TicketId::from(number), time(at));
        }

        pub fn why(&self, run_dir: &Path) -> WhyThisRun {
            let ports = Ports {
                board: &self.board,
                forge: &self.forge,
                ci_filter: None,
                manifest: &self.manifest,
                root: &self.root,
                home: &self.home,
                state_dir: &self.state_dir,
                alive: &|_: &Holder| false,
                version: None,
                now: time(100),
                vcs: None,
            };
            why_this_run(&ports, TicketId::from(TASK), run_dir).expect("the ticket reads")
        }

        pub fn set_log(&self, link: &str, log: CheckLog) {
            self.forge.set_check_log(CheckLink::from(link), log);
        }

        pub fn failed_log(&self, link: &str, lines: &str) {
            self.set_log(
                link,
                CheckLog::Failed {
                    job: JobId::from("77"),
                    lines: lines.to_owned(),
                },
            );
        }
    }

    pub use crate::ports::CheckLog as Log;
}

#[test]
fn fix_brief_carries_the_failed_checks_log() {
    let scene = scene::Scene::new();
    scene.red_pr("https://ci.example.com/jobs/77");
    scene.failed_log(
        "https://ci.example.com/jobs/77",
        "error[E0308]: mismatched types\n",
    );
    let run_dir = scene.state_dir.join("runs/fix-instance-2-on-2");

    let why = scene.why(&run_dir);

    let file = run_dir.join("ci-log-7-1.txt");
    let failed = why.failed.as_ref().expect("the phase failed");
    assert_eq!(
        failed.logs,
        vec![CheckLogFile {
            check: "ci".to_owned(),
            file: Ok(file.clone()),
        }]
    );
    let log = std::fs::read_to_string(&file).expect("the log is in the run folder");
    assert!(log.contains("error[E0308]: mismatched types"), "{log}");
    let text = why.render();
    assert!(
        text.contains(&format!("The log of `ci` is in {}.\n", file.display())),
        "{text}"
    );
}

#[test]
fn a_check_whose_link_names_no_job_gets_no_log_file() {
    let scene = scene::Scene::new();
    scene.red_pr("https://ci.example.com/builds/5");
    scene.set_log("https://ci.example.com/builds/5", scene::Log::NoJob);
    let run_dir = scene.state_dir.join("runs/fix-instance-2-on-2");

    let why = scene.why(&run_dir);

    assert!(why.failed.expect("failed").logs.is_empty());
    assert!(!run_dir.exists());
}

#[test]
fn fix_brief_carries_a_ruling_made_before_a_rerun_only_fix() {
    let scene = scene::Scene::new();
    scene.red_pr("https://ci.example.com/jobs/77");
    // The programmer's run built a brief at 10; the ruling came at 20; the fix that followed only
    // ran `ci-rerun` (no brief) at 30, and CI is red again.
    scene.ended_run("implement", 1, 10, true);
    scene.ruled_question(50, 20);
    scene.ended_run("fix", 2, 30, false);

    let why = scene.why(&scene.state_dir.join("runs/fix-instance-3-on-2"));

    let ruled: Vec<TicketId> = why.rulings.iter().map(|ruling| ruling.question).collect();
    assert_eq!(ruled, vec![TicketId::from(50)]);
}

#[test]
fn a_ruling_made_before_a_fix_that_built_a_brief_is_not_carried_again() {
    let scene = scene::Scene::new();
    scene.red_pr("https://ci.example.com/jobs/77");
    scene.ended_run("implement", 1, 10, true);
    scene.ruled_question(50, 20);
    scene.ended_run("fix", 2, 30, true);

    let why = scene.why(&scene.state_dir.join("runs/fix-instance-3-on-2"));

    assert!(why.rulings.is_empty(), "{:?}", why.rulings);
}
