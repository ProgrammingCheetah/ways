use strum::VariantArray;

use super::*;

const PROJECT: &str = "[project]\nname = \"p\"\n";

const FORGEJO: &str = "[board]\nkind = \"forgejo-issues\"\nrepo = \"example/b\"\n\
     url = \"https://forgejo.test\"\ntoken_env = \"BOARD_TOKEN\"\n\
     [forge]\nkind = \"forgejo\"\nrepo = \"example/f\"\nurl = \"https://forgejo.test\"\n\
     token_env = \"FORGE_TOKEN\"\n\
     [actions.bug-report]\nrepo = \"example/bugs\"\ntoken_env = \"BUG_TOKEN\"\n";

fn manifest(extra: &str) -> Manifest {
    format!("{PROJECT}{FORGEJO}{extra}")
        .parse()
        .expect("the manifest loads")
}

fn env(pairs: &[(&str, &str)]) -> Env {
    Env::from(
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect::<BTreeMap<_, _>>(),
    )
}

/// zaf's own environment, tokens included, as a caller hands it over.
fn base() -> Env {
    env(&[
        ("PATH", "/usr/bin"),
        ("HOME", "/home/u"),
        ("BOARD_TOKEN", "b"),
        ("FORGE_TOKEN", "f"),
        ("BUG_TOKEN", "x"),
        ("FORGEJO_TOKEN", "d"),
        ("PROXY", "p"),
    ])
}

#[test]
fn environment_for_removes_every_token_env_for_gate_and_instances() {
    let tables = "[environment.gate]\nkeep = [\"BOARD_TOKEN\"]\nclean = true\n\
         [environment.instances]\nset = { FORGE_TOKEN = \"again\" }\n";
    for extra in ["", tables, "[env]\nBUG_TOKEN = \"set\"\n"] {
        let manifest = manifest(extra);
        for who in [Consumer::Gate, Consumer::Instances] {
            let made = environment_for(&manifest, who, &base());
            for token in ["BOARD_TOKEN", "FORGE_TOKEN", "BUG_TOKEN"] {
                assert!(
                    !made.vars().contains_key(token),
                    "{who} keeps {token} with {extra:?}"
                );
            }
        }
    }
    let made = environment_for(&manifest(""), Consumer::Actions, &base());
    assert_eq!(made, base(), "an action keeps its tokens");
}

#[test]
fn a_defaulted_board_token_is_removed_too() {
    let manifest: Manifest = format!(
        "{PROJECT}[board]\nkind = \"forgejo-issues\"\nrepo = \"example/b\"\nurl = \"https://forgejo.test\"\n"
    )
    .parse()
    .expect("loads");
    let made = environment_for(&manifest, Consumer::Gate, &base());
    assert!(!made.vars().contains_key("FORGEJO_TOKEN"));
    assert!(made.vars().contains_key("BOARD_TOKEN"), "not named here");
}

#[test]
fn environment_section_refuses_an_unknown_key() {
    for bad in [
        "[environment]\nshell = true\n",
        "[environment.ci]\nclean = true\n",
        "[environment.gate]\nclear = true\n",
        "[environment.actions]\nkeep = \"PATH\"\n",
        "[environment.instances]\nset = { ZAF_INSTANCE = \"x\" }\n",
        "[environment.instances]\nset = { CLAUDE_CONFIG_DIR = \"/tmp\" }\n",
        "[environment.instances]\nset = { A = 1 }\n",
    ] {
        let loaded = format!("{PROJECT}{FORGEJO}{bad}").parse::<Manifest>();
        assert!(loaded.is_err(), "{bad} loads");
    }
    let message = format!("{PROJECT}{FORGEJO}[environment.gate]\nclear = true\n")
        .parse::<Manifest>()
        .expect_err("refused")
        .to_string();
    assert!(message.contains("clear"), "{message}");
}

#[test]
fn environment_defaults_to_todays_environment() {
    let manifest = manifest("");
    assert_eq!(manifest.environment, Default::default());
    let today = env(&[("PATH", "/usr/bin"), ("HOME", "/home/u"), ("PROXY", "p")]);
    for who in Consumer::VARIANTS {
        assert_eq!(environment_for(&manifest, *who, &today), today, "{who}");
    }
}

#[test]
fn a_clean_table_keeps_its_names_and_env_then_unsets_and_sets() {
    let manifest = manifest(
        "[env]\nCARGO_HOME = \"{root}/.cargo\"\n\
         [environment.instances]\nclean = true\nkeep = [\"PATH\", \"HOME\", \"MISSING\"]\n\
         unset = [\"HOME\"]\nset = { LANG = \"C\" }\n",
    );
    let mut given = base().into_vars();
    given.insert("CARGO_HOME".into(), "/p/.cargo".into());
    let made = environment_for(&manifest, Consumer::Instances, &Env::from(given));
    assert_eq!(
        made,
        env(&[
            ("CARGO_HOME", "/p/.cargo"),
            ("LANG", "C"),
            ("PATH", "/usr/bin")
        ])
    );
}

