//! `zaf ask`: asks the keeper, prints the verified answer, and logs every question.
//!
//! The keeper starts through the one launcher, [`launch_captured`], as `keeper`: the instance
//! environment with every `token_env` name removed, and no key and no broker (#1510), so `zaf ask`
//! works in the Engineer's own session with no build running. In 0.6.1's plan this is
//! `keeper.launched`, which the `zaf mcp` refusal waits for.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use super::Cli;
use super::brief::instance;
use super::exit::{BACKEND, OK, REFUSED, fail, fail_composition, note_design_paths};
use super::json::json_line;

use crate::app::actions::Caller;
use crate::app::ask::{AskFailure, AskOutcome, AskPorts, AskQuery, KEEPER_ROLE, LadderRung, ask};
use crate::app::brief::brief_dir;
use crate::app::environment::Env;
use crate::app::launch::{LaunchRequest, launch_captured};
use crate::composition::Composition;
use crate::domain::{Instance, InstanceNumber, RoleName, TicketId};
use crate::manifest::{ModelName, Rung, RunnerName};
use crate::ports::{PortError, RunOutput, RunRequest, Runner};

/// The runner a model rung runs on, with `{model}` set to the rung.
const MODEL_RUNNER: &str = "claude";

/// Asks the keeper up to five questions.
pub fn run(cli: &Cli, task: TicketId, questions: &[String]) -> u8 {
    let path = cli.verb.path();
    let composition = match Composition::discover_here() {
        Ok(composition) => composition,
        Err(error) => return fail_composition(&path, &error),
    };
    // A blank or malformed instance is refused before anything is read and before any keeper runs.
    if let Err(reason) = Caller::from_env() {
        crate::eprintln_zaf!("zaf {path}: {reason}");
        return REFUSED;
    }
    let board = match composition.board() {
        Ok(board) => board,
        Err(error) => return fail_composition(&path, &error),
    };
    let from = instance();
    // The papers the asker's brief staged, in its briefs folder.
    let own_briefs = brief_dir(&composition.state_dir(), &from);
    let design = match composition.design_with_papers(&own_briefs) {
        Ok(design) => design,
        Err(error) => return fail_composition(&path, &error),
    };
    let manifest = composition.manifest();
    let ladder = &manifest.ask.ladder;
    let keeper = keeper_instance(&from, task);
    let inherited = Env::from(std::env::vars().collect::<BTreeMap<_, _>>());
    let runners: Vec<Result<Box<dyn Runner>, String>> = ladder
        .iter()
        .map(|rung| runner_for(&composition, rung, &keeper, task, &inherited))
        .collect();
    let ports = AskPorts {
        board: board.as_ref(),
        design: design.as_deref(),
        ladder: ladder
            .iter()
            .zip(&runners)
            .map(|(name, runner)| LadderRung {
                name: name.clone(),
                runner: runner.as_ref().map(AsRef::as_ref).map_err(Clone::clone),
            })
            .collect(),
    };
    let state_dir = composition.state_dir();
    let query = AskQuery {
        task,
        from: &from,
        questions,
        max: manifest.ask.max,
        root: composition.root(),
        state_dir: &state_dir,
        cache_window: cache_window(&composition),
        now: SystemTime::now(),
    };
    match ask(&query, &ports) {
        Ok(outcome) => {
            let (text, code) = report(&outcome, cli.json, cli.more);
            print!("{text}");
            if outcome.has_check_failure() {
                // A cited page that cannot be read is most often a design source misplaced.
                note_design_paths(&path, &composition);
            }
            code
        }
        Err(AskFailure::Board(error)) => fail(&path, &error),
        Err(AskFailure::Design(error)) => {
            note_design_paths(&path, &composition);
            fail(&path, &error)
        }
        Err(error @ (AskFailure::State { .. } | AskFailure::Exhausted(_))) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            BACKEND
        }
        Err(error) => {
            crate::eprintln_zaf!("zaf {path}: {error}");
            REFUSED
        }
    }
}

