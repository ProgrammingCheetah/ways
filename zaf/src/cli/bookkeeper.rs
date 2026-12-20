//! `zaf bookkeeper file` and `zaf bookkeeper check [--run <instance>]` (design 0.6.2, D6, D7 and
//! I5): the answer set on stdin, TOML, one `[[entry]]` per question.
//!
//! `file` is the Bookkeeper's alone: a caller not brokered with the role `bookkeeper` is refused
//! before the set is read. A set that passes is filed, and prints one line per entry, `ruled
//! #<n>`, `escalated #<n>` or `skipped #<n>` (this run filed it already). A refused set files
//! nothing and prints one line per refusal, `#<n>: <why>`, or `<why>` for one that names no
//! question, and exits 1. `check` runs the same checks and files nothing; it is open to every
//! caller and checks against the caller's own run, or, with `--run`, that instance's. A board
//! that fails is exit 2, or 1 for one that refuses. With `--json` a filing is `{"ruled",
//! "escalated", "skipped"}`, a passed check `{"ok": true}` and a refusal `{"refused":
//! [{"question", "why"}]}`.
//!
//! `escalations` (D19) prints the open escalated questions, worked out from the board on each call,
//! as Markdown and with `--json` as `{"escalations": [{"question", "holds", "asked", "why",
//! "recommended", "resting_on_it", "how_to_answer"}]}`. It is open to every caller and reads no
//! stdin.
//!
//! `report --version <v>` (D20) prints the version's questions, each in one section with a count
//! line, and each Bookkeeper run against its batch, worked out from the board and the run folders
//! on each call; `--json` gives the same fields. It is open to every caller and reads no stdin.
//!
//! `resume` (0.6.3 D10) records that the Bookkeeper resumes and prints `resumed <time>`, with
//! `--json` `{"resumed": "<time>"}`. It reads no stdin; the policy refuses it to every instance. A
//! record that cannot be written is exit 2.
//!
//! Both print other models' and the board's words: their Markdown is [`printable`], so no text
//! drives the terminal.

use std::fmt::Write as _;
use std::io::Read as _;

use serde_json::json;

use super::build_release::{self, NameError};
use super::exit::{self, BACKEND, OK, REFUSED};
use super::json::{or_say, print_json};
use super::{BookkeeperAction, Cli};
use crate::adapters::process;
use crate::app::actions::{Caller, INSTANCE_VAR};
use crate::app::bookkeeper::resume::resume;
use crate::app::bookkeeper::runs::BOOKKEEPER_ROLE;
use crate::app::bookkeeper::{
    AnswersFiled, BookkeeperReport, EscalationDocument, FileRefusal, bookkeeper_runs, check_only,
    escalation_document, file, how_to_answer,
};
use crate::app::chair::ReleaseVersion;
use crate::composition::Composition;
use crate::domain::{AnswerRefusal, BookkeeperRun, InstanceName, TicketId, printable};
use crate::ports::{Board, PortError};

/// The most of an answer set read from stdin: one byte past it is read, so a set over it is
/// refused as too large, never cut.
const MAX_SET_BYTES: usize = 1 << 20;

/// What `file` prints for a caller that is not the Bookkeeper: the way on, as the policy's row
/// says it.
const NOT_THE_BOOKKEEPER: &str = "Only the Bookkeeper files an answer set; rule with `board ruling` in your own terminal, or in zaf's chair.";

/// What the answer set on stdin is for.
enum SetUse<'a> {
    /// Filing it, the Bookkeeper's alone.
    File,
    /// Checking it, against `--run`'s instance or the caller's own.
    Check(Option<&'a str>),
}

/// Runs the verb.
pub fn run(cli: &Cli, action: &BookkeeperAction) -> u8 {
    let path = cli.verb.path();
    match action {
        BookkeeperAction::Escalations => escalations(cli, &path),
        BookkeeperAction::Resume => resume_bookkeeper(cli, &path),
        BookkeeperAction::File => answer_set(cli, &path, &SetUse::File),
        BookkeeperAction::Check { run } => answer_set(cli, &path, &SetUse::Check(run.as_deref())),
        BookkeeperAction::Report { version } => version_report(cli, &path, version),
    }
}

