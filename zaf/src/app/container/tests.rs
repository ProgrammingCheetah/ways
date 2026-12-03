use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use super::*;
use crate::composition::MANIFEST_FILE;

const MANIFEST: &str = r#"[project]
name = "bookshelf"
[board]
kind = "github-issues"
repo = "example/b"
[container]
image = "zaf-dev:1"
caches = ["cargo"]
[roles.outside]
model = "opus"
effort = "high"
profile = "review"
turns = 10
"#;

/// A project laid out as a build finds it: a colocated jj repository whose exclude names the
/// copied `CLAUDE.md`, a state folder holding what instances must never see, and profiles
/// whose login links to a Claude home outside the project.
struct Project {
    dir: tempfile::TempDir,
    composition: Composition,
}

impl Project {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let root = dir.path().join("repo");
        fs::create_dir_all(root.join(".jj/repo")).expect(".jj");
        fs::create_dir_all(root.join(".git/hooks")).expect(".git/hooks");
        fs::create_dir_all(root.join(".git/info")).expect(".git/info");
        fs::write(root.join(".git/config"), "[core]\n").expect("config");
        fs::write(
            root.join(".git/info/exclude"),
            "/.zaf.toml\n/.zaf/\n/CLAUDE.md\n",
        )
        .expect("exclude");
        // A tracked one: the exclude does not name it, so the clone's own copy is not mounted.
        fs::write(root.join("CLAUDE.local.md"), "local\n").expect("CLAUDE.local.md");
        fs::write(root.join("CLAUDE.md"), "copied\n").expect("CLAUDE.md");
        fs::write(root.join(MANIFEST_FILE), MANIFEST).expect("the manifest");
        let state = root.join(".zaf");
        for kept_out in ["board", "forge", "runs", "phases", "workspaces", "ci"] {
            fs::create_dir_all(state.join(kept_out)).expect("a state folder");
        }
        let claude_home = dir.path().join("home/.claude");
        fs::create_dir_all(&claude_home).expect("the Claude home");
        fs::write(claude_home.join(CREDENTIALS_FILE), "{}").expect("the login");
        for profile in ["lean", "build", "review", "design"] {
            let home = state.join("profiles").join(profile);
            fs::create_dir_all(&home).expect("a profile");
            symlink(
                claude_home.join(CREDENTIALS_FILE),
                home.join(CREDENTIALS_FILE),
            )
            .expect("the login's link");
        }
        let composition = Composition::load_with_home(&root, None).expect("loads");
        Self { dir, composition }
    }

    fn root(&self) -> PathBuf {
        self.composition.root().to_owned()
    }

    fn state(&self) -> PathBuf {
        self.root().join(".zaf")
    }

    fn login(&self) -> PathBuf {
        self.dir.path().join("home/.claude").join(CREDENTIALS_FILE)
    }

    fn host(&self, runtime_sockets: Vec<PathBuf>) -> Host {
        Host {
            zaf: self.dir.path().join("bin/zaf"),
            runtime_sockets,
        }
    }

    fn spec(&self, runtime_sockets: Vec<PathBuf>) -> ContainerSpec {
        spec_on(&self.composition, "0.6.1", &self.host(runtime_sockets))
    }
}

fn rw(host: PathBuf) -> Mount {
    Mount {
        host,
        read_only: false,
    }
}

fn ro(host: PathBuf) -> Mount {
    Mount {
        host,
        read_only: true,
    }
}

fn profile_mounts(project: &Project, profile: &str) -> Vec<Mount> {
    let home = project.state().join("profiles").join(profile);
    vec![
        rw(home.clone()),
        ro(home.join("settings.json")),
        ro(home.join("CLAUDE.md")),
        rw(project.login()),
    ]
}

#[test]
fn container_mounts_only_what_instances_work_in() {
    let project = Project::new();
    let (root, state) = (project.root(), project.state());

    let spec = project.spec(Vec::new());

    assert_eq!(spec.name.as_str(), "zaf-bookshelf-0.6.1");
    assert_eq!(spec.image.as_str(), "zaf-dev:1");
    assert_eq!(spec.caches, vec!["cargo".into()]);
    let mut wanted = vec![
        rw(state.join("workspaces")),
        rw(state.join("ci")),
        rw(root.join(".jj")),
        rw(root.join(".git")),
        ro(root.join(".git/config")),
        ro(root.join(".git/hooks")),
        ro(root.join("CLAUDE.md")),
        rw(state.join("broker.sock")),
        ro(project.dir.path().join("bin/zaf")),
    ];
    // The pack's roles run with `lean` and `build`, the manifest's `outside` with `review`; the
    // login is one file, mounted once. `design` is the Engineer's, and no role runs with it.
    wanted.extend(profile_mounts(&project, "lean"));
    wanted.extend(profile_mounts(&project, "build").into_iter().take(3));
    wanted.extend(profile_mounts(&project, "review").into_iter().take(3));
    assert_eq!(spec.mounts, wanted);

    // Nothing else of the state folder: not the folder itself, nor what the instances are denied.
    for mount in &spec.mounts {
        assert_ne!(mount.host, state);
        assert_ne!(mount.host, root);
        for kept_out in ["board", "forge", "runs", "phases"] {
            assert!(!mount.host.starts_with(state.join(kept_out)), "{mount:?}");
        }
    }
}

