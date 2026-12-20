use std::fs;

use super::*;
use crate::domain::{Instance, QuestionText, Ticket, TicketState};
use crate::fakes::FakeBoard;

fn ticket(number: u64) -> TicketId {
    TicketId::from(number)
}

/// A Bookkeeper run on epic #10, its folder under a temporary state folder, the board the run
/// answers from, with epic #10 signed and task #11 under it.
struct Scene {
    board: FakeBoard,
    state: tempfile::TempDir,
    run: InstanceName,
}

impl Scene {
    /// The scene, its run's `batch` holding `batch`; every question is raised by [`raise`].
    fn new(batch: &str) -> Self {
        let state = tempfile::tempdir().expect("tempdir");
        let run = InstanceName::from("bookkeeper instance 1 on #10");
        let dir = state
            .path()
            .join("runs")
            .join("bookkeeper-instance-1-on-10");
        fs::create_dir_all(&dir).expect("the run folder");
        fs::write(dir.join(BATCH_FILE), batch).expect("the batch");
        let board = FakeBoard::default();
        board.add_signed_epic(ticket(10), "The rulings cache");
        board.add_ticket(Ticket {
            id: ticket(11),
            epic: Some(ticket(10)),
            title: "Read the cache".into(),
            body: "a task".into(),
            state: Some(TicketState::Question),
            url: "".into(),
            kind: None,
        });
        Self { board, state, run }
    }

    /// Raises a question on task #11, and returns its number.
    fn raise(&self, text: &str) -> TicketId {
        self.board
            .open_question(&NewQuestion {
                on: ticket(11),
                text: text.to_owned(),
                door: false,
            })
            .expect("raised")
    }

    /// The questions the board shows ruled, as the rulings cache would list them.
    fn ruled(&self) -> Vec<RuledQuestion> {
        (12..30)
            .map(ticket)
            .filter_map(|question| {
                let (_, text) = self.board.question(question)?;
                let text = text?;
                Some(RuledQuestion {
                    question,
                    raised_on: Some(ticket(11)),
                    asked: QuestionText::from(""),
                    ruling: RulingRecord {
                        text: RulingText::from(text),
                        by: self.board.ruled_by(question)?,
                        replan: None,
                    },
                    at: None,
                })
            })
            .collect()
    }

    fn file(&self, set: &str) -> Result<AnswersFiled, FileRefusal> {
        file_run(
            &self.board,
            self.state.path(),
            &self.ruled(),
            &self.run,
            set,
        )
    }

    fn check(&self, set: &str) -> Result<(), FileRefusal> {
        check_run(
            &self.board,
            self.state.path(),
            &self.ruled(),
            &self.run,
            set,
        )
    }
}

/// The refusal lines of `outcome`, as `zaf bookkeeper file` prints them.
fn lines<T: std::fmt::Debug>(outcome: Result<T, FileRefusal>) -> Vec<String> {
    match outcome {
        Err(FileRefusal::Refused(refusals)) => refusals
            .iter()
            .map(|refusal| match refusal.question {
                Some(question) => format!("{question}: {}", refusal.why.as_str()),
                None => refusal.why.as_str().to_owned(),
            })
            .collect(),
        other => panic!("not a refusal: {other:?}"),
    }
}

fn rule(question: TicketId, text: &str) -> String {
    format!(
        "[[entry]]\nquestion = {}\nrule = \"{text}\"\n",
        question.get()
    )
}

fn escalate(question: TicketId, reason: &str, recommend: &str) -> String {
    format!(
        "[[entry]]\nquestion = {}\nescalate = \"{reason}\"\nrecommend = \"{recommend}\"\n",
        question.get()
    )
}

