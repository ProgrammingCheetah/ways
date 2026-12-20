use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::fake::FakeCommands;
use super::*;
use crate::app::login::ModelLogin;
use crate::composition::STATE_DIR;

const HEAD: &str =
    "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

fn manifest(extra: &str) -> Manifest {
    format!("{HEAD}{extra}").parse().expect("a valid manifest")
}

/// [`super::doctor`] with no zaf home, so no test reads the machine's own actions, over a project
/// that provides the four `slice-*` names every project needs.
///
/// Every generated profile is stamped current first (which makes its home), so a test gets no
/// stale-profile failure it did not ask for; see [`doctor_unstamped`] for the profiles not made.
fn doctor(root: &Path, manifest: &Manifest, commands: &dyn Commands) -> Report {
    profile::write_stamps(root, &root.join(STATE_DIR), manifest);
    doctor_unstamped(root, manifest, commands)
}

/// [`doctor`] over profiles nobody generated: no homes, so none is named stale (a profile never
/// generated is the pack check's and the worksheet's to say).
///
/// A home that exists is given the settings `zaf profile init` writes, and its `claude mcp get zaf`
/// shows zaf's entry, so the profile's MCP row is `ok` unless a test used [`raw`].
fn doctor_unstamped(root: &Path, manifest: &Manifest, commands: &dyn Commands) -> Report {
    provide_slice_actions(root);
    write_good_settings(root, manifest);
    super::doctor(root, None, manifest, &WithProfileMcp(commands))
}

/// Gives every generated profile whose home exists the settings `zaf profile init` writes.
fn write_good_settings(root: &Path, manifest: &Manifest) {
    for name in profile::generated(manifest) {
        let home = profile::home(&root.join(STATE_DIR), name);
        if home.is_dir() {
            fs::write(
                home.join("settings.json"),
                hardened_settings(root).to_string(),
            )
            .expect("settings");
        }
    }
}

/// The settings of a profile with every MCP part in place, for a project with no `.mcp.json`.
fn good_settings() -> serde_json::Value {
    serde_json::json!({
        "permissions": {
            "allow": ["mcp__zaf__*", "Bash(ls *)"],
            "deny": ["Bash(zaf)", "Bash(zaf *)"],
        },
        "disableClaudeAiConnectors": true,
        "disabledMcpjsonServers": [],
    })
}

/// [`good_settings`] with every hardened deny rule of a project at `root` (0.6.1 D11), so the
/// profile has no gap either.
fn hardened_settings(root: &Path) -> serde_json::Value {
    let mut settings = good_settings();
    let deny = settings["permissions"]["deny"]
        .as_array_mut()
        .expect("a deny list");
    deny.extend(
        profile::hardened_deny(root, &root.join(STATE_DIR))
            .into_iter()
            .map(serde_json::Value::from),
    );
    settings
}

/// Each rule a written profile lacks or still holds is a failing line of its own, naming the
/// profile, the rule and `zaf profile init`: the hardened denies come from the profile module's
/// one list, the read-only rules and an exact gate line are not word rules, and a profile with
/// every rule has no line (0.6.1 D11).
#[test]
fn doctor_names_each_profile_gap() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    let manifest = manifest("[gate]\nfull = \"just gate\"\ntests = \"pytest {name}\"\n");
    let clean = doctor(root, &manifest, &FakeCommands::new());
    assert!(clean.profile_gaps.is_empty(), "{:?}", clean.lines());
    assert!(clean.passed(), "{:?}", clean.lines());

    let hardened = profile::hardened_deny(root, &root.join(STATE_DIR));
    let (dropped, kept) = hardened.split_at(2);
    let mut settings = good_settings();
    let mut deny = vec!["Bash(zaf)".to_owned(), "Bash(zaf *)".to_owned()];
    deny.extend_from_slice(kept);
    settings["permissions"]["deny"] = serde_json::json!(deny);
    settings["permissions"]["allow"] = serde_json::json!([
        "mcp__zaf__*",
        "Bash(ls *)",
        "Bash(pytest *)",
        "Bash(cargo *)",
        "Bash(git log *)",
        "Bash(npm *)",
    ]);
    let build = profile::home(&root.join(STATE_DIR), crate::domain::Profile::Build);
    fs::write(build.join("settings.json"), settings.to_string()).expect("settings");
    let report = super::doctor(root, None, &manifest, &WithProfileMcp(&FakeCommands::new()));
    let fix = " (fix: zaf profile init)";
    let mut wanted: Vec<String> = dropped
        .iter()
        .map(|rule| format!("profile build: deny {rule} missing{fix}"))
        .collect();
    wanted.extend(
        ["Bash(cargo *)", "Bash(npm *)"]
            .iter()
            .map(|rule| format!("profile build: allow {rule} still held{fix}")),
    );
    let lines = report.lines();
    let named: Vec<&String> = lines
        .iter()
        .filter(|line| line.contains(": deny ") || line.contains(": allow "))
        .collect();
    assert_eq!(named, wanted.iter().collect::<Vec<_>>(), "{lines:?}");
    assert_eq!(&lines[..wanted.len()], &wanted[..], "failures come first");
    assert!(!report.passed());
    let json = serde_json::to_value(&report).expect("serializes");
    assert_eq!(json["profile_gaps"][0]["kind"], "missing_deny");
    assert_eq!(json["profile_gaps"][0]["profile"], "build");
    assert_eq!(json["profile_gaps"][2]["kind"], "word_star");
}

/// A [`Commands`] that answers a profile's `claude mcp get zaf` with zaf's entry and hands every
/// other call to `inner`.
struct WithProfileMcp<'a>(&'a dyn Commands);

impl Commands for WithProfileMcp<'_> {
    fn run(&self, program: &str, args: &[&str]) -> io::Result<CommandOutput> {
        if program == "env" && args.ends_with(&["claude", "mcp", "get", "zaf"]) {
            return Ok(CommandOutput {
                text: profile::GET_SHOWS_OURS.to_owned(),
                success: true,
            });
        }
        self.0.run(program, args)
    }
}

/// [`super::doctor`] with the profiles stamped and nothing else done for them: no settings, and
/// the commands as given, so a test sets the profile's MCP row itself.
fn raw(root: &Path, manifest: &Manifest, commands: &dyn Commands) -> Report {
    profile::write_stamps(root, &root.join(STATE_DIR), manifest);
    provide_slice_actions(root);
    super::doctor(root, None, manifest, commands)
}

/// Writes the four `slice-*` actions into the project's tier.
fn provide_slice_actions(root: &Path) {
    use std::os::unix::fs::PermissionsExt;

    let dir = root.join(".zaf/actions");
    fs::create_dir_all(&dir).expect("actions dir");
    for name in ["slice-open", "slice-pr", "slice-merge", "slice-drop"] {
        let file = dir.join(name);
        fs::write(
            &file,
            "#!/bin/sh\n# zaf description: a slice step\n# zaf 1: failed\ntrue\n",
        )
        .expect("action");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).expect("mode");
    }
}

/// The calls the profiles' checks made: every call but the Engineer's own `claude mcp get zaf`.
fn profile_calls(commands: &FakeCommands) -> Vec<Vec<String>> {
    commands
        .calls()
        .into_iter()
        .filter(|call| call != &["claude", "mcp", "get", "zaf"])
        .collect()
}

fn status_of(report: &Report, tool: &str) -> ToolStatus {
    report
        .tools
        .iter()
        .find(|check| check.tool == tool)
        .unwrap_or_else(|| panic!("{tool} is checked"))
        .status
        .clone()
}

#[test]
fn doctor_prints_one_line_for_stale_profiles() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(STATE_DIR);
    let roles = "[runners.claude]\ncommand = \"true\"\n\n\
        [roles.team]\nmodel = \"opus\"\neffort = \"xhigh\"\nprofile = \"build\"\nturns = 5\nbatch = 2\n\n\
        [roles.programmer]\nmodel = \"sonnet\"\neffort = \"high\"\nprofile = \"lean\"\nturns = 5\nbatch = 2\n";
    let before = manifest(&format!("{roles}[forbidden]\ncommands = [\"git push\"]\n"));
    let after = manifest(&format!(
        "{roles}[forbidden]\ncommands = [\"gh pr merge\"]\n"
    ));
    profile::write_stamps(dir.path(), &state, &before);
    provide_slice_actions(dir.path());

    let report = super::doctor(dir.path(), None, &after, &logged_in());
    let lines = report.lines();
    let stale: Vec<&String> = lines
        .iter()
        .filter(|line| line.contains("older than the manifest"))
        .collect();
    assert_eq!(
        stale,
        ["profiles lean and build are older than the manifest (forbidden changed)"],
        "{lines:?}"
    );
}

#[test]
fn doctor_names_a_stale_profile() {
    let dir = tempfile::tempdir().expect("temp dir");
    let state = dir.path().join(STATE_DIR);
    profile::write_stamps(
        dir.path(),
        &state,
        &manifest("[forbidden]\ncommands = [\"git push\"]\n"),
    );
    let edited = manifest("[forbidden]\ncommands = [\"gh pr merge\"]\n");
    provide_slice_actions(dir.path());
    let report = super::doctor(dir.path(), None, &edited, &logged_in());
    assert!(!report.passed());
    let lines = report.lines();
    assert!(
        lines.contains(
            &"profiles lean and build are older than the manifest (forbidden changed)".to_owned()
        ),
        "{lines:?}"
    );

    fs::remove_file(state.join("profiles/build").join(profile::STAMP_FILE)).expect("remove");
    let report = super::doctor(dir.path(), None, &edited, &logged_in());
    assert!(!report.passed());
    assert!(
        report.lines().contains(
            &"profile lean is older than the manifest (forbidden changed); \
                  profile build has no stamp"
                .to_owned()
        )
    );

    profile::write_stamps(dir.path(), &state, &edited);
    write_good_settings(dir.path(), &edited);
    let report = super::doctor(dir.path(), None, &edited, &WithProfileMcp(&logged_in()));
    assert!(report.passed(), "{:?}", report.lines());
}