/// `file` and `check`: the answer set on stdin.
fn answer_set(cli: &Cli, path: &str, how: &SetUse) -> u8 {
    let caller = match Caller::from_env() {
        Ok(caller) => caller,
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            return REFUSED;
        }
    };
    // The caller is read before anything else, so a caller that may not file reads nothing.
    if matches!(how, SetUse::File) && !is_bookkeeper(&caller) {
        crate::eprintln_zaf!("zaf {path}: {NOT_THE_BOOKKEEPER}");
        return REFUSED;
    }
    let checking = match how {
        SetUse::File => None,
        SetUse::Check(run) => match own_run(*run) {
            Some(run) => Some(run),
            None => {
                crate::eprintln_zaf!(
                    "zaf {path}: name the run to check against with --run <instance>"
                );
                return REFUSED;
            }
        },
    };
    let set = match read_set(path) {
        Ok(set) => set,
        Err(code) => return code,
    };
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(path, &error),
    };
    let outcome = match checking {
        None => file(&composition, &caller, &set).map(Some),
        Some(run) => check_only(&composition, &run, &set).map(|()| None),
    };
    report(cli, path, outcome)
}

/// `resume`: records the resume and prints its time.
fn resume_bookkeeper(cli: &Cli, path: &str) -> u8 {
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return exit::fail_composition(path, &error),
    };
    match resume(&composition) {
        Ok(at) => {
            let at = humantime::format_rfc3339_seconds(at).to_string();
            if cli.json {
                or_say(print_json(&json!({ "resumed": at })));
            } else {
                println!("resumed {at}");
            }
            OK
        }
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: cannot record the resume: {error}");
            BACKEND
        }
    }
}

/// The project found here and its board, or the exit code of the failure, said.
fn project_board(path: &str) -> Result<(Composition, Box<dyn Board>), u8> {
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return Err(exit::fail_composition(path, &error)),
    };
    match composition.board() {
        Ok(board) => Ok((composition, board)),
        Err(error) => {
            let unset = PortError::Unavailable(format!("the board is not set up: {error}"));
            Err(exit::fail(path, &unset))
        }
    }
}

/// `escalations`: the open escalations, worked out from the board, as Markdown or, with
/// `--json`, as the same fields. Open to every caller, and it reads no stdin.
fn escalations(cli: &Cli, path: &str) -> u8 {
    let board = match project_board(path) {
        Ok((_, board)) => board,
        Err(code) => return code,
    };
    match escalation_document(board.as_ref()) {
        Ok(document) => {
            if cli.json {
                or_say(print_json(&document_json(&document)));
            } else {
                print!("{}", document_markdown(&document));
            }
            OK
        }
        Err(error) => exit::fail(path, &error),
    }
}

/// The document as JSON: `{"escalations": [...]}`, each entry with the question's number, the
/// ticket it holds (`{"number", "title"}` or null), the question, why, the recommended answer,
/// the questions that rest on it and how to answer.
fn document_json(document: &EscalationDocument) -> serde_json::Value {
    let entries: Vec<_> = document
        .entries
        .iter()
        .map(|entry| {
            let asked = &document.asked[&entry.question];
            let held = asked
                .held
                .as_ref()
                .map(|(number, title)| json!({ "number": number.get(), "title": title }));
            json!({
                "question": entry.question.get(),
                "holds": held,
                "asked": asked.text.as_str(),
                "why": entry.escalation.reason.as_str(),
                "recommended": entry.escalation.recommended.as_str(),
                "resting_on_it": numbers(&document.resting_on(entry.question)),
                "how_to_answer": how_to_answer(entry.question),
            })
        })
        .collect();
    json!({ "escalations": entries })
}

fn numbers(questions: &[TicketId]) -> Vec<u64> {
    questions.iter().map(|question| question.get()).collect()
}

/// `report --version <v>`: the version's questions and each Bookkeeper run's tally (D20), worked
/// out from the board and the run folders, as Markdown or, with `--json`, as the same fields. Open
/// to every caller, and it reads no stdin. Run folders that cannot be read are exit 2.
fn version_report(cli: &Cli, path: &str, version: &str) -> u8 {
    let (composition, board) = match project_board(path) {
        Ok(found) => found,
        Err(code) => return code,
    };
    let runs: Vec<BookkeeperRun> =
        match bookkeeper_runs(&composition.state_dir(), board.as_ref(), &process::alive) {
            Ok(runs) => runs.into_iter().map(|read| read.run).collect(),
            Err(why) => {
                crate::eprintln_zaf!("zaf {path}: {why}");
                return BACKEND;
            }
        };
    let key = match build_release::find(&composition, version) {
        Ok(release) => release.key,
        Err(error) => return build_release::fail(path, &NameError::Resolve(error)),
    };
    let version = ReleaseVersion::from(version);
    match crate::app::bookkeeper::report(board.as_ref(), &runs, &key) {
        Ok(report) => {
            if cli.json {
                or_say(print_json(&report.to_json(&version)));
            } else {
                print!("{}", report_markdown(&report, &version));
            }
            OK
        }
        Err(error) => exit::fail(path, &error),
    }
}