#[test]
fn bookkeeper_file_files_each_ruling_with_the_bookkeepers_mark() {
    let scene = Scene::new("12\n13\n");
    let (first, second) = (scene.raise("Which lock?"), scene.raise("Where?"));
    let set = format!(
        "[[entry]]\nquestion = {first_n}\nrule = \"Go on as filed.\"\nper = [\"#1790\", \"docs/zaf-actions.md\"]\n\
         replan = {{ epic = 10, scope = \"Add a task.\" }}\n\n{rest}",
        first_n = first.get(),
        rest = rule(second, "Keep it.")
    );
    let filed = scene.file(&set).expect("a good set is filed");
    assert_eq!(filed.ruled, [first, second]);
    assert!(filed.escalated.is_empty() && filed.skipped.is_empty());
    let mark = RulingBy::Bookkeeper(scene.run.clone());
    assert_eq!(scene.board.ruled_by(first), Some(mark.clone()));
    assert_eq!(scene.board.ruled_by(second), Some(mark));
    let (_, text) = scene.board.question(first).expect("the question");
    assert!(scene.board.is_closed(first));
    assert_eq!(
        text.as_deref(),
        Some("Go on as filed.\nPer: #1790, docs/zaf-actions.md.\nRe-plan scope: Add a task.")
    );
    let (_, text) = scene.board.question(second).expect("the question");
    assert_eq!(text.as_deref(), Some("Keep it."));
}

#[test]
fn bookkeeper_file_files_escalations_with_reason_and_recommendation() {
    let scene = Scene::new("12\n13\n");
    let (first, second) = (scene.raise("Which lock?"), scene.raise("Where?"));
    let set = format!(
        "{}\n{}",
        escalate(first, "It changes D9.", "Keep D9."),
        rule(second, "Keep it.")
    );
    let filed = scene.file(&set).expect("filed");
    assert_eq!((filed.escalated, filed.ruled), (vec![first], vec![second]));
    let escalations = scene.board.escalations().expect("listed");
    assert_eq!(escalations.len(), 1);
    assert_eq!(escalations[0].question, first);
    assert!(escalations[0].open, "an escalated question stays open");
    assert_eq!(
        escalations[0].escalation,
        Escalation {
            by: Escalator::Bookkeeper(scene.run.clone()),
            reason: "It changes D9.".into(),
            recommended: "Keep D9.".into(),
            rests_on: Vec::new(),
        }
    );
    assert_eq!(scene.board.ruled_by(first), None, "the Engineer rules it");
}

#[test]
fn bookkeeper_file_refuses_a_caller_not_brokered_as_the_bookkeeper() {
    let programmer: Instance = "programmer instance 2 on #10".parse().expect("instance");
    let bookkeeper: Instance = "bookkeeper instance 1 on #10".parse().expect("instance");
    for caller in [
        Caller::Engineer,
        Caller::Role(bookkeeper.role.clone()),
        Caller::Role(programmer.role.clone()),
        Caller::Brokered(programmer),
    ] {
        assert_eq!(
            bookkeeper_run(&caller),
            Err(FileRefusal::NotTheBookkeeper),
            "{caller:?}"
        );
    }
    assert_eq!(
        bookkeeper_run(&Caller::Brokered(bookkeeper)),
        Ok(InstanceName::from("bookkeeper instance 1 on #10"))
    );
}

#[test]
fn bookkeeper_file_refused_set_files_nothing() {
    let scene = Scene::new("12\n");
    let (inside, outside) = (scene.raise("Which lock?"), scene.raise("Where?"));
    let set = format!(
        "{}\n{}",
        rule(inside, "Keep it."),
        escalate(outside, "Unsure.", "Keep it.")
    );
    assert_eq!(
        lines(scene.file(&set)),
        [format!("{outside}: not in this run's batch")]
    );
    for write in ["record_ruling", "escalate"] {
        assert_eq!(scene.board.calls(write), 0, "{write} was called");
    }
    assert_eq!(scene.board.ruled_by(inside), None);
    assert_eq!(
        lines(scene.file("[[entry]]\nquestion = 12\n")),
        ["#12: neither rules nor escalates"]
    );
}

#[test]
fn bookkeeper_file_refuses_a_ruling_on_a_question_it_escalated() {
    let scene = Scene::new("12\n");
    let question = scene.raise("Which lock?");
    scene
        .file(&escalate(question, "Unsure.", "Keep it."))
        .expect("escalated");
    assert_eq!(
        lines(scene.file(&rule(question, "Keep it."))),
        [format!("{question}: escalated: only the Engineer rules it")]
    );
    assert_eq!(scene.board.calls("record_ruling"), 0);
}

