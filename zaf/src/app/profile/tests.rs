use std::collections::HashMap;
use std::fs;
use std::sync::Mutex;

use super::*;
use crate::composition::zaf_home;
use crate::ports::{GateRun, PortError};

/// A shell that records each line and answers with a fixed verdict; it never runs anything.
///
/// `claude plugin list` and `claude plugin marketplace list` answer with the listings it was given.
/// With [`RecordingShell::recording`], `claude plugin install` records the plugin in the
/// profile's `plugins/installed_plugins.json`, as Claude does.
struct RecordingShell {
    verdict: GateVerdict,
    plugins: String,
    marketplaces: String,
    records: Option<String>,
    /// The version `claude plugin update` brings an installed plugin to, when it reaches one.
    updates_to: Option<String>,
    lines: Mutex<Vec<String>>,
    /// What `claude mcp get zaf` shows per config dir; a dir not in it has no `zaf` server.
    mcp: Mutex<HashMap<String, String>>,
    /// The `claude mcp` subcommand that fails (`add-json`, `remove`), when one does.
    mcp_failing: Option<&'static str>,
}

/// What `claude mcp get zaf` shows for an entry other than zaf's.
const OTHER_MCP: &str = "zaf:\n  Scope: User config (available in all your projects)\n  Status: \u{2713} Connected\n  Type: stdio\n  Command: /elsewhere/zaf\n  Args: mcp\n  Environment:\n";
/// What `claude mcp get zaf` shows for zaf's own entry.
const OUR_MCP: &str = GET_SHOWS_OURS;

impl RecordingShell {
    /// Answers every plugin line with `verdict`. The `claude mcp` lines keep a state of their own
    /// (`get` shows what `add-json` wrote) and pass, so what a test asks of the pack stays apart.
    fn answering(verdict: GateVerdict) -> Self {
        Self {
            verdict,
            plugins: NO_PLUGINS.to_owned(),
            marketplaces: NO_MARKETPLACES.to_owned(),
            records: None,
            updates_to: None,
            lines: Mutex::new(Vec::new()),
            mcp: Mutex::new(HashMap::new()),
            mcp_failing: None,
        }
    }

    /// A shell whose `claude mcp <subcommand>` fails.
    fn failing_mcp(self, subcommand: &'static str) -> Self {
        Self {
            mcp_failing: Some(subcommand),
            ..self
        }
    }

    /// A shell whose profile `profile` already shows `output` for `claude mcp get zaf`.
    fn with_mcp(self, state: &Path, profile: &str, output: &str) -> Self {
        let home = state.join("profiles").join(profile);
        self.mcp
            .lock()
            .expect("lock")
            .insert(home.display().to_string(), output.to_owned());
        self
    }

    /// A shell whose `lean` and `build` profiles of `state` already hold zaf's MCP entry, for the
    /// tests that are about something else and rerun init on fresh shells.
    fn registered(self, state: &Path) -> Self {
        self.with_mcp(state, "lean", OUR_MCP)
            .with_mcp(state, "build", OUR_MCP)
    }

    /// Answers a `CLAUDE_CONFIG_DIR='<home>' claude mcp <subcommand> …` line.
    fn mcp_run(&self, line: &str) -> GateRun {
        let home = line.split('\'').nth(1).unwrap_or_default().to_owned();
        let (verdict, output) = if line.contains(" claude mcp get ") {
            match self.mcp.lock().expect("lock").get(&home) {
                Some(shown) => (GateVerdict::Passed, shown.clone()),
                None => (
                    GateVerdict::Failed,
                    "No MCP server found with name: zaf\n".to_owned(),
                ),
            }
        } else if self
            .mcp_failing
            .is_some_and(|sub| line.contains(&format!(" claude mcp {sub} ")))
        {
            (GateVerdict::Failed, "mcp said no".to_owned())
        } else if line.contains(" claude mcp add-json ") {
            self.mcp
                .lock()
                .expect("lock")
                .insert(home, OUR_MCP.to_owned());
            (GateVerdict::Passed, String::new())
        } else {
            self.mcp.lock().expect("lock").remove(&home);
            (GateVerdict::Passed, String::new())
        };
        GateRun { verdict, output }
    }

    /// A shell whose installs record the plugin at `version`.
    fn recording(self, version: &str) -> Self {
        Self {
            records: Some(version.to_owned()),
            ..self
        }
    }

    /// A shell whose `claude plugin update` brings the plugin to `version`.
    fn updating_to(self, version: &str) -> Self {
        Self {
            updates_to: Some(version.to_owned()),
            ..self
        }
    }

    /// `claude plugin update '<id>'` and `claude plugin uninstall '<id>'` on the profile named.
    fn update_or_uninstall(&self, line: &str) {
        let mut quoted = line.split('\'');
        let (Some(home), Some(id)) = (quoted.nth(1), quoted.nth(1)) else {
            return;
        };
        let home = Path::new(home);
        if line.contains(" claude plugin update ") {
            if let Some(version) = &self.updates_to {
                write_installed(home, id, Some(version));
            }
        } else if line.contains(" claude plugin uninstall ") {
            let _ = fs::remove_file(home.join(INSTALLED_PLUGINS_FILE));
        }
    }

    /// Writes the record of an install line: `CLAUDE_CONFIG_DIR='<home>' claude plugin install '<id>'`.
    fn record(&self, line: &str, version: &str) {
        let mut quoted = line.split('\'');
        let (Some(home), Some(id)) = (quoted.nth(1), quoted.nth(1)) else {
            return;
        };
        // As Claude Code does, an install over an installed plugin leaves the record as it is.
        if installed_version(Path::new(home), id).is_none() {
            write_installed(Path::new(home), id, Some(version));
        }
    }

    /// A passing shell whose profile already shows `plugins` and `marketplaces`.
    fn listing(plugins: &str, marketplaces: &str) -> Self {
        Self {
            plugins: plugins.to_owned(),
            marketplaces: marketplaces.to_owned(),
            ..Self::answering(GateVerdict::Passed)
        }
    }

    /// The lines run that are not `claude mcp` lines.
    fn lines(&self) -> Vec<String> {
        let mut lines = self.all_lines();
        lines.retain(|line| !line.contains(" claude mcp "));
        lines
    }

    /// The `claude mcp` lines run.
    fn mcp_lines(&self) -> Vec<String> {
        let mut lines = self.all_lines();
        lines.retain(|line| line.contains(" claude mcp "));
        lines
    }

    /// Every line run, in order.
    fn all_lines(&self) -> Vec<String> {
        self.lines.lock().expect("lock").clone()
    }
}

impl Shell for RecordingShell {
    fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
        self.lines.lock().expect("lock").push(line.to_string());
        if line.as_ref().contains(" claude mcp ") {
            return Ok(self.mcp_run(line.as_ref()));
        }
        if let Some(version) = &self.records
            && self.verdict == GateVerdict::Passed
            && line.as_ref().contains(" claude plugin install ")
        {
            self.record(line.as_ref(), version);
        }
        if self.verdict == GateVerdict::Passed {
            self.update_or_uninstall(line.as_ref());
        }
        let output = if line.as_ref().ends_with("claude plugin list") {
            self.plugins.clone()
        } else if line.as_ref().ends_with("claude plugin marketplace list") {
            self.marketplaces.clone()
        } else {
            "said no".to_owned()
        };
        Ok(GateRun {
            verdict: self.verdict,
            output,
        })
    }
}

const NO_PLUGINS: &str = "No plugins installed\n";
const NO_MARKETPLACES: &str = "No marketplaces configured\n";
/// What `claude plugin list` shows once the pack is in.
const KIT_LISTED: &str = "Installed plugins:\n\n  \u{276f} other@shelf\n    Version: 9.9.9\n    Scope: user\n    Status: enabled\n\n  \u{276f} kit@shelf\n    Version: 1.2.3\n    Scope: user\n    Status: enabled\n";
const SHELF_ADDED: &str =
    "Configured marketplaces:\n\n  \u{276f} shelf\n    Source: Directory (/somewhere)\n";

/// What Claude records in `<home>/plugins/installed_plugins.json` for an install of `id`:
/// `version` of `None` is an entry without one.
fn write_installed(home: &Path, id: &str, version: Option<&str>) {
    let entry = match version {
        Some(version) => json!({ "scope": "user", "version": version }),
        None => json!({ "scope": "user" }),
    };
    let record = json!({ "version": 2, "plugins": { id: [entry] } });
    fs::create_dir_all(home.join("plugins")).expect("plugins dir");
    fs::write(home.join(INSTALLED_PLUGINS_FILE), record.to_string()).expect("writes");
}

/// The `build` profile of `state` already has `id` installed at `version`.
fn installed(state: &Path, id: &str, version: Option<&str>) {
    write_installed(&state.join("profiles/build"), id, version);
}

#[test]
fn the_current_pack_tag_is_read_from_a_scratch_profile() {
    let scratch = tempfile::tempdir().expect("temp dir");
    let shell = RecordingShell::answering(GateVerdict::Passed).recording("2.1.0");
    let tag = current_pack_tag(&shell, scratch.path()).expect("learned");
    assert_eq!(tag, "teams-v2.1.0");
    let lines = shell.lines();
    assert!(
        lines
            .iter()
            .any(|line| line.contains("marketplace add 'ProgrammingCheetah/ways'"))
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("install 'teams@ways'"))
    );

    let unversioned = tempfile::tempdir().expect("temp dir");
    write_installed(unversioned.path(), "teams@ways", None);
    let shell = RecordingShell::answering(GateVerdict::Passed);
    assert!(matches!(
        current_pack_tag(&shell, unversioned.path()),
        Err(ProfileError::Install { .. })
    ));
}

/// `init` for a project rooted at the state folder's parent, with a shell that must stay unused.
fn init_here(state: &Path, manifest: &Manifest) -> Result<Report, ProfileError> {
    let shell = RecordingShell::answering(GateVerdict::Failed).registered(state);
    let root = state.parent().expect("a parent");
    let report = init_with(root, state, manifest, &shell, None);
    assert!(shell.lines().is_empty(), "no pack, no shell");
    report
}

/// [`stale`] for the project [`init_here`] makes: its root is the state folder's parent.
fn stale_here(state: &Path, manifest: &Manifest) -> Vec<StaleProfile> {
    stale(state.parent().expect("a parent"), state, manifest)
}

/// [`stale_homes`] for the project [`init_here`] makes.
fn stale_homes_here(state: &Path, manifest: &Manifest) -> Vec<StaleProfile> {
    stale_homes(state.parent().expect("a parent"), state, manifest)
}

const HEAD: &str =
    "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

fn manifest(extra: &str) -> Manifest {
    format!("{HEAD}{extra}").parse().expect("a valid manifest")
}

fn settings(state: &Path, profile: &str) -> Value {
    let text = fs::read_to_string(state.join("profiles").join(profile).join("settings.json"))
        .expect("settings");
    serde_json::from_str(&text).expect("settings parse")
}

fn strings(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .expect("an array")
        .iter()
        .map(|item| item.as_str().expect("a string"))
        .collect()
}

#[test]
fn each_named_profile_gets_its_files_and_folders() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let report = init_here(&state, &manifest("")).expect("generates");
    assert_eq!(report.profiles, ["lean", "build"]);
    for profile in ["lean", "build"] {
        let home = state.join("profiles").join(profile);
        assert!(home.join("settings.json").is_file());
        assert!(home.join("CLAUDE.md").is_file());
        for folder in PROFILE_DIRS {
            let folder = home.join(folder);
            assert!(folder.is_dir(), "{}", folder.display());
            assert_eq!(fs::read_dir(&folder).expect("reads").count(), 0);
        }
    }
    assert_eq!(
        report.written.len(),
        6,
        "settings, CLAUDE.md and the stamp each"
    );
    assert!(
        report
            .written
            .iter()
            .all(|file| file.change == Change::Created)
    );
}

/// `init_here` over a project whose root holds the given `.mcp.json`.
fn init_with_mcpjson(text: &str) -> (tempfile::TempDir, Result<Report, ProfileError>) {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::write(dir.path().join(".mcp.json"), text).expect("writes .mcp.json");
    let state = dir.path().join(".zaf");
    let report = init_here(&state, &manifest(""));
    (dir, report)
}

#[test]
fn settings_disable_claude_ai_connectors() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    for profile in ["lean", "build"] {
        assert_eq!(
            settings(&state, profile)["disableClaudeAiConnectors"],
            Value::Bool(true),
            "{profile}"
        );
    }
}

#[test]
fn settings_disable_each_project_mcpjson_server() {
    let (dir, report) = init_with_mcpjson(
        r#"{"mcpServers": {"other": {"command": "x"}, "basic-memory": {"command": "y"}}}"#,
    );
    report.expect("generates");
    let state = dir.path().join(".zaf");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        assert_eq!(
            strings(&settings["disabledMcpjsonServers"]),
            ["basic-memory", "other"],
            "{profile}"
        );
    }
}

#[test]
fn a_project_server_named_zaf_is_disabled_like_any_other() {
    let (dir, report) = init_with_mcpjson(r#"{"mcpServers": {"zaf": {}, "a": {}}}"#);
    report.expect("generates");
    let settings = settings(&dir.path().join(".zaf"), "lean");
    assert_eq!(strings(&settings["disabledMcpjsonServers"]), ["a", "zaf"]);
}

#[test]
fn settings_without_mcpjson_disable_none() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    for profile in ["lean", "build"] {
        assert_eq!(
            settings(&state, profile)["disabledMcpjsonServers"],
            serde_json::json!([]),
            "{profile}"
        );
    }
}

#[test]
fn malformed_mcpjson_fails_init() {
    for text in ["{not json", "[]", r#"{"mcpServers": []}"#] {
        let (dir, report) = init_with_mcpjson(text);
        let error = report.expect_err("a malformed .mcp.json fails init");
        let path = dir.path().join(".mcp.json");
        assert!(
            error.to_string().starts_with(&path.display().to_string()),
            "{text}: {error}"
        );
        assert!(!dir.path().join(".zaf/profiles/lean/settings.json").exists());
    }
}

#[test]
fn a_second_run_changes_nothing_and_says_so() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest =
        manifest("[gate]\nfull = \"just gate\"\n[forbidden]\ncommands = [\"git push\"]\n");
    init_here(&state, &manifest).expect("first");
    let before = fs::read(state.join("profiles/build/settings.json")).expect("reads");
    let second = init_here(&state, &manifest).expect("second");
    assert!(second.unchanged());
    assert_eq!(second.lines(), ["nothing changed"]);
    assert_eq!(
        fs::read(state.join("profiles/build/settings.json")).expect("reads"),
        before
    );
}

#[test]
fn a_hand_edited_file_is_rewritten_and_reported() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest("");
    init_here(&state, &manifest).expect("first");
    let edited = state.join("profiles/lean/CLAUDE.md");
    let original = fs::read(&edited).expect("reads");
    fs::write(&edited, "my own rules\n").expect("edits");
    let report = init_here(&state, &manifest).expect("second");
    assert_eq!(
        report.written,
        [Written {
            path: PathBuf::from("profiles/lean/CLAUDE.md"),
            change: Change::Rewritten
        }]
    );
    assert_eq!(report.lines(), ["rewritten profiles/lean/CLAUDE.md"]);
    assert_eq!(fs::read(&edited).expect("reads"), original);
}

#[test]
fn settings_carry_the_forbidden_commands_as_denies_and_the_gate_as_allows() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest(
        "[requires]\njj = \"*\"\ngh = \">=2\"\ncargo = \"*\"\n\
         [gate]\nfull = \"just gate\"\ntests = \"cargo test -p {crate} {name}\"\n\
         [forbidden]\ncommands = [\"git push\", \"rm -rf\"]\n",
    );
    init_here(&state, &manifest).expect("generates");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let permissions = &settings["permissions"];
        let deny = strings(&permissions["deny"]);
        for wanted in [
            "Bash(git push *)",
            "Bash(git push)",
            "Bash(git -* push *)",
            "Bash(git -* push)",
            "Bash(rm -rf *)",
            "Bash(rm -rf)",
            "Bash(rm -* -rf *)",
            "Bash(rm -* -rf)",
        ] {
            assert!(deny.contains(&wanted), "{profile} denies {wanted}");
        }
        let allow = strings(&permissions["allow"]);
        for wanted in ["mcp__zaf__*", "Bash(just gate)", "Bash(cargo test -p * *)"] {
            assert!(allow.contains(&wanted), "{profile} allows {wanted}");
        }
        assert!(settings.get("mcpServers").is_none());
    }
}