/// The report as Markdown, [`printable`]: its texts are other models' and the board's words.
fn report_markdown(report: &BookkeeperReport, version: &ReleaseVersion) -> String {
    printable(&report.markdown(version))
}

/// The document as Markdown: a section per question. The texts are other models' and the
/// board's words, so each sits in a fence it cannot close, never loose among the headings, and
/// the whole is [`printable`], so none drives the terminal.
fn document_markdown(document: &EscalationDocument) -> String {
    let mut out = String::from("# Open escalations\n");
    if document.entries.is_empty() {
        out.push_str("\nNone.\n");
        return out;
    }
    for entry in &document.entries {
        let asked = &document.asked[&entry.question];
        let holds = asked.held.as_ref().map_or_else(
            || "no ticket".to_owned(),
            |(number, title)| format!("{number} {title:?}"),
        );
        let _ = write!(out, "\n## {}, holding {holds}\n", entry.question);
        push_fenced(&mut out, "The question:", asked.text.as_str());
        push_fenced(
            &mut out,
            "Why it was escalated:",
            entry.escalation.reason.as_str(),
        );
        let recommended = entry.escalation.recommended.as_str();
        let recommended = if recommended.trim().is_empty() {
            "none recorded"
        } else {
            recommended
        };
        push_fenced(&mut out, "Recommended answer:", recommended);
        let resting = document.resting_on(entry.question);
        let resting = if resting.is_empty() {
            "none".to_owned()
        } else {
            resting
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let _ = write!(
            out,
            "\nResting on it: {resting}\n\nTo answer: {}\n",
            how_to_answer(entry.question)
        );
    }
    printable(&out)
}

/// `label`, then `text` in a fence of tildes no line of `text` can close. The text is made
/// [`printable`] first, so the fence is measured on what is printed.
fn push_fenced(out: &mut String, label: &str, text: &str) {
    let text = printable(text);
    let mut longest = 0;
    let mut run = 0;
    for found in text.chars() {
        run = if found == '~' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "~".repeat(longest.max(2) + 1);
    let _ = write!(out, "\n{label}\n\n{fence}text\n");
    for line in text.lines() {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(&fence);
    out.push('\n');
}

/// Whether the caller came through the broker with the role `bookkeeper`.
fn is_bookkeeper(caller: &Caller) -> bool {
    matches!(caller, Caller::Brokered(instance) if instance.role.as_str() == BOOKKEEPER_ROLE)
}

/// The run to check against: `--run`, else the caller's own instance from `ZAF_INSTANCE`.
fn own_run(run: Option<&str>) -> Option<InstanceName> {
    run.map(str::to_owned)
        .or_else(|| std::env::var(INSTANCE_VAR).ok())
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .map(InstanceName::from)
}

/// The answer set on stdin, read as text.
fn read_set(path: &str) -> Result<String, u8> {
    let mut bytes = Vec::new();
    let read = std::io::stdin()
        .take(MAX_SET_BYTES as u64 + 1)
        .read_to_end(&mut bytes);
    if let Err(error) = read {
        crate::eprintln_zaf!("zaf {path}: reading the answer set on stdin: {error}");
        return Err(BACKEND);
    }
    if bytes.len() > MAX_SET_BYTES {
        crate::eprintln_zaf!("zaf {path}: the answer set is over {MAX_SET_BYTES} bytes");
        return Err(REFUSED);
    }
    String::from_utf8(bytes).map_err(|_| {
        crate::eprintln_zaf!("zaf {path}: the answer set is not UTF-8 text");
        REFUSED
    })
}

/// Prints what `outcome` is and returns the exit code. `Some` is a filing, `None` a check.
fn report(cli: &Cli, path: &str, outcome: Result<Option<AnswersFiled>, FileRefusal>) -> u8 {
    match outcome {
        Ok(Some(filed)) => {
            print_filed(cli, &filed);
            OK
        }
        Ok(None) => {
            if cli.json {
                or_say(print_json(&json!({ "ok": true })));
            }
            OK
        }
        Err(FileRefusal::Refused(refusals)) => {
            print_refusals(cli, &refusals);
            REFUSED
        }
        Err(FileRefusal::NotTheBookkeeper) => {
            crate::eprintln_zaf!("zaf {path}: {NOT_THE_BOOKKEEPER}");
            REFUSED
        }
        Err(FileRefusal::NoSuchRun(run)) => {
            crate::eprintln_zaf!("zaf {path}: no run folder holds a batch for `{run}`");
            REFUSED
        }
        Err(FileRefusal::Board(error)) => exit::fail(path, &error),
    }
}

fn print_filed(cli: &Cli, filed: &AnswersFiled) {
    if cli.json {
        let numbers = |questions: &[TicketId]| -> Vec<u64> {
            questions.iter().map(|question| question.get()).collect()
        };
        or_say(print_json(&json!({
            "ruled": numbers(&filed.ruled),
            "escalated": numbers(&filed.escalated),
            "skipped": numbers(&filed.skipped),
        })));
        return;
    }
    for (word, questions) in [
        ("escalated", &filed.escalated),
        ("ruled", &filed.ruled),
        ("skipped", &filed.skipped),
    ] {
        for question in questions {
            println!("{word} {question}");
        }
    }
}

fn print_refusals(cli: &Cli, refusals: &[AnswerRefusal]) {
    if cli.json {
        let refused: Vec<_> = refusals
            .iter()
            .map(|refusal| {
                json!({
                    "question": refusal.question.map(TicketId::get),
                    "why": refusal.why.as_str(),
                })
            })
            .collect();
        or_say(print_json(&json!({ "refused": refused })));
        return;
    }
    for refusal in refusals {
        match refusal.question {
            Some(question) => println!("{question}: {}", refusal.why.as_str()),
            None => println!("{}", refusal.why.as_str()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::app::bookkeeper::Asked;
    use crate::domain::{
        Escalated, Escalation, EscalationReason, QuestionText, RuledQuestion, RulingBy,
        RulingRecord, RulingText,
    };

    /// What no printed text may hold: an escape, a bell, a bidi override, a zero-width space.
    const HIDDEN: [char; 4] = ['\u{1b}', '\u{7}', '\u{202e}', '\u{200b}'];

    /// `escalations` prints the board's and the models' words without a character that drives
    /// the terminal, and a fence measured on what is printed.
    #[test]
    fn escalations_markdown_is_printable() {
        let question = TicketId::from(7);
        let mut escalation = Escalation::not_recorded();
        escalation.reason = EscalationReason::from("a door\u{1b}]52;c;AAAA\u{7}");
        escalation.recommended = RulingText::from("Yes\u{1b}[2J.");
        let document = EscalationDocument {
            entries: vec![Escalated {
                question,
                escalation,
                open: true,
            }],
            asked: BTreeMap::from([(
                question,
                Asked {
                    text: QuestionText::from("Which\u{1b}[31m one?\u{202e}\n~~~\u{200b}~"),
                    held: Some((TicketId::from(2), "Export\u{1b}[2J".to_owned())),
                },
            )]),
        };
        let markdown = document_markdown(&document);
        for hidden in HIDDEN {
            assert!(!markdown.contains(hidden), "{hidden:?} in {markdown:?}");
        }
        assert!(
            markdown.contains("\n~~~~~text\nWhich[31m one?\n~~~~\n~~~~~\n"),
            "{markdown}"
        );
    }

    /// `report` prints the board's and the models' words without a character that drives the
    /// terminal.
    #[test]
    fn report_markdown_is_printable() {
        let question = TicketId::from(7);
        let report = BookkeeperReport {
            ruled: vec![RuledQuestion {
                question,
                raised_on: None,
                asked: QuestionText::from("Which\u{1b}[2J one?\u{202e}"),
                ruling: RulingRecord {
                    text: RulingText::from("Yes.\u{7}\u{200b}"),
                    by: RulingBy::Bookkeeper(InstanceName::from("bookkeeper instance 1 on #7")),
                    replan: None,
                },
                at: None,
            }],
            escalated: Vec::new(),
            engineer_ruled: Vec::new(),
            open: Vec::new(),
            runs: Vec::new(),
            notes: BTreeMap::new(),
        };
        let markdown = report_markdown(&report, &ReleaseVersion::from("0.6.2"));
        for hidden in HIDDEN {
            assert!(!markdown.contains(hidden), "{hidden:?} in {markdown:?}");
        }
        assert!(markdown.contains("\n### #7: Which[2J one?\n"), "{markdown}");
        assert!(markdown.contains("\n- Ruling: Yes.\n"), "{markdown}");
    }
}
