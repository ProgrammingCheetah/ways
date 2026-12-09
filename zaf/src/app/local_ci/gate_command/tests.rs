use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use super::*;
use crate::composition::MANIFEST_FILE;
use crate::domain::ContainerId;
use crate::fakes::{ContainerCall, FakeContainerRuntime};

const HEAD: &str = r#"[project]
name = "bookshelf"
[board]
kind = "forgejo-issues"
url = "https://forgejo.test"
repo = "example/b"
token_env = "BOARD_TOKEN"
[gate]
full = "printf ran > ran && env > seen"
"#;

const CONTAINER: &str = "[container]\nimage = \"zaf-dev:1\"\n";

/// A project with `manifest`, a CI checkout under its state folder, and the environment zaf
/// runs in, holding the board's token.
struct Project {
    _dir: tempfile::TempDir,
    composition: Composition,
    checkout: PathBuf,
    inherited: Env,
}

impl Project {
    fn new(manifest: &str) -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let root = dir.path().join("repo");
        let checkout = root.join(".zaf/ci/0");
        fs::create_dir_all(&checkout).expect("the checkout");
        fs::write(root.join(MANIFEST_FILE), manifest).expect("the manifest");
        let composition = Composition::load_with_home(&root, None).expect("loads");
        let inherited = Env::from(BTreeMap::from([
            ("BOARD_TOKEN".to_owned(), "secret".to_owned()),
            ("KEPT".to_owned(), "yes".to_owned()),
            ("PATH".to_owned(), std::env::var("PATH").unwrap_or_default()),
        ]));
        Self {
            _dir: dir,
            composition,
            checkout,
            inherited,
        }
    }

    /// Runs `command` to its end and reads what the gate line saw.
    fn run(&self, mut command: Command) -> String {
        let status = command.status().expect("the gate starts");
        assert!(status.success(), "the gate line passes");
        assert_eq!(
            fs::read_to_string(self.checkout.join("ran")).expect("ran in the checkout"),
            "ran"
        );
        fs::read_to_string(self.checkout.join("seen")).expect("its environment")
    }
}

#[test]
fn local_ci_runs_inside_the_container() {
    let project = Project::new(&format!("{HEAD}{CONTAINER}"));
    let runtime = FakeContainerRuntime::default();
    // The build's start made the bind sources, which the fake demands as podman does.
    crate::app::container::prepared_spec(&project.composition, "0.6.1").expect("the sources");

    let command = gate_command(
        &project.composition,
        "0.6.1",
        &project.checkout,
        &project.inherited,
        Some(&runtime),
    )
    .expect("the command");
    let seen = project.run(command);

    let spec = container_spec(&project.composition, "0.6.1");
    let calls = runtime.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0], ContainerCall::Ensure(spec.clone()));
    let ContainerCall::Exec { id, dir, env, argv } = &calls[1] else {
        panic!("an exec: {calls:?}");
    };
    assert_eq!(id, &ContainerId::from("fake-1".to_owned()));
    assert_eq!(dir, &project.checkout);
    assert_eq!(
        argv,
        &["sh", "-c", "printf ran > ran && env > seen"].map(str::to_owned)
    );
    assert!(
        env.iter()
            .any(|(name, value)| name == "KEPT" && value == "yes")
    );
    assert!(env.iter().all(|(name, _)| name != "BOARD_TOKEN"), "{env:?}");
    assert!(seen.contains("KEPT=yes"));
    assert!(!seen.contains("BOARD_TOKEN"), "{seen}");

    // A second run enters the same container: `ensure` is idempotent by name.
    let again = gate_command(
        &project.composition,
        "0.6.1",
        &project.checkout,
        &project.inherited,
        Some(&runtime),
    )
    .expect("the command");
    drop(again);
    assert_eq!(runtime.running(), vec![(spec, id.clone())]);
}

#[test]
fn local_ci_runs_on_the_host_without_a_container() {
    let project = Project::new(HEAD);

    let command = gate_command(
        &project.composition,
        "0.6.1",
        &project.checkout,
        &project.inherited,
        None,
    )
    .expect("the command");
    let seen = project.run(command);

    assert!(seen.contains("KEPT=yes"));
    assert!(!seen.contains("BOARD_TOKEN"), "{seen}");
}

#[test]
fn local_ci_without_a_gate_is_refused_before_a_container_is_entered() {
    let manifest = format!("{HEAD}{CONTAINER}")
        .replace("[gate]\nfull = \"printf ran > ran && env > seen\"\n", "");
    let project = Project::new(&manifest);
    let runtime = FakeContainerRuntime::default();

    let refused = gate_command(
        &project.composition,
        "0.6.1",
        &project.checkout,
        &project.inherited,
        Some(&runtime),
    );

    assert!(matches!(refused, Err(PortError::Unavailable(_))));
    assert!(runtime.calls().is_empty());
}