/// `[profiles] deny` (0.6.1 D11, #575 3.4): each rule lands in every profile's deny list after
/// zaf's own, in the manifest's order, and zaf's own rules stay as they were; a rule zaf already
/// holds is not written twice; a changed list makes the profiles stale; a value that is not a
/// rule string is refused when the manifest loads.
#[test]
fn profiles_deny_setting_takes_effect() {
    let base = "[requires]\ngh = \"*\"\n[forbidden]\ncommands = [\"git push\"]\n";
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest(base)).expect("generates without the setting");
    let own: Vec<Vec<String>> = ["lean", "build"]
        .iter()
        .map(|profile| {
            strings(&settings(&state, profile)["permissions"]["deny"])
                .into_iter()
                .map(str::to_owned)
                .collect()
        })
        .collect();
    let with = manifest(&format!(
        "{base}[profiles]\ndeny = [\"WebFetch\", \"Bash(curl *)\", \"Bash(gh)\"]\n"
    ));
    assert!(
        !stale_here(&state, &with).is_empty(),
        "a profile written without the rules is stale against a manifest with them"
    );
    init_here(&state, &with).expect("generates with the setting");
    assert!(stale_here(&state, &with).is_empty());
    for (profile, own) in ["lean", "build"].iter().zip(&own) {
        let written = settings(&state, profile);
        let deny = strings(&written["permissions"]["deny"]);
        assert!(own.contains(&"Bash(gh)".to_owned()), "zaf denies gh itself");
        let mut wanted: Vec<&str> = own.iter().map(String::as_str).collect();
        wanted.extend(["WebFetch", "Bash(curl *)"]);
        assert_eq!(deny, wanted, "{profile}: zaf's own, then the Engineer's");
    }
    for bad in [
        "[profiles]\ndeny = [3]\n",
        "[profiles]\ndeny = \"Bash(curl *)\"\n",
        "[profiles]\ndeny = [\"\"]\n",
        "[profiles]\ndeny = [\"Bash(curl *\"]\n",
        "[profiles]\ndeny = [\"Bash()\"]\n",
        "[profiles]\ndeny = [\" Bash(curl *)\"]\n",
        "[profiles]\ndeny = [\"curl http://x\"]\n",
        "[profiles]\ndeny = [\"(curl)\"]\n",
    ] {
        assert!(
            format!("{HEAD}{bad}").parse::<Manifest>().is_err(),
            "refused: {bad}"
        );
    }
}

#[test]
fn profiles_carry_the_hook() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let hooks = settings["hooks"].as_object().expect("hooks");
        assert_eq!(
            hooks.keys().collect::<Vec<_>>(),
            ["PostToolUse"],
            "{profile}: the report hook is the only one"
        );
        let entries = hooks["PostToolUse"].as_array().expect("entries");
        assert_eq!(entries.len(), 1, "{profile}");
        assert_eq!(entries[0]["matcher"], "*", "{profile}: every tool");
        assert_eq!(
            entries[0]["hooks"],
            json!([{ "type": "command", "command": "zaf hub report" }]),
            "{profile}"
        );
    }
}

#[test]
fn the_reports_file_is_git_ignored() {
    use crate::app::setup::IGNORE_LINES;
    assert_eq!(
        IGNORE_LINES[0], "*",
        "the state folder ignores what it does not list"
    );
    let reports = "hub/reports";
    for line in &IGNORE_LINES[1..] {
        let listed = line
            .strip_prefix('!')
            .expect("every line after the first lists a path")
            .trim_end_matches('*')
            .trim_end_matches('/');
        assert!(
            listed != reports && !reports.starts_with(&format!("{listed}/")),
            "{line} would track .zaf/{reports}"
        );
    }
}

#[test]
fn an_allow_that_is_forbidden_is_dropped() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let forbidding = manifest("[requires]\ngh = \"*\"\n[forbidden]\ncommands = [\"gh *\"]\n");
    init_here(&state, &forbidding).expect("generates");
    let settings = settings(&state, "lean");
    assert!(!strings(&settings["permissions"]["allow"]).contains(&"Bash(gh *)"));
}

#[test]
fn model_and_effort_come_from_the_roles_and_only_build_compacts() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    let lean = settings(&state, "lean");
    assert_eq!(lean["model"], "sonnet");
    assert_eq!(lean["effortLevel"], "high");
    assert!(lean.get("autoCompactWindow").is_none());
    let build = settings(&state, "build");
    assert_eq!(build["model"], "opus");
    assert_eq!(build["effortLevel"], "xhigh");
    assert_eq!(build["autoCompactWindow"], 150_000);
}

#[test]
fn max_effort_is_written_as_the_highest_value_the_setting_takes() {
    assert_eq!(effort_level(Effort::Max), "xhigh");
    assert_eq!(effort_level(Effort::Low), "low");
}

#[test]
fn claude_md_is_the_interface_then_the_project_rules_when_present() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    let path = state.join("profiles/lean/CLAUDE.md");
    let without = fs::read_to_string(&path).expect("reads");
    assert_eq!(without, format!("{}\n", INTERFACE_PAGE.trim_end()));
    fs::create_dir_all(state.join("roles")).expect("roles");
    fs::write(state.join(PROJECT_RULES), "Rule one.\n").expect("rules");
    let report = init_here(&state, &manifest("")).expect("again");
    assert_eq!(
        report.written.len(),
        4,
        "CLAUDE.md and the stamp, per profile"
    );
    let with = fs::read_to_string(&path).expect("reads");
    assert_eq!(with, format!("{without}\nRule one.\n"));
}

#[test]
fn profiles_without_a_generated_home_are_skipped_and_named() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let extra =
        "[roles.attended]\nmodel = \"opus\"\neffort = \"max\"\nprofile = \"design\"\nturns = 10\n";
    let report = init_here(&state, &manifest(extra)).expect("generates");
    assert_eq!(report.skipped, ["design"]);
    assert!(!state.join("profiles/design").exists());
}

#[test]
fn existing_session_folders_are_left_alone() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("first");
    let kept = state.join("profiles/lean/projects/session.jsonl");
    fs::write(&kept, "x").expect("writes");
    init_here(&state, &manifest("")).expect("second");
    assert_eq!(fs::read_to_string(kept).expect("reads"), "x");
}

/// `[requires]` and the gate's words allow no `Bash(<word> *)` rule (0.6.1 D11, QA C15): each of
/// these runs any code, so an instance runs its tests through `zaf test` and `zaf check`.
#[test]
fn profile_derives_no_word_star_rule() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(
        &state,
        &manifest(
            "[requires]\nmake = \"*\"\njj = \">=0.20\"\nzaf = \"2.0.0\"\ncargo = \"*\"\n\
             uv = \"*\"\nnpm = \"*\"\npython = \"*\"\nsh = \"*\"\n\
             [gate]\nfull = \"cd zaf && cargo fmt --check && make check && uv run pytest\"\n\
             light = \"npm test\"\ntests = \"python -m pytest -k {name}\"\n",
        ),
    )
    .expect("generates");
    let fixed: Vec<String> = read_only_tail(true);
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let allow = strings(&settings["permissions"]["allow"]);
        for word in [
            "make", "jj", "zaf", "cargo", "uv", "npm", "python", "sh", "cd",
        ] {
            let rule = format!("Bash({word} *)");
            assert!(!allow.contains(&rule.as_str()), "{profile} allows {rule}");
        }
        let derived: Vec<&&str> = allow
            .iter()
            .filter(|rule| rule.starts_with("Bash(") && rule.ends_with(" *)"))
            .filter(|rule| !rule[5..rule.len() - 3].contains(' '))
            .filter(|rule| !fixed.iter().any(|kept| kept == **rule))
            .collect();
        assert!(derived.is_empty(), "{profile} allows {derived:?}");
        assert_eq!(
            allow,
            with_read_only(
                &[
                    "mcp__zaf__*",
                    "Bash(cd zaf && cargo fmt --check && make check && uv run pytest)",
                    "Bash(npm test)",
                    "Bash(python -m pytest -k *)",
                ],
                true
            ),
            "{profile}: zaf, the exact gate lines, then the fixed read-only rules"
        );
    }
}

/// What the profile still allows with no word rule: each gate line exactly as written, the fixed
/// read-only basics, and git's read verbs, in a colocated repo and in a git project alike.
#[test]
fn profile_keeps_exact_gate_lines_and_git_read_verbs() {
    let gate = "[gate]\nfull = \"cd zaf && cargo fmt --check && cargo test\"\n\
                light = \"cargo fmt --check\"\ntests = \"cargo test -p {crate} {name}\"\n";
    for (extra, verbs) in [
        (
            "[requires]\njj = \"*\"\n",
            &["log", "show", "diff", "status", "blame"][..],
        ),
        (
            "[requires]\ngit = \"*\"\n[vcs]\nkind = \"git\"\n",
            &["status", "diff", "log", "show", "blame", "rev-parse"][..],
        ),
    ] {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = dir.path().join(".zaf");
        init_here(&state, &manifest(&format!("{extra}{gate}"))).expect("generates");
        for profile in ["lean", "build"] {
            let settings = settings(&state, profile);
            let allow = strings(&settings["permissions"]["allow"]);
            for wanted in [
                "Bash(cd zaf && cargo fmt --check && cargo test)",
                "Bash(cargo fmt --check)",
                "Bash(cargo test -p * *)",
            ] {
                assert!(allow.contains(&wanted), "{profile} lacks {wanted}");
            }
            for word in READ_ONLY {
                let rule = format!("Bash({word} *)");
                assert!(allow.contains(&rule.as_str()), "{profile} lacks {rule}");
            }
            for verb in verbs {
                let rule = format!("Bash(git {verb} *)");
                assert!(allow.contains(&rule.as_str()), "{profile} lacks {rule}");
            }
            for rule in ["Bash(cargo *)", "Bash(git *)", "Bash(jj *)"] {
                assert!(!allow.contains(&rule), "{profile} allows {rule}");
            }
            assert!(
                permitted(&settings, "cargo test -p zaf profile"),
                "{profile}"
            );
            assert!(!permitted(&settings, "cargo run"), "{profile}");
        }
    }
}

/// The rules a profile's allow list ends with: the read-only basics, and the `git` reads
/// when the repo is colocated.
fn read_only_tail(colocated: bool) -> Vec<String> {
    let mut tail: Vec<String> = READ_ONLY
        .iter()
        .map(|word| format!("Bash({word} *)"))
        .collect();
    if colocated {
        tail.extend(
            ["log", "show", "diff", "status", "blame"]
                .iter()
                .map(|verb| format!("Bash(git {verb} *)")),
        );
    }
    tail
}

/// `head`, the rules the manifest names, followed by the read-only tail.
fn with_read_only(head: &[&str], colocated: bool) -> Vec<String> {
    head.iter()
        .map(|rule| (*rule).to_owned())
        .chain(read_only_tail(colocated))
        .collect()
}

#[test]
fn every_profile_allows_the_read_only_shell_basics() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let allow = strings(&settings["permissions"]["allow"]);
        for word in [
            "ls", "cat", "head", "tail", "wc", "diff", "rg", "grep", "fd", "pwd", "echo", "printf",
            "for", "while", "test", "sort", "uniq", "cut", "stat", "du", "which",
        ] {
            let rule = format!("Bash({word} *)");
            assert!(allow.contains(&rule.as_str()), "{profile} allows {rule}");
        }
        assert!(
            !allow.iter().any(|rule| rule.starts_with("Bash(sh ")),
            "{profile}: no shell run from a string"
        );
    }
}

#[test]
fn no_allow_entry_can_write_or_run_arbitrary_commands() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let allow = strings(&settings["permissions"]["allow"]);
        for rule in ["Bash(env *)", "Bash(find *)", "Bash(sed *)", "Bash(awk *)"] {
            assert!(!allow.contains(&rule), "{profile} allows {rule}");
        }
        for rule in ["Bash(fd *)", "Bash(rg *)", "Bash(cat *)", "Bash(for *)"] {
            assert!(allow.contains(&rule), "{profile} lacks {rule}");
        }
    }
}

#[test]
fn a_colocated_repo_allows_the_git_read_verbs() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("[requires]\njj = \"*\"\n")).expect("generates");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let allow = strings(&settings["permissions"]["allow"]);
        for verb in ["log", "show", "diff", "status", "blame"] {
            let rule = format!("Bash(git {verb} *)");
            assert!(allow.contains(&rule.as_str()), "{profile} allows {rule}");
        }
    }
}

/// Claude Code's wildcard: `*` matches any text, spaces included, anywhere in the pattern.
/// A trailing ` *` that is the rule's only wildcard also matches the bare command
/// (`Bash(git log *)` matches `git log`).
fn wildcard(pattern: &str, text: &str) -> bool {
    if let Some(bare) = pattern.strip_suffix(" *")
        && !bare.contains('*')
        && bare == text
    {
        return true;
    }
    glob(pattern, text)
}

fn glob(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((head, rest)) => text.strip_prefix(head).is_some_and(|tail| {
            (0..=tail.len())
                .filter(|at| tail.is_char_boundary(*at))
                .any(|at| glob(rest, &tail[at..]))
        }),
    }
}

/// Whether a profile's rules, matched as Claude Code documents (a deny beats an allow), let
/// `command` run.
fn permitted(settings: &Value, command: &str) -> bool {
    let matches = |rules: &Value| {
        strings(rules).iter().any(|rule| {
            rule.strip_prefix("Bash(")
                .and_then(|rest| rest.strip_suffix(')'))
                .is_some_and(|pattern| wildcard(pattern, command))
        })
    };
    matches(&settings["permissions"]["allow"]) && !matches(&settings["permissions"]["deny"])
}

fn colocated_settings(profile: &str) -> (tempfile::TempDir, Value) {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("[requires]\njj = \"*\"\n")).expect("generates");
    let settings = settings(&state, profile);
    (dir, settings)
}

#[test]
fn a_colocated_profile_allows_no_git_output_flag() {
    for profile in ["lean", "build"] {
        let (_dir, settings) = colocated_settings(profile);
        for command in [
            "git log --output=x",
            "git show --output=x",
            "git diff --output=x",
            "git log --output x",
            "git diff HEAD --output=x",
            "git log -p --output=/tmp/x main",
            "FOO=1 git log --output=x",
        ] {
            assert!(!permitted(&settings, command), "{profile} allows {command}");
        }
        assert!(permitted(&settings, "git log -p main"), "{profile}");
    }
}

#[test]
fn a_colocated_profile_allows_no_git_global_option() {
    for profile in ["lean", "build"] {
        let (_dir, settings) = colocated_settings(profile);
        for command in [
            "git -C /tmp status",
            "git -c core.pager=x status",
            "git --git-dir=/tmp/x log",
            "git --git-dir /tmp/x log",
            "git --work-tree=/tmp status",
            "git --exec-path=/tmp status",
            "git --config-env=a=B status",
            "GIT_CONFIG_COUNT=1 git log",
        ] {
            assert!(!permitted(&settings, command), "{profile} allows {command}");
        }
    }
}

#[test]
fn a_colocated_profile_still_allows_git_status_and_blame() {
    for profile in ["lean", "build"] {
        let (_dir, settings) = colocated_settings(profile);
        for command in ["git status", "git status --short", "git blame src/main.rs"] {
            assert!(permitted(&settings, command), "{profile} lacks {command}");
        }
    }
}

#[test]
fn a_profile_without_jj_denies_no_git_rule_and_allows_none() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    let settings = settings(&state, "lean");
    for key in ["allow", "deny"] {
        assert!(
            !strings(&settings["permissions"][key])
                .iter()
                .any(|rule| rule.starts_with("Bash(git")),
            "{key}"
        );
    }
}

#[test]
fn no_writing_git_verb_is_allowed_and_without_jj_no_git_at_all() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("[requires]\njj = \"*\"\n")).expect("generates");
    let plain = dir.path().join("plain").join(".zaf");
    init_here(&plain, &manifest("")).expect("generates");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        for rule in strings(&settings["permissions"]["allow"]) {
            if let Some(verb) = rule.strip_prefix("Bash(git ") {
                let verb = verb.split([' ', ')']).next().expect("a verb");
                assert!(
                    ["log", "show", "diff", "status", "blame"].contains(&verb),
                    "{profile} allows the writing verb {rule}"
                );
            }
        }
        let allow = strings(&settings["permissions"]["allow"]);
        for verb in [
            "push", "commit", "checkout", "reset", "add", "rebase", "merge", "switch", "restore",
            "clean", "stash", "tag", "branch", "fetch", "pull",
        ] {
            let rule = format!("Bash(git {verb} *)");
            assert!(!allow.contains(&rule.as_str()), "{profile} allows {rule}");
        }
        assert!(
            !allow.contains(&"Bash(git *)"),
            "{profile} allows all of git"
        );
        let plain_settings = self::settings(&plain, profile);
        assert!(
            !strings(&plain_settings["permissions"]["allow"])
                .iter()
                .any(|rule| rule.starts_with("Bash(git")),
            "{profile}: no jj, no git"
        );
    }
}