#[test]
fn a_tool_that_satisfies_its_requirement_is_ok() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = manifest("[requires]\njj = \">=0.20\"\n");
    let commands = FakeCommands::new().with("jj", "jj 0.23.0-a1b2c3\n");
    let report = doctor(dir.path(), &manifest, &commands);
    assert_eq!(
        status_of(&report, "jj"),
        ToolStatus::Ok {
            found: "0.23.0".into()
        }
    );
    assert!(report.passed());
    assert_eq!(
        commands.calls()[0],
        ["jj", "--version"],
        "the tool is asked first; the stamped profiles' logins after"
    );
}

#[test]
fn a_tool_that_cannot_start_is_missing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = manifest("[requires]\njj = \"*\"\n");
    let report = doctor(dir.path(), &manifest, &FakeCommands::new());
    assert_eq!(status_of(&report, "jj"), ToolStatus::Missing);
    assert!(!report.passed());
}

#[test]
fn an_old_tool_says_found_and_wanted() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = manifest("[requires]\ngh = \">=2.40\"\n");
    let commands = FakeCommands::new().with("gh", "gh version 2.31.0 (2024-01-01)\n");
    let report = doctor(dir.path(), &manifest, &commands);
    let expected = ToolStatus::TooOld {
        found: "2.31.0".into(),
        wanted: ">=2.40".into(),
    };
    assert_eq!(status_of(&report, "gh"), expected);
    assert_eq!(
        report.lines()[0],
        "gh: too old 2.31.0 < >=2.40",
        "{:?}",
        report.lines()
    );
    assert!(!report.passed());
}

#[test]
fn a_star_requirement_takes_any_version() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = manifest("[requires]\nnodes = \"*\"\n");
    let commands = FakeCommands::new().with("nodes", "nodes v0.0.1\n");
    let report = doctor(dir.path(), &manifest, &commands);
    assert!(status_of(&report, "nodes").is_ok());
    assert_eq!(report.lines()[0], "nodes: ok");
}

#[test]
fn a_version_line_without_semver_is_unknown_and_failing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = manifest("[requires]\nagy = \"*\"\n");
    let commands = FakeCommands::new().with("agy", "agy nightly build\n");
    let report = doctor(dir.path(), &manifest, &commands);
    assert_eq!(status_of(&report, "agy"), ToolStatus::Unknown);
    assert!(!report.passed());
}

#[test]
fn a_pinned_release_tag_must_match_exactly() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = manifest("[requires]\nteams = \"teams-v2.0.0\"\n");
    let same = FakeCommands::new().with("teams", "teams 2.0.0");
    assert!(doctor(dir.path(), &manifest, &same).passed());
    let other = FakeCommands::new().with("teams", "teams 2.0.1");
    assert!(!doctor(dir.path(), &manifest, &other).passed());
}

#[test]
fn the_first_semver_skips_words_and_dates() {
    let found = |text: &str| first_semver(text).map(|version| version.to_string());
    assert_eq!(found("jj 0.23.0"), Some("0.23.0".into()));
    assert_eq!(found("v1.2.3"), Some("1.2.3".into()));
    assert_eq!(
        found("gh version 2.40.1 (2024-01-01)"),
        Some("2.40.1".into())
    );
    assert_eq!(found("tool 2024-01-01 then 3.4.5."), Some("3.4.5".into()));
    assert_eq!(found("only 1.2 here"), None);
    assert_eq!(found(""), None);
}

#[test]
fn a_declared_design_dir_must_exist() {
    let parent = tempfile::tempdir().expect("temp dir");
    let root = parent.path().join("project");
    fs::create_dir(&root).expect("project dir");
    let manifest = manifest(
        "[design]\nkind = \"git-sibling\"\nrepo = \"example/b-design\"\npath = \"../b-design\"\n",
    );
    let before = doctor(&root, &manifest, &FakeCommands::new());
    assert_eq!(before.design.as_ref().map(|check| check.ok), Some(false));
    assert!(!before.passed());
    assert!(before.lines()[0].starts_with("design dir not found: "));
    fs::create_dir(parent.path().join("b-design")).expect("design dir");
    fs::write(parent.path().join("b-design/index.md"), "").expect("index");
    assert!(doctor(&root, &manifest, &FakeCommands::new()).passed());
}

#[test]
fn a_missing_design_index_fails_and_names_the_path() {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::create_dir(dir.path().join("docs")).expect("design dir");
    let manifest = manifest("[design]\nkind = \"repo-dir\"\npath = \"docs\"\n");
    let report = doctor(dir.path(), &manifest, &FakeCommands::new());
    assert!(!report.passed());
    let missing = format!(
        "design index not found: {}",
        dir.path().join("docs/index.md").display()
    );
    assert!(report.lines().contains(&missing), "{:?}", report.lines());
    assert_eq!(report.lines()[0], missing);
    assert!(report.lines()[1].starts_with("design dir: ok"));
}

#[test]
fn a_present_design_index_is_ok() {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::create_dir(dir.path().join("docs")).expect("design dir");
    fs::write(dir.path().join("docs/index.md"), "# Pages\n").expect("index");
    let manifest = manifest("[design]\nkind = \"repo-dir\"\npath = \"docs\"\n");
    let report = doctor(dir.path(), &manifest, &FakeCommands::new());
    assert!(report.passed());
    assert!(
        report.lines()[1].starts_with("design index: ok"),
        "{:?}",
        report.lines()
    );
}

#[test]
fn a_declared_design_index_is_resolved_against_the_design_dir() {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::create_dir_all(dir.path().join("docs/meta")).expect("design dir");
    let manifest =
        manifest("[design]\nkind = \"repo-dir\"\npath = \"docs\"\nindex = \"meta/pages.md\"\n");
    let before = doctor(dir.path(), &manifest, &FakeCommands::new());
    assert!(!before.passed());
    assert_eq!(
        before.design_index.as_ref().map(|check| check.path.clone()),
        Some(dir.path().join("docs/meta/pages.md"))
    );
    fs::write(dir.path().join("docs/meta/pages.md"), "").expect("index");
    assert!(doctor(dir.path(), &manifest, &FakeCommands::new()).passed());
}

#[test]
fn a_design_index_that_is_a_folder_is_missing() {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::create_dir_all(dir.path().join("docs/index.md")).expect("a folder");
    let manifest = manifest("[design]\nkind = \"repo-dir\"\npath = \"docs\"\n");
    assert!(!doctor(dir.path(), &manifest, &FakeCommands::new()).passed());
}

#[test]
fn the_design_index_is_the_manifests_own_path() {
    let root = Path::new("/project");
    let named = manifest("[design]\nkind = \"repo-dir\"\npath = \"docs\"\nindex = \"meta/p.md\"\n");
    let default = manifest("[design]\nkind = \"repo-dir\"\npath = \"docs\"\n");
    assert_eq!(
        named.design.index_path(root),
        Some(PathBuf::from("/project/docs/meta/p.md"))
    );
    assert_eq!(
        default.design.index_path(root),
        Some(
            root.join("docs")
                .join(crate::manifest::DEFAULT_DESIGN_INDEX)
        )
    );
    assert_eq!(manifest("").design.index_path(root), None);
}

#[test]
fn a_missing_actions_dir_fails_and_names_the_path() {
    let dir = tempfile::tempdir().expect("temp dir");
    // The `doctor` helper provides the actions; the bare one does not.
    let report = super::doctor(dir.path(), None, &manifest(""), &FakeCommands::new());
    assert!(!report.passed());
    let missing = format!(
        "actions dir not found: {}",
        dir.path().join(".zaf/actions").display()
    );
    assert!(report.lines().contains(&missing), "{:?}", report.lines());
}

#[test]
fn no_design_kind_checks_no_design_dir() {
    let dir = tempfile::tempdir().expect("temp dir");
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert_eq!(report.design, None);
    assert_eq!(report.design_index, None);
    assert!(report.passed());
}

#[test]
fn the_workspaces_dir_must_be_creatable() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = manifest("");
    let report = doctor(dir.path(), &manifest, &FakeCommands::new());
    assert!(report.workspaces.ok, "a missing dir under a writable root");
    fs::write(dir.path().join("blocker"), "a file").expect("file");
    let blocked = self::manifest("[workspaces]\npath = \"blocker/ws\"\n");
    let report = doctor(dir.path(), &blocked, &FakeCommands::new());
    assert!(!report.workspaces.ok, "a file in the way");
    assert!(
        report
            .lines()
            .first()
            .expect("a line")
            .contains("not creatable")
    );
}

#[test]
fn the_report_serializes_as_a_table() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = manifest("[requires]\njj = \"*\"\ngh = \"*\"\n");
    let commands = FakeCommands::new().with("jj", "jj 0.23.0");
    let report = doctor(dir.path(), &manifest, &commands);
    let json = serde_json::to_value(&report).expect("serializes");
    assert_eq!(json["tools"][0]["tool"], "gh");
    assert_eq!(json["tools"][0]["status"], "missing");
    assert_eq!(json["tools"][1]["status"], "ok");
    assert_eq!(json["tools"][1]["found"], "0.23.0");
    assert_eq!(json["workspaces"]["ok"], true);
}

#[test]
fn a_sibling_design_dir_follows_the_project_root_rule() {
    let root = Path::new("/work/project");
    let design = |text: &str| manifest(text).design;
    let beside = design(
        "[design]\nkind = \"git-sibling\"\nrepo = \"example/b-design\"\npath = \"../b-design\"\n",
    );
    assert_eq!(
        design_dir(root, &beside),
        Some(PathBuf::from("/work/project/../b-design"))
    );
    let defaulted = design("[design]\nkind = \"git-sibling\"\nrepo = \"example/b-design\"\n");
    assert_eq!(
        design_dir(root, &defaulted),
        Some(PathBuf::from("/work/b-design"))
    );
    let inside = design("[design]\nkind = \"repo-dir\"\npath = \"docs\"\n");
    assert_eq!(
        design_dir(root, &inside),
        Some(PathBuf::from("/work/project/docs"))
    );
    assert_eq!(design_dir(root, &design("")), None);
}

fn profile_homes(root: &Path) -> (PathBuf, PathBuf) {
    let profiles = root.join(".zaf/profiles");
    let (lean, build) = (profiles.join("lean"), profiles.join("build"));
    fs::create_dir_all(&lean).expect("lean");
    fs::create_dir_all(&build).expect("build");
    (lean, build)
}

