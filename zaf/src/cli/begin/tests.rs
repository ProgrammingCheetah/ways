use super::*;

fn plain() -> Screen {
    Screen {
        colour: false,
        live: false,
        rows: 24,
        columns: 80,
    }
}

const FILE: &str = ".zaf/releases/0.1.0/objectives.md";

#[test]
fn begin_takes_a_release_by_its_label() {
    let key = "019b2f00-0000-7000-8000-000000000001";
    let find = |name: &str| match name {
        "Steadier build" => Ok(Release {
            key: crate::domain::ReleaseVersion::from(key),
            id: crate::domain::ReleaseId::parse(key),
            label: crate::domain::Label::parse("Steadier build").ok(),
            number: None,
            made: None,
            released_at: None,
            state: crate::domain::VersionState::Active,
        }),
        other => Err(ResolveError::NoSuchRelease(other.to_owned())),
    };

    let taken = begun_version("Steadier build", Terminal::Present, find);
    let refused = begun_version("Nightly", Terminal::Present, find);

    // Its key to go on with, and the release as the screens show it (0.6.6 D9).
    assert_eq!(taken, Ok((key.to_owned(), "Steadier build".to_owned())));
    assert_eq!(
        refused,
        Err(ResolveError::NoSuchRelease("Nightly".to_owned()))
    );
}

#[test]
fn closing_the_window_ends_everything_in_the_box() {
    use std::os::unix::process::CommandExt;
    // A session that starts a child of its own, in a group of its own, as a box's command does.
    let mut session = std::process::Command::new("/bin/sh");
    session
        .arg("-c")
        .arg("sleep 600 & echo $! ; wait")
        .stdout(std::process::Stdio::piped())
        .process_group(0);
    let mut session = session.spawn().expect("the session starts");
    let mut line = String::new();
    io::BufRead::read_line(
        &mut io::BufReader::new(session.stdout.take().expect("piped")),
        &mut line,
    )
    .expect("the child's pid");
    let child: i32 = line.trim().parse().expect("a pid");
    let alive = |pid: i32| {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        !stat.is_empty() && !stat.contains(") Z ")
    };
    assert!(alive(child), "the box holds a process");
    end_box(session.id());
    session.wait().expect("the session ended");
    let from = std::time::Instant::now();
    while alive(child) && from.elapsed() < std::time::Duration::from_secs(5) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!alive(child), "nothing is left in the box");
}

#[test]
fn begin_draws_five_stages_at_objectives() {
    let text = stages_text(&plain(), "0.1.0", 1);
    let expected = "
Release 0.1.0 goes through 5 stages. You are at the second:

  ✓ 1. Understanding you say what you want; Claude asks until it knows, and writes down the Deliverables; you sign
  ▸ 2. Objectives    you say what 0.1.0 is for; Claude asks, writes it down, you sign
    3. Design        Claude drafts how to build it; you answer its questions, you sign
    4. Epics         the design becomes epics of tickets; you sign each epic
    5. Build         zaf builds the signed tickets; you watch, and answer when asked
";
    assert_eq!(text, expected);
    assert!(!text.contains('\x1b'));
}

/// 0.6.6 D9: the stages name a labelled release by its label, never its key.
#[test]
fn begin_names_a_labelled_release_in_its_stages() {
    let text = stages_text(&plain(), "Steadier build", 1);
    assert!(
        text.contains("Release Steadier build goes through 5 stages."),
        "{text}"
    );
    assert!(
        text.contains("you say what Steadier build is for;"),
        "{text}"
    );
    let key = "019b2f00-0000-7000-8000-000000000001";
    let epics = epics_stage_text(&plain(), key, "Steadier build", 3, &two_epics());
    assert!(
        epics.starts_with("\nRelease Steadier build goes"),
        "{epics}"
    );
    assert!(
        epics.contains(&format!("zaf spawn --watch --version {key}")),
        "the command names the key: {epics}"
    );
}

#[test]
fn begin_marks_objectives_done_at_design() {
    let text = stages_text(&plain(), "0.1.0", 2);
    assert!(text.contains("You are at the third:"), "{text}");
    assert!(text.contains("  ✓ 2. Objectives "), "{text}");
    assert!(text.contains("  ▸ 3. Design "), "{text}");
    assert!(text.contains("    4. Epics "), "{text}");
}