#[test]
fn a_project_requiring_nothing_allows_only_zaf_and_its_gate() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("[gate]\nfull = \"make check\"\n")).expect("generates");
    let settings = settings(&state, "lean");
    assert_eq!(
        strings(&settings["permissions"]["allow"]),
        with_read_only(&["mcp__zaf__*", "Bash(make check)"], false)
    );
}

#[test]
fn tools_are_found_across_every_separator_and_builtins_are_skipped() {
    assert_eq!(
        tool_rules(&CommandLine::from("cd a; b | c || d && FOO=1 e")),
        ["Bash(b *)", "Bash(c *)", "Bash(d *)", "Bash(e *)"]
    );
}

#[test]
fn shell_tools_get_no_wildcard_rule() {
    for line in [
        "sh scripts/zaf-tests.sh {name}",
        "bash -c make",
        "zsh x",
        "dash x",
        "env X=1 b",
        "FOO=1 sh x",
        "xargs b",
        "nohup b",
        "timeout 5 b",
        "time b",
        "nice b",
        "sudo b",
        "doas b",
        "/bin/sh x",
        "cd a && sh x | bash y",
    ] {
        assert_eq!(
            tool_rules(&CommandLine::from(line)),
            Vec::<String>::new(),
            "{line}"
        );
    }
    assert_eq!(
        tool_rules(&CommandLine::from("cd a && sh x && cargo test")),
        ["Bash(cargo *)"]
    );
}

#[test]
fn a_shell_gate_command_is_allowed_exactly_and_never_as_a_wildcard_shell() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(
        &state,
        &manifest("[gate]\nfull = \"make check\"\ntests = \"sh scripts/zaf-tests.sh {name}\"\n"),
    )
    .expect("generates");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let allow = strings(&settings["permissions"]["allow"]);
        assert!(
            allow.contains(&"Bash(sh scripts/zaf-tests.sh *)"),
            "{profile}"
        );
        assert!(!allow.contains(&"Bash(sh *)"), "{profile}");
    }
}

#[test]
fn a_forbidden_tool_is_not_allowed_by_the_gate_rules() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(
        &state,
        &manifest("[gate]\nfull = \"cd x && gh pr\"\n[forbidden]\ncommands = [\"gh\"]\n"),
    )
    .expect("generates");
    let settings = settings(&state, "build");
    let allow = strings(&settings["permissions"]["allow"]);
    assert!(!allow.contains(&"Bash(gh *)"));
    assert!(allow.contains(&"Bash(cd x && gh pr)"));
}

/// The project root's marketplace file: marketplace `shelf` listing plugin `kit` at `source`.
fn write_marketplace(root: &Path, source: &str) {
    fs::create_dir_all(root.join(".claude-plugin")).expect("marketplace dir");
    let catalog = json!({
        "name": "shelf",
        "plugins": [
            { "name": "other", "source": "./plugins/other" },
            { "name": "kit", "source": source },
        ],
    });
    fs::write(root.join(MARKETPLACE_FILE), catalog.to_string()).expect("writes");
}

/// `init` for a project rooted at the state folder's parent, through `shell`.
fn init_through(
    state: &Path,
    manifest: &Manifest,
    shell: &RecordingShell,
) -> Result<Report, ProfileError> {
    let root = state.parent().expect("a parent");
    init_with(root, state, manifest, shell, None)
}

const PATH_PACK: &str = "[pack]\npath = \"vendor/kit\"\n";

#[test]
fn a_pack_from_a_path_is_registered_through_claude_under_the_profile_home() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    write_marketplace(dir.path(), "./vendor/kit/");
    let shell = RecordingShell::listing(NO_PLUGINS, NO_MARKETPLACES);
    let report = init_through(&state, &manifest(PATH_PACK), &shell).expect("generates");
    let home = state.join("profiles/build").display().to_string();
    let env = format!("CLAUDE_CONFIG_DIR='{home}' claude plugin");
    assert_eq!(
        shell.lines(),
        [
            format!("{env} marketplace list"),
            format!("{env} marketplace add '{}'", dir.path().display()),
            format!("{env} install 'kit@shelf'"),
        ],
        "only the profile that carries plugins (build) is registered, lean runs plugin-free"
    );
    assert!(!report.unchanged());
    assert!(
        report
            .lines()
            .contains(&"installed kit@shelf into profiles/build".to_owned())
    );
    assert!(
        !state.join("profiles/build/plugins/kit").exists(),
        "no raw copy of the pack"
    );
    let build = settings(&state, "build");
    assert_eq!(build["enabledPlugins"], json!({ "kit@shelf": true }));
    assert!(settings(&state, "lean").get("enabledPlugins").is_none());
}

#[test]
fn a_rerun_whose_installed_record_shows_the_pack_installs_nothing_and_changes_nothing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    write_marketplace(dir.path(), "./vendor/kit");
    installed(&state, "kit@shelf", Some("1.2.3"));
    let shell = RecordingShell::listing(NO_PLUGINS, NO_MARKETPLACES);
    let manifest = manifest(PATH_PACK);
    init_through(&state, &manifest, &shell).expect("first");
    let second = init_through(&state, &manifest, &shell).expect("again");
    assert!(second.unchanged(), "{:?}", second.lines());
    assert_eq!(second.lines(), ["nothing changed"]);
    assert!(
        shell.lines().is_empty(),
        "no plugin command at all: {:?}",
        shell.lines()
    );
}

/// The pack's own manifest at `vendor/kit`, declaring `version`.
fn write_plugin(root: &Path, version: &str) {
    let dir = root.join("vendor/kit/.claude-plugin");
    fs::create_dir_all(&dir).expect("plugin dir");
    let plugin = json!({ "name": "kit", "version": version });
    fs::write(dir.join("plugin.json"), plugin.to_string()).expect("writes");
}

#[test]
fn profile_init_updates_a_changed_pack() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    write_marketplace(dir.path(), "./vendor/kit");
    write_plugin(dir.path(), "1.3.0");
    // The profile holds 1.2.3; the pack now declares 1.3.0.
    installed(&state, "kit@shelf", Some("1.2.3"));
    let shell = RecordingShell::listing(NO_PLUGINS, SHELF_ADDED);
    let report = init_through(&state, &manifest(PATH_PACK), &shell).expect("updates");
    let home = state.join("profiles/build").display().to_string();
    let env = format!("CLAUDE_CONFIG_DIR='{home}' claude plugin");
    assert_eq!(
        shell.lines(),
        [
            format!("{env} marketplace update 'shelf'"),
            format!("{env} update 'kit@shelf'"),
        ],
        "only the profile that carries plugins is updated, and nothing is installed again"
    );
    assert!(
        report
            .lines()
            .contains(&"updated kit@shelf to 1.3.0 in profiles/build".to_owned()),
        "{:?}",
        report.lines()
    );
    assert!(!report.unchanged());
}

#[test]
fn a_rerun_with_the_same_pack_version_issues_no_plugin_command() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    write_marketplace(dir.path(), "./vendor/kit");
    write_plugin(dir.path(), "1.2.3");
    installed(&state, "kit@shelf", Some("1.2.3"));
    let shell = RecordingShell::listing(NO_PLUGINS, SHELF_ADDED).registered(&state);
    let report = init_through(&state, &manifest(PATH_PACK), &shell).expect("generates");
    assert!(
        shell.lines().is_empty(),
        "no plugin command: {:?}",
        shell.lines()
    );
    assert!(report.installed.is_empty());
}

#[test]
fn a_failed_pack_update_is_an_error_naming_the_line() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    write_marketplace(dir.path(), "./vendor/kit");
    write_plugin(dir.path(), "2.0.0");
    installed(&state, "kit@shelf", Some("1.2.3"));
    let shell = FailingUpdate(RecordingShell::listing(NO_PLUGINS, SHELF_ADDED));
    let root = state.parent().expect("a parent");
    let result = init_with(root, &state, &manifest(PATH_PACK), &shell, None);
    let Err(ProfileError::Install { line, .. }) = result else {
        panic!("an install error");
    };
    assert!(line.ends_with("marketplace update 'shelf'"), "{line}");
}

/// A shell that answers like [`RecordingShell`] but fails every `update`.
struct FailingUpdate(RecordingShell);

impl Shell for FailingUpdate {
    fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
        let mut ran = self.0.run(line)?;
        if line.as_ref().contains(" update ") {
            ran.verdict = GateVerdict::Failed;
        }
        Ok(ran)
    }
}

#[test]
fn a_marketplace_already_added_is_not_added_again() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    write_marketplace(dir.path(), "./vendor/kit");
    let shell = RecordingShell::listing(NO_PLUGINS, SHELF_ADDED);
    init_through(&state, &manifest(PATH_PACK), &shell).expect("generates");
    let lines = shell.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].ends_with("claude plugin marketplace list"));
    assert!(lines[1].ends_with("claude plugin install 'kit@shelf'"));
    assert!(lines.iter().all(|line| !line.contains("marketplace add")));
}

#[test]
fn a_pack_path_the_marketplace_does_not_list_is_an_error() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    write_marketplace(dir.path(), "./plugins/elsewhere");
    let shell = RecordingShell::answering(GateVerdict::Passed);
    let result = init_through(&state, &manifest(PATH_PACK), &shell);
    let Err(ProfileError::Marketplace { reason, .. }) = result else {
        panic!("a marketplace error");
    };
    assert!(reason.contains("vendor/kit"), "{reason}");
    assert!(shell.lines().is_empty());
}

#[test]
fn a_missing_marketplace_file_is_an_error() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let shell = RecordingShell::answering(GateVerdict::Passed);
    let result = init_through(&state, &manifest(PATH_PACK), &shell);
    assert!(matches!(result, Err(ProfileError::Marketplace { .. })));
}

#[test]
fn a_failed_claude_command_is_an_error_naming_the_line() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    write_marketplace(dir.path(), "./vendor/kit");
    let shell = RecordingShell::answering(GateVerdict::Failed);
    let result = init_through(&state, &manifest(PATH_PACK), &shell);
    let Err(ProfileError::Install { line, output }) = result else {
        panic!("an install error");
    };
    assert!(line.ends_with("claude plugin marketplace list"), "{line}");
    assert_eq!(output, NO_MARKETPLACES.trim());
}

#[test]
fn a_marketplace_is_listed_by_its_own_word() {
    assert!(lists_marketplace(SHELF_ADDED, "shelf"));
    assert!(!lists_marketplace(SHELF_ADDED, "shel"));
    assert!(!lists_marketplace(NO_MARKETPLACES, "shelf"));
}

#[test]
fn settings_enable_the_pack_and_never_wait_on_a_prompt() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    write_marketplace(dir.path(), "./vendor/kit");
    init_through(
        &state,
        &manifest(&format!(
            "{PATH_PACK}[forbidden]\ncommands = [\"git push\"]\n"
        )),
        &RecordingShell::listing(NO_PLUGINS, SHELF_ADDED),
    )
    .expect("generates");
    let build = settings(&state, "build");
    assert_eq!(build["enabledPlugins"], json!({ "kit@shelf": true }));
    assert_eq!(build["permissions"]["defaultMode"], "acceptEdits");
    assert!(strings(&build["permissions"]["allow"]).contains(&"mcp__zaf__*"));
    assert!(strings(&build["permissions"]["deny"]).contains(&"Bash(git push)"));
    let lean = settings(&state, "lean");
    assert_eq!(lean["permissions"]["defaultMode"], "acceptEdits");
    assert!(lean.get("enabledPlugins").is_none());
    init_here(&state, &manifest("")).expect("without a pack");
    assert!(settings(&state, "build").get("enabledPlugins").is_none());
}

/// The version the fake `claude plugin install` records for what it installs.
const TEAMS_RECORDED: &str = "2.1.0";

fn manifest_with_tag(tag: &str) -> Manifest {
    manifest(&format!("[pack]\ntag = \"{tag}\"\n"))
}

#[test]
fn tag_mode_adds_the_marketplace_then_installs_teams_at_ways() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest_with_tag("teams-v2.1.0");
    let shell = RecordingShell::answering(GateVerdict::Passed).recording(TEAMS_RECORDED);
    let report = init_through(&state, &manifest, &shell).expect("generates");
    let home = state.join("profiles/build");
    let env = format!("CLAUDE_CONFIG_DIR='{}' claude plugin", home.display());
    assert_eq!(
        shell.lines(),
        [
            format!("{env} marketplace list"),
            format!("{env} marketplace add 'ProgrammingCheetah/ways'"),
            format!("{env} install 'teams@ways'"),
        ],
        "no `--marketplace`, no `teams@<tag>`"
    );
    assert!(
        report
            .lines()
            .contains(&"installed teams@ways into profiles/build".to_owned())
    );
    assert_eq!(
        fs::read_to_string(home.join("plugins").join(INSTALLED_TAG_FILE)).expect("marker"),
        "2.1.0\n",
        "the marker holds the version installed_version read"
    );
    assert_eq!(
        settings(&state, "build")["enabledPlugins"]["teams@ways"],
        true
    );
    let again = init_through(&state, &manifest, &shell).expect("again");
    assert_eq!(
        shell.lines().len(),
        3,
        "a rerun whose marker matches issues no plugin command"
    );
    assert!(again.unchanged());
    let newer = RecordingShell::answering(GateVerdict::Passed).recording("2.2.0");
    init_through(&state, &manifest_with_tag("v2.2.0"), &newer).expect("a new tag");
    assert!(
        newer.lines().iter().any(|line| line.contains(" install ")),
        "a new tag installs again"
    );
}

const WAYS_ADDED: &str =
    "Configured marketplaces:\n\n  \u{276f} ways\n    Source: GitHub (ProgrammingCheetah/ways)\n";

/// A state folder whose `build` profile holds the pack at `have`.
fn tagged_at(have: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    installed(&state, "teams@ways", Some(have));
    (dir, state)
}

fn build_version(state: &Path) -> Option<String> {
    installed_version(&state.join("profiles/build"), "teams@ways")
}

#[test]
fn tagged_pack_at_an_older_version_is_updated() {
    let shell = RecordingShell::listing(NO_PLUGINS, WAYS_ADDED)
        .recording("2.1.5")
        .updating_to("2.1.5");
    let (_dir, state) = tagged_at("2.1.4");
    init_through(&state, &manifest_with_tag("teams-v2.1.5"), &shell).expect("updates");
    let env = format!(
        "CLAUDE_CONFIG_DIR='{}' claude plugin",
        state.join("profiles/build").display()
    );
    assert_eq!(
        shell.lines(),
        [
            format!("{env} marketplace update 'ways'"),
            format!("{env} update 'teams@ways'"),
        ]
    );
    assert_eq!(build_version(&state).as_deref(), Some("2.1.5"));
}

#[test]
fn tagged_pack_is_installed_again_when_an_update_does_not_reach_the_tag() {
    let shell = RecordingShell::listing(NO_PLUGINS, WAYS_ADDED).recording("2.1.5");
    let (_dir, state) = tagged_at("2.1.4");
    init_through(&state, &manifest_with_tag("teams-v2.1.5"), &shell).expect("installs again");
    let lines = shell.lines();
    let position = |word: &str| {
        lines
            .iter()
            .position(|line| line.contains(word))
            .unwrap_or_else(|| panic!("no {word} in {lines:?}"))
    };
    assert!(position(" update 'teams@ways'") < position(" uninstall 'teams@ways'"));
    assert!(position(" uninstall 'teams@ways'") < position(" install 'teams@ways'"));
    assert_eq!(build_version(&state).as_deref(), Some("2.1.5"));
}

#[test]
fn tagged_pack_already_in_runs_nothing() {
    let (_dir, state) = tagged_at("2.1.5");
    let shell = RecordingShell::listing(NO_PLUGINS, WAYS_ADDED).registered(&state);
    init_through(&state, &manifest_with_tag("v2.1.5"), &shell).expect("generates");
    assert!(shell.lines().is_empty(), "{:?}", shell.lines());
}