#[test]
fn a_profile_whose_auth_status_succeeds_has_its_login() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (lean, build) = profile_homes(dir.path());
    let commands = FakeCommands::new().with("env", "{\"loggedIn\": true}\n");
    let report = doctor(dir.path(), &manifest(""), &commands);
    let lines = report.lines();
    assert!(
        lines.contains(&"profile lean: login ok".to_owned()),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"profile build: login ok".to_owned()),
        "{lines:?}"
    );
    assert_eq!(
        profile_calls(&commands),
        [lean, build].map(|home| {
            vec![
                "env".to_owned(),
                format!("CLAUDE_CONFIG_DIR={}", home.display()),
                "claude".to_owned(),
                "auth".to_owned(),
                "status".to_owned(),
            ]
        })
    );
    assert!(report.passed());
}

#[test]
fn a_profile_without_a_login_is_missing_with_its_fix_and_the_doctor_still_passes() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_, build) = profile_homes(dir.path());
    let commands = FakeCommands::new().failing("env", "{\"loggedIn\": false}\n");
    let report = doctor(dir.path(), &manifest(""), &commands);
    let line = report
        .lines()
        .into_iter()
        .find(|line| line.starts_with("profile build:"))
        .expect("a build line");
    assert!(
        line.starts_with("profile build: login missing (fix: "),
        "{line}"
    );
    assert!(line.contains(&build.display().to_string()), "{line}");
    assert!(line.contains("[auth] token_env"), "{line}");
    assert!(report.passed(), "a missing login is reported, not failed");
    let json = serde_json::to_value(&report).expect("serializes");
    assert_eq!(json["logins"][1]["profile"], "build");
    assert_eq!(json["logins"][1]["ok"], false);
}

#[test]
fn a_profile_not_generated_yet_is_missing_without_asking() {
    let dir = tempfile::tempdir().expect("temp dir");
    let commands = FakeCommands::new().with("env", "ok");
    let report = doctor_unstamped(dir.path(), &manifest(""), &commands);
    assert_eq!(report.logins.len(), 2);
    assert!(report.logins.iter().all(|check| !check.ok));
    assert!(profile_calls(&commands).is_empty());
}

/// The moment the credentials tests run at, two seconds after the epoch.
const NOW: Duration = Duration::from_secs(2);

/// A credentials file with its secrets and its expiry, in milliseconds since the epoch.
fn credentials_text(expires_at: u64) -> String {
    format!(
        r#"{{"claudeAiOauth":{{"accessToken":"sk-access-secret","refreshToken":"sk-refresh-secret","expiresAt":{expires_at}}}}}"#
    )
}

/// A Claude home in `root`, logged in.
fn a_claude_home(root: &Path) -> PathBuf {
    let claude_home = root.join("claude-home");
    fs::create_dir(&claude_home).expect("claude home");
    fs::write(claude_home.join(CREDENTIALS_FILE), credentials_text(3_000)).expect("credentials");
    claude_home
}

/// The build profile's doctor line, with `claude auth status` answered by `commands`.
fn build_line(root: &Path, commands: &FakeCommands, claude_home: Option<&Path>) -> String {
    let now = UNIX_EPOCH + NOW;
    write_good_settings(root, &manifest(""));
    doctor_with(
        root,
        None,
        &manifest(""),
        &WithProfileMcp(commands),
        claude_home,
        now,
    )
    .lines()
    .into_iter()
    .find(|line| line.starts_with("profile build:"))
    .expect("a build line")
}

fn logged_in() -> FakeCommands {
    FakeCommands::new().with("env", "{\"loggedIn\": true}\n")
}

fn logged_out() -> FakeCommands {
    FakeCommands::new().failing("env", "{\"loggedIn\": false}\n")
}

#[test]
fn doctor_reports_a_stale_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_, build) = profile_homes(dir.path());
    let copy = build.join(CREDENTIALS_FILE);
    fs::write(&copy, credentials_text(1_000)).expect("a copy");

    let line = build_line(dir.path(), &logged_in(), None);
    assert!(
        line.starts_with("profile build: login ok (copy, stale; fix: remove "),
        "{line}"
    );
    assert!(line.contains(&copy.display().to_string()), "{line}");
    assert!(line.contains("zaf profile init"), "{line}");

    let line = build_line(dir.path(), &logged_out(), None);
    assert!(
        line.starts_with("profile build: login missing (copy, stale; fix: remove "),
        "a failed login still says why: {line}"
    );
    assert!(
        !line.contains("secret"),
        "the token is never printed: {line}"
    );

    provide_slice_actions(dir.path());
    profile::write_stamps(dir.path(), &dir.path().join(STATE_DIR), &manifest(""));
    write_good_settings(dir.path(), &manifest(""));
    let report = doctor_with(
        dir.path(),
        None,
        &manifest(""),
        &WithProfileMcp(&logged_out()),
        None,
        UNIX_EPOCH + NOW,
    );
    assert!(report.passed(), "a stale copy is reported, not failed");
    let json = serde_json::to_string(&report).expect("serializes");
    assert!(json.contains(r#""credentials":"stale""#), "{json}");
    assert!(!json.contains("secret"), "{json}");
    assert_eq!(
        fs::read_to_string(&copy).expect("reads"),
        credentials_text(1_000),
        "doctor leaves the copy alone"
    );
}

#[test]
fn a_copy_not_past_its_expiry_is_only_a_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_, build) = profile_homes(dir.path());
    fs::write(build.join(CREDENTIALS_FILE), credentials_text(3_000)).expect("a copy");
    assert_eq!(
        build_line(dir.path(), &logged_in(), None),
        "profile build: login ok (copy)"
    );
}

#[test]
fn a_copy_whose_expiry_cannot_be_read_is_only_a_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_, build) = profile_homes(dir.path());
    for text in [
        "not json",
        "{}",
        r#"{"claudeAiOauth":{}}"#,
        r#"{"claudeAiOauth":{"expiresAt":"soon"}}"#,
    ] {
        fs::write(build.join(CREDENTIALS_FILE), text).expect("a copy");
        assert_eq!(
            build_line(dir.path(), &logged_in(), None),
            "profile build: login ok (copy)",
            "{text}"
        );
    }
}

#[test]
fn an_access_token_is_stale_only_past_its_expiry() {
    let now = UNIX_EPOCH + NOW;
    assert!(is_past(1_999, now));
    assert!(!is_past(2_000, now));
    assert!(!is_past(u64::MAX, now));
}

#[test]
fn doctor_reports_a_shared_login() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_, build) = profile_homes(dir.path());
    let claude_home = a_claude_home(dir.path());
    symlink(
        claude_home.join(CREDENTIALS_FILE),
        build.join(CREDENTIALS_FILE),
    )
    .expect("the link");
    assert_eq!(
        build_line(dir.path(), &logged_in(), Some(&claude_home)),
        "profile build: login ok (shared)"
    );
    assert_eq!(
        build_line(dir.path(), &logged_out(), Some(&claude_home)),
        "profile build: login missing (shared; fix: log in to your Claude home)"
    );
}

#[test]
fn a_link_outside_the_claude_home_is_never_called_shared() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_, build) = profile_homes(dir.path());
    let claude_home = a_claude_home(dir.path());
    let elsewhere = dir.path().join("elsewhere.json");
    fs::write(&elsewhere, credentials_text(3_000)).expect("another file");
    symlink(&elsewhere, build.join(CREDENTIALS_FILE)).expect("a foreign link");
    for home in [Some(claude_home.as_path()), None] {
        let line = build_line(dir.path(), &logged_in(), home);
        assert!(
            line.starts_with("profile build: login ok (links outside the Claude home; fix: "),
            "{line}"
        );
        assert!(!line.contains("shared"), "{line}");
    }
}

#[test]
fn the_token_env_path_has_no_credentials_file_and_keeps_its_plain_line() {
    let dir = tempfile::tempdir().expect("temp dir");
    profile_homes(dir.path());
    let claude_home = a_claude_home(dir.path());
    assert_eq!(
        build_line(dir.path(), &logged_in(), Some(&claude_home)),
        "profile build: login ok"
    );
    let line = build_line(dir.path(), &logged_out(), Some(&claude_home));
    assert!(
        line.contains("set [auth] token_env = \"<VAR>\" in .zaf/local.toml and export that token"),
        "{line}"
    );
}

const PACK: &str = "[pack]\npath = \"vendor/kit\"\n";

/// The project's marketplace file: marketplace `shelf` listing plugin `kit` at `./vendor/kit`.
fn write_marketplace(root: &Path) {
    fs::create_dir_all(root.join(".claude-plugin")).expect("marketplace dir");
    fs::write(
        root.join(".claude-plugin/marketplace.json"),
        r#"{"name":"shelf","plugins":[{"name":"kit","source":"./vendor/kit"}]}"#,
    )
    .expect("writes");
}

/// The source pack's own manifest, declaring `version` (or none).
fn write_source_pack(root: &Path, version: Option<&str>) {
    let dir = root.join("vendor/kit/.claude-plugin");
    fs::create_dir_all(&dir).expect("plugin dir");
    let plugin = match version {
        Some(version) => format!(r#"{{"name":"kit","version":"{version}"}}"#),
        None => r#"{"name":"kit"}"#.to_owned(),
    };
    fs::write(dir.join("plugin.json"), plugin).expect("writes");
}

/// A profile's `plugins/installed_plugins.json` recording `entry` for `kit@shelf`.
fn write_installed(home: &Path, entry: &str) {
    let dir = home.join("plugins");
    fs::create_dir_all(&dir).expect("plugins dir");
    fs::write(
        dir.join("installed_plugins.json"),
        format!(r#"{{"version":2,"plugins":{{"kit@shelf":[{entry}]}}}}"#),
    )
    .expect("writes");
}

#[test]
fn doctor_prints_the_installed_pack_version() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_, build) = profile_homes(dir.path());
    write_marketplace(dir.path());
    write_source_pack(dir.path(), Some("1.2.3"));
    write_installed(&build, r#"{"scope":"user","version":"1.2.3"}"#);
    let commands = FakeCommands::new();
    let report = doctor(dir.path(), &manifest(PACK), &commands);
    let lines = report.lines();
    assert!(
        lines.contains(&"profile build: pack kit@shelf 1.2.3 ok".to_owned()),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .all(|line| !line.starts_with("profile lean: pack")),
        "lean runs plugin-free: {lines:?}"
    );
    assert!(
        commands
            .calls()
            .iter()
            .all(|call| !call.contains(&"plugin".to_owned())),
        "no `claude plugin` command is run"
    );
    assert!(report.passed());
    let json = serde_json::to_value(&report).expect("serializes");
    assert_eq!(json["packs"][0]["profile"], "build");
    assert_eq!(json["packs"][0]["version"], "1.2.3");
    assert_eq!(json["packs"][0]["source_version"], "1.2.3");
    assert_eq!(json["packs"][0]["ok"], true);
}

#[test]
fn an_unversioned_source_pack_has_nothing_to_compare() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_, build) = profile_homes(dir.path());
    write_marketplace(dir.path());
    write_source_pack(dir.path(), None);
    write_installed(&build, r#"{"scope":"user","version":"0.9.0"}"#);
    let report = doctor(dir.path(), &manifest(PACK), &FakeCommands::new());
    assert!(
        report
            .lines()
            .contains(&"profile build: pack kit@shelf 0.9.0 ok".to_owned())
    );
    assert!(report.passed());
}

