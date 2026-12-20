use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;

use std::sync::Arc;
use std::time::SystemTime;

use clap::CommandFactory;

use super::*;
use crate::app::broker::{Broker, Keys, LAUNCH_RECORD, serve, socket_in};
use crate::app::schedule::record::{GROUPS_FILE, InsideGroup, groups, inside_groups};
use crate::app::spawn::stop::mark::{MARK_FILE, Stopped, clear_stopped, mark_stopped};
use crate::cli::Cli;
use crate::cli::mcp::Catalog;
use crate::fakes::{ContainerCall, FakeContainerRuntime};

/// What the test's `login` action prints.
const TOKEN: &str = "sk-zafs-own-token";

/// A machine `login` action whose `get` prints [`TOKEN`].
fn with_login(place: &Place) {
    let actions = place.root.with_file_name("home").join("actions");
    fs::create_dir_all(&actions).expect("the actions folder");
    let action = actions.join("login");
    fs::write(&action, format!("#!/bin/sh\necho {TOKEN}\n")).expect("the action");
    fs::set_permissions(&action, fs::Permissions::from_mode(0o755)).expect("executable");
}

/// [`Place::inherited`] with the two API key variables.
fn with_api_keys(place: &Place) -> Env {
    let mut vars = place.inherited().into_vars();
    for name in API_KEY_VARS {
        vars.insert(name.to_owned(), "someone-elses".to_owned());
    }
    Env::from(vars)
}

#[test]
fn launch_puts_the_token_and_the_scrub_in_the_runner_env_only() {
    let place = Place::new("");
    with_login(&place);
    let launched = place.launch("programmer");
    let seen = place.seen();
    assert_eq!(seen.get(TOKEN_VAR).map(String::as_str), Some(TOKEN));
    assert_eq!(seen.get(SCRUB_VAR).map(String::as_str), Some("1"));
    assert_ne!(std::env::var(TOKEN_VAR).ok().as_deref(), Some(TOKEN));
    for entry in fs::read_dir(&launched.run).expect("the run folder") {
        let text = fs::read_to_string(entry.expect("an entry").path()).unwrap_or_default();
        assert!(!text.contains(TOKEN), "the run folder keeps no token");
    }

    // In a container the two go in `exec`'s environment, never in the line it runs.
    let place = Place::new(CONTAINER);
    with_login(&place);
    let runtime = FakeContainerRuntime::default();
    let launched = launch_on(
        &place.composition,
        &place.request("programmer"),
        &place.inherited(),
        Some(&runtime),
    )
    .expect("launches");
    assert_eq!(launched.exit, 0);
    let seen = place.seen();
    assert_eq!(seen.get(TOKEN_VAR).map(String::as_str), Some(TOKEN));
    assert_eq!(seen.get(SCRUB_VAR).map(String::as_str), Some("1"));
    let execs: Vec<_> = runtime
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            ContainerCall::Exec { env, argv, .. } => Some((env, argv)),
            _ => None,
        })
        .collect();
    let [(env, argv)] = execs.as_slice() else {
        panic!("one exec: {execs:?}");
    };
    assert!(env.contains(&(TOKEN_VAR.to_owned(), TOKEN.to_owned())));
    assert!(env.contains(&(SCRUB_VAR.to_owned(), "1".to_owned())));
    assert!(!argv.iter().any(|word| word.contains(TOKEN)), "{argv:?}");
}

#[test]
fn keeper_launch_gets_the_token() {
    for extra in ["", CONTAINER] {
        let place = Place::without_broker(extra);
        with_login(&place);
        let fake = FakeContainerRuntime::default();
        let runtime = (!extra.is_empty()).then_some(&fake as &dyn ContainerRuntime);
        let (launched, _) = launch_captured_on(
            &place.composition,
            &place.request("keeper"),
            "env > env.seen",
            &with_api_keys(&place),
            runtime,
        )
        .expect("starts");
        assert_eq!(launched.exit, 0);
        let seen = place.seen();
        assert_eq!(seen.get(TOKEN_VAR).map(String::as_str), Some(TOKEN));
        assert_eq!(seen.get(SCRUB_VAR).map(String::as_str), Some("1"));
        for name in API_KEY_VARS {
            assert!(!seen.contains_key(name), "{name} reaches the keeper");
        }
        assert_ne!(std::env::var(TOKEN_VAR).ok().as_deref(), Some(TOKEN));
        for entry in fs::read_dir(&launched.run).expect("the run folder") {
            let text = fs::read_to_string(entry.expect("an entry").path()).unwrap_or_default();
            assert!(!text.contains(TOKEN), "the run folder keeps no token");
        }
        // In a container it goes in `exec`'s environment, never in the line it runs.
        for call in fake.calls() {
            if let ContainerCall::Exec { argv, .. } = call {
                assert!(!argv.iter().any(|word| word.contains(TOKEN)), "{argv:?}");
            }
        }
    }
}

#[test]
fn launch_drops_api_key_variables() {
    for extra in ["", CONTAINER] {
        let place = Place::new(extra);
        with_login(&place);
        let fake = FakeContainerRuntime::default();
        let runtime = (!extra.is_empty()).then_some(&fake as &dyn ContainerRuntime);
        launch_on(
            &place.composition,
            &place.request("programmer"),
            &with_api_keys(&place),
            runtime,
        )
        .expect("launches");
        let seen = place.seen();
        assert!(seen.contains_key(TOKEN_VAR));
        for name in API_KEY_VARS {
            assert!(!seen.contains_key(name), "{name} reaches the runner");
        }
    }

    // With no login of zaf's own, the runner logs in as it did before.
    let place = Place::new("");
    launch_from(
        &place.composition,
        &place.request("programmer"),
        &with_api_keys(&place),
    )
    .expect("launches");
    let seen = place.seen();
    assert!(!seen.contains_key(SCRUB_VAR));
    for name in API_KEY_VARS {
        assert!(seen.contains_key(name), "{name}");
    }
}

/// The tokens the test manifest names: the board's, the forge's and an action's.
const TOKENS: [&str; 3] = ["BOARD_TOKEN", "FORGE_TOKEN", "BUG_TOKEN"];

/// The variables `sh` sets on its own, whatever it is started with.
const SHELL_OWN: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];

/// The runner line: what the instance sees, and the group it leads, written into its workspace.
const RUNNER: &str = "[runners.claude]\n\
     command = \"env > env.seen; echo $$ > leader; echo {model} {effort} {turns} {root} > line.seen; : {prompt}\"\n";

const ROLES: &str = "[roles.programmer]\nmodel = \"sonnet\"\neffort = \"high\"\nprofile = \"lean\"\nturns = 150\n\
     [roles.keeper]\nmodel = \"haiku\"\neffort = \"low\"\nprofile = \"lean\"\nturns = 5\n";