#[test]
fn begin_stage_index_follows_the_stage_and_a_named_phase() {
    assert_eq!(stage_index(true, Some(Stage::Design), Phase::Design), 2);
    assert_eq!(
        stage_index(true, Some(Stage::Objectives), Phase::Objectives),
        1
    );
    assert_eq!(
        stage_index(true, Some(Stage::Objectives), Phase::Understanding),
        0
    );
    // A phase named by hand opens whatever stage the board reports.
    assert_eq!(stage_index(false, Some(Stage::Build), Phase::Objectives), 1);
    assert_eq!(
        stage_index(false, Some(Stage::Build), Phase::Understanding),
        0
    );
    assert_eq!(stage_index(true, None, Phase::Design), 2);
}

#[test]
fn begin_coloured_screen_paints_the_stage_marks() {
    let screen = Screen {
        colour: true,
        ..plain()
    };
    let text = stages_text(&screen, "0.1.0", 1);
    assert!(text.contains("\x1b[32m✓\x1b[0m"), "{text:?}");
    assert!(text.contains("\x1b[1;36m▸\x1b[0m"), "{text:?}");
}

#[test]
fn begin_preface_names_the_session_and_how_to_leave_it() {
    let text = preface_text(&plain(), Phase::Objectives);
    assert!(
        text.contains("zaf now opens Claude Code for the objectives interview."),
        "{text}"
    );
    assert!(
        text.contains(
            "Answer in your own words. Leave Claude (/exit) when the file says what you mean."
        ),
        "{text}"
    );
}

#[test]
fn begin_open_no_changes_nothing() {
    let mut out = Vec::new();
    let opened = open_it(&plain(), "0.1.0", &mut "n\n".as_bytes(), &mut out).expect("write");
    assert!(!opened);
    let out = String::from_utf8(out).expect("utf8");
    assert_eq!(
        out,
        "Open it? [Y/n] \nNothing changed. Run zaf begin --version 0.1.0 when you are ready.\n"
    );
}

#[test]
fn begin_open_goes_on_at_enter() {
    let mut out = Vec::new();
    assert!(open_it(&plain(), "0.1.0", &mut "\n".as_bytes(), &mut out).expect("write"));
}

#[test]
fn begin_prints_written_then_asks_sign() {
    let mut out = Vec::new();
    let yes = sign_it(&plain(), FILE, &mut "y\n".as_bytes(), &mut out).expect("write");
    assert!(yes);
    let out = String::from_utf8(out).expect("utf8");
    assert_eq!(
        out,
        format!(
            "\n  ✓ {FILE} written\nSign it? It says what you mean, and an edit later unsigns it. [Y/n] "
        )
    );
    assert_eq!(signed_text(&plain(), FILE), format!("  ✓ {FILE} signed"));
}

#[test]
fn sign_question_is_yes_by_default_on_screen() {
    for yes in ["\n", "y\n", "yes\n"] {
        let mut out = Vec::new();
        assert!(
            sign_it(&plain(), FILE, &mut yes.as_bytes(), &mut out).expect("write"),
            "{yes:?}"
        );
        assert!(
            String::from_utf8(out).expect("utf8").ends_with("[Y/n] "),
            "{yes:?}"
        );
    }
    for no in ["n\n", "nope\n", ""] {
        let mut out = Vec::new();
        assert!(
            !sign_it(&plain(), FILE, &mut no.as_bytes(), &mut out).expect("write"),
            "{no:?}"
        );
    }
}

#[test]
fn sign_question_other_answers_ask_again_on_screen() {
    let mut out = Vec::new();
    assert!(sign_it(&plain(), FILE, &mut "q\ny\n".as_bytes(), &mut out).expect("write"));
    let out = String::from_utf8(out).expect("utf8");
    assert_eq!(out.matches("[Y/n] ").count(), 2, "{out}");
}

#[test]
fn begin_sign_no_says_not_signed() {
    let mut out = Vec::new();
    assert!(!sign_it(&plain(), FILE, &mut "n\n".as_bytes(), &mut out).expect("write"));
    assert_eq!(
        not_signed_text(&plain(), "0.1.0"),
        "\nNot signed. Run zaf begin --version 0.1.0 to open it again.\n"
    );
}

fn to_sign(number: u64, title: &str, total: usize, unsigned: bool) -> EpicToSign {
    EpicToSign {
        epic: crate::app::epic::EpicLine {
            number: number.into(),
            title: title.into(),
            stage: if unsigned {
                crate::domain::EpicStage::Unsigned
            } else {
                crate::domain::EpicStage::Signed
            },
            done: 0,
            total,
            signature_void: false,
        },
        unsigned,
    }
}