#[test]
fn doctor_fails_on_a_stale_pack() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_, build) = profile_homes(dir.path());
    write_marketplace(dir.path());
    write_source_pack(dir.path(), Some("1.3.0"));
    write_installed(&build, r#"{"scope":"user","version":"1.2.3"}"#);
    let report = doctor(dir.path(), &manifest(PACK), &FakeCommands::new());
    let lines = report.lines();
    let line = lines
        .iter()
        .find(|line| line.starts_with("profile build: pack"))
        .expect("a pack line");
    assert!(line.contains("1.2.3") && line.contains("1.3.0"), "{line}");
    assert!(line.contains("zaf profile init updates it"), "{line}");
    assert!(!line.ends_with(" ok"), "{line}");
    assert!(!report.passed());
    let json = serde_json::to_value(&report).expect("serializes");
    assert_eq!(json["packs"][0]["ok"], false);
}

#[test]
fn a_profile_whose_installed_file_lacks_the_pack_fails_with_its_fix() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (_, build) = profile_homes(dir.path());
    write_marketplace(dir.path());
    write_source_pack(dir.path(), Some("1.2.3"));
    fs::create_dir_all(build.join("plugins")).expect("plugins dir");
    fs::write(
        build.join("plugins/installed_plugins.json"),
        r#"{"version":2,"plugins":{"other@shelf":[{"version":"1.2.3"}]}}"#,
    )
    .expect("writes");
    let commands = FakeCommands::new();
    let report = doctor(dir.path(), &manifest(PACK), &commands);
    let lines = report.lines();
    assert!(
        lines.contains(
            &"profile build: pack missing (fix: zaf profile init installs it)".to_owned()
        ),
        "{lines:?}"
    );
    assert!(!report.passed(), "a missing pack fails the report");
    let json = serde_json::to_value(&report).expect("serializes");
    assert_eq!(json["packs"][0]["ok"], false);
}

#[test]
fn a_profile_not_generated_yet_has_its_pack_missing_without_asking() {
    let dir = tempfile::tempdir().expect("temp dir");
    write_marketplace(dir.path());
    let commands = FakeCommands::new();
    let report = doctor_unstamped(dir.path(), &manifest(PACK), &commands);
    assert!(
        report.lines().contains(
            &"profile build: pack missing (fix: zaf profile init installs it)".to_owned()
        )
    );
    assert!(!report.passed(), "a missing pack fails the report");
    assert!(profile_calls(&commands).is_empty());
}

#[test]
fn a_project_without_a_pack_has_no_pack_lines() {
    let dir = tempfile::tempdir().expect("temp dir");
    profile_homes(dir.path());
    let commands = FakeCommands::new();
    let report = doctor(dir.path(), &manifest(""), &commands);
    assert!(report.packs.is_empty());
    assert!(report.lines().iter().all(|line| !line.contains("pack")));
}

/// A project whose lean and build profiles hold zaf's entry and `settings` (when given), checked
/// with `get` as what their `claude mcp get zaf` prints; the profile rows and the report.
fn profile_mcp_rows(
    settings: Option<serde_json::Value>,
    mcp_json: Option<&str>,
    get: Option<&str>,
) -> (Vec<String>, bool) {
    let dir = tempfile::tempdir().expect("temp dir");
    let (lean, build) = profile_homes(dir.path());
    if let Some(text) = mcp_json {
        put(dir.path(), ".mcp.json", text);
    }
    if let Some(settings) = settings {
        for home in [&lean, &build] {
            fs::write(home.join("settings.json"), settings.to_string()).expect("settings");
        }
    }
    let commands = match get {
        Some(text) => FakeCommands::new().with("env", text),
        None => FakeCommands::new().failing("env", "No MCP server found with name: zaf"),
    };
    let report = raw(dir.path(), &manifest(""), &commands);
    let rows = report
        .lines()
        .into_iter()
        .filter(|line| line.starts_with("profile ") && line.contains(": mcp "))
        .collect();
    (rows, report.passed())
}

#[test]
fn doctor_profile_mcp_ok() {
    let (rows, _) = profile_mcp_rows(Some(good_settings()), None, Some(profile::GET_SHOWS_OURS));
    assert_eq!(rows, ["profile lean: mcp ok", "profile build: mcp ok"]);
    let dir = tempfile::tempdir().expect("temp dir");
    profile_homes(dir.path());
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(report.passed(), "{:?}", report.lines());
    let json = serde_json::to_value(&report).expect("serializes");
    assert_eq!(json["profile_mcp"][0]["ok"], true);
}

#[test]
fn doctor_profile_mcp_server_missing_fails() {
    let (rows, passed) = profile_mcp_rows(Some(good_settings()), None, None);
    assert_eq!(rows.len(), 2, "{rows:?}");
    for row in &rows {
        assert!(row.contains("server zaf missing"), "{row}");
        assert!(row.contains("zaf profile init"), "{row}");
    }
    assert!(!passed);
}

#[test]
fn doctor_profile_still_allowing_bash_zaf_fails() {
    let mut settings = good_settings();
    settings["permissions"]["allow"] = serde_json::json!(["mcp__zaf__*", "Bash(zaf *)"]);
    let (rows, passed) = profile_mcp_rows(Some(settings), None, Some(profile::GET_SHOWS_OURS));
    assert_eq!(rows.len(), 2, "{rows:?}");
    for row in &rows {
        assert!(row.contains("Bash(zaf *) still allowed"), "{row}");
        assert!(row.contains("zaf profile init"), "{row}");
    }
    assert!(!passed);
}

#[test]
fn doctor_profile_with_connectors_on_fails() {
    let mut settings = good_settings();
    settings["disableClaudeAiConnectors"] = serde_json::json!(false);
    let (rows, passed) = profile_mcp_rows(Some(settings), None, Some(profile::GET_SHOWS_OURS));
    assert!(
        rows.iter()
            .all(|row| row.contains("disableClaudeAiConnectors")),
        "{rows:?}"
    );
    assert!(!passed);
    let mut settings = good_settings();
    settings
        .as_object_mut()
        .expect("object")
        .remove("disableClaudeAiConnectors");
    let (rows, passed) = profile_mcp_rows(Some(settings), None, Some(profile::GET_SHOWS_OURS));
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(!passed);
}

#[test]
fn doctor_profile_missing_mcpjson_name_fails() {
    let mut settings = good_settings();
    settings["disabledMcpjsonServers"] = serde_json::json!(["memory"]);
    let mcp_json = r#"{"mcpServers":{"memory":{},"other":{}}}"#;
    let (rows, passed) = profile_mcp_rows(
        Some(settings),
        Some(mcp_json),
        Some(profile::GET_SHOWS_OURS),
    );
    assert_eq!(rows.len(), 2, "{rows:?}");
    for row in &rows {
        assert!(row.contains("disabledMcpjsonServers lacks other"), "{row}");
        assert!(!row.contains("lacks memory"), "{row}");
    }
    assert!(!passed);
}

#[test]
fn a_profile_without_settings_or_not_generated_is_named_or_left_out() {
    // A home with no settings file fails; a home not made gets no row and asks nothing.
    let (rows, passed) = profile_mcp_rows(None, None, Some(profile::GET_SHOWS_OURS));
    assert!(
        rows.iter().all(|row| row.contains("settings.json")),
        "{rows:?}"
    );
    assert!(!passed);
    let dir = tempfile::tempdir().expect("temp dir");
    let commands = FakeCommands::new();
    let report = doctor_unstamped(dir.path(), &manifest(""), &commands);
    assert!(report.profile_mcp.is_empty());
    assert!(profile_calls(&commands).is_empty());
}

/// Writes `text` to `<root>/<name>`, making its folder.
fn put(root: &Path, name: &str, text: &str) {
    let file = root.join(name);
    fs::create_dir_all(file.parent().expect("parent")).expect("folder");
    fs::write(file, text).expect("file");
}

#[test]
fn doctor_names_the_manifest_files_it_reads() {
    let dir = tempfile::tempdir().expect("temp dir");
    put(dir.path(), ".zaf.toml", HEAD);
    put(dir.path(), ".zaf/config.toml", "[spawn]\nslots = 2\n");
    put(dir.path(), ".zaf/local.toml", "[spawn]\nslots = 4\n");
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    let expected = [
        dir.path().join(".zaf/local.toml"),
        dir.path().join(".zaf.toml"),
        dir.path().join(".zaf/config.toml"),
    ];
    assert_eq!(report.manifest, expected, "highest layer first");
    let named: Vec<String> = expected
        .iter()
        .map(|file| file.display().to_string())
        .collect();
    let line = format!("manifest: {}", named.join(", "));
    assert!(report.lines().contains(&line), "{:?}", report.lines());
    // Without a local file it is not named.
    fs::remove_file(dir.path().join(".zaf/local.toml")).expect("remove");
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert_eq!(report.manifest, expected[1..]);
}