/// What the verb prints for an outcome and the exit code: a question that ended on a failed
/// citation check prints its `check failed` line and the verb exits 2, whatever else answered.
fn report(outcome: &AskOutcome, json: bool, more: bool) -> (String, u8) {
    use std::fmt::Write as _;

    let code = if outcome.has_check_failure() {
        BACKEND
    } else {
        OK
    };
    if json {
        let line = json_line(&serde_json::json!(outcome.lines)).unwrap_or_default();
        return (format!("{line}\n"), code);
    }
    let mut text = outcome.render();
    if more {
        for (entry, line) in outcome.answer.questions.iter().zip(&outcome.lines) {
            let rung = line.rung.as_deref().unwrap_or("none");
            let _ = writeln!(text, "{}: rung {rung}, check {}", entry.id, line.check);
        }
    }
    (text, code)
}

/// How long an answered question is served from the log, from `[ask] cache_hours`.
fn cache_window(composition: &Composition) -> Duration {
    Duration::from_secs(composition.manifest().ask.cache_hours.saturating_mul(3600))
}

/// A rung naming a declared runner runs on it (`local`); any other rung is a model
/// on `[runners.claude]`, with `{model}` substituted (`haiku`, `sonnet`). Either way the keeper
/// starts through the one launcher ([`launch_captured`]) as `keeper`, in the environment
/// `inherited` gives it.
fn runner_for<'a>(
    composition: &'a Composition,
    rung: &Rung,
    keeper: &Instance,
    task: TicketId,
    inherited: &Env,
) -> Result<Box<dyn Runner + 'a>, String> {
    let runners = &composition.manifest().runners;
    let own = RunnerName::from(rung.as_ref());
    let (runner, model) = if runners.contains_key(&own) {
        (own, None)
    } else {
        let model_runner = RunnerName::from(MODEL_RUNNER);
        if !runners.contains_key(&model_runner) {
            return Err(format!(
                "no [runners.{rung}] and no [runners.{MODEL_RUNNER}]"
            ));
        }
        (model_runner, Some(ModelName::from(rung.as_ref())))
    };
    Ok(Box::new(KeeperLaunch {
        composition,
        runner,
        model,
        keeper: keeper.clone(),
        task,
        inherited: inherited.clone(),
    }))
}

/// The keeper `from`'s ask starts: `from`'s epic and number, as the keeper; an asker that is no
/// instance (`local`, the Engineer's own session) gets keeper 1 on the task asked about.
fn keeper_instance(from: &str, task: TicketId) -> Instance {
    let asker = from.parse::<Instance>().ok();
    Instance {
        role: RoleName::from(KEEPER_ROLE),
        epic: asker.as_ref().map_or(task, |asker| asker.epic),
        number: asker.map_or(InstanceNumber::from(1), |asker| asker.number),
    }
}

/// A rung's runner on the one launcher: its line, started by [`launch_captured`] as the keeper,
/// whose stdout is the transcript the ask parses.
struct KeeperLaunch<'a> {
    composition: &'a Composition,
    runner: RunnerName,
    model: Option<ModelName>,
    keeper: Instance,
    task: TicketId,
    inherited: Env,
}