const FORGEJO: &str = "[board]\nkind = \"forgejo-issues\"\nrepo = \"example/b\"\n\
     url = \"https://forgejo.test\"\ntoken_env = \"BOARD_TOKEN\"\n\
     [forge]\nkind = \"forgejo\"\nrepo = \"example/f\"\nurl = \"https://forgejo.test\"\n\
     token_env = \"FORGE_TOKEN\"\n\
     [actions.bug-report]\nrepo = \"example/bugs\"\ntoken_env = \"BUG_TOKEN\"\n";

/// A project, a workspace outside it, the phase run folder an action launches from, and the broker
/// the scheduler serves while the build runs.
struct Place {
    root: PathBuf,
    workspace: PathBuf,
    phase: PathBuf,
    composition: Composition,
    broker: Option<Broker>,
    // Last, so the broker is gone before its folder is.
    _dir: tempfile::TempDir,
}

impl Place {
    /// A place whose broker answers, as while the scheduler runs.
    fn new(extra: &str) -> Self {
        let mut place = Self::without_broker(extra);
        place.serve();
        place
    }

    /// Serves the real broker on the state folder's socket, as the scheduler does.
    fn serve(&mut self) {
        let state = self.composition.state_dir().to_path_buf();
        fs::create_dir_all(&state).expect("the state folder");
        let broker = serve(
            &self.composition,
            &socket_in(&state),
            Keys::load(&state).expect("keys"),
            Arc::new(Catalog::new(Cli::command())),
            None,
        )
        .expect("serves");
        self.broker = Some(broker);
    }

    /// A place with no scheduler, so nothing answers on the broker's socket.
    fn without_broker(extra: &str) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let base = fs::canonicalize(dir.path()).expect("real path");
        let root = base.join("project");
        let workspace = base.join("workspace");
        let phase = root.join(".zaf/phases/1672-implement");
        for folder in [&root, &workspace, &phase] {
            fs::create_dir_all(folder).expect("mkdir");
        }
        fs::write(phase.join(TASK_FILE), "1672\n").expect("task file");
        fs::write(
            root.join(".zaf.toml"),
            format!("[project]\nname = \"p\"\n{FORGEJO}{RUNNER}{ROLES}{extra}"),
        )
        .expect("manifest");
        let composition =
            Composition::discover_with_home(&root, Some(&base.join("home"))).expect("composes");
        // The fake refuses a bind source that is missing, as podman does: the build's start made
        // them before the instances launched.
        if composition.manifest().container.is_some() {
            crate::app::container::prepared_spec(&composition, "0.6.1").expect("the sources");
        }
        Self {
            root,
            workspace,
            phase,
            composition,
            broker: None,
            _dir: dir,
        }
    }

    fn request(&self, role: &str) -> LaunchRequest {
        LaunchRequest {
            role: RoleName::from(role),
            instance: format!("{role} instance 7 on #1415")
                .parse()
                .expect("an instance"),
            task: TicketId::from(1672),
            dir: self.workspace.clone(),
            prompt: "Task #1672, round 1. It's here.".to_owned(),
        }
    }

    /// zaf's own environment as an action hands it over: tokens, the action's `ZAF_` variables
    /// and its phase run folder.
    fn inherited(&self) -> Env {
        let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_owned());
        let pairs = [
            ("PATH", path.as_str()),
            ("HOME", "/home/u"),
            ("PROXY", "p"),
            ("BOARD_TOKEN", "b"),
            ("FORGE_TOKEN", "f"),
            ("BUG_TOKEN", "x"),
            ("ZAF_ACTION", "implement"),
            ("ZAF_BROKERED", "1"),
            ("ZAF_INSTANCE", "implement instance 7 on #1415"),
            ("ZAF_VERSION", "0.6.1"),
            ("ZAF_RUN", &self.phase.display().to_string()),
        ];
        Env::from(
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect::<BTreeMap<_, _>>(),
        )
    }

    fn launch(&self, role: &str) -> Launched {
        let launched = launch_from(&self.composition, &self.request(role), &self.inherited())
            .expect("launches");
        assert_eq!(launched.exit, 0, "the runner line exits 0");
        launched
    }

    /// The instance's environment as its runner line saw it.
    fn seen(&self) -> BTreeMap<String, String> {
        fs::read_to_string(self.workspace.join("env.seen"))
            .expect("the line wrote its environment")
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }
}

fn names(vars: &BTreeMap<String, String>) -> BTreeSet<&str> {
    vars.keys().map(String::as_str).collect()
}

#[test]
fn launch_env_names_a_labelled_release_by_its_number_and_its_key() {
    const ID: &str = "019b3f2a-7c10-7abc-8def-0123456789ab";
    let place = Place::new("[env]\nSEEN = \"{version} {release}\"\n");
    let folder = place.root.join(".teams/releases").join(ID);
    fs::create_dir_all(&folder).expect("the release folder");
    fs::write(
        folder.join("release.toml"),
        "label = \"Steadier build\"\nnumber = \"0.6.7\"\n",
    )
    .expect("release.toml");
    let run = place.root.join(".zaf/runs/programmer-instance-7-on-1415");
    let mut vars = place.inherited().into_vars();
    vars.insert("ZAF_VERSION".to_owned(), "0.6.7".to_owned());

    let env_of = |vars: &BTreeMap<String, String>| {
        launch_env(
            &place.composition,
            &place.request("programmer"),
            &Env::from(vars.clone()),
            None,
            &run,
        )
        .expect("an environment")
        .into_vars()
    };
    let named = |env: &BTreeMap<String, String>| {
        ["SEEN", "ZAF_VERSION", "ZAF_RELEASE", "ZAF_RELEASE_LABEL"]
            .map(|name| env.get(name).cloned().unwrap_or_default())
    };
    let labelled = [
        format!("0.6.7 {ID}"),
        "0.6.7".to_owned(),
        ID.to_owned(),
        "Steadier build".to_owned(),
    ];

    // Told only the number, as the scheduler tells a launch: every name is the release's.
    assert_eq!(named(&env_of(&vars)), labelled);

    // Told the key, and a label and a number the release no longer has, as a launcher started
    // before a rename or a numbering is: the instance is told the release as it reads now.
    vars.remove("ZAF_VERSION");
    vars.insert("ZAF_RELEASE".to_owned(), ID.to_owned());
    vars.insert("ZAF_RELEASE_LABEL".to_owned(), "An old label".to_owned());
    assert_eq!(named(&env_of(&vars)), labelled);

    // A release numbered before labels is told as it was: its number, and its key the same.
    vars.clear();
    vars.extend(place.inherited().into_vars());
    vars.insert("ZAF_VERSION".to_owned(), "0.6.1".to_owned());
    let env = env_of(&vars);
    assert_eq!(
        named(&env),
        [
            "0.6.1 0.6.1".to_owned(),
            "0.6.1".to_owned(),
            "0.6.1".to_owned(),
            String::new()
        ]
    );
    assert!(!env.contains_key("ZAF_RELEASE_LABEL"));
}