#[test]
fn doctor_names_guard_settings_left_in_the_old_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    put(dir.path(), ".zaf.toml", HEAD);
    put(
        dir.path(),
        "state/local.toml",
        "[budget]\nweekly_usd = 50\n",
    );
    let with_state = manifest("[state]\nroot = \"state\"\n");
    let report = doctor(dir.path(), &with_state, &FakeCommands::new());
    assert!(!report.passed());
    let old = dir.path().join("state/local.toml");
    let line = report
        .lines()
        .into_iter()
        .find(|line| line.starts_with("guard settings:"))
        .expect("a line");
    assert!(line.contains(&old.display().to_string()), "{line}");
    assert!(line.contains("[budget] weekly_usd"), "{line}");
    assert!(line.contains(".zaf/local.toml"), "{line}");
    assert!(line.contains("delete"), "{line}");
    // An empty old file, or the default state folder (the same file), says nothing.
    put(dir.path(), "state/local.toml", "");
    let report = doctor(dir.path(), &with_state, &FakeCommands::new());
    assert!(report.old_guard_file.is_none());
    put(dir.path(), ".zaf/local.toml", "[budget]\nweekly_usd = 50\n");
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(report.old_guard_file.is_none());
}

#[test]
fn doctor_names_a_release_file_that_does_not_read() {
    const ID: &str = "019b3f2a-7c10-7abc-8def-0123456789ab";
    let dir = tempfile::tempdir().expect("temp dir");
    put(dir.path(), ".zaf.toml", HEAD);
    put(
        dir.path(),
        ".teams/releases/0.6.6/release.toml",
        "label = \"Labels\"\n",
    );
    put(
        dir.path(),
        &format!(".teams/releases/{ID}/release.toml"),
        "number = \"0.6\"\n",
    );
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(!report.passed());
    let file = dir
        .path()
        .join(".teams/releases")
        .join(ID)
        .join("release.toml");
    let lines: Vec<String> = report
        .lines()
        .into_iter()
        .filter(|line| line.starts_with("release file:"))
        .collect();
    let [line] = lines.as_slice() else {
        panic!("one line: {lines:?}");
    };
    assert!(line.contains(&file.display().to_string()), "{line}");
    assert!(line.contains("\"0.6\" is not x.y.z"), "{line}");
    assert!(
        line.contains(&format!("release {ID} reads as unknown")),
        "{line}"
    );
    // Once it reads, nothing is said.
    put(
        dir.path(),
        &format!(".teams/releases/{ID}/release.toml"),
        "number = \"0.6.7\"\n",
    );
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(
        report.release_files.is_empty(),
        "{:?}",
        report.release_files
    );
}

#[test]
fn doctor_warns_about_an_unread_toml() {
    let dir = tempfile::tempdir().expect("temp dir");
    put(dir.path(), ".zaf.toml", HEAD);
    put(dir.path(), ".zaf/local.toml", "");
    put(dir.path(), ".zaf/extra.toml", "[spawn]\nslots = 9\n");
    // A `.toml` below `.zaf/` is nobody's file to warn about.
    put(dir.path(), ".zaf/profiles/p/settings.toml", "");
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    let warnings: Vec<String> = report
        .lines()
        .into_iter()
        .filter(|line| line.starts_with("unread:"))
        .collect();
    assert_eq!(warnings, ["unread: .zaf/extra.toml"]);
    assert!(report.passed(), "a warning does not fail the report");
}

/// The override notes of a report, as lines.
fn override_notes(report: &Report) -> Vec<String> {
    report
        .lines()
        .into_iter()
        .filter(|line| line.starts_with("role override "))
        .collect()
}

#[test]
fn bash_zaf_lines_fire_on_a_code_span_and_the_word_bash() {
    let text = "# Role\n\nrun `zaf check pr` in Bash\nand `zaf board ready`, then stop";
    assert_eq!(bash_zaf_lines(text), [3]);
}

#[test]
fn bash_zaf_lines_stay_quiet_on_a_line_naming_the_tool() {
    let text = "call the tool `check` (`mcp__zaf__check`), not `zaf check` in Bash";
    assert!(bash_zaf_lines(text).is_empty());
}

#[test]
fn bash_zaf_lines_stay_quiet_on_never() {
    for text in [
        "Never type `zaf` in Bash; it is denied.",
        "never run `zaf check` in Bash",
        "NEVER run `zaf check` in Bash",
    ] {
        assert!(bash_zaf_lines(text).is_empty(), "{text}");
    }
}

#[test]
fn doctor_notes_a_role_override_typing_zaf_in_bash() {
    let dir = tempfile::tempdir().expect("temp dir");
    put(
        dir.path(),
        ".zaf/roles/programmer.md",
        "# Programmer\n\nWhen done, run `zaf check pr` in Bash.\n",
    );
    put(dir.path(), ".zaf/roles/planning.md", "Plan well.\n");
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert_eq!(
        override_notes(&report),
        [
            "role override .zaf/roles/programmer.md:3 tells a model to type zaf in Bash; \
             instances call zaf's MCP tools (mcp__zaf__<verb>)"
        ]
    );
    assert_eq!(report.role_overrides.len(), 1);
    assert_eq!(report.role_overrides[0].line, 3);
    assert!(report.passed(), "a note does not fail the report");
}

#[test]
fn doctor_quiet_on_an_override_naming_the_tool() {
    let dir = tempfile::tempdir().expect("temp dir");
    put(
        dir.path(),
        ".zaf/roles/programmer.md",
        "Call the tool `check` (`mcp__zaf__check`).\nNever type `zaf` in Bash; it is denied.\n",
    );
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(override_notes(&report).is_empty(), "{:?}", report.lines());
    assert!(report.role_overrides.is_empty());
}

#[test]
fn doctor_quiet_without_role_overrides() {
    let dir = tempfile::tempdir().expect("temp dir");
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(override_notes(&report).is_empty());
    fs::create_dir_all(dir.path().join(".zaf/roles")).expect("roles");
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(override_notes(&report).is_empty(), "an empty folder too");
}

/// A board whose backend answers the checks it was given, and trusts whom it was told.
struct AnsweringBoard(
    Vec<crate::ports::AccessCheck>,
    Result<Vec<crate::ports::Login>, crate::ports::PortError>,
);

impl AnsweringBoard {
    /// One that answers `checks` and trusts its own login, `zaf-bot`.
    fn answering(checks: Vec<crate::ports::AccessCheck>) -> Self {
        Self(checks, Ok(vec![crate::ports::Login::from("zaf-bot")]))
    }
}

impl Board for AnsweringBoard {
    fn access(&self) -> Vec<crate::ports::AccessCheck> {
        self.0.clone()
    }

    fn trusted_logins(&self) -> Result<Vec<crate::ports::Login>, crate::ports::PortError> {
        self.1.clone()
    }

    fn ready(&self) -> Result<Vec<crate::domain::Ticket>, crate::ports::PortError> {
        Ok(Vec::new())
    }

    fn task(
        &self,
        number: crate::domain::TicketId,
    ) -> Result<crate::domain::Ticket, crate::ports::PortError> {
        Err(crate::ports::PortError::NotFound(number.to_string()))
    }

    fn claim(
        &self,
        _: crate::domain::TicketId,
        _: &crate::domain::Instance,
    ) -> Result<crate::ports::ClaimOutcome, crate::ports::PortError> {
        unreachable!("doctor claims nothing")
    }

    fn heartbeat(
        &self,
        _: crate::domain::TicketId,
        _: &crate::domain::Instance,
    ) -> Result<(), crate::ports::PortError> {
        unreachable!("doctor touches no claim")
    }

    fn claims(&self) -> Result<Vec<crate::ports::ClaimRecord>, crate::ports::PortError> {
        Ok(Vec::new())
    }

    fn release(
        &self,
        _: crate::domain::TicketId,
        _: &crate::domain::Instance,
    ) -> Result<(), crate::ports::PortError> {
        unreachable!("doctor releases nothing")
    }

    fn set_state(
        &self,
        _: crate::domain::TicketId,
        _: crate::domain::TicketState,
    ) -> Result<(), crate::ports::PortError> {
        unreachable!("doctor sets no state")
    }

    fn comment(&self, _: crate::domain::TicketId, _: &str) -> Result<(), crate::ports::PortError> {
        unreachable!("doctor comments nowhere")
    }

    fn report(
        &self,
        _: crate::domain::TicketId,
        _: &crate::domain::Instance,
        _: &str,
    ) -> Result<(), crate::ports::PortError> {
        unreachable!("doctor reports nowhere")
    }

    fn questions(&self) -> Result<Vec<crate::domain::Ticket>, crate::ports::PortError> {
        Ok(Vec::new())
    }

    fn open_question(
        &self,
        _: &crate::ports::NewQuestion,
    ) -> Result<crate::domain::TicketId, crate::ports::PortError> {
        unreachable!("doctor asks nothing")
    }

    fn record_ruling(
        &self,
        _: crate::domain::TicketId,
        _: &crate::domain::RulingRecord,
    ) -> Result<Option<crate::domain::TicketId>, crate::ports::PortError> {
        unreachable!("doctor rules nothing")
    }
}

fn access(what: &str, ok: bool, detail: &str) -> crate::ports::AccessCheck {
    crate::ports::AccessCheck {
        what: what.to_owned(),
        ok,
        detail: detail.to_owned(),
    }
}

#[test]
fn a_report_that_asked_no_board_has_no_board_line_and_no_json_key() {
    let dir = tempfile::tempdir().expect("temp dir");
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(report.board.is_empty());
    assert!(report.lines().iter().all(|line| !line.starts_with("board")));
    let json = serde_json::to_value(&report).expect("serializes");
    assert!(json.get("board").is_none(), "{json}");
}

#[test]
fn a_board_reached_through_a_tool_is_asked_only_whom_it_trusts() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    let board = crate::fakes::FakeBoard::default();
    board.set_trusted_logins(&["alice"]);
    report.board = board_checks(&board);
    assert_eq!(
        report.board,
        [BackendCheck {
            what: "trusted logins".to_owned(),
            ok: true,
            detail: "zaf-bot, alice".to_owned(),
        }]
    );
    assert!(
        report
            .lines()
            .contains(&"board trusted logins: ok (zaf-bot, alice)".to_owned()),
        "{:?}",
        report.lines()
    );
    assert!(report.passed(), "{:?}", report.lines());
}