impl Runner for KeeperLaunch<'_> {
    fn run(&self, request: &RunRequest) -> Result<RunOutput, PortError> {
        let backend = |error: &dyn std::fmt::Display| PortError::Backend(error.to_string());
        let line = self
            .composition
            .runner_line(&self.runner, self.model.as_ref(), request)
            .map_err(|error| backend(&error))?;
        let launch = LaunchRequest {
            role: RoleName::from(KEEPER_ROLE),
            instance: self.keeper.clone(),
            task: self.task,
            dir: request.dir.clone(),
            prompt: request.prompt.clone(),
        };
        let (launched, transcript) =
            launch_captured(self.composition, &launch, &line, &self.inherited)
                .map_err(|error| backend(&error))?;
        Ok(RunOutput {
            exit_code: launched.exit,
            transcript,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::app::ask::{CheckResult, LogLine, Read};
    use crate::app::broker::LAUNCH_RECORD;
    use crate::app::launch::{BROKER_VAR, KEY_VAR};
    use crate::app::profile::CONFIG_DIR_VAR;
    use crate::app::schedule::record::groups;
    use crate::domain::{Answer, Pid, Profile};
    use crate::ports::{INSTANCE_VAR, RUN_VAR};

    const MANIFEST: &str = "\
[project]
name = \"example\"

[board]
kind = \"github-issues\"
repo = \"owner/example\"

[runners.local]
command = \"echo local-model\"
";

    /// A board, a forge and an action that each name a token.
    const TOKENS: &str = "\
[project]
name = \"example\"

[board]
kind = \"forgejo-issues\"
repo = \"example/b\"
url = \"https://forgejo.test\"
token_env = \"BOARD_TOKEN\"

[forge]
kind = \"forgejo\"
repo = \"example/f\"
url = \"https://forgejo.test\"
token_env = \"FORGE_TOKEN\"

[actions.bug-report]
repo = \"example/bugs\"
token_env = \"BUG_TOKEN\"
";

    fn composition(extra: &str) -> (tempfile::TempDir, Composition) {
        composed(MANIFEST, extra)
    }

    fn composed(manifest: &str, extra: &str) -> (tempfile::TempDir, Composition) {
        let root = tempfile::tempdir().expect("temp dir");
        let manifest = format!("{manifest}{extra}");
        std::fs::write(root.path().join("ZAF.toml"), manifest).expect("manifest");
        let composition = Composition::load_with_home(root.path(), None).expect("composition");
        (root, composition)
    }

    fn keeper() -> Instance {
        keeper_instance("programmer instance 7 on #1415", TicketId::from(1670))
    }

    /// The rung's runner as `zaf ask` builds it, for the asker `programmer instance 7 on #1415`.
    fn rung<'a>(composition: &'a Composition, name: &str, inherited: &Env) -> Box<dyn Runner + 'a> {
        runner_for(
            composition,
            &Rung::from(name),
            &keeper(),
            TicketId::from(1670),
            inherited,
        )
        .expect("a runner")
    }

    fn inherited(pairs: &[(&str, &str)]) -> Env {
        let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned());
        let mut vars = BTreeMap::from([("PATH".to_owned(), path)]);
        vars.extend(
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
        );
        Env::from(vars)
    }

    fn output(runner: &dyn Runner, dir: &Path) -> RunOutput {
        let request = RunRequest {
            role: RoleName::from("keeper"),
            profile: Profile::Lean,
            prompt: String::new(),
            dir: dir.to_owned(),
            env: std::collections::BTreeMap::new(),
            holder_file: None,
        };
        runner.run(&request).expect("run")
    }

    fn transcript(runner: &dyn Runner, dir: &Path) -> String {
        output(runner, dir).transcript
    }

    /// The `NAME=value` lines a runner line printed with `env`.
    fn printed_env(transcript: &str) -> BTreeMap<String, String> {
        transcript
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }

    #[test]
    fn ask_keeper_starts_through_launch() {
        let (root, composition) = composition(
            "\n[runners.leader]\ncommand = \"echo $$ > leader; echo answer {model}\"\n",
        );
        let phase = root.path().join(".zaf/phases/1670-implement");
        std::fs::create_dir_all(&phase).expect("phase folder");
        let phase_var = phase.display().to_string();
        let env = inherited(&[(RUN_VAR, phase_var.as_str())]);
        let dir = root.path().join("ask-run");
        std::fs::create_dir_all(&dir).expect("run dir");

        let answered = output(rung(&composition, "leader", &env).as_ref(), &dir);

        assert_eq!(answered.exit_code, 0);
        assert_eq!(
            answered.transcript, "answer {model}\n",
            "the stdout of the rung's own line, captured for the ask to parse"
        );
        let leader: u32 = std::fs::read_to_string(dir.join("leader"))
            .expect("the line wrote its pid")
            .trim()
            .parse()
            .expect("a pid");
        // The launcher's run folder for the keeper, and the phase's, record the group it leads.
        let run = composition
            .state_dir()
            .join("runs/keeper-instance-7-on-1415");
        assert_eq!(groups(&run), [Pid::from(leader)], "the launch's folder");
        assert_eq!(groups(&phase), [Pid::from(leader)], "the phase's folder");
        assert!(
            !run.join(LAUNCH_RECORD).exists(),
            "the keeper gets no key, so no record (#1510)"
        );

        // A model rung is `[runners.claude]` with `{model}` set, on the same launcher.
        let (root, composition) = composed(
            MANIFEST,
            "\n[runners.claude]\ncommand = \"echo model={model}\"\n",
        );
        let haiku = output(rung(&composition, "haiku", &env).as_ref(), root.path());
        assert_eq!(haiku.transcript, "model=haiku\n");
        assert_eq!(
            groups(
                &composition
                    .state_dir()
                    .join("runs/keeper-instance-7-on-1415")
            )
            .len(),
            1
        );

        // A line that fails hands its exit code to the ask.
        let (root, composition) = composed(MANIFEST, "\n[runners.fails]\ncommand = \"exit 3\"\n");
        let failed = output(rung(&composition, "fails", &env).as_ref(), root.path());
        assert_eq!(failed.exit_code, 3);
    }

    #[test]
    fn ask_keeper_env_holds_no_token() {
        let printer = "\n[runners.local]\ncommand = \"env\"\n";
        let roles = "\n[roles.keeper]\nmodel = \"haiku\"\neffort = \"low\"\nprofile = \"build\"\nturns = 5\n";
        let tables = "\n[environment.instances]\nset = { FORGE_TOKEN = \"again\" }\n";
        let env = inherited(&[
            ("HOME", "/home/u"),
            ("BOARD_TOKEN", "b"),
            ("FORGE_TOKEN", "f"),
            ("BUG_TOKEN", "x"),
            ("ZAF_KEY", "an asker's key"),
            ("ZAF_BROKER", "/an/asker/broker.sock"),
            (INSTANCE_VAR, "programmer instance 7 on #1415"),
        ]);
        for extra in ["", roles, tables] {
            let (root, composition) = composed(TOKENS, &format!("{printer}{extra}"));
            let seen = printed_env(&transcript(
                rung(&composition, "local", &env).as_ref(),
                root.path(),
            ));
            for token in ["BOARD_TOKEN", "FORGE_TOKEN", "BUG_TOKEN"] {
                assert!(
                    !seen.contains_key(token),
                    "the keeper sees {token} with {extra:?}"
                );
            }
            assert!(
                !seen.contains_key(KEY_VAR) && !seen.contains_key(BROKER_VAR),
                "no key and no broker, not even the asker's (#1510), with {extra:?}"
            );
            assert_eq!(seen[INSTANCE_VAR], "keeper instance 7 on #1415");
            assert_eq!(seen["HOME"], "/home/u", "the instance environment passes");
            let profile = if extra == roles {
                Profile::Build
            } else {
                Profile::Lean
            };
            assert_eq!(
                seen[CONFIG_DIR_VAR],
                composition.profile_dir(profile).display().to_string(),
                "`[roles.keeper]`'s profile, or lean when it declares none, with {extra:?}"
            );
        }
    }

    /// A keeper prompt past the longest one argument the OS takes still runs: the line holds
    /// only the file's name, and the keeper's `{root}` is its ask run's folder and no other.
    #[test]
    fn keeper_prompt_over_the_argument_limit_runs() {
        use crate::app::ask::PROMPT_FILE;
        use crate::domain::{PageStatus, Ticket, TicketState};
        use crate::fakes::{FakeBoard, FakeDesign};
        use crate::ports::Page;

        const BODY: &str = "Goal: Export a list.\nOwned paths: src/**\nInterfaces: none\n\
            Design pages: 1001 (decided)\nArchitecture: app over ports\nAcceptance:\n  - one\n\
            Tests: beside\nSecurity trigger: no\nModel: sonnet\nSize: S\nBlocked by: —\n";
        const ANSWER: &str = "q1: settled\n    answer: Yes.\n    pages: 1001 (decided)\n    \
            quote: \"the header row only\"\n";
        // One argument over Linux's 128 KiB limit for a single word of a command line.
        let page_text = format!("{} the header row only", "x".repeat(300_000));

        let board = FakeBoard::default();
        board.add_ticket(Ticket {
            id: TicketId::from(12),
            epic: Some(TicketId::from(10)),
            title: "Export".into(),
            body: BODY.into(),
            state: Some(TicketState::Claimed),
            url: "".into(),
            kind: None,
        });
        let design = FakeDesign::default();
        design.add_page(Page {
            id: "1001".parse().expect("page id"),
            title: "Export".to_owned(),
            status: PageStatus::Decided,
            text: page_text,
        });
        // The line records `{root}`, wants the prompt file to be over the limit and its own
        // `{prompt}` to be short, then answers from a file beside the run folders.
        let answer = std::env::temp_dir().join(format!("keeper-answer-{}.txt", std::process::id()));
        std::fs::write(&answer, ANSWER).expect("answer");
        let command = format!(
            "echo {{root}} > root.txt; test \"$(wc -c < {{root}}/{PROMPT_FILE})\" -gt 131072 \
             && test \"$(printf %s {{prompt}} | wc -c)\" -lt 1000 && cat \"{}\"",
            answer.display()
        );
        let manifest = format!("\n[runners.keeper-line]\ncommand = '''{command}'''\n");
        let (root, composition) = composed(MANIFEST, &manifest);
        let env = inherited(&[]);
        let runner = rung(&composition, "keeper-line", &env);
        let ports = AskPorts {
            board: &board,
            design: Some(&design),
            ladder: vec![LadderRung {
                name: Rung::from("keeper-line"),
                runner: Ok(runner.as_ref()),
            }],
        };
        let state = composition.state_dir();
        let questions = ["rule: Is the header row the only row?".to_owned()];
        let query = AskQuery {
            task: TicketId::from(12),
            from: "programmer instance 7 on #1415",
            questions: &questions,
            max: 5,
            root: root.path(),
            state_dir: &state,
            cache_window: Duration::from_secs(0),
            now: SystemTime::now(),
        };

        let outcome = ask(&query, &ports).expect("the keeper ran");

        assert_eq!(outcome.lines[0].rung.as_deref(), Some("keeper-line"));
        assert_eq!(outcome.lines[0].verdict, "settled");
        let run = std::fs::read_dir(state.join("runs/programmer-instance-7-on-1415"))
            .expect("runs")
            .map(|entry| entry.expect("entry").path())
            .find(|path| path.join(PROMPT_FILE).is_file())
            .expect("the ask run's folder holds the prompt file");
        let granted = std::fs::read_to_string(run.join("root.txt")).expect("root.txt");
        let _ = std::fs::remove_file(&answer);
        assert_eq!(
            granted.trim(),
            run.display().to_string(),
            "the keeper's {{root}} is the ask run's folder and no other"
        );
    }

    #[test]
    fn the_keeper_takes_the_askers_place_or_the_task() {
        assert_eq!(keeper().to_string(), "keeper instance 7 on #1415");
        assert_eq!(
            keeper_instance("local", TicketId::from(1670)).to_string(),
            "keeper instance 1 on #1670"
        );
    }

    fn line(verdict: &str, answer: &str, check: CheckResult) -> LogLine {
        LogLine {
            time: 1_800_000_000,
            task: 83,
            from: "programmer-1".to_owned(),
            kind: "rule".to_owned(),
            question: "Is it so?".to_owned(),
            verdict: verdict.to_owned(),
            pages: Vec::new(),
            answer: answer.to_owned(),
            rung: None,
            check,
            read: Read::default(),
        }
    }

    fn outcome(lines: Vec<LogLine>) -> AskOutcome {
        let questions = lines
            .iter()
            .enumerate()
            .map(|(index, _)| {
                let text = format!(
                    "q{}: not settled\n    next: question ticket on #83 (door: no)\n",
                    index + 1
                );
                text.parse::<Answer>().expect("answer").questions.remove(0)
            })
            .collect();
        AskOutcome {
            answer: Answer { questions },
            lines,
            unknown_pages: Vec::new(),
        }
    }

    #[test]
    fn a_failed_citation_check_prints_its_line_and_exits_2() {
        let failed = line(
            "check failed",
            "q1: check failed — page 21594113 could not be read (design dir or index misconfigured)",
            CheckResult::Failed(vec!["page 21594113 could not be read".to_owned()]),
        );

        let (text, code) = report(&outcome(vec![failed]), false, false);

        assert_eq!(
            text,
            "q1: check failed — page 21594113 could not be read (design dir or index misconfigured)\n"
        );
        assert_eq!(code, BACKEND);
    }

    #[test]
    fn a_not_settled_prints_as_before_and_exits_0() {
        let silent = line("not settled", "", CheckResult::Passed);

        let (text, code) = report(&outcome(vec![silent]), false, false);

        assert_eq!(
            text,
            "q1: not settled\n    next: question ticket on #83 (door: no)\n"
        );
        assert_eq!(code, OK);
    }

    #[test]
    fn json_output_keeps_the_log_lines_and_the_exit_code_follows_the_check() {
        let failed = line(
            "check failed",
            "q1: check failed — page 1 could not be read (design dir or index misconfigured)",
            CheckResult::Failed(vec!["page 1 could not be read".to_owned()]),
        );

        let (text, code) = report(&outcome(vec![failed]), true, false);

        assert!(text.contains("\"verdict\":\"check failed\""), "{text}");
        assert_eq!(code, BACKEND);
    }

    #[test]
    fn the_cache_window_comes_from_the_manifest() {
        let (_root, default) = composition("");
        assert_eq!(cache_window(&default), Duration::from_secs(24 * 3600));
        let (_root, short) = composition("\n[ask]\ncache_hours = 2\n");
        assert_eq!(cache_window(&short), Duration::from_secs(2 * 3600));
    }

    #[test]
    fn a_rung_naming_a_runner_runs_on_it_and_a_model_rung_fills_model() {
        let (root, composition) =
            composition("\n[runners.claude]\ncommand = \"echo model={model}\"\n");
        let env = inherited(&[]);
        let local = rung(&composition, "local", &env);
        assert_eq!(transcript(local.as_ref(), root.path()), "local-model\n");
        let haiku = rung(&composition, "haiku", &env);
        assert_eq!(transcript(haiku.as_ref(), root.path()), "model=haiku\n");
    }

    #[test]
    fn a_model_rung_without_the_model_runner_fails_only_itself() {
        let (_root, composition) = composition("");
        let env = inherited(&[]);
        let task = TicketId::from(1670);
        assert!(runner_for(&composition, &Rung::from("local"), &keeper(), task, &env).is_ok());
        let error = runner_for(&composition, &Rung::from("sonnet"), &keeper(), task, &env)
            .err()
            .expect("no runner");
        assert_eq!(error, "no [runners.sonnet] and no [runners.claude]");
    }
}