#[test]
fn launch_env_holds_only_allowed_variables() {
    let place = Place::new(
        "[environment.instances]\nclean = true\nkeep = [\"PATH\", \"HOME\", \"BOARD_TOKEN\"]\n",
    );
    let key = LaunchKey::generate().expect("a key");
    let run = place.root.join(".zaf/runs/programmer-instance-7-on-1415");
    let env = launch_env(
        &place.composition,
        &place.request("programmer"),
        &place.inherited(),
        Some(&key),
        &run,
    )
    .expect("an environment");
    let vars = env.vars();
    assert_eq!(
        names(vars),
        BTreeSet::from([
            "PATH",
            "HOME",
            "ZAF_INSTANCE",
            "ZAF_RUN",
            "ZAF_VERSION",
            "ZAF_RELEASE",
            KEY_VAR,
            BROKER_VAR,
            "CLAUDE_CONFIG_DIR",
        ]),
        "a clean table keeps its names, the role's ZAF_ variables, the release's names and the \
         profile; no token, no inherited ZAF_ variable"
    );
    assert_eq!(vars["ZAF_INSTANCE"], "programmer instance 7 on #1415");
    assert_eq!(vars["ZAF_RUN"], run.display().to_string());
    assert_eq!(vars["ZAF_VERSION"], "0.6.1");
    assert_eq!(vars[KEY_VAR], key.to_string());
    assert_eq!(
        vars[BROKER_VAR],
        socket_in(&place.root.join(".zaf")).display().to_string()
    );

    // Not clean: the inherited environment passes, less every ZAF_ variable and every token.
    let place = Place::new("");
    let env = launch_env(
        &place.composition,
        &place.request("programmer"),
        &place.inherited(),
        Some(&key),
        &run,
    )
    .expect("an environment");
    let inherited_zaf: Vec<&str> = names(env.vars())
        .into_iter()
        .filter(|name| name.starts_with(ZAF_PREFIX))
        .collect();
    assert_eq!(
        inherited_zaf,
        [
            "ZAF_BROKER",
            "ZAF_INSTANCE",
            "ZAF_KEY",
            "ZAF_RELEASE",
            "ZAF_RUN",
            "ZAF_VERSION"
        ],
        "ZAF_ACTION and ZAF_BROKERED do not reach the instance"
    );
    assert!(env.vars().contains_key("PROXY"));

    // What the process sees is that environment and what the shell sets itself, nothing more.
    let launched = place.launch("programmer");
    let seen = place.seen();
    let allowed = launch_env(
        &place.composition,
        &place.request("programmer"),
        &place.inherited(),
        Some(&key),
        &launched.run,
    )
    .expect("an environment");
    for name in names(&seen) {
        assert!(
            allowed.vars().contains_key(name) || SHELL_OWN.contains(&name),
            "the instance sees `{name}`, which the launcher does not set"
        );
    }
}

#[test]
fn an_own_home_is_the_instance_home() {
    // `[environment.instances]` keeps the inherited HOME; the profile's own one still wins.
    let place = Place::new(
        "[profiles]\nhome = \"own\"\n[environment.instances]\nclean = true\nkeep = [\"PATH\", \"HOME\"]\n",
    );
    place.launch("programmer");
    let seen = place.seen();
    let own = crate::app::profile::own_home(
        &place.composition.state_dir(),
        Profile::Lean,
        place.composition.manifest(),
    )
    .expect("an own home");
    assert_eq!(seen["HOME"], own.display().to_string());
    assert_eq!(
        seen[crate::app::profile::GIT_CONFIG_GLOBAL_VAR],
        own.join(crate::app::profile::GITCONFIG_FILE)
            .display()
            .to_string()
    );

    // The default keeps the user's.
    let place = Place::new("");
    place.launch("programmer");
    let seen = place.seen();
    assert_eq!(seen["HOME"], "/home/u");
    assert!(!seen.contains_key(crate::app::profile::GIT_CONFIG_GLOBAL_VAR));
}

#[test]
fn instance_env_holds_no_token() {
    let tables = "[environment.instances]\nset = { FORGE_TOKEN = \"again\" }\n";
    let env_line = "[env]\nBUG_TOKEN = \"set\"\n";
    for extra in ["", tables, env_line] {
        for role in ["programmer", "keeper"] {
            let place = Place::new(extra);
            place.launch(role);
            let seen = place.seen();
            for token in TOKENS {
                assert!(
                    !seen.contains_key(token),
                    "a {role} instance sees {token} with {extra:?}"
                );
            }
            assert!(seen.contains_key("PATH"), "the instance environment passes");
        }
    }

    // The keeper calls no zaf tool: no key, no broker, no record (#1510).
    let place = Place::new("");
    let launched = place.launch("keeper");
    let seen = place.seen();
    assert!(!seen.contains_key(KEY_VAR));
    assert!(!seen.contains_key(BROKER_VAR));
    assert_eq!(seen["ZAF_INSTANCE"], "keeper instance 7 on #1415");
    assert!(!launched.run.join(LAUNCH_RECORD).exists());
}

#[test]
fn launch_records_its_process_group() {
    let place = Place::new("");
    let launched = place.launch("programmer");
    let leader: u32 = fs::read_to_string(place.workspace.join("leader"))
        .expect("the line wrote its pid")
        .trim()
        .parse()
        .expect("a pid");
    // `sh -c` leads the group zaf made for it, so its pid is the group's id.
    assert_eq!(
        groups(&launched.run),
        [Pid::from(leader)],
        "the launch's folder"
    );
    assert_eq!(
        groups(&place.phase),
        [Pid::from(leader)],
        "the phase's folder"
    );
    assert_eq!(
        launched.run,
        place.root.join(".zaf/runs/programmer-instance-7-on-1415")
    );
}