#[test]
fn a_board_that_cannot_read_its_own_login_fails_the_report_and_names_the_fix() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(report.passed(), "{:?}", report.lines());
    let unread = crate::ports::PortError::Backend(
        "the board cannot read the login its token posts as, whose zaf comments it trusts \
         (Forgejo answered 403): set `[board] trusted_logins` in the manifest, or give the \
         token the right to read its user"
            .to_owned(),
    );
    report.board = board_checks(&AnsweringBoard(
        vec![access(
            "token",
            true,
            "`FORGEJO_TOKEN` reads and writes o/r",
        )],
        Err(unread),
    ));
    let lines = report.lines();
    assert_eq!(
        lines[0],
        "board trusted logins failed: backend failed: the board cannot read the login its token \
         posts as, whose zaf comments it trusts (Forgejo answered 403): set `[board] \
         trusted_logins` in the manifest, or give the token the right to read its user",
        "the failing check comes first: {lines:?}"
    );
    assert!(!report.passed());
    let json = serde_json::to_value(&report).expect("serializes");
    assert_eq!(json["board"][1]["what"], "trusted logins");
    assert_eq!(json["board"][1]["ok"], false);
}

#[test]
fn the_boards_answers_are_lines_and_a_failed_one_fails_the_report() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(report.passed(), "{:?}", report.lines());
    report.board = board_checks(&AnsweringBoard::answering(vec![
        access("instance", true, "Forgejo 15.0.11 at http://forgejo.test"),
        access(
            "token",
            false,
            "`FORGEJO_TOKEN` is not set: export a Forgejo access token in it, with read and write on the repository's issues and pull requests",
        ),
    ]));
    let lines = report.lines();
    assert!(
        lines.contains(&"board instance: ok (Forgejo 15.0.11 at http://forgejo.test)".to_owned()),
        "{lines:?}"
    );
    assert!(
        lines.contains(
            &"board token failed: `FORGEJO_TOKEN` is not set: export a Forgejo access token in it, with read and write on the repository's issues and pull requests"
                .to_owned()
        ),
        "{lines:?}"
    );
    assert!(!report.passed());
    let json = serde_json::to_value(&report).expect("serializes");
    assert_eq!(json["board"][0]["what"], "instance");
    assert_eq!(json["board"][1]["ok"], false);
}

#[test]
fn the_forges_answers_are_lines_and_a_failed_one_comes_first_and_fails_the_report() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    report.forge = forge_checks(&crate::fakes::FakeForge::default());
    assert!(
        report.forge.is_empty(),
        "a forge reached through gh answers nothing"
    );
    let json = serde_json::to_value(&report).expect("serializes");
    assert!(json.get("forge").is_none(), "{json}");

    report.board = board_checks(&AnsweringBoard::answering(vec![
        access("instance", true, "Forgejo 15.0.11 at http://forgejo.test"),
        access("token", true, "`FORGEJO_TOKEN` reads and writes o/r"),
    ]));
    report.forge = vec![BackendCheck::from(access(
        "token",
        false,
        "`FORGEJO_TOKEN` cannot write o/r's pull requests: Forgejo answered 403 forbidden",
    ))];
    let lines = report.lines();
    let board = lines
        .iter()
        .position(|line| line == "board token: ok (`FORGEJO_TOKEN` reads and writes o/r)")
        .expect("the board's token line");
    let forge = lines
        .iter()
        .position(|line| {
            line == "forge token failed: `FORGEJO_TOKEN` cannot write o/r's pull requests: \
                     Forgejo answered 403 forbidden"
        })
        .expect("the forge's token line");
    assert!(forge < board, "{lines:?}");
    assert!(!report.passed());
    let json = serde_json::to_value(&report).expect("serializes");
    assert_eq!(json["forge"][0]["what"], "token");
    assert_eq!(json["forge"][0]["ok"], false);

    report.forge[0].ok = true;
    assert!(report.passed(), "{:?}", report.lines());
}

#[test]
fn gh_is_not_needed_when_neither_the_board_nor_the_forge_is_on_github() {
    let forgejo = "[project]\nname = \"bookshelf\"\n\
                   [board]\nkind = \"forgejo-issues\"\nrepo = \"o/r\"\nurl = \"http://forgejo.test\"\n\
                   [forge]\nkind = \"forgejo\"\nrepo = \"o/r\"\nurl = \"http://forgejo.test\"\n\
                   [requires]\ngh = \">=2\"\n";
    let manifest: Manifest = forgejo.parse().expect("a valid manifest");
    let dir = tempfile::tempdir().expect("temp dir");

    let report = doctor(dir.path(), &manifest, &FakeCommands::new());
    assert_eq!(
        status_of(&report, "gh"),
        ToolStatus::NotNeeded {
            found: "missing".to_owned()
        }
    );
    assert!(report.passed(), "{:?}", report.lines());
    assert!(
        report.lines().contains(
            &"gh: missing, not needed: neither the board nor the forge is on GitHub".to_owned()
        ),
        "{:?}",
        report.lines()
    );

    // A gh that is there is reported as it is.
    let report = doctor(
        dir.path(),
        &manifest,
        &FakeCommands::new().with("gh", "gh version 2.40.1 (2024-01-01)"),
    );
    assert_eq!(
        status_of(&report, "gh"),
        ToolStatus::Ok {
            found: "2.40.1".to_owned()
        }
    );

    // A forge on GitHub needs it, whatever the board.
    let github_forge = forgejo.replace(
        "[forge]\nkind = \"forgejo\"\nrepo = \"o/r\"\nurl = \"http://forgejo.test\"\n",
        "[forge]\nkind = \"github\"\nrepo = \"o/r\"\n",
    );
    let manifest: Manifest = github_forge.parse().expect("a valid manifest");
    let report = doctor(dir.path(), &manifest, &FakeCommands::new());
    assert_eq!(status_of(&report, "gh"), ToolStatus::Missing);
    assert!(!report.passed());

    // And so does a board on GitHub, with no forge at all.
    let report = doctor(
        dir.path(),
        &self::manifest("[requires]\ngh = \"*\"\n"),
        &FakeCommands::new(),
    );
    assert_eq!(status_of(&report, "gh"), ToolStatus::Missing);
}

fn hub_report(home: Option<&Path>, commands: &FakeCommands) -> Report {
    let dir = tempfile::tempdir().expect("project");
    let mut report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    let before = report.passed();
    report.hub = Some(hub::check(
        home,
        commands,
        std::net::IpAddr::from([192, 168, 1, 5]),
        &|_| true,
    ));
    let failed = report.hub.as_ref().is_some_and(HubCheck::failed);
    assert_eq!(
        report.passed(),
        before && !failed,
        "only a failed or crash-looping hub moves the exit"
    );
    report
}

#[test]
fn doctor_fails_on_a_hub_crash_loop_with_the_journals_last_line() {
    let commands = FakeCommands::new()
        .with(
            "systemctl",
            "LoadState=loaded\nActiveState=activating\nNRestarts=7\n",
        )
        .with("journalctl", "address already in use\n");
    let report = hub_report(None, &commands);
    assert!(
        report.lines().iter().any(|line| line
            == "hub service: crash-looping (7 restarts; journal: address already in use)")
    );
    let failed = FakeCommands::new()
        .with(
            "systemctl",
            "LoadState=loaded\nActiveState=failed\nNRestarts=0\n",
        )
        .with("journalctl", "exited 1\n");
    let report = hub_report(None, &failed);
    assert!(!report.passed());
    assert!(
        report
            .lines()
            .contains(&"hub service: failed (journal: exited 1)".into())
    );
}

#[test]
fn hub_running() {
    let home = tempfile::tempdir().expect("home");
    let holder = crate::ports::Holder {
        pid: 10,
        start: "100".to_owned(),
    };
    crate::app::hub::lock::HubLock::take(home.path(), &holder, 8080, &|_| true).expect("lock");
    let commands = FakeCommands::new().with("systemctl", "LoadState=loaded\nActiveState=active\n");
    let lines = hub_report(Some(home.path()), &commands).lines();
    assert!(lines.contains(&"hub service: running on port 8080 (http://192.168.1.5:8080/)".into()));
}

#[test]
fn hub_stopped() {
    let commands =
        FakeCommands::new().with("systemctl", "LoadState=loaded\nActiveState=inactive\n");
    let lines = hub_report(None, &commands).lines();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("hub service: installed, stopped"))
    );
}

#[test]
fn hub_not_installed() {
    let commands =
        FakeCommands::new().with("systemctl", "LoadState=not-found\nActiveState=inactive\n");
    let report = hub_report(None, &commands);
    assert!(
        report
            .lines()
            .iter()
            .any(|line| line.contains("zaf hub service install"))
    );
}

/// What `claude mcp get zaf` prints when another entry holds the name.
const GET_SHOWS_OTHER: &str = "zaf:\n  Scope: User config (available in all your projects)\n  Status: \u{2713} Connected\n  Type: stdio\n  Command: /opt/other/zaf\n  Args: serve\n  Environment:\n\nTo remove this server, run: claude mcp remove \"zaf\" -s user\n";

fn mcp_lines(commands: &FakeCommands) -> (Vec<String>, bool) {
    let dir = tempfile::tempdir().expect("project");
    let with_claude = doctor(dir.path(), &manifest(""), commands);
    let without = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    let lines = with_claude
        .lines()
        .into_iter()
        .filter(|line| line.starts_with("mcp:"))
        .collect();
    assert_eq!(
        with_claude.passed(),
        without.passed(),
        "the mcp row never moves the exit"
    );
    (lines, with_claude.passed())
}

#[test]
fn doctor_mcp_row_ok_at_user_scope() {
    let commands = FakeCommands::new().with("claude", profile::GET_SHOWS_OURS);
    let (lines, _) = mcp_lines(&commands);
    assert_eq!(lines, ["mcp: ok (user scope)"]);
    assert!(commands.calls().contains(&vec![
        "claude".into(),
        "mcp".into(),
        "get".into(),
        "zaf".into()
    ]));
}

#[test]
fn doctor_mcp_row_missing_names_the_fix() {
    // A failed `get` is how Claude says it knows no such server.
    let failing = FakeCommands::new().failing("claude", "No MCP server found with name: zaf");
    // No `claude` at all gives the same row, not a doctor error.
    for commands in [failing, FakeCommands::new()] {
        let (lines, passed) = mcp_lines(&commands);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("mcp: missing"), "{lines:?}");
        assert!(lines[0].contains("zaf setup"), "{lines:?}");
        assert!(lines[0].contains(&profile::mcp_add_line(None)), "{lines:?}");
        assert!(passed, "the report still passes");
    }
}