fn two_epics() -> Vec<EpicToSign> {
    vec![
        to_sign(12, "Accounts: sign up and sign in", 6, false),
        to_sign(13, "Profile page", 0, true),
    ]
}

#[test]
fn begin_epics_stage_cleans_titles() {
    let epics = [to_sign(12, "A\x1b[2J\x1b]52;c;aGk=\x07B\u{9b}C", 6, true)];
    let text = epics_stage_text(&plain(), "0.1.0", "0.1.0", 2, &epics);
    assert!(text.contains("A [2J ]52;c;aGk= B C"), "{text:?}");
    assert!(
        !text.chars().any(|c| c.is_control() && c != '\n'),
        "{text:?}"
    );
}

#[test]
fn begin_epics_stage_lists_read_and_sign() {
    let text = epics_stage_text(&plain(), "0.1.0", "0.1.0", 3, &two_epics());
    assert!(text.contains("  ✓ 2. Objectives "), "{text}");
    assert!(text.contains("  ▸ 4. Epics "), "{text}");
    assert!(
        text.contains("The design became 2 epics. Read each, then sign it to let zaf build it:"),
        "{text}"
    );
    assert!(
        text.contains("  12   Accounts: sign up and sign in"),
        "{text}"
    );
    assert!(text.contains("6 tickets"), "{text}");
    assert!(
        text.contains("       read zaf epic show 12   signed\n"),
        "{text}"
    );
    assert!(
        text.contains("       read zaf epic show 13   sign zaf epic sign 13\n"),
        "{text}"
    );
    assert!(!text.contains('\x1b'));
}

#[test]
fn begin_epics_stage_notes_unsigned_epic() {
    let text = epics_stage_text(&plain(), "0.1.0", "0.1.0", 2, &two_epics());
    assert!(text.contains("  13   Profile page"), "{text}");
    assert!(
        text.contains("zaf plans its tickets once you sign it"),
        "{text}"
    );
    assert_eq!(text.matches("plans its tickets").count(), 1, "{text}");
    assert!(!text.contains("sign zaf epic sign 12"), "{text}");
}

#[test]
fn begin_epics_stage_ends_with_spawn_line() {
    let text = epics_stage_text(&plain(), "0.1.0", "0.1.0", 2, &two_epics());
    assert!(
        text.ends_with(
            "\nOnce they are signed, start the build:\n\n  zaf spawn --watch --version 0.1.0   leave it running; zaf hub shows it live\n\n"
        ),
        "{text}"
    );
}

#[test]
fn begin_epics_stage_json_unchanged() {
    let value = nothing_due_json("0.1.0", &two_epics());
    assert_eq!(value["version"], "0.1.0");
    assert_eq!(value["due"], "nothing");
    let first = value["epics"][0].as_object().expect("an epic object");
    let mut keys: Vec<&str> = first.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "done",
            "number",
            "signature_void",
            "stage",
            "title",
            "total",
            "unsigned"
        ]
    );
}

#[test]
fn begin_end_names_new_release() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = built_stage(
        &plain(),
        "0.5.2",
        || {
            Ok(Released::PullRequest(ReleasePullRequest {
                number: crate::ports::PrNumber::from(77),
                link: Some("https://forge.example/pulls/77".to_owned()),
            }))
        },
        &mut out,
        &mut err,
    );
    assert_eq!(code, OK);
    assert!(err.is_empty());
    let out = String::from_utf8(out).expect("utf8");
    for mark in [
        "  ✓ 1. Understanding",
        "  ✓ 2. Objectives",
        "  ✓ 3. Design",
        "  ✓ 4. Epics",
        "  ✓ 5. Build",
    ] {
        assert!(out.contains(mark), "{out}");
    }
    assert!(!out.contains('▸'), "{out}");
    assert!(
        out.contains("Release pull request #77 https://forge.example/pulls/77"),
        "{out}"
    );
    assert!(
        out.contains("Next release: New Release (N in the chair, or zaf release new)"),
        "{out}"
    );
    assert!(!out.contains("zaf begin --version"), "{out}");
    assert!(!out.contains('\x1b'));
}