#[test]
fn launch_writes_its_record_with_mode_600() {
    let place = Place::new("");
    let launched = place.launch("programmer");
    let record = launched.run.join(LAUNCH_RECORD);
    let mode = fs::metadata(&record)
        .expect("a record")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);

    // The key the instance held names this launch's record, read as the broker reads it.
    let key: LaunchKey = place.seen()[KEY_VAR].parse().expect("a key");
    let found = LaunchRecord::read(&launched.run).expect("the record reads");
    assert_eq!(found.key, key);
    assert_eq!(found.instance.to_string(), "programmer instance 7 on #1415");
    assert_eq!(found.role, RoleName::from("programmer"));
    assert_eq!(found.task, TicketId::from(1672));
    assert_eq!(found.workspace, place.workspace);
    assert_eq!(
        found.phase_run.as_deref(),
        Some(place.phase.as_path()),
        "the record names the phase run the launch inherited as ZAF_RUN (#1791)"
    );

    // A second launch of the instance keeps the first record and writes its own beside it.
    let first = fs::read_to_string(&record).expect("reads");
    let again = place.launch("programmer");
    assert_eq!(
        again.run,
        place.root.join(".zaf/runs/programmer-instance-7-on-1415-2")
    );
    assert_eq!(fs::read_to_string(&record).expect("reads"), first);
    let mode = fs::metadata(again.run.join(LAUNCH_RECORD))
        .expect("a record")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

/// #1791: a launch made with no `ZAF_RUN`, or an empty one, records no phase run.
#[test]
fn a_launch_outside_a_phase_run_records_none() {
    let place = Place::new("");
    for phase in [None, Some("")] {
        let mut vars = place.inherited().into_vars();
        vars.remove(RUN_VAR);
        if let Some(phase) = phase {
            vars.insert(RUN_VAR.to_owned(), phase.to_owned());
        }
        let launched = launch_from(
            &place.composition,
            &place.request("programmer"),
            &Env::from(vars),
        )
        .expect("launches");
        let key: LaunchKey = place.seen()[KEY_VAR].parse().expect("a key");
        let found = LaunchRecord::read(&launched.run).expect("the record reads");
        assert_eq!(found.key, key);
        assert_eq!(found.phase_run, None, "{}", launched.run.display());
    }
}

/// A launch's key lives as long as the launch: once the instance has ended, the broker reads its
/// record as no record, and the record stays as it was written (ruling #1803).
#[test]
fn an_ended_launch_holds_no_live_key() {
    let place = Place::new("");
    let launched = place.launch("programmer");
    let key: LaunchKey = place.seen()[KEY_VAR].parse().expect("a key");
    let keys = Keys::load(&place.root.join(".zaf")).expect("keys");
    assert_eq!(
        keys.find(&key).expect("reads"),
        None,
        "the launch has ended, so its key names nothing"
    );
    assert_eq!(
        LaunchRecord::read(&launched.run)
            .expect("the record reads")
            .key,
        key,
        "the record itself is kept"
    );
}

/// A launch ended from outside (its time bound passed) has its key ended with its groups.
#[test]
fn end_recorded_ends_the_launchs_key() {
    let place = Place::new("");
    let run = place.root.join(".zaf/runs/programmer-instance-8-on-1415");
    fs::create_dir_all(&run).expect("a run folder");
    let record = LaunchRecord {
        key: LaunchKey::generate().expect("a key"),
        instance: "programmer instance 8 on #1415"
            .parse()
            .expect("an instance"),
        role: RoleName::from("programmer"),
        task: TicketId::from(1672),
        workspace: place.workspace.clone(),
        phase_run: None,
        planning: None,
    };
    record.write(&run).expect("the record writes");
    let keys = Keys::load(&place.root.join(".zaf")).expect("keys");
    assert_eq!(
        keys.find(&record.key).expect("reads"),
        Some(record.clone()),
        "live while the launch runs"
    );
    end_recorded(&run);
    assert_eq!(keys.find(&record.key).expect("reads"), None);
}

#[test]
fn launch_line_names_the_workspace_and_the_role_settings_never_the_root() {
    let place = Place::new("");
    let line = launch_line(&place.composition, &place.request("programmer")).expect("a line");
    let root = place.root.display().to_string();
    assert!(
        !line.contains(&format!("'{root}'")),
        "the line names the project root: {line}"
    );
    place.launch("programmer");
    let seen = fs::read_to_string(place.workspace.join("line.seen")).expect("written");
    assert_eq!(
        seen.trim(),
        format!("sonnet high 150 {}", place.workspace.display())
    );
}

/// Writes `request`'s brief where zaf writes it, and hands back its folder.
fn write_brief(place: &Place, request: &LaunchRequest) -> PathBuf {
    write_brief_in(&place.composition, request)
}

/// [`write_brief`] for `composition`'s project.
fn write_brief_in(composition: &Composition, request: &LaunchRequest) -> PathBuf {
    let folder = own_brief_folder(composition, &request.instance);
    fs::create_dir_all(&folder).expect("the brief folder");
    fs::write(folder.join("brief.md"), "the brief").expect("the brief");
    folder
}

#[test]
fn host_launch_grants_its_own_brief_folder() {
    let place = Place::new("");
    let request = place.request("programmer");
    let folder = write_brief(&place, &request);
    let line = launch_line(&place.composition, &request).expect("a line");
    assert!(
        line.contains(&format!("--add-dir '{}'", folder.display())),
        "{line}"
    );
    assert!(folder.ends_with(".zaf/briefs/programmer-instance-7-on-1415"));
    // A launch zaf wrote no brief for is granted no brief folder.
    let mut other = place.request("programmer");
    other.instance = "programmer instance 8 on #1415"
        .parse()
        .expect("an instance");
    let line = launch_line(&place.composition, &other).expect("a line");
    assert!(!line.contains("briefs"), "{line}");
}

#[test]
fn host_launch_grants_no_other_launchs_brief() {
    let place = Place::new("");
    let request = place.request("programmer");
    let own = write_brief(&place, &request);
    let mut neighbour = place.request("programmer");
    neighbour.instance = "programmer instance 8 on #1415"
        .parse()
        .expect("an instance");
    let theirs = write_brief(&place, &neighbour);
    let line = launch_line(&place.composition, &request).expect("a line");
    let briefs = own.parent().expect("the briefs folder");
    assert!(!line.contains(&*theirs.to_string_lossy()), "{line}");
    assert!(
        !line.contains(&format!("'{}'", briefs.display())),
        "the whole briefs folder is granted: {line}"
    );
    assert_eq!(line.matches("briefs").count(), 1, "{line}");
    // The runner line as it ran: one grant for the workspace, one for its own brief folder.
    place.launch("programmer");
    let seen = fs::read_to_string(place.workspace.join("line.seen")).expect("written");
    assert_eq!(
        seen.trim(),
        format!("sonnet high 150 {}", place.workspace.display())
    );
}