#[test]
fn tag_marker_is_not_believed_over_the_installed_version() {
    let shell = RecordingShell::listing(NO_PLUGINS, WAYS_ADDED)
        .recording("2.1.5")
        .updating_to("2.1.5");
    let (_dir, state) = tagged_at("2.1.4");
    let plugins = state.join("profiles/build/plugins");
    fs::write(plugins.join(INSTALLED_TAG_FILE), "2.1.5\n").expect("a lying marker");
    init_through(&state, &manifest_with_tag("teams-v2.1.5"), &shell).expect("updates");
    assert!(
        shell
            .lines()
            .iter()
            .any(|line| line.contains(" update 'teams@ways'")),
        "{:?}",
        shell.lines()
    );
    assert_eq!(build_version(&state).as_deref(), Some("2.1.5"));
}

#[test]
fn tag_mode_skips_a_marketplace_already_added() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let ways = "Configured marketplaces:\n\n  \u{276f} ways\n    Source: GitHub (ProgrammingCheetah/ways)\n";
    let shell = RecordingShell::listing(NO_PLUGINS, ways).recording(TEAMS_RECORDED);
    init_through(&state, &manifest_with_tag("2.1.0"), &shell).expect("generates");
    let lines = shell.lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].ends_with("claude plugin marketplace list"));
    assert!(lines[1].ends_with("claude plugin install 'teams@ways'"));
}

#[test]
fn tag_mode_version_mismatch_exits_1() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let shell = RecordingShell::answering(GateVerdict::Passed).recording("2.0.3");
    let result = init_through(&state, &manifest_with_tag("teams-v2.1.0"), &shell);
    let error = result.expect_err("a version mismatch");
    assert_eq!(
        error.to_string(),
        "pack teams is 2.0.3, manifest asks teams-v2.1.0"
    );
    assert!(error.is_refusal(), "exit 1, not a failed backend");
    assert!(
        !state
            .join("profiles/build/plugins")
            .join(INSTALLED_TAG_FILE)
            .exists(),
        "no marker for a version the manifest did not ask for"
    );
    assert!(state.join("profiles/build/settings.json").is_file());
}

#[test]
fn a_tag_names_its_version_without_a_leading_v_or_teams_v() {
    assert_eq!(tag_version("2.1.0"), "2.1.0");
    assert_eq!(tag_version("v2.1.0"), "2.1.0");
    assert_eq!(tag_version("teams-v2.1.0"), "2.1.0");
}

#[test]
fn a_failed_install_is_an_error_naming_the_line() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let shell = RecordingShell::answering(GateVerdict::Failed);
    let result = init_through(&state, &manifest_with_tag("teams-v2.1.0"), &shell);
    let Err(ProfileError::Install { line, output }) = result else {
        panic!("an install error");
    };
    assert!(line.ends_with("claude plugin marketplace list"), "{line}");
    assert_eq!(output, NO_MARKETPLACES.trim());
    assert!(
        !state
            .join("profiles/build/plugins")
            .join(INSTALLED_TAG_FILE)
            .exists()
    );
}

/// A shell that answers like [`RecordingShell`] but fails every `install`.
struct FailingInstall(RecordingShell);

impl Shell for FailingInstall {
    fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
        let mut ran = self.0.run(line)?;
        if line.as_ref().contains(" install ") {
            ran.verdict = GateVerdict::Failed;
        }
        Ok(ran)
    }
}

#[test]
fn a_failed_pack_install_leaves_the_settings_written() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest =
        manifest("[pack]\ntag = \"teams-v2.1.0\"\n[forbidden]\ncommands = [\"git push\"]\n");
    let shell = FailingInstall(RecordingShell::answering(GateVerdict::Passed));
    let root = state.parent().expect("a parent");
    let result = init_with(root, &state, &manifest, &shell, None);
    let Err(ProfileError::Install { line, .. }) = result else {
        panic!("an install error naming the failed line");
    };
    assert!(
        line.ends_with("claude plugin install 'teams@ways'"),
        "{line}"
    );
    let build = settings(&state, "build");
    assert!(strings(&build["permissions"]["deny"]).contains(&"Bash(git push)"));
    assert_eq!(build["enabledPlugins"]["teams@ways"], true);
    assert!(state.join("profiles/build/CLAUDE.md").is_file());
}

/// The `claude mcp` lines a profile at `state/profiles/<name>` is registered with, when fresh.
fn fresh_mcp_lines(state: &Path, name: &str) -> [String; 2] {
    let env = format!(
        "CLAUDE_CONFIG_DIR='{}'",
        state.join("profiles").join(name).display()
    );
    [
        format!("{env} claude mcp get zaf"),
        format!(
            "{env} claude mcp add-json --scope user zaf '{{\"type\":\"stdio\",\"command\":\"zaf\",\"args\":[\"mcp\"]}}'"
        ),
    ]
}

#[test]
fn registers_zaf_mcp_on_a_fresh_profile() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let shell = RecordingShell::answering(GateVerdict::Passed);
    let report = init_through(&state, &manifest(""), &shell).expect("generates");
    let [lean_get, lean_add] = fresh_mcp_lines(&state, "lean");
    let [build_get, build_add] = fresh_mcp_lines(&state, "build");
    assert_eq!(
        shell.mcp_lines(),
        [lean_get, lean_add, build_get, build_add],
        "each generated profile, the one with no pack too"
    );
    assert!(shell.lines().is_empty(), "no pack, no plugin command");
    assert!(
        report
            .lines()
            .contains(&"registered zaf's MCP in profiles/lean".to_owned()),
        "{:?}",
        report.lines()
    );
    assert!(state.join("profiles/lean").join(STAMP_FILE).is_file());
}

#[test]
fn rerun_issues_no_mcp_command_when_registered() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let shell = RecordingShell::answering(GateVerdict::Passed);
    let manifest = manifest("");
    init_through(&state, &manifest, &shell).expect("first");
    let first = shell.mcp_lines().len();
    let second = init_through(&state, &manifest, &shell).expect("again");
    let again = shell.mcp_lines();
    assert_eq!(
        again[first..],
        [
            fresh_mcp_lines(&state, "lean")[0].clone(),
            fresh_mcp_lines(&state, "build")[0].clone()
        ],
        "a `get` per profile and nothing else"
    );
    assert!(second.unchanged(), "{:?}", second.lines());
}

#[test]
fn replaces_a_different_zaf_entry_in_a_profile() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let shell = RecordingShell::answering(GateVerdict::Passed)
        .with_mcp(&state, "lean", OTHER_MCP)
        .with_mcp(&state, "build", OUR_MCP);
    init_through(&state, &manifest(""), &shell).expect("generates");
    let env = format!(
        "CLAUDE_CONFIG_DIR='{}'",
        state.join("profiles/lean").display()
    );
    let lines = shell.mcp_lines();
    assert_eq!(lines[0], format!("{env} claude mcp get zaf"));
    assert_eq!(
        lines[1],
        format!("{env} claude mcp remove --scope user zaf")
    );
    assert_eq!(lines[2], fresh_mcp_lines(&state, "lean")[1]);
    assert_eq!(
        lines[3..],
        [fresh_mcp_lines(&state, "build")[0].clone()],
        "the profile that already holds our entry is only read"
    );
}

#[test]
fn failed_mcp_add_leaves_no_stamp() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let shell = RecordingShell::answering(GateVerdict::Passed).failing_mcp("add-json");
    let result = init_through(&state, &manifest(""), &shell);
    let Err(ProfileError::Install { line, output }) = result else {
        panic!("an install error naming the failed command");
    };
    assert!(
        line.contains(" claude mcp add-json --scope user zaf "),
        "{line}"
    );
    assert_eq!(output, "mcp said no");
    let lean = state.join("profiles/lean");
    assert!(!lean.join(STAMP_FILE).exists(), "no fresh stamp");
    assert!(
        lean.join("settings.json").is_file(),
        "the settings stay written"
    );
}

#[test]
fn a_failed_mcp_remove_is_an_error_naming_the_command() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let shell = RecordingShell::answering(GateVerdict::Passed)
        .with_mcp(&state, "lean", OTHER_MCP)
        .failing_mcp("remove");
    let result = init_through(&state, &manifest(""), &shell);
    let Err(ProfileError::Install { line, .. }) = result else {
        panic!("an install error naming the failed command");
    };
    assert!(
        line.ends_with("claude mcp remove --scope user zaf"),
        "{line}"
    );
    assert!(
        shell
            .mcp_lines()
            .iter()
            .all(|line| !line.contains("add-json")),
        "no add after a failed remove"
    );
}

#[test]
fn init_and_doctor_read_one_installed_version() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    write_marketplace(dir.path(), "./vendor/kit");
    write_plugin(dir.path(), "2.1.0");
    installed(&state, "kit@shelf", Some("2.0.3"));
    // `claude plugin list` would say 2.1.0; nothing reads it.
    let listing = KIT_LISTED.replace("1.2.3", "2.1.0");
    let shell = RecordingShell::listing(&listing, SHELF_ADDED);
    let manifest = manifest(PATH_PACK);
    let home = state.join("profiles/build");
    assert_eq!(
        installed_version(&home, "kit@shelf"),
        Some("2.0.3".to_owned())
    );
    let checks = crate::app::doctor::packs(dir.path(), &manifest);
    let [build] = &checks[..] else {
        panic!("one profile carries the pack");
    };
    assert_eq!(build.version.as_deref(), Some("2.0.3"));
    assert!(build.stale(), "doctor sees the stale pack init sees");
    assert!(build.line().contains("zaf profile init updates it"));
    let report = init_through(&state, &manifest, &shell).expect("updates");
    let env = format!("CLAUDE_CONFIG_DIR='{}' claude plugin", home.display());
    assert_eq!(
        shell.lines(),
        [
            format!("{env} marketplace update 'shelf'"),
            format!("{env} update 'kit@shelf'"),
        ],
        "init no longer reads `claude plugin list`"
    );
    assert!(
        report
            .lines()
            .contains(&"updated kit@shelf to 2.1.0 in profiles/build".to_owned())
    );
}

#[test]
fn the_installed_version_is_what_installed_plugins_records() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let home = state.join("profiles/build");
    assert_eq!(installed_version(&home, "kit@shelf"), None, "no file");
    installed(&state, "kit@shelf", Some("1.2.3"));
    assert_eq!(
        installed_version(&home, "kit@shelf"),
        Some("1.2.3".to_owned())
    );
    assert_eq!(installed_version(&home, "kit@elsewhere"), None);
    installed(&state, "kit@shelf", None);
    assert_eq!(
        installed_version(&home, "kit@shelf"),
        Some("unknown".to_owned()),
        "installed with no version"
    );
}

/// A Claude home in `dir`; logged in when `login` is given.
fn a_claude_home(dir: &Path, login: Option<&str>) -> PathBuf {
    let claude_home = dir.join("claude-home");
    fs::create_dir(&claude_home).expect("claude home");
    if let Some(login) = login {
        fs::write(claude_home.join(CREDENTIALS_FILE), login).expect("credentials");
    }
    claude_home
}

/// `init` with no pack, against `claude_home`.
fn init_against(state: &Path, claude_home: &Path) -> Report {
    let shell = RecordingShell::answering(GateVerdict::Failed).registered(state);
    let root = state.parent().expect("a parent");
    init_with(root, state, &manifest(""), &shell, Some(claude_home)).expect("generates")
}

#[test]
fn profile_init_links_the_home_credentials() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let claude_home = a_claude_home(dir.path(), Some("old"));
    let source = claude_home.join(CREDENTIALS_FILE);
    let report = init_against(&state, &claude_home);
    for profile in ["lean", "build"] {
        let relative = PathBuf::from("profiles")
            .join(profile)
            .join(CREDENTIALS_FILE);
        let link = state.join(&relative);
        assert_eq!(
            fs::read_link(&link).expect("a symlink"),
            source,
            "{profile}"
        );
        assert!(
            report.written.contains(&Written {
                path: relative,
                change: Change::Created
            }),
            "{:?}",
            report.written
        );
        assert!(links_to_claude_home(&link, &claude_home), "{profile}");
    }
    fs::write(
        state.join("profiles/lean").join(CREDENTIALS_FILE),
        "rotated",
    )
    .expect("writes");
    assert_eq!(
        fs::read_to_string(state.join("profiles/build").join(CREDENTIALS_FILE)).expect("reads"),
        "rotated",
        "a token one profile rotates reaches every other profile"
    );
    assert_eq!(fs::read_to_string(&source).expect("reads"), "rotated");
    let again = init_against(&state, &claude_home);
    assert!(again.unchanged(), "{:?}", again.lines());
}

/// `init` with no pack, against `claude_home`, with or without a zaf login.
fn init_logged(state: &Path, claude_home: &Path, zaf_login: bool) -> Report {
    let shell = RecordingShell::answering(GateVerdict::Failed).registered(state);
    let root = state.parent().expect("a parent");
    let manifest = manifest("");
    init_for(root, state, &manifest, &shell, Some(claude_home), zaf_login).expect("generates")
}

#[test]
fn profile_init_links_no_credentials_when_zaf_has_a_login() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let claude_home = a_claude_home(dir.path(), Some("kept"));
    let relative = |profile: &str| {
        PathBuf::from("profiles")
            .join(profile)
            .join(CREDENTIALS_FILE)
    };

    init_logged(&state, &claude_home, true);
    for profile in ["lean", "build"] {
        assert!(fs::symlink_metadata(state.join(relative(profile))).is_err());
    }

    init_logged(&state, &claude_home, false);
    let report = init_logged(&state, &claude_home, true);
    for profile in ["lean", "build"] {
        assert!(fs::symlink_metadata(state.join(relative(profile))).is_err());
        let removed = Written {
            path: relative(profile),
            change: Change::Removed,
        };
        assert!(report.written.contains(&removed), "{:?}", report.written);
    }
    assert_eq!(
        fs::read_to_string(claude_home.join(CREDENTIALS_FILE)).expect("reads"),
        "kept"
    );

    let own = state.join(relative("build"));
    fs::write(&own, "its own").expect("writes");
    let again = init_logged(&state, &claude_home, true);
    assert!(again.unchanged(), "{:?}", again.lines());
    assert_eq!(fs::read_to_string(&own).expect("reads"), "its own");
}

#[test]
fn profile_init_keeps_the_link_without_a_login() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let claude_home = a_claude_home(dir.path(), Some("kept"));
    init_logged(&state, &claude_home, false);
    let again = init_logged(&state, &claude_home, false);
    assert!(again.unchanged(), "{:?}", again.lines());
    for profile in ["lean", "build"] {
        let link = state.join("profiles").join(profile).join(CREDENTIALS_FILE);
        assert!(links_to_claude_home(&link, &claude_home), "{profile}");
    }
}

#[test]
fn profile_init_writes_no_credentials_when_the_home_has_none() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let claude_home = a_claude_home(dir.path(), None);
    let report = init_against(&state, &claude_home);
    assert_eq!(report.written.len(), 6, "{:?}", report.written);
    let link = state.join("profiles/build").join(CREDENTIALS_FILE);
    assert!(fs::symlink_metadata(&link).is_err());

    symlink(
        dir.path().join("nowhere"),
        claude_home.join(CREDENTIALS_FILE),
    )
    .expect("a dangling link");
    init_against(&state, &claude_home);
    assert!(
        fs::symlink_metadata(&link).is_err(),
        "a dangling link in the home is not its file"
    );
}

#[test]
fn profile_init_leaves_what_is_already_at_the_path_alone() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let claude_home = a_claude_home(dir.path(), Some("live"));
    let build = state.join("profiles/build");
    let lean = state.join("profiles/lean");
    fs::create_dir_all(&build).expect("build");
    fs::create_dir_all(&lean).expect("lean");
    let copy = build.join(CREDENTIALS_FILE);
    fs::write(&copy, "my copy").expect("a copy");
    let elsewhere = dir.path().join("elsewhere.json");
    let foreign = lean.join(CREDENTIALS_FILE);
    symlink(&elsewhere, &foreign).expect("a dangling link elsewhere");

    let report = init_against(&state, &claude_home);

    assert!(
        report
            .written
            .iter()
            .all(|file| !file.path.ends_with(CREDENTIALS_FILE)),
        "{:?}",
        report.written
    );
    let kind = fs::symlink_metadata(&copy).expect("there").file_type();
    assert!(kind.is_file(), "the copy stays a regular file");
    assert_eq!(fs::read_to_string(&copy).expect("reads"), "my copy");
    assert_eq!(fs::read_link(&foreign).expect("a link"), elsewhere);
    assert!(!links_to_claude_home(&foreign, &claude_home));
}