#[test]
fn begin_built_stage_refused_release_open() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = built_stage(
        &plain(),
        "0.5.2",
        || {
            Err(BuildError::Refused(
                "feature/0.5.2 is not on the remote origin".to_owned(),
            ))
        },
        &mut out,
        &mut err,
    );
    assert_eq!(code, REFUSED);
    let err = String::from_utf8(err).expect("utf8");
    assert_eq!(
        err,
        "zaf begin: feature/0.5.2 is not on the remote origin\n"
    );
    let out = String::from_utf8(out).expect("utf8");
    assert!(!out.contains("New Release"), "{out}");
}

#[test]
fn begin_built_stage_backend_failure_exits_2() {
    let mut err = Vec::new();
    let code = built_stage(
        &plain(),
        "0.5.2",
        || Err(BuildError::Backend("FAIL release-open".to_owned())),
        &mut Vec::new(),
        &mut err,
    );
    assert_eq!(code, BACKEND);
    assert_eq!(
        String::from_utf8(err).expect("utf8"),
        "zaf begin: FAIL release-open\n"
    );
}

#[test]
fn end_screen_says_which_release_it_waits_for() {
    const MANIFEST: &str = "[project]\nname = \"example\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n[vcs]\nkind = \"jj\"\n\n[release]\ntag = \"v{version}\"\n";
    const LOWER: &str = "01a3185c-5000-7bab-abab-abababababab";
    const OWN: &str = "01a3185c-5001-7bab-abab-abababababab";
    const SENTENCE: &str = "0.6.7 waits for 0.6.6 Labels first to ship or be archived";

    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("repo");
    std::fs::create_dir_all(&root).expect("root");
    std::fs::write(root.join(".zaf.toml"), MANIFEST).expect("manifest");
    let composition =
        Composition::load_with_home(&root, Some(&temp.path().join("home"))).expect("the manifest");
    for (key, number, label) in [(LOWER, "0.6.6", "Labels first"), (OWN, "0.6.7", "Next")] {
        let folder = ReleaseFolder::of(&root, composition.manifest(), key);
        folder.ensure().expect("folder");
        std::fs::write(
            folder.path().join("release.toml"),
            format!("label = \"{label}\"\nnumber = \"{number}\"\n"),
        )
        .expect("release.toml");
    }

    // `zaf begin` at the built stage, by the key.
    let mut err = Vec::new();
    let code = built_stage(
        &plain(),
        OWN,
        || {
            built::ship_order(&composition, OWN)?;
            panic!("a release that waits is not opened")
        },
        &mut Vec::new(),
        &mut err,
    );
    assert_eq!(code, REFUSED);
    assert_eq!(
        String::from_utf8(err).expect("utf8"),
        format!("zaf begin: {SENTENCE}\n")
    );

    // The scheduler's release step, by the number.
    let number = crate::domain::ReleaseNumber::parse("0.6.7").expect("a number");
    assert_eq!(
        built::open_release(
            &composition,
            &crate::domain::ReleaseVersion::from(OWN),
            &number,
            None
        )
        .expect_err("waits"),
        SENTENCE
    );

    // The lower one archived: nothing holds it any more.
    std::fs::write(
        crate::app::release::versions_file(&root, composition.manifest()),
        format!("[\"{LOWER}\"]\nstate = \"archived\"\nat = 2026-12-01T00:00:00Z\n"),
    )
    .expect("versions file");
    built::ship_order(&composition, OWN).expect("out of the way");
}

#[test]
fn begin_draws_five_stages_with_understanding_first() {
    let text = stages_text(&plain(), "0.1.0", 0);
    let line = "you say what you want; Claude asks until it knows, and writes down the Deliverables; you sign";
    assert!(
        text.contains("goes through 5 stages. You are at the first:"),
        "{text}"
    );
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| line.starts_with("  ") && line.contains(". "))
        .collect();
    assert_eq!(lines.len(), 5, "{text}");
    assert!(lines[0].starts_with("  ▸ 1. Understanding"), "{text}");
    assert!(lines[0].ends_with(line), "{text}");
    assert!(lines[1].starts_with("    2. Objectives"), "{text}");
    assert!(lines[4].starts_with("    5. Build"), "{text}");
}

#[test]
fn begin_refuses_an_archived_version() {
    let version = crate::app::chair::ReleaseVersion::from("0.5.5");
    let archived = crate::domain::StateAnswers {
        shown: crate::domain::Shown::Always,
        may_start_work: false,
        may_ask: false,
        is_final: true,
    };

    let why = crate::app::versions::start_refusal(archived, &version).expect("refused");

    assert!(why.contains("0.5.5") && why.contains("archived"), "{why}");
}