#[test]
fn every_launch_that_writes_a_brief_carries_the_grant() {
    // The roles zaf writes a brief for: the tick's standing brief (planning, challenger) and
    // `zaf brief`'s packs (the phase roles).
    let roles = [
        "planning",
        "challenger",
        "programmer",
        "fix",
        "pretty",
        "fast",
        "release",
        "designer",
    ];
    let sections: String = roles
        .iter()
        .map(|role| format!("[roles.{role}]\n{ROLE_BODY}"))
        .collect();
    let (root, composition) = limited_project("every-brief", &sections);
    for role in roles {
        let request = LaunchRequest {
            role: RoleName::from(role),
            instance: format!("{role} instance 3 on #2638")
                .parse()
                .expect("an instance"),
            task: TicketId::from(2641),
            dir: root.clone(),
            prompt: "Read the brief.".to_owned(),
        };
        let folder = write_brief_in(&composition, &request);
        // The tick's brief file lies in the same folder the launch grants.
        assert_eq!(
            folder
                .file_name()
                .map(|name| name.to_string_lossy().into_owned()),
            Some(slug(&request.instance)),
            "{role}"
        );
        let line = launch_line(&composition, &request).expect("a line");
        assert!(
            line.contains(&format!("--add-dir '{}'", folder.display())),
            "{role}: {line}"
        );
    }
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn a_request_whose_instance_is_another_role_is_refused() {
    let place = Place::new("");
    let mut request = place.request("programmer");
    request.instance = "implement instance 7 on #1415"
        .parse()
        .expect("an instance");
    let error = launch_from(&place.composition, &request, &place.inherited());
    assert!(matches!(error, Err(LaunchError::Io(_))));
    assert!(!place.workspace.join("env.seen").exists(), "nothing ran");
}

#[test]
fn a_missing_workspace_writes_no_record() {
    let place = Place::new("");
    let mut request = place.request("programmer");
    request.dir = place.workspace.join("gone");
    let error = launch_from(&place.composition, &request, &place.inherited());
    assert!(matches!(error, Err(LaunchError::Io(_))));
    assert!(
        !place.root.join(".zaf/runs").exists(),
        "no run folder, so no record holding a key"
    );
}

/// A manifest that runs the build in a container.
const CONTAINER: &str = "[container]\nimage = \"zaf-dev:1\"\n";

#[test]
fn launch_in_container_execs_with_allowed_env() {
    let place = Place::new(&format!(
        "{CONTAINER}[environment.instances]\nclean = true\nkeep = [\"PATH\", \"BOARD_TOKEN\"]\n"
    ));
    let runtime = FakeContainerRuntime::default();
    let request = place.request("programmer");
    let launched = launch_on(
        &place.composition,
        &request,
        &place.inherited(),
        Some(&runtime),
    )
    .expect("launches");
    assert_eq!(launched.exit, 0, "the runner line exits 0");

    let calls = runtime.calls();
    let [
        ContainerCall::Ensure(spec),
        ContainerCall::Exec { id, dir, env, argv },
    ] = &calls[..]
    else {
        panic!("one ensure, then one exec: {calls:?}");
    };
    assert_eq!(
        *spec,
        container_spec(&place.composition, "0.6.1"),
        "the build's container, named by ZAF_VERSION"
    );
    assert_eq!(
        *id,
        runtime.running()[0].1,
        "the container ensure handed back"
    );
    assert_eq!(*dir, place.workspace, "the workspace's host path");
    assert_eq!(
        argv[..],
        inside_argv(&launch_line(&place.composition, &request).expect("a line"))
    );

    // Exactly the environment the launcher builds on the host: no token, no inherited ZAF_.
    let key: LaunchKey = place.seen()[KEY_VAR].parse().expect("a key");
    let allowed = launch_env(
        &place.composition,
        &request,
        &place.inherited(),
        Some(&key),
        &launched.run,
    )
    .expect("an environment");
    let given: BTreeMap<String, String> = env.iter().cloned().collect();
    assert_eq!(given.len(), env.len(), "each variable once");
    assert_eq!(&given, allowed.vars());
    for token in TOKENS {
        assert!(!given.contains_key(token), "the container is given {token}");
    }
    assert!(!given.contains_key("ZAF_ACTION"));

    // What the line saw is that environment and what the shell sets itself.
    for name in names(&place.seen()) {
        assert!(
            allowed.vars().contains_key(name) || SHELL_OWN.contains(&name),
            "the instance sees `{name}`, which the launcher does not set"
        );
    }

    // The launch still records its group and writes its record.
    assert_eq!(groups(&launched.run).len(), 1);
    assert!(launched.run.join(LAUNCH_RECORD).exists());
}

#[test]
fn containerised_instance_finds_its_profile_copy_where_it_is_pointed() {
    use crate::app::container::profile_copy_dir;
    use crate::app::profile::{CONFIG_DIR_VAR, GIT_CONFIG_GLOBAL_VAR};
    use crate::composition::HOME_VAR;

    let place = Place::new(&format!("{CONTAINER}[profiles]\nhome = \"own\"\n"));
    let runtime = FakeContainerRuntime::default();
    launch_on(
        &place.composition,
        &place.request("programmer"),
        &place.inherited(),
        Some(&runtime),
    )
    .expect("launches");

    let calls = runtime.calls();
    let [ContainerCall::Ensure(spec), ContainerCall::Exec { env, .. }] = &calls[..] else {
        panic!("one ensure, then one exec: {calls:?}");
    };
    let given: BTreeMap<String, String> = env.iter().cloned().collect();
    let copy = profile_copy_dir(&place.composition, Profile::Lean);
    // The config folder and the own HOME the instance is given lie in what the container mounts
    // there: the profile's copy, never the real folder (D69).
    for name in [CONFIG_DIR_VAR, HOME_VAR, GIT_CONFIG_GLOBAL_VAR] {
        let path = Path::new(&given[name]);
        let mount = spec
            .mounts
            .iter()
            .filter(|mount| path.starts_with(mount.inside()))
            .max_by_key(|mount| mount.inside().components().count())
            .unwrap_or_else(|| panic!("{name}={}: nothing is mounted there", path.display()));
        assert!(
            mount.host.starts_with(&copy),
            "{name}={} is bound from {}",
            path.display(),
            mount.host.display()
        );
    }
}

#[test]
fn one_container_serves_every_instance_of_a_build() {
    let place = Place::new(CONTAINER);
    let runtime = FakeContainerRuntime::default();
    for role in ["programmer", "keeper", "programmer"] {
        let launched = launch_on(
            &place.composition,
            &place.request(role),
            &place.inherited(),
            Some(&runtime),
        )
        .expect("launches");
        assert_eq!(launched.exit, 0, "the {role} line exits 0");
    }
    let running = runtime.running();
    assert_eq!(running.len(), 1, "one container for the build: {running:?}");
    let ids: Vec<ContainerId> = runtime
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            ContainerCall::Exec { id, .. } => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(ids, vec![running[0].1.clone(); 3], "every launch enters it");

    // A container an earlier run of the build left is entered, not made again.
    let place = Place::new(CONTAINER);
    let runtime = FakeContainerRuntime::default();
    let left = runtime.leave(&container_spec(&place.composition, "0.6.1"));
    launch_on(
        &place.composition,
        &place.request("programmer"),
        &place.inherited(),
        Some(&runtime),
    )
    .expect("launches");
    assert_eq!(runtime.running().len(), 1);
    assert!(matches!(
        runtime.calls().last(),
        Some(ContainerCall::Exec { id, .. }) if *id == left
    ));
}

#[test]
fn without_a_runtime_the_launch_runs_on_the_host() {
    let place = Place::new("");
    assert!(place.composition.container_runtime().is_none());
    let launched = launch_on(
        &place.composition,
        &place.request("programmer"),
        &place.inherited(),
        None,
    )
    .expect("launches");
    assert_eq!(launched.exit, 0);
    assert!(place.seen().contains_key(KEY_VAR));
}

#[test]
fn a_container_launch_with_no_version_starts_nothing() {
    let place = Place::new(CONTAINER);
    let runtime = FakeContainerRuntime::default();
    let mut vars = place.inherited().into_vars();
    vars.remove("ZAF_VERSION");
    let error = launch_on(
        &place.composition,
        &place.request("programmer"),
        &Env::from(vars),
        Some(&runtime),
    );
    assert!(matches!(error, Err(LaunchError::NoVersion)), "{error:?}");
    assert!(runtime.calls().is_empty());
    assert!(
        !place.root.join(".zaf/runs").exists(),
        "no run folder, so no record holding a key"
    );
}

/// Nothing of a launch was made or started: no run folder (so no record holding a key), and the
/// runner line never ran.
fn assert_nothing_started(place: &Place) {
    assert!(
        !place.root.join(".zaf/runs").exists(),
        "no run folder, so no record holding a key"
    );
    assert!(!place.workspace.join("env.seen").exists(), "nothing ran");
    assert!(groups(&place.phase).is_empty(), "no group recorded");
}

#[test]
fn launch_refuses_without_a_broker() {
    let mut place = Place::without_broker("");
    let error = launch_from(
        &place.composition,
        &place.request("programmer"),
        &place.inherited(),
    )
    .expect_err("refused");
    let socket = socket_in(&place.root.join(".zaf"));
    assert!(
        matches!(&error, LaunchError::NoBroker { socket: asked } if *asked == socket),
        "{error:?}"
    );
    let line = error.to_string();
    assert!(!line.contains('\n'), "one line: {line}");
    assert!(line.contains(&socket.display().to_string()), "{line}");
    assert!(line.contains("zaf spawn start"), "the way on: {line}");
    assert_nothing_started(&place);

    // A socket left by a broker that is gone answers nothing either.
    fs::create_dir_all(socket.parent().expect("the broker's folder")).expect("the folder");
    drop(std::os::unix::net::UnixListener::bind(&socket).expect("binds"));
    assert!(socket.exists(), "the stale socket stays");
    let error = launch_from(
        &place.composition,
        &place.request("programmer"),
        &place.inherited(),
    )
    .expect_err("refused");
    assert!(matches!(error, LaunchError::NoBroker { .. }), "{error:?}");
    assert_nothing_started(&place);

    // Once the broker answers, the same launch starts.
    place.serve();
    place.launch("programmer");
}

#[test]
fn launch_refuses_while_the_build_is_stopped() {
    let place = Place::new("");
    let state = place.root.join(".zaf");
    let mark = Stopped {
        version: "0.6.1".to_owned(),
        at: SystemTime::now(),
    };
    mark_stopped(&state, &mark).expect("the mark");
    // The broker answers: the mark alone refuses, whatever the role.
    for role in ["programmer", "keeper"] {
        let error = launch_from(&place.composition, &place.request(role), &place.inherited())
            .expect_err("refused");
        let LaunchError::Stopped { why } = &error else {
            panic!("a {role} launch: {error:?}");
        };
        assert_eq!(*why, mark.why(&state));
        let line = error.to_string();
        assert!(!line.contains('\n'), "one line: {line}");
        assert!(line.contains(MARK_FILE), "the cause: {line}");
        assert!(line.contains("zaf spawn start"), "the way on: {line}");
        assert_nothing_started(&place);
    }

    // The stop is checked first: with no broker as well, the mark is what is named.
    let bare = Place::without_broker("");
    let state = bare.root.join(".zaf");
    mark_stopped(&state, &mark).expect("the mark");
    let error = launch_from(
        &bare.composition,
        &bare.request("programmer"),
        &bare.inherited(),
    )
    .expect_err("refused");
    assert!(matches!(error, LaunchError::Stopped { .. }), "{error:?}");

    // `zaf spawn start` removes the mark; the launch then starts.
    clear_stopped(&place.root.join(".zaf")).expect("cleared");
    place.launch("programmer");
}

#[test]
fn keeper_launch_needs_no_broker() {
    let place = Place::without_broker("");
    let socket = socket_in(&place.root.join(".zaf"));
    assert!(!socket.exists(), "no broker");
    let launched = place.launch("keeper");
    let seen = place.seen();
    assert_eq!(seen["ZAF_INSTANCE"], "keeper instance 7 on #1415");
    assert!(!seen.contains_key(KEY_VAR));
    assert!(!seen.contains_key(BROKER_VAR));
    assert!(!launched.run.join(LAUNCH_RECORD).exists());

    // A programmer in the same place is refused: the exemption is the keeper's alone.
    let error = launch_from(
        &place.composition,
        &place.request("programmer"),
        &place.inherited(),
    )
    .expect_err("refused");
    assert!(matches!(error, LaunchError::NoBroker { .. }), "{error:?}");
}

/// #2198: with `[container]` set the keeper's captured launch runs its line through the runtime's
/// `exec` in the build's container, with the keeper's environment and no `token_env` name; its stdout is
/// still the transcript. With no `[container]` it runs on the host, and with no version it starts
/// nothing.
#[test]
fn keeper_runs_inside_the_container() {
    let place = Place::without_broker(CONTAINER);
    let runtime = FakeContainerRuntime::default();
    let request = place.request("keeper");
    let line = "echo answered; env > env.seen";
    let (launched, transcript) = launch_captured_on(
        &place.composition,
        &request,
        line,
        &place.inherited(),
        Some(&runtime),
    )
    .expect("starts");
    assert_eq!(launched.exit, 0);
    assert_eq!(transcript, "answered\n");

    let calls = runtime.calls();
    let [
        ContainerCall::Ensure(spec),
        ContainerCall::Exec { id, dir, env, argv },
    ] = &calls[..]
    else {
        panic!("one ensure, then one exec: {calls:?}");
    };
    assert_eq!(*spec, container_spec(&place.composition, "0.6.1"));
    assert_eq!(*id, runtime.running()[0].1);
    assert_eq!(*dir, place.workspace);
    assert_eq!(argv[..], inside_argv(line));
    let given: BTreeMap<String, String> = env.iter().cloned().collect();
    assert_eq!(given[INSTANCE_VAR], "keeper instance 7 on #1415");
    assert!(!given.contains_key(KEY_VAR), "the keeper has no key");
    for token in TOKENS {
        assert!(!given.contains_key(token), "the container is given {token}");
    }
    assert!(!given.contains_key("ZAF_ACTION"));
    assert_eq!(groups(&launched.run).len(), 1, "its group is recorded");

    // No version names no container: nothing is made or started.
    let place = Place::without_broker(CONTAINER);
    let runtime = FakeContainerRuntime::default();
    let mut vars = place.inherited().into_vars();
    vars.remove("ZAF_VERSION");
    let error = launch_captured_on(
        &place.composition,
        &place.request("keeper"),
        line,
        &Env::from(vars),
        Some(&runtime),
    );
    assert!(matches!(error, Err(LaunchError::NoVersion)), "{error:?}");
    assert!(runtime.calls().is_empty());
    assert_nothing_started(&place);
}

/// O4, "nothing new starts": `zaf ask` starts its keeper through `launch_captured`, which a
/// brokered ask reaches after a stop as well; it refuses while the mark is there.
#[test]
fn a_captured_launch_refuses_while_the_build_is_stopped() {
    let place = Place::without_broker("");
    let state = place.root.join(".zaf");
    let mark = Stopped {
        version: "0.6.1".to_owned(),
        at: SystemTime::now(),
    };
    mark_stopped(&state, &mark).expect("the mark");
    let line = "echo answered; : > env.seen";
    let error = launch_captured(
        &place.composition,
        &place.request("keeper"),
        line,
        &place.inherited(),
    )
    .expect_err("refused");
    let LaunchError::Stopped { why } = &error else {
        panic!("a captured launch: {error:?}");
    };
    assert_eq!(*why, mark.why(&state));
    assert_nothing_started(&place);

    clear_stopped(&state).expect("cleared");
    let (launched, transcript) = launch_captured(
        &place.composition,
        &place.request("keeper"),
        line,
        &place.inherited(),
    )
    .expect("starts once the build is started again");
    assert_eq!(launched.exit, 0);
    assert_eq!(transcript, "answered\n");
}

const LIMITED: &str = "model = \"opus\"\neffort = \"high\"\nprofile = \"build\"\nturns = 5\n";

fn limit_names(limits: &[ToolName]) -> Vec<&str> {
    limits.iter().map(AsRef::as_ref).collect()
}

#[test]
fn role_tool_limits_only_add_to_the_pack_list() {
    let pack = RoleSection::pack_tool_limits("challenger");
    let challenger = RoleName::from("challenger");

    // A shorter or an empty manifest list, or none, still launches with the whole pack list.
    for list in [
        "disallowed_tools = [\"Agent\"]\n",
        "disallowed_tools = []\n",
        "",
    ] {
        let place = Place::without_broker(&format!("[roles.challenger]\n{LIMITED}{list}"));
        let limits = tool_limits(&place.composition, &challenger);
        assert_eq!(limit_names(&limits), pack, "{list}");
    }

    // A tool outside the pack's list is added after it.
    let place = Place::without_broker(&format!(
        "[roles.planning]\n{LIMITED}disallowed_tools = [\"Bash\"]\n"
    ));
    let limits = tool_limits(&place.composition, &RoleName::from("planning"));
    assert_eq!(
        limit_names(&limits),
        ["Agent", "Edit", "Write", "NotebookEdit", "Bash"]
    );
}

/// A project with a Claude runner and the roles given, in a scratch folder.
fn limited_project(name: &str, roles: &str) -> (PathBuf, Composition) {
    let root = std::env::temp_dir().join(format!("zaf-launch-{name}-{}", std::process::id()));
    fs::create_dir_all(&root).expect("create a scratch dir");
    fs::write(
        root.join(".zaf.toml"),
        format!(
            "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n\
             [runners.claude]\ncommand = \"claude -p {{prompt}} --model {{model}} --add-dir {{root}}\"\n{roles}"
        ),
    )
    .expect("write the manifest");
    let composition = Composition::load_with_home(&root, None).expect("loads");
    (root, composition)
}

const ROLE_BODY: &str = "model = \"opus\"\neffort = \"high\"\nprofile = \"build\"\nturns = 5\n";

#[test]
fn dry_run_prints_the_line_the_launch_runs() {
    let (root, composition) = limited_project(
        "describe",
        &format!("[roles.challenger]\n{ROLE_BODY}[roles.planning]\n{ROLE_BODY}"),
    );
    let run = root.join("run");
    let lines =
        describe_launch(&composition, &RoleName::from("challenger"), &run).expect("describes");
    assert!(
        lines.launch.contains(" launch 'challenger' --dir "),
        "{}",
        lines.launch
    );
    assert!(
        lines.launch.contains(&*run.to_string_lossy()),
        "{}",
        lines.launch
    );
    // `{root}` is the run folder, and the runner line is the one `zaf launch` runs.
    assert!(
        lines
            .runner
            .contains(&format!("--add-dir '{}'", run.display())),
        "{}",
        lines.runner
    );
    assert!(
        lines
            .runner
            .ends_with(" --disallowedTools Agent Edit Write NotebookEdit Bash WebFetch WebSearch")
    );
    let request = RunRequest {
        role: RoleName::from("challenger"),
        profile: Profile::Build,
        prompt: "<prompt>".to_owned(),
        dir: run.clone(),
        env: BTreeMap::new(),
        holder_file: None,
    };
    let (line, _) = composition.role_launch_in(&request, &run).expect("launch");
    assert_eq!(lines.runner, line);
    let planning =
        describe_launch(&composition, &RoleName::from("planning"), &run).expect("describes");
    assert!(
        planning
            .runner
            .ends_with(" --disallowedTools Agent Edit Write NotebookEdit")
    );
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn dry_run_prints_the_brief_grant() {
    let (root, composition) =
        limited_project("brief-grant", &format!("[roles.planning]\n{ROLE_BODY}"));
    let instance: Instance = "planning instance 1 on #2".parse().expect("an instance");
    let run = root.join(".zaf/runs/planning-instance-1-on-2");
    let lines = describe_launch_of(&composition, &instance, &run).expect("describes");
    let folder = root.join(".zaf/briefs/planning-instance-1-on-2");
    assert!(
        lines
            .runner
            .contains(&format!("--add-dir '{}'", folder.display())),
        "{}",
        lines.runner
    );
    // The grant comes before the tool limit, which ends the line.
    assert!(
        lines
            .runner
            .ends_with(" --disallowedTools Agent Edit Write NotebookEdit")
    );
    assert_eq!(
        lines.runner.matches("briefs").count(),
        1,
        "{}",
        lines.runner
    );
    fs::remove_dir_all(&root).expect("clean up");
}

#[test]
fn every_limited_role_launch_carries_its_tool_limits() {
    let (root, composition) = limited_project(
        "limits",
        &format!(
            "[roles.programmer]\n{ROLE_BODY}disallowed_tools = [\"WebFetch\", \"Bash\"]\n\
             [roles.challenger]\n{ROLE_BODY}disallowed_tools = [\"Bash\", \"Task\"]\n\
             [roles.planning]\n{ROLE_BODY}[roles.team]\n{ROLE_BODY}"
        ),
    );
    let runner = |role: &str| {
        describe_launch(&composition, &RoleName::from(role), &root)
            .expect("describes")
            .runner
    };
    assert!(runner("programmer").ends_with(" --disallowedTools WebFetch Bash"));
    assert!(runner("challenger").ends_with(
        " --disallowedTools Agent Edit Write NotebookEdit Bash WebFetch WebSearch Task"
    ));
    assert!(runner("planning").ends_with(" --disallowedTools Agent Edit Write NotebookEdit"));
    assert!(!runner("team").contains("--disallowedTools"));
    fs::remove_dir_all(&root).expect("clean up");
}

/// The fake runtime, keeping every signal it was asked to send.
#[derive(Default)]
struct Signalling {
    fake: FakeContainerRuntime,
    sent: std::sync::Mutex<Vec<(ContainerId, ProcessGroup, StopSignal)>>,
}

impl Signalling {
    fn sent(&self) -> Vec<(ContainerId, ProcessGroup, StopSignal)> {
        self.sent.lock().expect("the signals").clone()
    }
}

impl ContainerRuntime for Signalling {
    fn ensure(&self, spec: &crate::domain::ContainerSpec) -> Result<ContainerId, PortError> {
        self.fake.ensure(spec)
    }

    fn exec(
        &self,
        id: &ContainerId,
        dir: &Path,
        env: &[(String, String)],
        argv: &[String],
    ) -> Command {
        self.fake.exec(id, dir, env, argv)
    }

    fn signal(
        &self,
        id: &ContainerId,
        group: ProcessGroup,
        sig: StopSignal,
    ) -> Result<(), PortError> {
        let mut sent = self.sent.lock().expect("the signals");
        sent.push((id.clone(), group, sig));
        Ok(())
    }

    fn end(&self, id: &ContainerId) -> Result<(), PortError> {
        self.fake.end(id)
    }
}

/// A runner whose run passes its time bound.
struct PastItsBound;

impl crate::ports::Runner for PastItsBound {
    fn run(&self, _: &RunRequest) -> Result<crate::ports::RunOutput, PortError> {
        Err(PortError::TimedOut {
            bound: Duration::from_secs(60),
            command: "zaf launch".to_owned(),
        })
    }
}

/// Launches a programmer into `runtime`'s container: the launch, and the group its line ran in.
fn launch_inside(place: &Place, runtime: &Signalling) -> (Launched, InsideGroup) {
    let launched = launch_on(
        &place.composition,
        &place.request("programmer"),
        &place.inherited(),
        Some(runtime),
    )
    .expect("launches");
    let leader = fs::read_to_string(place.workspace.join("leader")).expect("the line's shell");
    let inside = InsideGroup {
        container: runtime.fake.running()[0].1.clone(),
        group: ProcessGroup(leader.trim().parse().expect("a pid")),
    };
    (launched, inside)
}

#[test]
fn time_bound_ends_the_instance_inside_the_container() {
    let place = Place::new(CONTAINER);
    let runtime = Signalling::default();
    let (launched, inside) = launch_inside(&place, &runtime);
    assert_eq!(inside_groups(&launched.run), std::slice::from_ref(&inside));

    let request = run_request(&place.composition, &place.request("programmer")).expect("a run");
    crate::app::bookkeeper::launch::supervise_on(
        &PastItsBound,
        &launched.run,
        &request,
        Some(&runtime),
    );

    assert_eq!(
        runtime.sent(),
        [(inside.container, inside.group, StopSignal::Kill)]
    );
}

#[test]
fn task_stop_ends_the_instance_inside_the_container() {
    let place = Place::new(CONTAINER);
    let runtime = Signalling::default();
    let (_, inside) = launch_inside(&place, &runtime);
    assert_eq!(inside_groups(&place.phase), std::slice::from_ref(&inside));

    // The phase run the launch was made inside, still going: held by a process of its own.
    let mut sleep = Command::new("sleep");
    std::os::unix::process::CommandExt::process_group(&mut sleep, 0);
    let mut held = sleep.arg("60").spawn().expect("a holder");
    let holder = crate::adapters::process::holder_of(held.id()).expect("its start");
    fs::write(place.phase.join("pid"), holder.to_string()).expect("pid");
    // The launch's host group ended with it, so its id is left out; the inside line stays.
    let line = format!("inside {} {}\n", inside.container, inside.group.0);
    fs::write(place.phase.join(GROUPS_FILE), line).expect("groups");
    let reaper = std::thread::spawn(move || held.wait());

    crate::app::spawn::stop::stop_on(
        place.request("programmer").task,
        &place.composition.state_dir(),
        &crate::fakes::FakeBoard::default(),
        &crate::cli::spawn_stop::Machine,
        crate::app::spawn::stop::GRACE,
        Some(&runtime),
    )
    .expect("stops");
    reaper.join().expect("joins").expect("reaped");

    assert_eq!(
        runtime.sent(),
        [StopSignal::Term, StopSignal::Kill].map(|sig| (
            inside.container.clone(),
            inside.group,
            sig
        ))
    );
}

#[test]
fn a_host_launch_records_no_group_inside() {
    let place = Place::new("");
    let launched = place.launch("programmer");
    assert!(inside_groups(&launched.run).is_empty());
}

#[test]
fn the_keeper_inside_records_its_group_and_keeps_its_errors() {
    let place = Place::new(CONTAINER);
    let runtime = Signalling::default();
    let (launched, _) = launch_captured_on(
        &place.composition,
        &place.request("keeper"),
        "echo no luck >&2",
        &place.inherited(),
        Some(&runtime),
    )
    .expect("launches");
    assert_eq!(inside_groups(&launched.run).len(), 1);
    let errors = fs::read_to_string(place.workspace.join(ERRORS_FILE)).expect("errors");
    assert_eq!(errors, "no luck\n", "the mark is not part of the errors");
}