#[test]
fn doctor_mcp_row_different_entry() {
    let commands = FakeCommands::new().with("claude", GET_SHOWS_OTHER);
    let (lines, passed) = mcp_lines(&commands);
    assert_eq!(
        lines,
        ["mcp: a different zaf entry (fix: zaf setup asks to replace it)"]
    );
    assert!(passed, "the report still passes");
}

#[test]
fn doctor_mcp_row_never_fails_the_report() {
    for check in [McpCheck::Ok, McpCheck::Missing, McpCheck::Different] {
        let dir = tempfile::tempdir().expect("project");
        let mut report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
        report.mcp = McpCheck::Ok;
        let before = report.passed();
        report.mcp = check;
        assert_eq!(report.passed(), before, "{check:?}");
        assert!(report.lines().contains(&check.line()), "{check:?}");
    }
}

/// A report whose design dir (ok) runs before its design index (missing).
fn passing_then_failing() -> (tempfile::TempDir, Report) {
    let dir = tempfile::tempdir().expect("temp dir");
    fs::create_dir(dir.path().join("docs")).expect("design dir");
    let manifest = manifest("[design]\nkind = \"repo-dir\"\npath = \"docs\"\n");
    let report = doctor(dir.path(), &manifest, &FakeCommands::new());
    (dir, report)
}

#[test]
fn failures_come_first() {
    let (dir, report) = passing_then_failing();
    let lines = report.lines();
    let missing = format!(
        "design index not found: {}",
        dir.path().join("docs/index.md").display()
    );
    assert_eq!(lines[0], missing, "{lines:?}");
    assert!(lines[1].starts_with("design dir: ok"), "{lines:?}");
}

#[test]
fn a_failed_checks_problems_stay_under_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = manifest("");
    let mut report = doctor(dir.path(), &manifest, &FakeCommands::new());
    report.needed.push(NeededCheck {
        name: "gone".to_owned(),
        tier: None,
        needed_by: vec!["a step".to_owned()],
        ok: false,
        problems: vec!["no file".to_owned()],
    });
    let lines = report.lines();
    assert!(
        lines[0].starts_with("needed gone: no provider"),
        "{lines:?}"
    );
    assert_eq!(lines[1], "  no file", "{lines:?}");
}

#[test]
fn reordering_keeps_every_line() {
    let (_dir, report) = passing_then_failing();
    let mut shown = report.lines();
    let mut ran: Vec<String> = report
        .groups()
        .iter()
        .flat_map(|group| &group.lines)
        .map(plain)
        .collect();
    assert_eq!(shown.len(), ran.len());
    shown.sort();
    ran.sort();
    assert_eq!(shown, ran);
}

#[test]
fn manifest_refuses_isolation_container_and_warns_on_process() {
    // `container` is refused at load, naming [container], with or without its old image.
    for section in [
        "[isolation]\nkind = \"container\"\n",
        "[isolation]\nkind = \"container\"\nimage = \"example/runner:1\"\n",
    ] {
        let message = format!("{HEAD}{section}")
            .parse::<Manifest>()
            .expect_err("a container kind is refused")
            .to_string();
        assert!(message.contains("[isolation]"), "{message}");
        assert!(message.contains("[container]"), "{message}");
    }

    // `process` loads, and doctor warns that the section does nothing, without failing.
    let dir = tempfile::tempdir().expect("temp dir");
    let warning = "[isolation]: does nothing and can be removed from the manifest \
                   (containers are the [container] section)";
    let with_process = manifest("[isolation]\nkind = \"process\"\n");
    let report = doctor(dir.path(), &with_process, &FakeCommands::new());
    assert!(report.isolation);
    assert!(
        report.lines().contains(&warning.to_owned()),
        "{:?}",
        report.lines()
    );
    assert!(report.passed(), "{:?}", report.lines());

    // A manifest without the section gets no warning.
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(!report.isolation);
    assert!(
        !report
            .lines()
            .iter()
            .any(|line| line.starts_with("[isolation]"))
    );
}

#[test]
fn doctor_fails_local_forge_on_old_git() {
    let dir = tempfile::tempdir().expect("temp dir");
    // A local forge is isolated mode's, beside the board on disk.
    let checkout = dir.path().join("checkout");
    fs::create_dir_all(checkout.join(".git")).expect("a checkout");
    let local: Manifest = format!(
        "[project]\nname = \"bookshelf\"\n[board]\nkind = \"local\"\nlogin = \"zuri\"\n\
         [forge]\nkind = \"local\"\n[isolated]\nsource = {}\n",
        toml::Value::String(checkout.to_string_lossy().into_owned())
    )
    .parse()
    .expect("an isolated manifest");
    let git_line = |report: &Report| {
        report
            .lines()
            .into_iter()
            .find(|line| line.starts_with("git version:"))
    };

    // Below the floor, the report fails and its line names the command the local forge needs.
    let old = FakeCommands::new().with("git", "git version 2.37.9\n");
    let report = doctor(dir.path(), &local, &old);
    assert!(!report.passed(), "{:?}", report.lines());
    let line = git_line(&report).expect("a git version line");
    assert!(
        line.contains("2.37.9")
            && line.contains("2.38.0")
            && line.contains("`git merge-tree --write-tree`"),
        "{line}"
    );

    // At the floor it passes.
    let current = FakeCommands::new().with("git", "git version 2.38.0\n");
    let report = doctor(dir.path(), &local, &current);
    assert_eq!(
        git_line(&report).as_deref(),
        Some("git version: ok (2.38.0)")
    );

    // Another forge gets no git line from it.
    let github = manifest("[forge]\nkind = \"github\"\nrepo = \"o/r\"\n");
    let report = doctor(dir.path(), &github, &old);
    assert!(report.git_version.is_none(), "{:?}", report.lines());
    assert_eq!(git_line(&report), None);
}

/// A project on the board on disk, written as `zuri`, with `extra` after its board section, loaded
/// as the composition loads it with `machine` as the machine's zaf home; its report is what `zaf
/// doctor` asks of it without the hub and the container, which read this machine.
fn local_project(root: &Path, extra: &str, machine: Option<&Path>) -> Report {
    let text = format!(
        "[project]\nname = \"bookshelf\"\n[board]\nkind = \"local\"\nlogin = \"zuri\"\n{extra}\
         [runners.claude]\ncommand = \"true\"\n"
    );
    fs::write(root.join(".zaf.toml"), text).expect("manifest");
    let composition =
        crate::composition::Composition::load_with_home(root, machine).expect("loads");
    let mut report = doctor(root, composition.manifest(), &FakeCommands::new());
    crate::cli::doctor::add_project_checks(&mut report, &composition);
    report
}

/// The report's lines that start with `board`.
fn board_lines(report: &Report) -> Vec<String> {
    report
        .lines()
        .into_iter()
        .filter(|line| line.starts_with("board"))
        .collect()
}

#[test]
fn doctor_passes_local_board_offline() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();

    let report = local_project(root, "", None);

    assert!(report.passed(), "{:?}", report.lines());
    let folder = root.join(".zaf/board");
    let lines = board_lines(&report);
    assert!(
        lines.contains(&format!("board folder: ok ({})", folder.display())),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"board trusted logins: ok (zuri)".to_owned()),
        "{lines:?}"
    );
    let asked: Vec<&str> = report
        .board
        .iter()
        .map(|check| check.what.as_str())
        .collect();
    assert_eq!(asked, ["trusted logins"], "no token and no network asked");
    assert!(report.forge.is_empty(), "no forge, none asked");

    // A folder under one that cannot be written fails the report and says so.
    let read_only = root.join("read-only");
    fs::create_dir_all(&read_only).expect("folder");
    let mut permissions = fs::metadata(&read_only).expect("meta").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&read_only, permissions).expect("read-only");
    let mut failing = report.clone();
    failing.local_board = Some(super::local_board::check(&read_only.join("board"), false));
    assert!(!failing.passed());
    assert!(
        failing.lines().contains(&format!(
            "board folder failed: {} cannot be made or written",
            read_only.join("board").display()
        )),
        "{:?}",
        failing.lines()
    );
}

#[test]
fn doctor_warns_local_board_trust_is_advisory_without_container() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    let warning = format!(
        "board trust: advisory (warning): without [container] an instance's tests run as your \
         user and could write {}",
        root.join(".zaf/board").display()
    );

    let report = local_project(root, "", None);

    assert!(
        board_lines(&report).contains(&warning),
        "{:?}",
        report.lines()
    );
    assert!(report.passed(), "a warning never fails the report");

    let contained = local_project(root, "[container]\nimage = \"zaf-build\"\n", None);
    let lines = board_lines(&contained);
    assert!(
        lines.iter().all(|line| !line.starts_with("board trust:")),
        "with [container] the instances cannot reach it: {lines:?}"
    );
}

#[test]
fn doctor_names_pack_actions_missing_from_the_state_home() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    let (_, build) = profile_homes(root);
    write_marketplace(root);
    write_source_pack(root, None);
    let pack = root.join("vendor/kit/actions");
    let machine = root.join("machine-home/actions");
    let own = root.join("own-home/actions");
    for folder in [&pack, &machine, &own] {
        fs::create_dir_all(folder).expect("actions folder");
    }
    // The pack and the machine's home have all three; the project's own home has one.
    for name in ["ci-wait", "merge", "slice-pr"] {
        fs::write(pack.join(name), "#!/bin/sh\ntrue\n").expect("pack action");
        fs::write(machine.join(name), "#!/bin/sh\ntrue\n").expect("machine action");
    }
    fs::write(own.join("merge"), "#!/bin/sh\ntrue\n").expect("own action");
    let entry = serde_json::json!({
        "scope": "user",
        "version": "1.0.0",
        "installPath": root.join("vendor/kit"),
    });
    write_installed(&build, &entry.to_string());
    let extra = format!("{PACK}[state]\nhome = \"own-home\"\n");
    let machine_home = root.join("machine-home");

    let report = local_project(root, &extra, Some(&machine_home));

    let wanted = format!(
        "pack actions missing from {}: ci-wait, slice-pr (fix: zaf setup installs them)",
        own.display()
    );
    assert!(report.lines().contains(&wanted), "{:?}", report.lines());
    assert!(!report.passed());
    let json = serde_json::to_value(&report).expect("serializes");
    assert_eq!(json["home_actions"]["missing"][0], "ci-wait");

    for name in ["ci-wait", "slice-pr"] {
        fs::write(own.join(name), "#!/bin/sh\ntrue\n").expect("installed");
    }
    let report = local_project(root, &extra, Some(&machine_home));
    let ok = format!("pack actions: ok ({})", own.display());
    assert!(report.lines().contains(&ok), "{:?}", report.lines());
}