/// A machine that records what it was asked to start detached.
#[derive(Default)]
struct Detaching {
    launched: std::sync::Mutex<Vec<crate::app::spawn::scheduler::Launch>>,
}

impl Processes for Detaching {
    fn program(&self) -> Result<std::path::PathBuf, String> {
        Ok(std::path::PathBuf::from("/usr/local/bin/zaf"))
    }

    fn scheduler(&self, _state_dir: &Path) -> Option<crate::app::schedule::lock::Holding> {
        None
    }

    fn terminate(&self, _holder: &crate::ports::Holder) {}

    fn detach(&self, launch: &crate::app::spawn::scheduler::Launch) -> Result<u32, String> {
        self.launched
            .lock()
            .expect("not poisoned")
            .push(launch.clone());
        Ok(5150)
    }

    fn ask_tick(
        &self,
        _state_dir: &Path,
    ) -> Result<Option<crate::app::schedule::lock::Holding>, String> {
        Ok(None)
    }
}

#[test]
fn begin_starts_the_build_in_its_own_process() {
    let root = tempfile::tempdir().expect("root");
    let machine = Detaching::default();
    let mut followed = Vec::new();

    let code = start_detached_build(root.path(), "0.6.5", &machine, &mut |pid| {
        followed.push(pid);
        OK
    });

    assert_eq!(code, OK);
    assert_eq!(
        followed,
        [5150],
        "the launched process's record is followed"
    );
    let launched = machine.launched.lock().expect("not poisoned");
    let [launch] = launched.as_slice() else {
        panic!("one detached launch: {launched:?}");
    };
    assert_eq!(launch.args, ["spawn", "--watch", "--version", "0.6.5"]);
}

/// `zaf begin` at the built stage resolves the release it was given and opens it with its number,
/// from its key's folder: a labelled release is not refused by `release-open` for naming its key.
#[test]
fn begin_built_stage_opens_a_labelled_release_by_its_number() {
    use std::os::unix::fs::PermissionsExt;

    const MANIFEST: &str = "[project]\nname = \"example\"\n\n[board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n[vcs]\nkind = \"jj\"\n";
    const KEY: &str = "01a3185c-5001-7bab-abab-abababababab";
    // As the shipped action, it refuses an argument that is not `ZAF_VERSION`.
    const ACTION: &str = "#!/bin/sh\n# zaf description: a stub\n# zaf 1: refused\n# zaf 2: failed\n# zaf mode: 750\n[ \"$1\" = \"$ZAF_VERSION\" ] || { echo \"version $1 is not ZAF_VERSION $ZAF_VERSION\"; exit 1; }\nprintf '%s\\n' \"$1\" \"$ZAF_RELEASE\" \"$ZAF_RELEASE_DIR\" >\"$ZAF_ROOT/ran\"\necho 41\necho https://forge.example/pulls/41\n";

    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("repo");
    let home = temp.path().join("home");
    let action = root.join(".zaf/actions/release-open");
    std::fs::create_dir_all(action.parent().expect("parent")).expect("actions");
    std::fs::create_dir_all(&home).expect("home");
    std::fs::write(root.join(".zaf.toml"), MANIFEST).expect("manifest");
    std::fs::write(&action, ACTION).expect("action");
    std::fs::set_permissions(&action, std::fs::Permissions::from_mode(0o750)).expect("mode");
    let composition = Composition::load_with_home(&root, Some(&home)).expect("the manifest");
    let folder = ReleaseFolder::of(&root, composition.manifest(), KEY);
    folder.ensure().expect("folder");
    std::fs::write(
        folder.path().join("release.toml"),
        "label = \"Next\"\nnumber = \"0.6.7\"\n",
    )
    .expect("release.toml");

    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = built_stage(
        &plain(),
        KEY,
        || open_built(&composition, KEY),
        &mut out,
        &mut err,
    );

    assert_eq!(code, OK, "{}", String::from_utf8_lossy(&err));
    let out = String::from_utf8(out).expect("utf8");
    assert!(
        out.contains("Release pull request #41 https://forge.example/pulls/41"),
        "{out}"
    );
    assert_eq!(
        std::fs::read_to_string(root.join("ran")).expect("ran"),
        format!("0.6.7\n{KEY}\n{}\n", folder.path().display())
    );
}