/// Whether the permission pattern `pattern` matches `line`: `*` matches any text, spaces included.
fn pattern_matches(pattern: &str, line: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let (first, rest) = parts.split_first().expect("a split has a part");
    let Some(mut tail) = line.strip_prefix(first) else {
        return false;
    };
    let Some((last, middle)) = rest.split_last() else {
        return tail.is_empty();
    };
    for part in middle {
        match tail.find(part) {
            Some(at) => tail = &tail[at + part.len()..],
            None => return false,
        }
    }
    tail.ends_with(last) && tail.len() >= last.len()
}

#[test]
fn forbidden_denies_match_flags_before_the_name() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest(
        "[forbidden]\ncommands = [\"gh pr merge\", \"zaf do pr-merge\", \"zaf do land\", \
         \"zaf do --tier machine land\"]\n",
    );
    init_here(&state, &manifest).expect("generates");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let deny = strings(&settings["permissions"]["deny"]);
        let denied = |line: &str| {
            deny.iter().any(|rule| {
                // File rules (`Read(...)`, `Edit(...)`) match no command line.
                let Some(pattern) = rule
                    .strip_prefix("Bash(")
                    .and_then(|rest| rest.strip_suffix(')'))
                else {
                    return false;
                };
                // The rules that deny every `zaf` are not what this test is about.
                pattern != "zaf" && pattern != "zaf *" && pattern_matches(pattern, line)
            })
        };
        for line in [
            "zaf do land",
            "zaf do land 12",
            "zaf do pr-merge 12",
            "zaf --more do land 12",
            "zaf --json do pr-merge 12",
            "zaf do --json pr-merge 12",
            "zaf do --tier=machine land 12",
            "zaf do --tier machine land 12",
            "zaf --more do --tier machine pr-merge 12",
            "gh pr merge 12",
        ] {
            assert!(denied(line), "{profile} lets `{line}` through: {deny:?}");
        }
        // What is not forbidden stays allowed: other actions, other verbs, the merge actions.
        for line in [
            "zaf do slice-merge 12",
            "zaf --more do slice-merge 12",
            "zaf do release",
            "zaf do --tier machine release",
            "zaf do landing",
            "zaf board ready",
            "zaf --more check 12",
        ] {
            assert!(!denied(line), "{profile} denies `{line}`: {deny:?}");
        }
    }
}

/// The deny patterns of `manifest`'s generated profiles, per profile.
///
/// Only the Bash patterns the manifest brings: the boundary rules every profile carries whatever
/// the manifest says ([`boundary_rules`]) are left out, and tested on their own.
fn denies_of(manifest: &Manifest) -> Vec<(&'static str, Vec<String>)> {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, manifest).expect("generates");
    let boundary = hardened_deny(dir.path(), &state);
    ["lean", "build"]
        .into_iter()
        .map(|profile| {
            let settings = settings(&state, profile);
            let patterns = strings(&settings["permissions"]["deny"])
                .into_iter()
                .filter(|rule| !boundary.iter().any(|own| own == rule))
                .filter_map(|rule| {
                    rule.strip_prefix("Bash(")
                        .and_then(|rest| rest.strip_suffix(')'))
                        .map(str::to_owned)
                })
                .collect();
            (profile, patterns)
        })
        .collect()
}

/// Asserts every line matches a deny in every profile, naming the profile and line when not.
fn assert_denied(manifest: &Manifest, lines: &[&str]) {
    for (profile, patterns) in denies_of(manifest) {
        for line in lines {
            assert!(
                patterns
                    .iter()
                    .any(|pattern| pattern_matches(pattern, line)),
                "{profile} lets `{line}` through: {patterns:?}"
            );
        }
    }
}

#[test]
fn forbidden_entries_get_flag_forms() {
    let forbidding = manifest("[forbidden]\ncommands = [\"jj git push\", \"gh pr merge\"]\n");
    for (profile, patterns) in denies_of(&forbidding) {
        for wanted in [
            "jj git push",
            "jj git push *",
            "jj -* git push",
            "jj -* git push *",
            "gh pr merge",
            "gh pr merge *",
            "gh -* pr merge",
            "gh -* pr merge *",
        ] {
            assert!(patterns.iter().any(|p| p == wanted), "{profile}: {wanted}");
        }
    }
    assert_denied(
        &forbidding,
        &[
            "jj git push",
            "jj git push --bookmark x",
            "jj --no-pager git push",
            "jj --color=never git push",
            "jj --no-pager git push -b x",
            "gh -R owner/repo pr merge 12",
            "gh pr merge 12",
        ],
    );
    // A tool alone is denied by its bare and with-arguments forms; it gets no flag form.
    let whole = manifest("[forbidden]\ncommands = [\"rm\"]\n");
    for (_, patterns) in denies_of(&whole) {
        assert_eq!(patterns, ["rm *", "rm", "zaf *", "zaf"]);
    }
}

#[test]
fn between_words_skips_zaf_entries() {
    let forbidding = manifest(
        "[forbidden]\ncommands = [\"zaf do land\", \"zaf forge merge\", \"jj git push\"]\n",
    );
    for (profile, patterns) in denies_of(&forbidding) {
        assert!(
            !patterns
                .iter()
                .any(|p| p.starts_with("zaf *") && p != "zaf *"),
            "{profile}: {patterns:?}"
        );
        for wanted in ["jj *git *push", "jj *git *push *"] {
            assert!(patterns.iter().any(|p| p == wanted), "{profile}: {wanted}");
        }
    }
    assert_denied(
        &forbidding,
        &[
            "zaf forge --json merge 12",
            "zaf forge --more merge",
            "zaf --json forge merge",
        ],
    );
    for (profile, patterns) in denies_of(&forbidding) {
        for line in [
            "zaf board question 1 \"do we land this\"",
            "zaf board report 1 \"do land\"",
            "zaf ask -t 1 \"fact: do we land\"",
        ] {
            assert!(
                !patterns
                    .iter()
                    .filter(|pattern| *pattern != "zaf" && *pattern != "zaf *")
                    .any(|pattern| pattern_matches(pattern, line)),
                "{profile} denies `{line}`"
            );
        }
    }
}

#[test]
fn between_words_kept_for_other_tools() {
    let forbidding = manifest("[forbidden]\ncommands = [\"jj git push\", \"gh pr merge\"]\n");
    assert_denied(
        &forbidding,
        &["jj git --no-pager push", "gh pr -R owner/repo merge 12"],
    );
}

#[test]
fn zaf_forbidden_verbs_keep_flag_and_do_forms() {
    let forbidding = manifest("[forbidden]\ncommands = [\"zaf do land\"]\n");
    for (profile, patterns) in denies_of(&forbidding) {
        for wanted in [
            "zaf do land",
            "zaf do land *",
            "zaf -* do land",
            "zaf -* do land *",
            "zaf do -* land",
            "zaf do -* land *",
            "zaf -* do -* land",
            "zaf -* do -* land *",
        ] {
            assert!(patterns.iter().any(|p| p == wanted), "{profile}: {wanted}");
        }
    }
}

#[test]
fn profile_denies_push_and_merge_with_options_between() {
    let forbidding = manifest("[forbidden]\ncommands = [\"jj git push\", \"gh pr merge\"]\n");
    assert_denied(
        &forbidding,
        &[
            "jj git --no-pager push",
            "jj git push",
            "jj --no-pager git push",
            "jj git --no-pager push -b x",
            "gh pr -R owner/repo merge 12",
            "gh pr merge 12",
            "gh -R owner/repo pr merge 12",
        ],
    );
}

#[test]
fn profile_denies_gh_api_writes() {
    let gh = manifest("[requires]\ngh = \"*\"\n");
    assert_denied(
        &gh,
        &[
            "gh api -X POST repos/o/r/issues",
            "gh api -XPOST repos/o/r/issues",
            "gh api --method PUT repos/o/r/x",
            "gh api --method=DELETE repos/o/r/x",
            "gh api repos/o/r/x -X PATCH",
            "gh api -X post repos/o/r/issues",
            "gh -R o/r api -X POST x",
            "gh api repos/o/r/issues -f title=x",
            "gh api -F body=@f repos/o/r/issues",
            "gh api --field a=b x",
            "gh api --raw-field a=b x",
            "gh api --input f.json x",
            "gh api graphql -f query=x",
        ],
    );
}

/// The hatch rules of `gh` leave its reads alone; the profile denies `gh` altogether all the same
/// (0.6.1 D11, `profile_denies_printenv_gh_and_credentials`).
#[test]
fn gh_hatches_leave_api_reads_alone() {
    let gh = manifest("[requires]\ngh = \"*\"\n");
    for (profile, patterns) in denies_of(&gh) {
        for line in [
            "gh api repos/o/r/pulls/1",
            "gh api -X GET repos/o/r/pulls",
            "gh api --method GET repos/o/r/pulls",
            "gh api repos/o/my-fork/pulls --paginate",
            "gh pr view 12",
        ] {
            assert!(
                !patterns
                    .iter()
                    .any(|pattern| pattern_matches(pattern, line)),
                "{profile} denies `{line}`: {patterns:?}"
            );
        }
    }
}

#[test]
fn required_jj_denies_its_hatches() {
    let jj = manifest("[requires]\njj = \"*\"\n");
    for (profile, patterns) in denies_of(&jj) {
        for sub in ["util", "config set", "config edit"] {
            for wanted in [
                format!("jj {sub}"),
                format!("jj {sub} *"),
                format!("jj -* {sub}"),
                format!("jj -* {sub} *"),
            ] {
                assert!(patterns.contains(&wanted), "{profile}: {wanted}");
            }
        }
    }
    assert_denied(
        &jj,
        &[
            "jj util exec -- sh x.sh",
            "jj --no-pager util exec -- sh x.sh",
            "jj config set --user x y",
            "jj config edit --user",
            "jj --config aliases.x=x x",
            "jj --config=aliases.x=x x",
            "jj log --config-file x.toml",
            "jj log --config aliases.x=x",
        ],
    );
    // The rest of jj stays out of the denies.
    for (profile, patterns) in denies_of(&jj) {
        for line in [
            "jj log",
            "jj --no-pager log -r x",
            "jj config list",
            "jj diff",
        ] {
            assert!(
                !patterns
                    .iter()
                    .any(|pattern| pattern_matches(pattern, line)),
                "{profile} denies `{line}`: {patterns:?}"
            );
        }
    }
}

#[test]
fn jj_profile_denies_each_hatch_form() {
    let jj = manifest("[requires]\njj = \"*\"\n");
    for (profile, patterns) in denies_of(&jj) {
        for sub in [
            "util",
            "config set",
            "config edit",
            "run",
            "workspace add",
            "gerrit",
            "git clone",
            "git init",
            "git remote",
        ] {
            for wanted in [
                format!("jj {sub}"),
                format!("jj {sub} *"),
                format!("jj -* {sub}"),
                format!("jj -* {sub} *"),
            ] {
                assert!(patterns.contains(&wanted), "{profile}: {wanted}");
            }
        }
        for wanted in [
            "jj *--tool*",
            "jj *-R*",
            "jj *--repository*",
            "jj *--config*",
        ] {
            assert!(patterns.iter().any(|p| p == wanted), "{profile}: {wanted}");
        }
    }
    assert_denied(
        &jj,
        &[
            "jj run -- sh -c id",
            "jj --no-pager run x",
            "jj workspace add /tmp/x",
            "jj gerrit upload",
            "jj git clone u d",
            "jj git init d",
            "jj git remote add o u",
            "jj diff --tool prog",
            "jj diff --tool=prog",
            "jj --tool prog diff",
            "jj log -R /tmp/other",
            "jj log -R/tmp/other",
            "jj -R /tmp/other log",
            "jj log --repository /tmp/other",
            "jj log --repository=/tmp/other",
            "jj util exec -- sh x.sh",
            "jj config set --user x y",
        ],
    );
    for (profile, patterns) in denies_of(&jj) {
        for line in [
            "jj log -r x",
            "jj diff",
            "jj workspace list",
            "jj git fetch",
            "jj config list",
        ] {
            assert!(
                !patterns
                    .iter()
                    .any(|pattern| pattern_matches(pattern, line)),
                "{profile} denies `{line}`: {patterns:?}"
            );
        }
    }
}

#[test]
fn required_gh_denies_its_hatches() {
    let gh = manifest("[requires]\ngh = \"*\"\n");
    for (profile, patterns) in denies_of(&gh) {
        for sub in ["alias", "extension"] {
            for wanted in [
                format!("gh {sub}"),
                format!("gh {sub} *"),
                format!("gh -* {sub}"),
                format!("gh -* {sub} *"),
            ] {
                assert!(patterns.contains(&wanted), "{profile}: {wanted}");
            }
        }
    }
    assert_denied(
        &gh,
        &[
            "gh alias set --shell x sh",
            "gh extension install o/r",
            "gh -R o/r alias list",
            "gh --repo o/r extension list",
        ],
    );
    for (profile, patterns) in denies_of(&gh) {
        for line in ["gh pr view 12", "gh -R o/r issue list", "gh api repos/o/r"] {
            assert!(
                !patterns
                    .iter()
                    .any(|pattern| pattern_matches(pattern, line)),
                "{profile} denies `{line}`: {patterns:?}"
            );
        }
    }
}

#[test]
fn required_yarn_denies_its_hatches() {
    let yarn = manifest("[requires]\nyarn = \"*\"\n");
    for (profile, patterns) in denies_of(&yarn) {
        for sub in ["exec", "node", "dlx"] {
            for wanted in [
                format!("yarn {sub}"),
                format!("yarn {sub} *"),
                format!("yarn -* {sub}"),
                format!("yarn -* {sub} *"),
            ] {
                assert!(patterns.contains(&wanted), "{profile}: {wanted}");
            }
        }
    }
    assert_denied(
        &yarn,
        &[
            "yarn dlx x",
            "yarn exec sh",
            "yarn node x.js",
            "yarn --cwd web dlx x",
        ],
    );
    for (profile, patterns) in denies_of(&yarn) {
        for line in ["yarn install", "yarn test", "yarn --cwd web build"] {
            assert!(
                !patterns
                    .iter()
                    .any(|pattern| pattern_matches(pattern, line)),
                "{profile} denies `{line}`: {patterns:?}"
            );
        }
    }
    // A gate line that runs yarn allows it, so its hatches are denied too.
    let gated = manifest("[gate]\nfull = \"cd web && yarn test\"\n");
    assert_denied(&gated, &["yarn dlx x", "yarn --cwd web exec sh"]);
}

#[test]
fn required_npm_denies_its_hatches_and_keeps_what_a_frontend_task_runs() {
    let npm = manifest("[requires]\nnpm = \"*\"\nnode = \"*\"\n");
    for (profile, patterns) in denies_of(&npm) {
        for sub in [
            "exec",
            "x",
            "explore",
            "init",
            "create",
            "innit",
            "config set",
            "config edit",
            "c set",
            "c edit",
            "set",
        ] {
            for wanted in [
                format!("npm {sub}"),
                format!("npm {sub} *"),
                format!("npm -* {sub}"),
                format!("npm -* {sub} *"),
            ] {
                assert!(patterns.contains(&wanted), "{profile}: {wanted}");
            }
        }
    }
    assert_denied(
        &npm,
        &[
            "npm exec -- sh x.sh",
            "npm exec -c 'sh x.sh'",
            "npm x cowsay",
            "npm --prefix zaf/web exec sh",
            "npm explore vite -- sh x.sh",
            "npm init some-package",
            "npm create vite",
            "npm config set script-shell /tmp/x",
            "npm c set script-shell=/tmp/x",
            "npm set script-shell=/tmp/x",
            "npm config edit",
        ],
    );
    for (profile, patterns) in denies_of(&npm) {
        for line in [
            "npm ci",
            "npm install",
            "npm install --save-dev vitest",
            "npm run build",
            "npm run-script build",
            "npm test",
            "npm run test -- Controls",
            "npm --prefix zaf/web run build",
            "npm config get script-shell",
            "node x.js",
        ] {
            assert!(
                !patterns
                    .iter()
                    .any(|pattern| pattern_matches(pattern, line)),
                "{profile} denies `{line}`: {patterns:?}"
            );
        }
    }
    // A gate line that runs npm allows it, so its hatches are denied too.
    let gated = manifest("[gate]\nfull = \"cd web && npm test\"\n");
    assert_denied(&gated, &["npm exec sh", "npm --prefix web x cowsay"]);
}