#[test]
fn container_mounts_no_copy_for_a_project_that_is_not_isolated() {
    let project = Project::new();
    fs::write(project.root().join(".git/info/exclude"), "/.zaf/\n").expect("exclude");

    let spec = project.spec(Vec::new());

    assert!(!spec.mounts.iter().any(
        |m| m.host.ends_with("CLAUDE.md") && m.host.parent() == Some(project.root().as_path())
    ));
}

#[test]
fn container_never_mounts_the_runtime_socket() {
    let project = Project::new();
    let state = project.state();
    // A runtime serving inside the workspaces folder, and one reached through a CI folder that is
    // a link to the runtime's own folder.
    let runtime_dir = project.dir.path().join("run/podman");
    fs::create_dir_all(&runtime_dir).expect("the runtime's folder");
    fs::remove_dir(state.join("ci")).expect("the ci folder");
    symlink(&runtime_dir, state.join("ci")).expect("the ci link");
    let sockets = vec![
        state.join("workspaces/podman/podman.sock"),
        runtime_dir.join("podman.sock"),
        project.login(),
    ];

    let spec = project.spec(sockets.clone());

    for mount in &spec.mounts {
        assert!(
            !sockets.iter().any(|socket| socket.starts_with(&mount.host)),
            "{mount:?} holds a runtime socket"
        );
    }
    let hosts: Vec<&Path> = spec.mounts.iter().map(|m| m.host.as_path()).collect();
    assert!(!hosts.contains(&state.join("workspaces").as_path()));
    assert!(!hosts.contains(&state.join("ci").as_path()));
    assert!(!hosts.contains(&project.login().as_path()));
    // What holds no socket is still mounted.
    assert!(hosts.contains(&state.join("broker.sock").as_path()));

    // And on the real host, none of the places a runtime serves on is mounted.
    let spec = container_spec(&project.composition, "0.6.1");
    let current = Host::current().runtime_sockets;
    assert!(
        spec.mounts
            .iter()
            .all(|mount| !current.iter().any(|socket| socket.starts_with(&mount.host)))
    );
}

#[test]
fn runtime_sockets_cover_both_runtimes_rootful_and_rootless() {
    let env = |name: &str| -> Option<OsString> {
        match name {
            "XDG_RUNTIME_DIR" => Some("/tmp/xdg".into()),
            "HOME" => Some("/home/u".into()),
            "DOCKER_HOST" => Some("unix:///srv/docker.sock".into()),
            "CONTAINER_HOST" => Some("tcp://10.0.0.1:2375".into()),
            _ => None,
        }
    };

    let sockets = runtime_sockets(1000, env);

    for wanted in [
        "/run/docker.sock",
        "/var/run/docker.sock",
        "/run/podman/podman.sock",
        "/run/user/1000/podman/podman.sock",
        "/run/user/1000/docker.sock",
        "/tmp/xdg/podman/podman.sock",
        "/tmp/xdg/docker.sock",
        "/home/u/.docker/run/docker.sock",
        "/srv/docker.sock",
    ] {
        assert!(sockets.contains(&PathBuf::from(wanted)), "{wanted}");
    }
    assert!(
        !sockets
            .iter()
            .any(|s| s.to_string_lossy().contains("10.0.0.1"))
    );
}

#[test]
fn a_project_without_a_container_section_has_no_image() {
    let project = Project::new();
    let manifest = MANIFEST.split("[container]").next().expect("the head");
    fs::write(project.root().join(MANIFEST_FILE), manifest).expect("the manifest");
    let composition = Composition::load_with_home(&project.root(), None).expect("loads");

    let spec = spec_on(&composition, "0.6.1", &project.host(Vec::new()));

    assert!(spec.image.as_str().is_empty());
    assert!(spec.caches.is_empty());
}