#[test]
fn bookkeeper_file_after_a_failure_completes_the_rest() {
    let scene = Scene::new("12\n13\n14\n");
    let [first, second, third] = ["One?", "Two?", "Three?"].map(|text| scene.raise(text));
    let set = format!(
        "{}\n{}\n{}",
        rule(second, "Two."),
        rule(third, "Three."),
        escalate(first, "Unsure.", "One.")
    );
    scene.board.fail_rulings_after(1);
    let error = scene
        .file(&set)
        .expect_err("the board fails on the third write");
    assert!(matches!(error, FileRefusal::Board(_)), "{error:?}");
    assert_eq!(scene.board.escalations().expect("listed").len(), 1);
    assert!(scene.board.is_closed(second) && !scene.board.is_closed(third));

    scene.board.heal_rulings();
    let escalations = scene.board.calls("escalate");
    let filed = scene.file(&set).expect("the rest is filed");
    assert_eq!(filed.ruled, [third]);
    assert_eq!(filed.skipped, [first, second]);
    assert!(filed.escalated.is_empty());
    assert_eq!(
        scene.board.calls("escalate"),
        escalations,
        "not filed twice"
    );
    assert!(scene.board.is_closed(third));
    let again = scene.file(&set).expect("a third time is quiet");
    assert!(again.ruled.is_empty() && again.escalated.is_empty());
    assert_eq!(again.skipped.len(), 3);
}

#[test]
fn bookkeeper_check_files_nothing_and_names_each_refusal() {
    let scene = Scene::new("12\n14\n15\n");
    let (first, outside) = (scene.raise("Which lock?"), scene.raise("Where?"));
    let (gate, dead) = (
        scene.raise("No check: abc123."),
        scene.raise("Dead dependency: #7."),
    );
    let good = format!("{}\n", rule(first, "Keep it."));
    assert_eq!(scene.check(&good), Ok(()));
    assert!(!scene.board.is_closed(first));

    let set = format!(
        "{good}{}{}{}{}",
        rule(outside, "Keep it."),
        rule(gate, "Go."),
        rule(dead, "Go."),
        rule(first, "Twice.")
    );
    let refusals = lines(scene.check(&set));
    assert_eq!(
        refusals,
        [
            format!("{outside}: not in this run's batch"),
            format!("{gate}: a gate question: only the Engineer rules it"),
            format!("{dead}: a dead end: rule it only with a re-plan"),
            format!("{first}: appears twice in the set"),
        ]
    );
    for write in ["record_ruling", "escalate"] {
        assert_eq!(scene.board.calls(write), 0, "{write} was called");
    }
}

/// The fake records `question` ruled by `scene`'s run with `text`, as a write that died between the
/// comment and the close leaves it: the ruling comment posted, the question still open.
fn half_ruled(scene: &Scene, question: TicketId, text: &str) {
    scene.board.ruling_left_open(
        question,
        &RulingRecord {
            text: RulingText::from(text),
            by: RulingBy::Bookkeeper(scene.run.clone()),
            replan: None,
        },
    );
}

#[test]
fn bookkeeper_file_finishes_a_ruling_whose_close_died() {
    let scene = Scene::new("12\n");
    let question = scene.raise("Which lock?");
    half_ruled(&scene, question, "Keep it.");
    assert!(!scene.board.is_closed(question));
    let filed = scene
        .file(&rule(question, "Keep it."))
        .expect("filed again");
    assert_eq!(filed.ruled, [question], "not skipped while it is open");
    assert!(scene.board.is_closed(question), "its ticket is freed");
    let again = scene.file(&rule(question, "Keep it.")).expect("quiet");
    assert_eq!(again.skipped, [question]);
}

#[test]
fn bookkeeper_file_reads_an_unlabelled_escalation_as_escalated() {
    let scene = Scene::new("12\n");
    let question = scene.raise("Which lock?");
    // zaf's escalation comment posted, its label never set: the question is the Engineer's.
    scene.board.escalation_as(
        question,
        crate::fakes::OWN_LOGIN,
        &Escalation {
            by: Escalator::Zaf,
            reason: "A gate question.".into(),
            recommended: "Look first.".into(),
            rests_on: Vec::new(),
        },
    );
    assert_eq!(
        lines(scene.check(&rule(question, "Keep it."))),
        [format!("{question}: escalated: only the Engineer rules it")]
    );
}