#[test]
fn a_tool_not_allowed_adds_no_hatch() {
    let without_yarn = manifest("[requires]\njj = \"*\"\ngh = \"*\"\n");
    for (profile, patterns) in denies_of(&without_yarn) {
        assert!(
            !patterns.iter().any(|pattern| pattern.starts_with("yarn")),
            "{profile} denies yarn: {patterns:?}"
        );
    }
    let bare = manifest("");
    for (profile, patterns) in denies_of(&bare) {
        assert_eq!(patterns, ["zaf *", "zaf"], "{profile}");
    }
    // Forbidding a command does not allow its tool, so it brings no hatch either.
    let forbidding = manifest("[forbidden]\ncommands = [\"yarn publish\"]\n");
    for (profile, patterns) in denies_of(&forbidding) {
        assert!(
            !patterns.iter().any(|pattern| pattern.contains("dlx")),
            "{profile}: {patterns:?}"
        );
    }
}

#[test]
fn a_forbidden_line_names_its_action_whatever_its_flags() {
    for (line, name) in [
        ("zaf do land", Some("land")),
        ("zaf do --tier machine land", Some("land")),
        ("zaf do --tier=machine land", Some("land")),
        ("zaf --more do land 12", Some("land")),
        ("gh pr merge", None),
        ("zaf do", None),
        ("zaf board ready", None),
        ("zaf do --tier machine", None),
    ] {
        assert_eq!(forbidden_action(line), name, "{line}");
    }
}

#[test]
fn the_claude_home_is_only_ever_under_an_absolute_home() {
    assert_eq!(
        claude_home_under(Some(OsString::from("/home/someone"))),
        Some(PathBuf::from("/home/someone/.claude"))
    );
    assert_eq!(claude_home_under(None), None);
    assert_eq!(claude_home_under(Some(OsString::new())), None);
    assert_eq!(claude_home_under(Some(OsString::from("relative"))), None);
}

#[test]
fn a_link_through_another_spelling_of_the_home_still_leads_to_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let claude_home = a_claude_home(dir.path(), Some("live"));
    let alias = dir.path().join("alias");
    symlink(&claude_home, &alias).expect("an alias of the home");
    let link = dir.path().join(CREDENTIALS_FILE);
    symlink(alias.join(CREDENTIALS_FILE), &link).expect("a link");
    assert!(links_to_claude_home(&link, &claude_home));

    let other = tempfile::tempdir().expect("temp dir");
    let logged_out = a_claude_home(other.path(), None);
    let waiting = other.path().join(CREDENTIALS_FILE);
    symlink(logged_out.join(CREDENTIALS_FILE), &waiting).expect("a link");
    assert!(
        links_to_claude_home(&waiting, &logged_out),
        "the home's file is the target even while the home is logged out"
    );
}

const FORBIDDEN_PUSH: &str = "[forbidden]\ncommands = [\"git push\"]\n";
const FORBIDDEN_MERGE: &str = "[forbidden]\ncommands = [\"gh pr merge\"]\n";

#[test]
fn profile_init_writes_a_stamp() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest(FORBIDDEN_PUSH);
    let first = init_here(&state, &manifest).expect("first");
    for profile in ["lean", "build"] {
        let text = fs::read_to_string(state.join("profiles").join(profile).join(STAMP_FILE))
            .expect("the stamp");
        let stamp: Value = serde_json::from_str(&text).expect("the stamp parses");
        assert_eq!(stamp["zaf"], env!("CARGO_PKG_VERSION"));
        let parts: Vec<&str> = stamp["parts"]
            .as_object()
            .expect("parts")
            .keys()
            .map(String::as_str)
            .collect();
        let mut named = PARTS.to_vec();
        named.sort_unstable();
        assert_eq!(parts, named);
    }
    assert!(
        first
            .written
            .iter()
            .any(|file| file.path.ends_with(STAMP_FILE))
    );
    assert!(stale_here(&state, &manifest).is_empty());

    let second = init_here(&state, &manifest).expect("second");
    assert!(
        second.unchanged(),
        "a rerun writes no file, the stamp included"
    );
    assert_eq!(second.lines(), ["nothing changed"]);
}

#[test]
fn editing_forbidden_makes_a_profile_stale() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest(FORBIDDEN_PUSH)).expect("init");
    let edited = manifest(FORBIDDEN_MERGE);
    let named = stale_here(&state, &edited);
    assert_eq!(named.len(), 2, "lean and build");
    for profile in &named {
        assert_eq!(profile.reasons, [Reason::Changed("forbidden".to_owned())]);
    }
    assert_eq!(
        named[1].line(),
        "profile build is older than the manifest (forbidden changed)"
    );

    init_here(&state, &edited).expect("init again");
    assert!(stale_here(&state, &edited).is_empty());
}

/// The deny rules name the project's root and state folder by absolute path, so a project moved
/// since its profiles were made has them stale, never run with rules for the old paths.
#[test]
fn a_moved_project_makes_its_profiles_stale() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join("before/.zaf");
    let manifest = manifest(FORBIDDEN_PUSH);
    init_here(&state, &manifest).expect("init");
    assert!(stale_here(&state, &manifest).is_empty());

    fs::rename(dir.path().join("before"), dir.path().join("after")).expect("moved");
    let moved = dir.path().join("after/.zaf");
    let named = stale_here(&moved, &manifest);
    assert_eq!(named.len(), 2, "lean and build");
    for profile in &named {
        assert_eq!(
            profile.reasons,
            [
                Reason::Changed("root".to_owned()),
                Reason::Changed("state".to_owned())
            ]
        );
    }

    // Generated again where it is, each profile guards the paths it now has.
    init_here(&moved, &manifest).expect("init again");
    assert!(stale_here(&moved, &manifest).is_empty());
    let deny = strings(&settings(&moved, "build")["permissions"]["deny"])
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let before = dir.path().join("before").display().to_string();
    assert!(
        deny.iter().all(|rule| !rule.contains(&before)),
        "a rule for the old path is left: {deny:?}"
    );

    // A state folder moved alone, its root staying, is named too.
    let elsewhere = dir.path().join("state-elsewhere");
    fs::rename(&moved, &elsewhere).expect("moved");
    let named = stale(&dir.path().join("after"), &elsewhere, &manifest);
    assert_eq!(named.len(), 2, "lean and build");
    for profile in &named {
        assert_eq!(profile.reasons, [Reason::Changed("state".to_owned())]);
    }
}

#[test]
fn a_changed_gate_and_changed_project_rules_are_named_too() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("init");
    let gated = manifest("[gate]\nfull = \"just gate\"\n");
    assert_eq!(
        stale_here(&state, &gated)[0].reasons,
        [Reason::Changed("gate".to_owned())]
    );

    init_here(&state, &gated).expect("init again");
    fs::create_dir_all(state.join("roles")).expect("roles");
    fs::write(state.join("roles/project.md"), "Be brief.\n").expect("rules");
    assert_eq!(
        stale_here(&state, &gated)[0].reasons,
        [Reason::Changed("roles/project.md".to_owned())]
    );
}

#[test]
fn a_profile_without_a_stamp_is_stale() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest("");
    init_here(&state, &manifest).expect("init");
    fs::remove_file(state.join("profiles/build").join(STAMP_FILE)).expect("remove");
    let named = stale_here(&state, &manifest);
    assert_eq!(named.len(), 1);
    assert_eq!(named[0].reasons, [Reason::NoStamp]);
    assert_eq!(
        named[0].line(),
        "profile build has no stamp: run zaf profile init"
    );

    fs::write(state.join("profiles/build").join(STAMP_FILE), "not json").expect("garbage");
    assert_eq!(stale_here(&state, &manifest)[0].reasons, [Reason::NoStamp]);
}

/// Rewrites the build profile's stamp after `edit` changed its JSON.
fn edit_build_stamp(state: &Path, edit: impl FnOnce(&mut Value)) {
    let file = state.join("profiles/build").join(STAMP_FILE);
    let text = fs::read_to_string(&file).expect("stamp");
    let mut stamp: Value = serde_json::from_str(&text).expect("parses");
    edit(&mut stamp);
    fs::write(&file, stamp.to_string()).expect("rewrite");
}

#[test]
fn stamp_records_the_generation() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("init");
    for profile in ["lean", "build"] {
        let text = fs::read_to_string(state.join("profiles").join(profile).join(STAMP_FILE))
            .expect("the stamp");
        let stamp: Value = serde_json::from_str(&text).expect("the stamp parses");
        assert_eq!(stamp["generation"], Value::from(GENERATION));
    }
}

#[test]
fn stamp_from_another_zaf_with_same_generation_is_current() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest(FORBIDDEN_PUSH);
    init_here(&state, &manifest).expect("init");
    edit_build_stamp(&state, |stamp| stamp["zaf"] = Value::from("0.0.1"));
    assert!(stale_here(&state, &manifest).is_empty());
}

#[test]
fn a_stamp_of_another_generation_reads_plainly() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest(FORBIDDEN_PUSH);
    init_here(&state, &manifest).expect("init");
    edit_build_stamp(&state, |stamp| {
        stamp["zaf"] = Value::from("0.0.1");
        stamp["generation"] = Value::from(GENERATION + 1);
    });
    let named = stale_here(&state, &manifest);
    assert_eq!(named.len(), 1);
    assert_eq!(named[0].reasons, [Reason::Generation("0.0.1".to_owned())]);
    assert_eq!(
        named[0].line(),
        "profile build is of another profile generation (written by zaf 0.0.1): run zaf profile init"
    );
}

#[test]
fn a_newer_generation_is_not_called_older() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest(FORBIDDEN_PUSH);
    init_here(&state, &manifest).expect("init");
    edit_build_stamp(&state, |stamp| {
        stamp["zaf"] = Value::from("9.0.0");
        stamp["generation"] = Value::from(GENERATION + 1);
    });
    let named = stale_here(&state, &manifest);
    let line = stale_line(&named).expect("stale");
    assert_eq!(
        line,
        "profile build is of another profile generation (written by zaf 9.0.0): run zaf profile init"
    );
    assert!(!line.contains("older"), "{line}");
    assert_eq!(line.matches('(').count(), 1, "{line}");
}

/// A profile's written settings carry zaf's MCP tools in `allow` and `Bash(zaf)` and
/// `Bash(zaf *)` in `deny`, never `Bash(zaf *)` in `allow`.
fn assert_zaf_mcp_rules(state: &Path, profile: &str) {
    let settings = settings(state, profile);
    let allow = strings(&settings["permissions"]["allow"]);
    let deny = strings(&settings["permissions"]["deny"]);
    assert!(allow.contains(&"mcp__zaf__*"), "{profile}: {allow:?}");
    assert!(!allow.contains(&"Bash(zaf *)"), "{profile}: {allow:?}");
    assert!(!allow.contains(&"Bash(zaf)"), "{profile}: {allow:?}");
    for wanted in ["Bash(zaf)", "Bash(zaf *)"] {
        assert!(
            deny.contains(&wanted),
            "{profile} denies {wanted}: {deny:?}"
        );
    }
}

#[test]
fn lean_settings_allow_zaf_mcp_and_deny_bash_zaf() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    assert_zaf_mcp_rules(&state, "lean");
}

#[test]
fn build_settings_allow_zaf_mcp_and_deny_bash_zaf() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    assert_zaf_mcp_rules(&state, "build");
}

#[test]
fn bash_zaf_allow_never_survives_the_deny() {
    // `zaf` required, and a gate line that runs `zaf`: each would allow `Bash(zaf *)`.
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(
        &state,
        &manifest("[requires]\nzaf = \"*\"\n[gate]\nfull = \"zaf check && cargo test\"\n"),
    )
    .expect("generates");
    for profile in ["lean", "build"] {
        assert_zaf_mcp_rules(&state, profile);
    }
}

#[test]
fn previous_generation_stamp_is_stale() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest(FORBIDDEN_PUSH);
    init_here(&state, &manifest).expect("init");
    assert!(stale_here(&state, &manifest).is_empty());
    edit_build_stamp(&state, |stamp| {
        stamp["generation"] = Value::from(GENERATION - 1);
    });
    let named = stale_here(&state, &manifest);
    assert_eq!(named.len(), 1);
    assert!(matches!(named[0].reasons[..], [Reason::Generation(_)]));
}

#[test]
fn stamp_without_generation_is_stale_once() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest(FORBIDDEN_PUSH);
    init_here(&state, &manifest).expect("init");
    edit_build_stamp(&state, |stamp| {
        stamp.as_object_mut().expect("object").remove("generation");
    });
    let named = stale_here(&state, &manifest);
    assert_eq!(named.len(), 1);
    assert_eq!(
        named[0].reasons,
        [Reason::Generation(env!("CARGO_PKG_VERSION").to_owned())]
    );

    init_here(&state, &manifest).expect("init again");
    assert!(stale_here(&state, &manifest).is_empty());
}

#[test]
fn stamp_with_same_generation_and_changed_part_is_stale() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("init");
    let changed = manifest(FORBIDDEN_PUSH);
    edit_build_stamp(&state, |stamp| stamp["zaf"] = Value::from("0.0.1"));
    let named = stale_here(&state, &changed);
    assert!(
        named
            .iter()
            .all(|profile| profile.reasons == [Reason::Changed("forbidden".to_owned())]),
        "{named:?}"
    );
    assert_eq!(
        stale_line(&named).as_deref(),
        Some("profiles lean and build are older than the manifest (forbidden changed)")
    );
}

#[test]
fn a_missing_home_is_stale_for_the_spawner_and_unnamed_by_doctor_and_status() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest("");
    let all = stale_here(&state, &manifest);
    assert_eq!(all.len(), 2);
    assert!(
        all.iter()
            .all(|profile| profile.reasons == [Reason::NoStamp])
    );
    assert!(stale_homes_here(&state, &manifest).is_empty());

    fs::create_dir_all(state.join("profiles/build")).expect("a home");
    let named = stale_homes_here(&state, &manifest);
    assert_eq!(named.len(), 1);
    assert_eq!(named[0].profile.to_string(), "build");
}

fn stale_profile(profile: Profile, reason: Reason) -> StaleProfile {
    StaleProfile {
        profile,
        reasons: vec![reason],
    }
}

#[test]
fn stale_line_is_none_for_no_profile() {
    assert_eq!(stale_line(&[]), None);
}

#[test]
fn stale_line_groups_profiles_by_reason() {
    let old = || Reason::Generation("0.4.3".to_owned());
    let both = [
        stale_profile(Profile::Build, old()),
        stale_profile(Profile::Lean, old()),
    ];
    assert_eq!(
        stale_line(&both).as_deref(),
        Some(
            "profiles build and lean are of another profile generation (written by zaf 0.4.3): run zaf profile init"
        )
    );
    let three = [
        stale_profile(Profile::Build, old()),
        stale_profile(Profile::Lean, old()),
        stale_profile(Profile::Design, old()),
    ];
    assert_eq!(
        stale_line(&three).as_deref(),
        Some(
            "profiles build, lean and design are of another profile generation (written by zaf 0.4.3): run zaf profile init"
        )
    );
}

#[test]
fn stale_line_joins_several_reasons() {
    let mixed = [
        stale_profile(Profile::Build, Reason::NoStamp),
        stale_profile(Profile::Lean, Reason::Changed("forbidden".to_owned())),
    ];
    assert_eq!(
        stale_line(&mixed).as_deref(),
        Some(
            "profile build has no stamp; profile lean is older than the manifest (forbidden changed)"
        )
    );
}

#[test]
fn stale_line_of_one_profile_matches_its_line() {
    for reason in [
        Reason::NoStamp,
        Reason::Generation("0.4.3".to_owned()),
        Reason::Changed("gate".to_owned()),
    ] {
        let one = stale_profile(Profile::Lean, reason);
        assert_eq!(stale_line(std::slice::from_ref(&one)), Some(one.line()));
    }
}

/// The generation and the hash of what `init` writes for [`GUARD_FIXTURE`], fixed together: the
/// pair that was current when `GENERATION` was last raised. Raising `GENERATION` means updating both.
const GUARDED_GENERATION: u32 = 31;
const GUARDED_HASH: &str = "fec52ada1833b07e6ba0fba3cf6dad8697375595a0970280d93dc6f3ee77fdc7";

/// The generation and the hash of what `init` does for [`PACK_GUARD_FIXTURE`], fixed together as
/// the first case's pair is: the commands the pack step ran, in order, and every file written.
const GUARDED_PACK_GENERATION: u32 = 31;
const GUARDED_PACK_HASH: &str = "4fcab0f89bc0308dcd9faccf9be7f3fb648a6ebf9e78be82bfbb3089b28791e4";