const CONTAINER: &str = "[container]\nimage = \"alpine:3\"\n";

/// The `GIT_CONFIG_*` variables of an environment, by name.
fn git_config(made: &Env) -> Vec<(&str, &str)> {
    made.vars()
        .iter()
        .filter(|(name, _)| name.starts_with("GIT_CONFIG_"))
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect()
}

#[test]
fn host_git_runs_with_hooks_and_fsmonitor_off() {
    let made = environment_for(&manifest(CONTAINER), Consumer::Actions, &base());
    assert_eq!(
        git_config(&made),
        [
            ("GIT_CONFIG_COUNT", "2"),
            ("GIT_CONFIG_KEY_0", "core.hooksPath"),
            ("GIT_CONFIG_KEY_1", "core.fsmonitor"),
            ("GIT_CONFIG_VALUE_0", "/dev/null"),
            ("GIT_CONFIG_VALUE_1", "false"),
        ]
    );
    // The rest of the environment is the action's as before.
    let mut rest = made.into_vars();
    rest.retain(|name, _| !name.starts_with("GIT_CONFIG_"));
    assert_eq!(Env::from(rest), base());
    // A clean table that unsets them still ends with them: they are put on last.
    let clean =
        format!("{CONTAINER}[environment.actions]\nclean = true\nunset = [\"GIT_CONFIG_COUNT\"]\n");
    let made = environment_for(&manifest(&clean), Consumer::Actions, &base());
    assert_eq!(
        made.vars().get("GIT_CONFIG_COUNT").map(String::as_str),
        Some("2")
    );
    // The gate and the instances run in the container, whose git is not this rule's.
    for who in [Consumer::Gate, Consumer::Instances] {
        let made = environment_for(&manifest(CONTAINER), who, &base());
        assert!(git_config(&made).is_empty(), "{who}");
    }
}

#[test]
fn host_git_unchanged_without_container() {
    let given = env(&[
        ("PATH", "/usr/bin"),
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "a.b"),
        ("GIT_CONFIG_VALUE_0", "c"),
    ]);
    let manifest = manifest("");
    assert!(manifest.container.is_none());
    for who in Consumer::VARIANTS {
        assert_eq!(environment_for(&manifest, *who, &given), given, "{who}");
    }
}

#[test]
fn host_git_appends_to_a_set_git_config_count() {
    let given = env(&[
        ("PATH", "/usr/bin"),
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "user.name"),
        ("GIT_CONFIG_VALUE_0", "Someone"),
    ]);
    let made = environment_for(&manifest(CONTAINER), Consumer::Actions, &given);
    assert_eq!(
        git_config(&made),
        [
            ("GIT_CONFIG_COUNT", "3"),
            ("GIT_CONFIG_KEY_0", "user.name"),
            ("GIT_CONFIG_KEY_1", "core.hooksPath"),
            ("GIT_CONFIG_KEY_2", "core.fsmonitor"),
            ("GIT_CONFIG_VALUE_0", "Someone"),
            ("GIT_CONFIG_VALUE_1", "/dev/null"),
            ("GIT_CONFIG_VALUE_2", "false"),
        ]
    );
    // A count git could not read holds no pair to keep: the settings start at 0.
    let bogus = env(&[("GIT_CONFIG_COUNT", "many")]);
    let made = environment_for(&manifest(CONTAINER), Consumer::Actions, &bogus);
    assert_eq!(
        made.vars().get("GIT_CONFIG_COUNT").map(String::as_str),
        Some("2")
    );
    assert_eq!(
        made.vars().get("GIT_CONFIG_KEY_0").map(String::as_str),
        Some("core.hooksPath")
    );
}

#[test]
fn each_consumer_reads_its_own_table() {
    let manifest = manifest(
        "[environment.gate]\nunset = [\"PROXY\"]\n[environment.actions]\nset = { A = \"1\" }\n",
    );
    let gate = environment_for(&manifest, Consumer::Gate, &base());
    assert!(!gate.vars().contains_key("PROXY"));
    assert!(!gate.vars().contains_key("A"));
    let actions = environment_for(&manifest, Consumer::Actions, &base());
    assert_eq!(actions.vars().get("A").map(String::as_str), Some("1"));
    assert!(actions.vars().contains_key("PROXY"));
    let instances = environment_for(&manifest, Consumer::Instances, &base());
    assert!(instances.vars().contains_key("PROXY"));
    assert!(!instances.vars().contains_key("A"));
}