#[test]
fn bookkeeper_file_skips_an_escalation_of_a_question_already_escalated() {
    let scene = Scene::new("12\n13\n");
    let (gate, other) = (scene.raise("Which lock?"), scene.raise("Where?"));
    let by_zaf = Escalation {
        by: Escalator::Zaf,
        reason: "A gate question.".into(),
        recommended: "Look first.".into(),
        rests_on: Vec::new(),
    };
    scene
        .board
        .escalate(gate, &by_zaf)
        .expect("zaf escalates on sight");
    let set = format!(
        "{}\n{}",
        escalate(gate, "Unsure.", "Keep it."),
        rule(other, "Keep it.")
    );
    let filed = scene.file(&set).expect("the rest is filed");
    assert_eq!(filed.skipped, [gate]);
    assert_eq!(filed.ruled, [other]);
    assert!(filed.escalated.is_empty());
    let escalations = scene.board.escalations().expect("listed");
    assert_eq!(escalations.len(), 1);
    assert_eq!(escalations[0].escalation, by_zaf, "zaf's escalation stands");
}

#[test]
fn bookkeeper_file_goes_by_a_ruled_door_read_by_its_own_label() {
    let scene = Scene::new("13\n");
    let precedent = scene
        .board
        .open_question(&NewQuestion {
            on: ticket(11),
            text: "Is this a stored format?".to_owned(),
            door: true,
        })
        .expect("raised");
    let door = scene
        .board
        .open_question(&NewQuestion {
            on: ticket(11),
            text: "Is this one a stored format?".to_owned(),
            door: true,
        })
        .expect("raised");
    let set = format!(
        "[[entry]]\nquestion = {}\nrule = \"Keep it.\"\nprecedent = {{ question = {}, quote = \"the Engineer's\" }}\n",
        door.get(),
        precedent.get()
    );
    // Ruled, but its close died: still open, no precedent yet.
    scene.board.ruling_left_open(
        precedent,
        &RulingRecord::engineer("A stored format is the Engineer's."),
    );
    assert_eq!(
        lines(scene.check(&set)),
        [format!(
            "{door}: its precedent {precedent} is not a ruled door question"
        )]
    );
    // Ruled and closed: the open doors no longer list it, its own label is read.
    scene.board.close(precedent);
    assert!(
        !scene
            .board
            .open_doors()
            .expect("doors")
            .contains(&precedent)
    );
    let filed = scene.file(&set).expect("a ruled door is a precedent");
    assert_eq!(filed.ruled, [door]);
    assert!(scene.board.calls("is_door") > 0);
}

#[test]
fn bookkeeper_filing_resolves_zaf_version_to_the_key() {
    const ID: &str = "01a3185c-5000-7bab-abab-abababababab";
    const MANIFEST: &str =
        "[project]\nname = \"demo\"\n[board]\nkind = \"github-issues\"\nrepo = \"owner/demo\"\n";
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join(".zaf.toml"), MANIFEST).expect("manifest");
    let composition = Composition::load_with_home(dir.path(), None).expect("loads");
    let folder = crate::app::release::ReleaseFolder::of(dir.path(), composition.manifest(), ID);
    folder.ensure().expect("the release folder");
    fs::write(
        folder.path().join("release.toml"),
        "label = \"Steadier build\"\nnumber = \"0.6.7\"\n",
    )
    .expect("release.toml");

    for name in [ID, "0.6.7", " steadier build\n"] {
        assert_eq!(
            filing_release(&composition, name),
            ReleaseVersion::from(ID),
            "{name:?}"
        );
    }
    assert_eq!(
        filing_release(&composition, "0.9.0"),
        ReleaseVersion::from("0.9.0")
    );
}

#[test]
fn a_run_with_no_batch_is_no_run() {
    let scene = Scene::new("12\n");
    let other = InstanceName::from("bookkeeper instance 9 on #10");
    let question = scene.raise("Which lock?");
    let outcome = check_run(
        &scene.board,
        scene.state.path(),
        &[],
        &other,
        &rule(question, "Keep it."),
    );
    assert_eq!(outcome, Err(FileRefusal::NoSuchRun(other)));
}

#[test]
fn a_set_that_is_not_toml_is_refused_before_the_run_is_read() {
    let scene = Scene::new("12\n");
    let lines = lines(scene.file("this is not a set"));
    assert_eq!(lines.len(), 1);
    assert!(lines[0].starts_with("the set is not TOML"), "{lines:?}");
}