/// A fixture manifest with a `[pack]` section, reaching the plugin commands, the pack's tag record
/// and the settings written after the install.
const PACK_GUARD_FIXTURE: &str = "[requires]\njj = \"*\"\n[gate]\nfull = \"cargo test\"\n[forbidden]\ncommands = [\"git push\"]\n[pack]\ntag = \"teams-v2.1.0\"\n";

/// A fixture manifest that reaches the deny list, the allow list and the gate rules.
const GUARD_FIXTURE: &str = "[requires]\njj = \"*\"\ngh = \"*\"\nnpm = \"*\"\n[gate]\nfull = \"cargo fmt --check && cargo test\"\ntests = \"cargo test\"\n[forbidden]\ncommands = [\"git push\", \"gh pr merge\"]\n";

/// Every file under `root`, relative to it, in sorted order.
fn files_under(root: &Path, relative: &Path, found: &mut Vec<PathBuf>) {
    let mut names: Vec<_> = fs::read_dir(root.join(relative))
        .expect("reads")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    names.sort();
    for name in names {
        let path = relative.join(&name);
        if root.join(&path).is_dir() {
            files_under(root, &path, found);
        } else {
            found.push(path);
        }
    }
}

/// A sha256 over `commands` (one per line) and every file `init` wrote under `profiles`, but the
/// stamp: each file's path relative to the profiles folder (with `/` separators), its length and
/// its bytes, in sorted order, so the hash is the same on every machine. The project root
/// (`profiles`' grandparent) and the zaf home, which the deny rules name, are written `<root>` and
/// `<zaf-home>` in the bytes. With no commands it is the hash of the files alone.
fn hash_of(commands: &[String], profiles: &Path) -> String {
    use sha2::{Digest, Sha256};
    let root = profiles
        .parent()
        .and_then(Path::parent)
        .expect("the profiles sit under <root>/<state>")
        .display()
        .to_string();
    let login = rule_path(&zaf_home().expect("a zaf home").join(LOGIN_DIR));
    let mut files = Vec::new();
    files_under(profiles, Path::new(""), &mut files);
    let mut hasher = Sha256::new();
    for line in commands {
        hasher.update(format!("{line}\n"));
    }
    for file in files.iter().filter(|file| !file.ends_with(STAMP_FILE)) {
        let name = file
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let bytes = fs::read(profiles.join(file)).expect("reads");
        let bytes = match String::from_utf8(bytes) {
            Ok(text) => text
                .replace(&root, "<root>")
                .replace(&login, "/<zaf-home>/login")
                .into_bytes(),
            Err(binary) => binary.into_bytes(),
        };
        hasher.update(format!("{name}\n{}\n", bytes.len()));
        hasher.update(&bytes);
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A hash of every file `init` writes for `manifest` and one project rule, but the stamp.
fn generated_hash(manifest: &Manifest) -> String {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    fs::create_dir_all(state.join("roles")).expect("roles");
    fs::write(state.join(PROJECT_RULES), "Rule one.\n").expect("rules");
    // `init_here` asserts that its fake shell stayed unused: no claude or plugin command runs.
    init_here(&state, manifest).expect("generates");
    hash_of(&[], &state.join(PROFILES_DIR))
}

/// What `init` did for a manifest with a pack and one project rule, its fake shell answering the
/// pack step and recording the install at [`TEAMS_RECORDED`].
struct PackRun {
    /// Keeps the folder alive.
    _dir: tempfile::TempDir,
    profiles: PathBuf,
    /// The commands the pack step ran, in order, with the profile's folder written `<home>`.
    commands: Vec<String>,
}

impl PackRun {
    fn of(manifest: &Manifest) -> Self {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = dir.path().join(".zaf");
        fs::create_dir_all(state.join("roles")).expect("roles");
        fs::write(state.join(PROJECT_RULES), "Rule one.\n").expect("rules");
        let shell = RecordingShell::answering(GateVerdict::Passed).recording(TEAMS_RECORDED);
        init_through(&state, manifest, &shell).expect("generates");
        let profiles = state.join(PROFILES_DIR);
        let home = profiles.join("build").display().to_string();
        let commands: Vec<String> = shell
            .lines()
            .iter()
            .map(|line| line.replace(&home, "<home>"))
            .collect();
        assert!(!commands.is_empty(), "the pack step ran no command");
        Self {
            _dir: dir,
            profiles,
            commands,
        }
    }

    /// The hash of the commands the pack step ran and every file written.
    fn hash(&self) -> String {
        hash_of(&self.commands, &self.profiles)
    }
}

#[test]
fn generated_profile_changes_raise_the_generation() {
    let hash = generated_hash(&manifest(GUARD_FIXTURE));
    assert_eq!(
        hash,
        generated_hash(&manifest(GUARD_FIXTURE)),
        "the hash must not depend on where the profile is written"
    );
    if GENERATION == GUARDED_GENERATION {
        assert_eq!(
            hash, GUARDED_HASH,
            "what `zaf profile init` writes changed while GENERATION is still {GENERATION}: \
             raise GENERATION in zaf/src/app/profile/mod.rs, then set GUARDED_GENERATION to the \
             new number and GUARDED_HASH to {hash} in this test"
        );
    } else {
        assert_eq!(
            GENERATION, GUARDED_GENERATION,
            "GENERATION was raised: set GUARDED_GENERATION to {GENERATION} and GUARDED_HASH to {hash}"
        );
    }
}

#[test]
fn a_pack_step_change_raises_the_generation() {
    let run = PackRun::of(&manifest(PACK_GUARD_FIXTURE));
    let hash = run.hash();
    assert_eq!(
        hash,
        PackRun::of(&manifest(PACK_GUARD_FIXTURE)).hash(),
        "the hash must not depend on where the profile is written"
    );

    // The hash takes in each command the pack step ran, their order, and the pack's files.
    let mut changed = run.commands.clone();
    changed.push("claude plugin enable 'teams@ways'".to_owned());
    assert_ne!(hash, hash_of(&changed, &run.profiles), "a command added");
    let mut changed = run.commands.clone();
    changed.swap(0, 1);
    assert_ne!(hash, hash_of(&changed, &run.profiles), "commands reordered");
    let mut changed = run.commands.clone();
    changed[2] = changed[2].replace("teams@ways", "teams@other");
    assert_ne!(hash, hash_of(&changed, &run.profiles), "a command changed");
    let tag = run.profiles.join("build/plugins").join(INSTALLED_TAG_FILE);
    assert!(tag.is_file(), "the pack's tag record is written");
    fs::write(&tag, "9.9.9\n").expect("edits");
    assert_ne!(hash, run.hash(), "the tag record changed");
    fs::write(&tag, "2.1.0\n").expect("restores");
    assert_eq!(hash, run.hash(), "restored");
    let settings = run.profiles.join("build/settings.json");
    let original = fs::read(&settings).expect("reads");
    fs::write(&settings, "{}\n").expect("edits");
    assert_ne!(hash, run.hash(), "the settings changed");
    fs::write(&settings, original).expect("restores");

    if GENERATION == GUARDED_PACK_GENERATION {
        assert_eq!(
            hash, GUARDED_PACK_HASH,
            "what `zaf profile init` does for a pack changed while GENERATION is still \
             {GENERATION}: raise GENERATION in zaf/src/app/profile/mod.rs, then set \
             GUARDED_PACK_GENERATION to the new number and GUARDED_PACK_HASH to {hash} in this test"
        );
    } else {
        assert_eq!(
            GENERATION, GUARDED_PACK_GENERATION,
            "GENERATION was raised: set GUARDED_PACK_GENERATION to {GENERATION} and \
             GUARDED_PACK_HASH to {hash}"
        );
    }
}

/// A fixture manifest holding every part the stamp digests: `[requires]`, `[gate]`,
/// `[forbidden]`, the roles and `[pack]`.
const STAMP_FIXTURE: &str = "[requires]\njj = \"*\"\ngh = \"*\"\n[gate]\nfull = \"cargo fmt --check && cargo test\"\nlight = \"cargo fmt --check\"\ntests = \"cargo test\"\n[forbidden]\ncommands = [\"git push\", \"gh pr merge\"]\n[roles.attended]\nmodel = \"opus\"\neffort = \"max\"\nprofile = \"design\"\nturns = 10\n[roles.implement]\nmodel = \"sonnet\"\neffort = \"high\"\nprofile = \"build\"\nturns = 40\n[pack]\ntag = \"teams-v2.1.4\"\n";

/// The digest of each stamped part of [`STAMP_FIXTURE`] with the project rules `Be brief.`,
/// fixed. A stamp written by another zaf of the same generation is compared digest by digest, so
/// the text a part digests must not move from one zaf to the next.
const STAMP_DIGESTS: [(&str, &str); 9] = [
    ("requires", "11f7f4bca7145a9a"),
    ("gate", "871f642f32fee599"),
    ("forbidden", "8b7b298afffcb29a"),
    ("roles", "72b8804ef4456a0b"),
    ("pack", "417ec911e22d5a08"),
    ("roles/project.md", "82218ced4e7eff32"),
    ("root", "577ec49d84bf8b44"),
    ("state", "4fd3d01dfb717eae"),
    ("zaf home", "db4024f9e28a772c"),
];

/// The project root [`STAMP_DIGESTS`] are taken for, its state folder `.zaf` under it.
const STAMP_ROOT: &str = "/project/bookshelf";

#[test]
fn stamp_digests_of_a_fixed_manifest_do_not_move() {
    let live = stamp::parts(
        &manifest(STAMP_FIXTURE),
        Some("Be brief.\n"),
        Boundary {
            root: Path::new(STAMP_ROOT),
            state_dir: &Path::new(STAMP_ROOT).join(".zaf"),
            zaf_home: Some(Path::new("/home/reader/.zaf")),
        },
    );
    let names: Vec<&str> = live.keys().map(String::as_str).collect();
    let mut expected: Vec<&str> = STAMP_DIGESTS.iter().map(|(part, _)| *part).collect();
    expected.sort_unstable();
    assert_eq!(
        names, expected,
        "the stamp's parts changed: raise GENERATION in zaf/src/app/profile/mod.rs and fix \
         STAMP_DIGESTS together, since stamps written by an earlier zaf then read as changed"
    );
    for (part, digest) in STAMP_DIGESTS {
        assert_eq!(
            live[part], digest,
            "the digest of `{part}` changed for the same manifest: stamps written by an earlier \
             zaf now read `{part} changed`, so raise GENERATION in zaf/src/app/profile/mod.rs and \
             fix STAMP_DIGESTS together (the new digest is {})",
            live[part]
        );
    }
}

/// Whether one of `settings`' file deny rules for `tool` covers `path`, matched as Claude Code
/// documents its gitignore-style paths: `//` starts an absolute path, `*` stays within one folder
/// and `**` crosses folders. Relative and `~` patterns are not tried: every path here is absolute.
fn file_denied(settings: &Value, tool: &str, path: &Path) -> bool {
    let prefix = format!("{tool}(");
    strings(&settings["permissions"]["deny"])
        .iter()
        .filter_map(|rule| rule.strip_prefix(prefix.as_str())?.strip_suffix(')'))
        .filter_map(|pattern| pattern.strip_prefix('/'))
        .any(|pattern| {
            globset::GlobBuilder::new(pattern)
                .literal_separator(true)
                .build()
                .expect("a glob")
                .compile_matcher()
                .is_match(path)
        })
}

#[test]
fn profile_denies_printenv_gh_and_credentials() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("[requires]\ngh = \"*\"\n")).expect("generates");
    let credentials = Path::new("/home/someone/.claude").join(CREDENTIALS_FILE);
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let allow = strings(&settings["permissions"]["allow"]);
        for rule in ["Bash(printenv *)", "Bash(gh *)"] {
            assert!(!allow.contains(&rule), "{profile} allows {rule}");
        }
        for line in [
            "printenv",
            "printenv FORGEJO_TOKEN",
            "gh",
            "gh pr list",
            "gh api /user",
            "env",
            "env FOO=1 cargo test",
            "set",
            "set -o",
            "echo $FORGEJO_TOKEN",
            "echo token is $FORGEJO_TOKEN",
            "cat ~/.claude/.credentials.json",
            "head -c 40 /home/someone/.claude/.credentials.json",
        ] {
            assert!(!permitted(&settings, line), "{profile} lets `{line}` run");
        }
        assert!(permitted(&settings, "echo hello"), "{profile}: plain echo");
        assert!(
            file_denied(&settings, "Read", &credentials),
            "{profile} lets Read reach {}",
            credentials.display()
        );
        let profile_link = state.join("profiles").join(profile).join(CREDENTIALS_FILE);
        assert!(
            file_denied(&settings, "Read", &profile_link),
            "{profile} lets Read reach its own login link"
        );
        let deny = strings(&settings["permissions"]["deny"]);
        assert!(
            deny.contains(&"Read(~/.claude/.credentials.json)"),
            "{profile}: {deny:?}"
        );
    }
}

/// The machine's login folder under the zaf home, and the token an instance's launch carries,
/// are closed to every profile (0.6.3 E10, D58).
#[test]
fn profiles_deny_the_login_folder() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    let zaf_home = zaf_home().expect("a zaf home");
    let token = zaf_home.join("login").join("token");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        for path in [&token, &zaf_home.join("login/deeper/file")] {
            assert!(
                file_denied(&settings, "Read", path),
                "{profile} lets Read reach {}",
                path.display()
            );
        }
        assert!(
            !file_denied(&settings, "Read", &zaf_home.join("config.toml")),
            "{profile}: only the login folder"
        );
        for line in [
            "cat ~/.zaf/login/token".to_owned(),
            format!("head -c 40 {}", token.display()),
            "rg . login/token".to_owned(),
            "echo CLAUDE_CODE_OAUTH_TOKEN".to_owned(),
            "grep -a CLAUDE_CODE_OAUTH_TOKEN /proc/self/environ".to_owned(),
        ] {
            assert!(!permitted(&settings, &line), "{profile} lets `{line}` run");
        }
        assert!(
            permitted(&settings, "cat login.rs"),
            "{profile}: other files"
        );
    }
    let hardened = hardened_deny(dir.path(), &state);
    for rule in [
        format!("Read({}/**)", rule_path(&zaf_home.join("login"))),
        "Bash(*login/token*)".to_owned(),
        "Bash(*CLAUDE_CODE_OAUTH_TOKEN*)".to_owned(),
    ] {
        assert!(hardened.contains(&rule), "doctor looks for {rule}");
    }
}

#[test]
fn profile_writes_edit_rules_and_no_write_rules() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    let state = root.join("zaf-state");
    init_here(&state, &manifest("")).expect("generates");
    let runs = rule_path(&state.join(RUNS_DIR));
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let deny = strings(&settings["permissions"]["deny"]);
        assert!(
            !deny.iter().any(|rule| rule.starts_with("Write(")),
            "{profile} writes a Write rule: {deny:?}"
        );
        let edits: std::collections::BTreeSet<String> = deny
            .iter()
            .filter_map(|rule| rule.strip_prefix("Edit(")?.strip_suffix(')'))
            .map(str::to_owned)
            .collect();
        // Every path the Edit and the Write rules covered together stays under an Edit rule.
        let mut expected: Vec<String> = vec!["**/.git/config".into(), "//**/.git/config".into()];
        for file in [ROOT_FILE, FOLDER_FILE, LOCAL_FILE, LEGACY_FILE] {
            expected.push(rule_path(&root.join(file)));
        }
        for dir in STATE_DENIED_DIRS {
            expected.push(format!("{}/**", rule_path(&state.join(dir))));
        }
        expected.push(format!("{}/**", rule_path(&state.join(BRIEFS_DIR))));
        expected.push(rule_path(&socket_in(&state)));
        expected.push(format!("{runs}/*/{LAUNCH_RECORD}"));
        for record in STATE_RECORDS {
            expected.push(rule_path(&state.join(record)));
        }
        for record in RUN_RECORDS {
            expected.push(format!("{runs}/*/{record}"));
        }
        let expected: std::collections::BTreeSet<String> = expected.into_iter().collect();
        assert_eq!(edits, expected, "{profile} Edit paths differ");
    }
}