/// A project action that shadows a pack action of the same name and differs from it is warned,
/// naming both files (0.6.3 D47); an equal copy, a project action the pack lacks
/// and a machine action are not, and the warning never fails the report.
#[test]
fn doctor_names_a_project_action_older_than_the_packs() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    let (_, build) = profile_homes(root);
    write_marketplace(root);
    write_source_pack(root, None);
    let pack = root.join("vendor/kit/actions");
    let project = root.join(".zaf/actions");
    let machine = root.join("machine-home/actions");
    for folder in [&pack, &project, &machine] {
        fs::create_dir_all(folder).expect("actions folder");
    }
    for name in ["merge", "same", "ci-wait"] {
        fs::write(pack.join(name), "#!/bin/sh\nnew\n").expect("pack action");
        fs::write(machine.join(name), "#!/bin/sh\nold\n").expect("machine action");
    }
    fs::write(project.join("merge"), "#!/bin/sh\nold\n").expect("older");
    fs::write(project.join("same"), "#!/bin/sh\nnew\n").expect("same");
    fs::write(project.join("own"), "#!/bin/sh\nold\n").expect("project only");
    let entry = serde_json::json!({
        "scope": "user",
        "version": "1.0.0",
        "installPath": root.join("vendor/kit"),
    });
    write_installed(&build, &entry.to_string());

    let report = local_project(root, PACK, Some(&root.join("machine-home")));

    let wanted = format!(
        "action merge (project): older than the pack's (warning): {} differs from the pack's {} (fix: the project keeps its own copy: compare the two, then port it to match the pack's, or delete it)",
        project.join("merge").display(),
        root.join("vendor/kit/actions/merge").display()
    );
    let lines = report.lines();
    let warned: Vec<&String> = lines
        .iter()
        .filter(|line| line.contains("older than the pack's"))
        .collect();
    assert_eq!(warned, [&wanted], "{lines:?}");
    assert_eq!(report.older_actions.len(), 1);
}

/// The hint of a project's older copy of a pack action says the project keeps its own copy, to
/// be ported or deleted (D54), and doing either clears the warning.
#[test]
fn copied_action_hint_says_to_port_or_delete_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path();
    let (_, build) = profile_homes(root);
    write_marketplace(root);
    write_source_pack(root, None);
    let pack = root.join("vendor/kit/actions");
    let project = root.join(".zaf/actions");
    for folder in [&pack, &project] {
        fs::create_dir_all(folder).expect("actions folder");
    }
    for name in ["merge", "ci-wait"] {
        fs::write(pack.join(name), "#!/bin/sh\nnew\n").expect("pack action");
        fs::write(project.join(name), "#!/bin/sh\nold\n").expect("older");
    }
    let entry = serde_json::json!({
        "scope": "user",
        "version": "1.0.0",
        "installPath": root.join("vendor/kit"),
    });
    write_installed(&build, &entry.to_string());
    let machine = root.join("machine-home");

    let report = local_project(root, PACK, Some(&machine));
    let hint = "(fix: the project keeps its own copy: compare the two, then port it to match the \
                pack's, or delete it)";
    let lines = report.lines();
    let hinted = lines.iter().filter(|line| line.ends_with(hint)).count();
    assert_eq!(hinted, 2, "{lines:?}");

    // Port one copy and delete the other.
    fs::copy(pack.join("merge"), project.join("merge")).expect("ported");
    fs::remove_file(project.join("ci-wait")).expect("deleted");
    let report = local_project(root, PACK, Some(&machine));
    assert_eq!(report.older_actions, [], "{:?}", report.lines());
}

/// An isolated project that sets no `[state] home` is warned (0.6.1 D8): a machine action such as
/// `bug-report` could file a work project's details on the Engineer's own board. The warning never
/// fails the report; a project that names its home, or one that is not isolated, gets none.
#[test]
fn doctor_warns_an_isolated_project_with_no_state_home() {
    let dir = tempfile::tempdir().expect("temp dir");
    let checkout = dir.path().join("checkout");
    fs::create_dir_all(checkout.join(".git")).expect("a checkout");
    let isolated = |extra: &str| -> Manifest {
        format!(
            "[project]\nname = \"bookshelf\"\n[board]\nkind = \"local\"\nlogin = \"zuri\"\n\
             [forge]\nkind = \"local\"\n[isolated]\nsource = {}\n{extra}",
            toml::Value::String(checkout.to_string_lossy().into_owned())
        )
        .parse()
        .expect("an isolated manifest")
    };
    let warning = "state home: not set (warning): an isolated project should set `[state] home`, \
                   so a machine action such as bug-report cannot file this project's details on \
                   the machine's own board";
    let git = FakeCommands::new().with("git", "git version 2.38.0\n");

    let report = doctor(dir.path(), &isolated(""), &git);
    assert!(report.isolated_without_home);
    assert!(
        report.lines().contains(&warning.to_owned()),
        "{:?}",
        report.lines()
    );
    assert!(report.passed(), "a warning only: {:?}", report.lines());

    for quiet in [
        doctor(
            dir.path(),
            &isolated("[state]\nhome = \"../own-home\"\n"),
            &git,
        ),
        doctor(dir.path(), &manifest(""), &FakeCommands::new()),
    ] {
        assert!(!quiet.isolated_without_home);
        assert!(
            !quiet
                .lines()
                .iter()
                .any(|line| line.starts_with("state home:")),
            "{:?}",
            quiet.lines()
        );
    }
}

/// The report's `zaf login` line for a login saved `age_days` before now, and whether the report
/// passes as it did without it.
fn zaf_login_saved(age_days: u64) -> (String, bool) {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut report = local_project(dir.path(), "", Some(dir.path()));
    let passed = report.passed();
    // 2027-01-01T00:00:00Z.
    let saved_at = UNIX_EPOCH + Duration::from_secs(1_798_761_600);
    report.zaf_login = Some(ZafLoginCheck::judge(
        Ok(Some(ModelLogin { saved_at })),
        saved_at + Duration::from_secs(age_days * 24 * 60 * 60),
    ));
    let line = report
        .lines()
        .into_iter()
        .find(|line| line.starts_with("zaf login:"))
        .expect("a zaf login line");
    (line, report.passed() == passed)
}

#[test]
fn doctor_shows_zafs_login_and_its_end() {
    let (line, unchanged) = zaf_login_saved(0);
    assert_eq!(line, "zaf login: ok, ends about 2028-01-01");
    assert!(unchanged);
}

#[test]
fn doctor_warns_a_month_before_the_login_ends() {
    assert_eq!(
        zaf_login_saved(334).0,
        "zaf login: ok, ends about 2028-01-01"
    );
    for (age, state) in [(335, "ends"), (364, "ends"), (365, "ended")] {
        let (line, unchanged) = zaf_login_saved(age);
        assert_eq!(
            line,
            format!("zaf login: {state} about 2028-01-01 (warning): run zaf login save")
        );
        assert!(unchanged);
    }
}

#[test]
fn doctor_says_when_a_release_cannot_be_told() {
    const FORGE: &str = "[forge]\nkind = \"github\"\nrepo = \"o/r\"\n";
    const TAG: &str = "[release]\ntag = \"zaf-v{version}\"\n";
    const ONE_BRANCH: &str = "[branches]\nintegration = \"develop\"\n";
    let dir = tempfile::tempdir().expect("temp dir");
    let lines_of = |extra: &str| {
        doctor(dir.path(), &manifest(extra), &FakeCommands::new())
            .lines()
            .into_iter()
            .filter(|line| line.starts_with("release: "))
            .collect::<Vec<_>>()
    };

    // No tag and no forge.
    let lines = lines_of("");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("no tag pattern, no forge"), "{lines:?}");
    // No tag, a forge, and one integration branch for every version.
    let lines = lines_of(&format!("{FORGE}{ONE_BRANCH}"));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains("no tag pattern, one integration branch for all versions"),
        "{lines:?}"
    );
    // A tag pattern tells a release; a forge with a branch per version answers for a merge.
    assert!(lines_of(TAG).is_empty());
    assert!(lines_of(FORGE).is_empty());
    // The line is a warning: it never fails the report.
    let report = doctor(dir.path(), &manifest(""), &FakeCommands::new());
    assert!(report.release_untold.is_some());
}

#[test]
fn doctor_warns_with_no_login_of_zafs_own() {
    let dir = tempfile::tempdir().expect("temp dir");
    let report = local_project(dir.path(), "", Some(dir.path()));
    assert_eq!(report.zaf_login, Some(ZafLoginCheck::Missing));
    let lines = report.lines();
    assert!(
        lines.contains(&"zaf has no login of its own: run zaf login save".to_owned()),
        "{lines:?}"
    );
}

struct FakeLock(Result<(), crate::ports::NoLock>);

impl crate::ports::SessionLock for FakeLock {
    fn wrap(
        &self,
        command: std::process::Command,
        _plan: &crate::ports::LockPlan,
    ) -> Result<std::process::Command, crate::ports::NoLock> {
        self.0.clone().map(|()| command)
    }
}

/// The report's `planning sessions` line for a box that answers `lock`, and whether the report
/// passes as it did without it.
fn session_lock_line(lock: FakeLock) -> (String, bool) {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut report = local_project(dir.path(), "", Some(dir.path()));
    let passed = report.passed();
    report.session_lock = Some(SessionLockCheck::check(&lock));
    let line = report
        .lines()
        .into_iter()
        .find(|line| line.starts_with("planning sessions:"))
        .expect("a planning sessions line");
    (line, report.passed() == passed)
}

#[test]
fn doctor_says_whether_planning_sessions_are_locked() {
    let (line, unchanged) = session_lock_line(FakeLock(Ok(())));
    assert_eq!(line, "planning sessions: locked");
    assert!(unchanged);
    let no_box = crate::ports::NoLock("bubblewrap is not installed: install bubblewrap".to_owned());
    let (line, unchanged) = session_lock_line(FakeLock(Err(no_box)));
    assert_eq!(
        line,
        "planning sessions: unlocked (warning): bubblewrap is not installed: install bubblewrap"
    );
    assert!(unchanged);
}
