use std::fs;

use super::*;

const PROJECT: &str =
    "[project]\nname = \"p\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

/// Writes the action `name` into `home`'s machine tier.
fn put_action(home: &Path, name: &str) {
    let actions = home.join("actions");
    fs::create_dir_all(&actions).expect("actions dir");
    let text = format!("#!/bin/sh\n# zaf description: {name}\n# zaf 1: failed\necho {name}\n");
    fs::write(actions.join(name), text).expect("action");
}

/// The names `zaf do` lists for the project at `root` and their tiers, on a machine whose zaf
/// home is `machine`.
fn listed(root: &Path, machine: &Path) -> Vec<(String, Tier)> {
    let discovered = Composition::discover_with_home(root, Some(machine));
    let place = Place::found(discovered, Some(machine.to_owned())).expect("a place");
    list_actions(
        place.vcs(),
        place.root.as_deref(),
        &place.home,
        &Caller::Engineer,
    )
    .expect("listed")
    .into_iter()
    .map(|action| (action.name, action.tier))
    .collect()
}

#[test]
fn state_home_replaces_machine_actions_for_the_project() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("project");
    let machine = temp.path().join("machine-home");
    let own = temp.path().join("project-home");
    fs::create_dir_all(&root).expect("project dir");
    put_action(&machine, "bug-report");
    put_action(&own, "own-report");

    // No `[state] home`: the machine's actions, as before.
    fs::write(root.join(".zaf.toml"), PROJECT).expect("manifest");
    assert_eq!(
        listed(&root, &machine),
        [("bug-report".to_owned(), Tier::Machine)]
    );

    // `[state] home`: its actions are the machine tier, and the machine's are not reachable.
    let text = format!("{PROJECT}[state]\nhome = \"../project-home\"\n");
    fs::write(root.join(".zaf.toml"), text).expect("manifest");
    assert_eq!(
        listed(&root, &machine),
        [("own-report".to_owned(), Tier::Machine)]
    );
    let discovered = Composition::discover_with_home(&root, Some(&machine));
    let place = Place::found(discovered, Some(machine.clone())).expect("a place");
    let read = |name: &str| {
        let caller = Caller::Engineer;
        read_action(
            None,
            place.root.as_deref(),
            &place.home,
            name,
            None,
            &caller,
        )
    };
    assert!(read("own-report").is_ok());
    assert!(
        read("bug-report").is_err(),
        "the machine's action is not the project's"
    );

    // Outside a project the machine's home stands as ever.
    let outside = temp.path().join("elsewhere");
    fs::create_dir_all(&outside).expect("outside");
    let place = Place::found(
        Composition::discover_with_home(&outside, Some(&machine)),
        Some(machine.clone()),
    )
    .expect("a place");
    assert_eq!(place.home, std::path::absolute(&machine).expect("absolute"));
}

/// A phase run of a labelled release with no number leaves `{version}` unset and fills
/// `{release}` with its key (0.6.6 D31a), where it once filled `{version}` with the key too.
#[test]
fn a_phase_run_of_a_release_with_no_number_leaves_version_unset() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().join("project");
    let key = "019b3c2e-5a40-7abc-8def-0123456789ab";
    let folder = root.join(".teams/releases").join(key);
    fs::create_dir_all(&folder).expect("release folder");
    fs::write(folder.join("release.toml"), "label = \"Steadier build\"\n").expect("release.toml");
    let manifest =
        format!("{PROJECT}[env]\nSEEN_VERSION = \"{{version}}\"\nSEEN_RELEASE = \"{{release}}\"\n");
    fs::write(root.join(".zaf.toml"), manifest).expect("manifest");
    let actions = root.join(".zaf/actions");
    fs::create_dir_all(&actions).expect("actions");
    let body = "#!/bin/sh\n# zaf description: dump\n# zaf 1: failed\n\
                echo \"v=${SEEN_VERSION-unset} r=${SEEN_RELEASE-unset}\" > \"$ZAF_ROOT/seen\"\n";
    let path = actions.join("dump");
    fs::write(&path, body).expect("action");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("mode");

    let phase = PhaseEnv {
        release: RunRelease::read(&folder, key),
        phase: "understanding".to_owned(),
        input: None,
        ready: None,
        deliverable: None,
        lock: None,
        header: None,
    };
    let version = key.to_owned();
    let outcome = run_named_at(
        Some(&root),
        "dump",
        &[],
        None,
        Terminal::Absent,
        VersionFrom::Given(&version),
        None,
        Some(phase),
    );
    assert_eq!(outcome.exit, 0, "{:?}", outcome.meaning);
    let seen = fs::read_to_string(root.join("seen")).expect("the action wrote");
    assert_eq!(seen.trim(), format!("v=unset r={key}"));
}