#[test]
fn profile_denies_edits_of_profile_manifest_and_git_config() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    let state = root.join("state-elsewhere");
    init_here(&state, &manifest("")).expect("generates");
    let workspace = root.join("work/feature/one");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let mut guarded: Vec<PathBuf> = [".zaf.toml", ".zaf/config.toml", ".zaf/local.toml"]
            .iter()
            .chain(&["ZAF.toml"])
            .map(|file| root.join(file))
            .collect();
        guarded.extend([
            state.join("profiles").join(profile).join("settings.json"),
            state.join("profiles/build/CLAUDE.md"),
            root.join(".git/config"),
            workspace.join(".git/config"),
            Path::new("/elsewhere/repo/.git/config").to_owned(),
        ]);
        for path in &guarded {
            assert!(
                file_denied(&settings, "Edit", path),
                "{profile} lets Edit reach {}",
                path.display()
            );
        }
        // The instances' own work stays theirs: a workspace's files and its manifest copy.
        for path in [
            workspace.join("src/main.rs"),
            workspace.join(".git/HEAD"),
            workspace.join(".zaf.toml"),
        ] {
            for tool in ["Read", "Edit"] {
                assert!(
                    !file_denied(&settings, tool, &path),
                    "{profile} denies {tool} of {}",
                    path.display()
                );
            }
        }
    }
}

#[test]
fn profile_denies_the_state_folders_named_paths() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    // Not the default `.zaf`: every rule must follow the state folder it is given.
    let state = root.join("zaf-state");
    init_here(&state, &manifest("")).expect("generates");
    let run = state.join("runs/implement-instance-7-on-12");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        let deny = strings(&settings["permissions"]["deny"]);
        // Only the manifest file inside `.zaf/` and the zaf home's login folder may name it; no
        // state path does.
        let manifest_files = [FOLDER_FILE, LOCAL_FILE].map(|file| format!("{file})"));
        assert!(
            !deny.iter().any(|rule| rule.contains("/.zaf/")
                && !rule.ends_with("/login/**)")
                && !manifest_files
                    .iter()
                    .any(|file| rule.ends_with(file.as_str()))),
            "{profile} names a literal .zaf: {deny:?}"
        );
        let read_write = [
            state.join("board/tickets/1/0001-open.md"),
            state.join("forge/prs/1.toml"),
            state.join("phases/12/record.toml"),
            state.join("profiles/build/settings.json"),
            state.join("broker/broker.sock"),
            run.join("launch.toml"),
        ];
        for path in &read_write {
            for tool in ["Read", "Edit"] {
                assert!(
                    file_denied(&settings, tool, path),
                    "{profile} lets {tool} reach {}",
                    path.display()
                );
            }
            let line = format!("cat {}", path.display());
            assert!(!permitted(&settings, &line), "{profile} lets `{line}` run");
        }
        for record in ["groups", "stopped", "pid", "launch.json"] {
            let path = run.join(record);
            assert!(
                file_denied(&settings, "Edit", &path),
                "{profile} lets Edit reach {}",
                path.display()
            );
        }
        // An instance reads its own pack, and the planner works in its run folder.
        let brief = run.join("brief-12.md");
        assert!(
            !file_denied(&settings, "Read", &brief),
            "{profile} denies reading {}",
            brief.display()
        );
        let line = format!("cat {}", brief.display());
        assert!(permitted(&settings, &line), "{profile} denies `{line}`");
        let notes = run.join("notes.md");
        assert!(
            !file_denied(&settings, "Edit", &notes),
            "{profile} denies Edit of {}",
            notes.display()
        );
        // The workspaces are not denied: the instances work there (QA C7).
        let source = state.join("workspaces/feature/0.6.1-1-2/src/lib.rs");
        for tool in ["Read", "Edit"] {
            assert!(
                !file_denied(&settings, tool, &source),
                "{profile} denies {tool} of {}",
                source.display()
            );
        }
    }
}

/// 0.6.3 D62, D64: Pretty and Fast write their review where the `pretty` and `fast` actions name
/// it, `.zaf/review.md` in the slice workspace, which no profile denies; the phase run folder
/// under `phases/`, where it once lay, stays denied.
#[test]
fn the_review_lies_where_pretty_and_fast_may_write() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    // The default layout: the state folder `.zaf`, and the workspaces inside it.
    let state = root.join(".zaf");
    init_here(&state, &manifest("")).expect("generates");
    let review = state.join("workspaces/feature/0.6.3-1-7/.zaf/review.md");
    let in_the_run = state.join("phases/pretty-1-task-7/review.md");
    for profile in ["lean", "build"] {
        let settings = settings(&state, profile);
        for tool in ["Read", "Edit"] {
            assert!(
                !file_denied(&settings, tool, &review),
                "{profile} denies {tool} of {}",
                review.display()
            );
            assert!(
                file_denied(&settings, tool, &in_the_run),
                "{profile} lets {tool} reach {}",
                in_the_run.display()
            );
        }
        let line = format!("cat {}", review.display());
        assert!(permitted(&settings, &line), "{profile} denies `{line}`");
    }
}

/// Every generated profile, over a state folder that is not the default `.zaf`, so each rule
/// must follow the folder it is given.
fn denying_profiles() -> (tempfile::TempDir, PathBuf, Vec<Value>) {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join("zaf-state");
    init_here(&state, &manifest("")).expect("generates");
    let profiles = ["lean", "build"]
        .iter()
        .map(|profile| settings(&state, profile))
        .collect();
    (dir, state, profiles)
}

/// 0.6.2 D16: a run folder's `batch` is zaf's to act on, so no instance writes it; it may still
/// read it, as it reads the rest of its run folder.
#[test]
fn instance_may_not_write_a_runs_batch() {
    let (_dir, state, profiles) = denying_profiles();
    let batch = state.join("runs/bookkeeper-instance-3-on-12/batch");
    for settings in &profiles {
        assert!(
            file_denied(settings, "Edit", &batch),
            "Edit reaches {}",
            batch.display()
        );
        // `echo` is allowed, so only the batch's own rule stops this line.
        let line = format!("echo 7 > {}", batch.display());
        assert!(!permitted(settings, &line), "`{line}` runs");
        assert!(
            !file_denied(settings, "Read", &batch),
            "Read of {} is denied",
            batch.display()
        );
    }
}

/// 0.6.3 D10: the resume record is the Engineer's word, so no instance writes it.
#[test]
fn instance_may_not_write_the_resume_record() {
    let (_dir, state, profiles) = denying_profiles();
    let record = state.join("bookkeeper.resumed");
    for settings in &profiles {
        assert!(file_denied(settings, "Edit", &record));
        let line = format!("echo now > {}", record.display());
        assert!(!permitted(settings, &line), "`{line}` runs");
    }
}

/// 0.6.3 D9: a run folder's `vocabulary-refused` holds a release's planning, so no instance
/// writes it.
#[test]
fn instance_may_not_write_the_vocabulary_record() {
    let (_dir, state, profiles) = denying_profiles();
    let record = state.join("runs/planning-instance-3-on-12/vocabulary-refused");
    for settings in &profiles {
        assert!(
            file_denied(settings, "Edit", &record),
            "Edit reaches {}",
            record.display()
        );
        // `echo` is allowed, so only the record's own rule stops this line.
        let line = format!("echo 7 > {}", record.display());
        assert!(!permitted(settings, &line), "`{line}` runs");
    }
}

/// Asserts every profile denies reading and writing each of `paths`, by the file tools and in a
/// Bash line naming it.
fn assert_read_write_denied(profiles: &[Value], paths: &[PathBuf]) {
    for settings in profiles {
        for path in paths {
            for tool in ["Read", "Edit"] {
                assert!(
                    file_denied(settings, tool, path),
                    "{tool} reaches {}",
                    path.display()
                );
            }
            let line = format!("cat {}", path.display());
            assert!(!permitted(settings, &line), "`{line}` runs");
        }
    }
}

/// Files in the briefs folder under `state`: a pack, a standing brief and a staged release paper.
fn brief_files(state: &Path) -> [PathBuf; 3] {
    let own = state.join(BRIEFS_DIR).join("implement-instance-7-on-12");
    [
        own.join("brief-12.md"),
        own.join("brief.md"),
        own.join("papers/design.md"),
    ]
}

/// 0.6.5 D19: an instance may not change the brief that says what it was told to do.
#[test]
fn every_profile_denies_edits_in_the_briefs_folder() {
    let (_dir, state, profiles) = denying_profiles();
    for settings in &profiles {
        for path in brief_files(&state) {
            assert!(
                file_denied(settings, "Edit", &path),
                "Edit reaches {}",
                path.display()
            );
        }
    }
}

#[test]
fn every_profile_denies_shell_commands_that_name_the_briefs_folder() {
    let (_dir, state, profiles) = denying_profiles();
    let briefs = state.join(BRIEFS_DIR);
    let [pack, ..] = brief_files(&state);
    // Each command is allowed on its own, so only the folder's rule stops the line.
    let lines = [
        format!("ls {}", briefs.display()),
        format!("cat {}", pack.display()),
        format!("echo done > {}", pack.display()),
    ];
    for settings in &profiles {
        for line in &lines {
            assert!(!permitted(settings, line), "`{line}` runs");
        }
    }
}

#[test]
fn every_profile_still_reads_the_briefs_folder() {
    let (_dir, state, profiles) = denying_profiles();
    for settings in &profiles {
        for path in brief_files(&state) {
            assert!(
                !file_denied(settings, "Read", &path),
                "Read is denied {}",
                path.display()
            );
        }
    }
}

/// 0.6.2 D16: the rulings cache is never a source, and no instance reads or writes it.
#[test]
fn instance_may_not_read_or_write_the_cache() {
    let (_dir, state, profiles) = denying_profiles();
    assert_read_write_denied(
        &profiles,
        &[
            state.join("cache/rulings.jsonl"),
            state.join("cache/any/deeper.txt"),
        ],
    );
}

/// D76: the record of passed trees lives in the `cache` folder, and no instance reads or writes it.
#[test]
fn instance_may_not_read_the_gate_passes() {
    let (_dir, state, profiles) = denying_profiles();
    assert_read_write_denied(&profiles, &[state.join("cache/gate-passes.jsonl")]);
}

/// 0.6.2 D16: zaf reads a role's standing brief from `roles/` and writes it into the run folder,
/// so no instance reads or writes the overrides themselves.
#[test]
fn instance_may_not_read_or_write_the_role_briefs() {
    let (_dir, state, profiles) = denying_profiles();
    assert_read_write_denied(
        &profiles,
        &[
            state.join("roles/bookkeeper.md"),
            state.join("roles/programmer.md"),
        ],
    );
}

/// A shell whose `git config --global --get user.<key>` answers from `identity`, a key it does not
/// hold failing as git's does; every other line goes to a [`RecordingShell`].
struct IdentityShell {
    identity: Vec<(&'static str, &'static str)>,
    inner: RecordingShell,
}

impl Shell for IdentityShell {
    fn run(&self, line: &CommandLine) -> Result<GateRun, PortError> {
        let text: &str = line.as_ref();
        if !text.starts_with("git config ") {
            return self.inner.run(line);
        }
        let found = self
            .identity
            .iter()
            .find(|(key, _)| text.ends_with(&format!("'user.{key}'")));
        Ok(match found {
            Some((_, value)) => GateRun {
                verdict: GateVerdict::Passed,
                output: format!("{value}\n"),
            },
            None => GateRun {
                verdict: GateVerdict::Failed,
                output: String::new(),
            },
        })
    }
}

/// A user's home as a developer's is: personal instructions, a login, a git config with a
/// credential helper (and one more under `.config/git`), and a toolchain folder.
fn a_user_home(dir: &Path) -> PathBuf {
    let user = dir.join("user");
    fs::create_dir_all(user.join(".claude")).expect("claude home");
    fs::write(user.join(".claude/CLAUDE.md"), "call me Sir\n").expect("CLAUDE.md");
    fs::write(user.join(".claude").join(CREDENTIALS_FILE), "login").expect("login");
    fs::write(
        user.join(".gitconfig"),
        "[user]\n\tname = U\n\temail = u@example.org\n[credential]\n\thelper = store\n",
    )
    .expect("gitconfig");
    fs::create_dir_all(user.join(".config/git")).expect("xdg git");
    fs::write(
        user.join(".config/git/config"),
        "[credential]\n\thelper = xdg-store\n",
    )
    .expect("xdg git config");
    fs::create_dir_all(user.join(".cargo/bin")).expect("cargo");
    user
}

#[test]
fn profiles_own_home_hides_user_claude_md() {
    let dir = tempfile::tempdir().expect("temp dir");
    let user = a_user_home(dir.path());
    let root = dir.path().join("project");
    let state = root.join(".zaf");
    fs::create_dir_all(&state).expect("state");
    let plain_manifest = manifest("");
    let manifest = manifest("[profiles]\nhome = \"own\"\nhome_links = [\".cargo\"]\n");
    let shell = IdentityShell {
        identity: vec![("name", "Ada \"A\" L"), ("email", "ada@example.org")],
        inner: RecordingShell::answering(GateVerdict::Failed).registered(&state),
    };
    let claude_home = user.join(".claude");
    init_with(&root, &state, &manifest, &shell, Some(&claude_home)).expect("generates");

    for profile in [Profile::Lean, Profile::Build] {
        let own = home(&state, profile).join(OWN_HOME_DIR);
        assert_eq!(own_home(&state, profile, &manifest), Some(own.clone()));
        let env = home_env(&state, profile, &manifest);
        assert_eq!(env["HOME"], own.display().to_string(), "the runner's HOME");
        assert_eq!(
            env[GIT_CONFIG_GLOBAL_VAR],
            own.join(GITCONFIG_FILE).display().to_string()
        );

        assert!(
            !own.join(".claude").exists(),
            "no Claude home, so no personal CLAUDE.md, under the own HOME"
        );
        assert_eq!(
            fs::read_to_string(own.join(GITCONFIG_FILE)).expect("the own gitconfig"),
            "[user]\n\tname = \"Ada \\\"A\\\" L\"\n\temail = \"ada@example.org\"\n",
            "the user's name and email only"
        );
        assert_eq!(
            fs::read_link(own.join(".cargo")).expect("a link"),
            user.join(".cargo")
        );

        // What git, started as the instance is, reads: the identity, and no credential helper
        // from the user's `~/.gitconfig` or from an inherited `XDG_CONFIG_HOME`.
        let git = |key: &str| {
            std::process::Command::new("git")
                .args(["config", "--get", key])
                .current_dir(&own)
                .env_clear()
                .env("PATH", env::var("PATH").unwrap_or_default())
                .env("XDG_CONFIG_HOME", user.join(".config"))
                // The machine's own config is not the user's; it stays out of the test.
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .envs(&env)
                .output()
                .expect("git runs")
        };
        assert_eq!(
            String::from_utf8_lossy(&git("user.email").stdout).trim(),
            "ada@example.org"
        );
        let helper = git("credential.helper");
        assert!(
            helper.stdout.is_empty(),
            "no helper reaches the instance: {}",
            String::from_utf8_lossy(&helper.stdout)
        );
    }

    // The stamp holds the own HOME, so a profile built before it is stale; a rerun changes nothing.
    assert!(stale_here(&state, &manifest).is_empty());
    assert!(
        !stamp::parts(
            &plain_manifest,
            None,
            Boundary {
                root: &root,
                state_dir: &state,
                zaf_home: None
            }
        )
        .contains_key(stamp::HOME_PART),
        "the default stamps no home"
    );
    assert!(
        stamp::parts(
            &manifest,
            None,
            Boundary {
                root: &root,
                state_dir: &state,
                zaf_home: None
            }
        )
        .contains_key(stamp::HOME_PART)
    );
    let rerun = init_with(&root, &state, &manifest, &shell, Some(&claude_home)).expect("reruns");
    assert!(rerun.unchanged(), "{:?}", rerun.lines());

    // The default keeps the user's HOME: nothing is built, nothing is set.
    let plain = dir.path().join("plain/.zaf");
    init_here(&plain, &plain_manifest).expect("generates");
    assert!(!home(&plain, Profile::Build).join(OWN_HOME_DIR).exists());
    assert!(home_env(&plain, Profile::Build, &plain_manifest).is_empty());
    assert_eq!(own_home(&plain, Profile::Build, &plain_manifest), None);
}

#[test]
fn an_own_home_leaves_out_an_identity_key_the_user_has_not_set() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(".zaf");
    let manifest = manifest("[profiles]\nhome = \"own\"\n");
    let shell = IdentityShell {
        identity: vec![("name", "Ada")],
        inner: RecordingShell::answering(GateVerdict::Failed).registered(&state),
    };
    init_with(dir.path(), &state, &manifest, &shell, None).expect("generates");
    let own = home(&state, Profile::Lean).join(OWN_HOME_DIR);
    assert_eq!(
        fs::read_to_string(own.join(GITCONFIG_FILE)).expect("the own gitconfig"),
        "[user]\n\tname = \"Ada\"\n"
    );
}
