use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::CommandFactory;

use super::*;
use crate::app::spawn::scheduler::serve_broker;
use crate::cli::Cli;
use crate::cli::mcp::Catalog;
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
            fs::write(home.join("settings.json"), "{}").expect("settings");
            fs::write(home.join("CLAUDE.md"), "rules\n").expect("rules");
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

    fn copy(&self, profile: &str) -> PathBuf {
        self.state().join("container/profiles").join(profile)
    }

    fn host(&self, runtime_sockets: Vec<PathBuf>) -> Host {
        Host {
            zaf: self.dir.path().join("bin/zaf"),
            runtime_sockets,
        }
    }

    fn prepared(&self, runtime_sockets: Vec<PathBuf>) -> io::Result<ContainerSpec> {
        // The zaf binary of the host is a file that is there.
        let zaf = self.dir.path().join("bin/zaf");
        fs::create_dir_all(zaf.parent().expect("bin")).expect("bin");
        fs::write(&zaf, "").expect("zaf");
        prepared_on(&self.composition, "0.6.1", &self.host(runtime_sockets))
    }

    fn spec(&self, runtime_sockets: Vec<PathBuf>) -> ContainerSpec {
        spec_on(&self.composition, "0.6.1", &self.host(runtime_sockets))
    }
}

fn rw(host: PathBuf) -> Mount {
    Mount {
        host,
        read_only: false,
        at: None,
    }
}

fn ro(host: PathBuf) -> Mount {
    Mount {
        host,
        read_only: true,
        at: None,
    }
}

/// `mount`, sitting at `at` inside.
fn at(mount: Mount, at: PathBuf) -> Mount {
    Mount {
        at: Some(at),
        ..mount
    }
}

/// The copy of `profile`, at the profile's own path, and its read-only files at theirs.
fn profile_mounts(project: &Project, profile: &str) -> Vec<Mount> {
    let copy = project.copy(profile);
    let home = project.state().join("profiles").join(profile);
    vec![
        at(rw(copy.clone()), home.clone()),
        at(ro(copy.join("settings.json")), home.join("settings.json")),
        at(ro(copy.join("CLAUDE.md")), home.join("CLAUDE.md")),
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
        ro(state.join("briefs")),
        ro(state.join("broker")),
        ro(project.dir.path().join("bin/zaf")),
    ];
    // The pack's roles run with `lean` and `build`, the manifest's `outside` with `review`.
    // `design` is the Engineer's, and no role runs with it.
    wanted.extend(profile_mounts(&project, "lean"));
    wanted.extend(profile_mounts(&project, "build"));
    wanted.extend(profile_mounts(&project, "review"));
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
fn containerised_programmer_reads_its_brief() {
    let project = Project::new();
    let briefs = project.state().join("briefs");

    let spec = project.prepared(Vec::new()).expect("prepared");

    // The briefs folder is a bind source that exists, mounted read-only.
    assert!(briefs.is_dir());
    assert!(spec.mounts.contains(&ro(briefs.clone())));
    // A pack `zaf brief` writes lies under what is mounted.
    let pack = briefs.join("programmer-3/brief-12.md");
    assert!(pack.starts_with(&briefs));
}

#[test]
fn container_mounts_the_broker_folder_alone() {
    let project = Project::new();
    let folder = project.state().join("broker");
    let spec = project.prepared(Vec::new()).expect("prepared");

    let checker = Arc::new(Catalog::new(Cli::command()));
    let broker = serve_broker(&project.composition, checker, None).expect("the broker serves");

    // The folder, read-only, and no mount of the socket itself.
    assert!(spec.mounts.contains(&ro(folder.clone())));
    assert!(
        spec.mounts
            .iter()
            .all(|mount| mount.host != broker.socket())
    );
    // The folder holds the socket and nothing else.
    assert_eq!(broker.socket().parent(), Some(folder.as_path()));
    let held: Vec<PathBuf> = fs::read_dir(&folder)
        .expect("the folder")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    assert_eq!(held, vec![broker.socket().to_path_buf()]);
}

#[test]
fn runs_folder_never_mounted() {
    let project = Project::new();
    let runs = project.state().join("runs");

    let spec = project.prepared(Vec::new()).expect("prepared");

    for mount in &spec.mounts {
        assert!(!mount.host.starts_with(&runs), "{mount:?}");
        assert!(!runs.starts_with(&mount.host), "{mount:?}");
    }
}

#[test]
fn container_mounts_a_copy_of_each_profile() {
    let project = Project::new();
    let home = project.state().join("profiles/build");
    fs::create_dir_all(home.join("memory")).expect("memory");
    fs::write(home.join("memory/note.md"), "kept\n").expect("note");
    // A link to somewhere else is not followed into the copy.
    symlink(project.dir.path(), home.join("elsewhere")).expect("a link");

    let spec = project
        .prepared(Vec::new())
        .expect("the copies are made and the sources too");

    for profile in ["lean", "build", "review"] {
        let copy = project.copy(profile);
        let mounts = profile_mounts(&project, profile);
        assert!(spec.mounts.contains(&mounts[0]), "{profile}");
        assert!(spec.mounts.contains(&mounts[1]));
        assert_eq!(
            fs::read_to_string(copy.join("CLAUDE.md")).expect("copied"),
            "rules\n"
        );
        assert!(!copy.join(CREDENTIALS_FILE).exists(), "{profile}: no login");
    }
    let copy = project.copy("build");
    assert_eq!(
        fs::read_to_string(copy.join("memory/note.md")).expect("deep"),
        "kept\n"
    );
    assert!(!copy.join("elsewhere").exists());
    // The design profile is no role's: no copy of it.
    assert!(!project.copy("design").exists());
}

#[test]
fn host_profile_folder_is_never_mounted() {
    let project = Project::new();
    let profiles = project.state().join("profiles");
    // A copy made by an earlier zaf that held a login is cleaned, and the real files are not
    // touched.
    fs::create_dir_all(project.copy("lean")).expect("an old copy");
    fs::write(project.copy("lean").join(CREDENTIALS_FILE), "secret").expect("a login");

    let spec = project.prepared(Vec::new()).expect("prepared");

    for mount in &spec.mounts {
        assert!(!mount.host.starts_with(&profiles), "{mount:?}");
        assert_ne!(mount.host, project.login(), "the login is not mounted");
    }
    assert!(!project.copy("lean").join(CREDENTIALS_FILE).exists());
    assert!(profiles.join("lean").join(CREDENTIALS_FILE).is_symlink());
}

#[test]
fn each_profile_copy_sits_at_the_profiles_own_path() {
    let project = Project::new();

    let spec = project.prepared(Vec::new()).expect("prepared");

    // What an instance is given as its config folder is where the copy is mounted, from the copy.
    for profile in ["lean", "build", "review"] {
        let home = project
            .composition
            .profile_dir(profile.parse().expect("a profile"));
        let mount = spec
            .mounts
            .iter()
            .find(|mount| mount.inside() == home)
            .unwrap_or_else(|| panic!("{profile}: nothing is mounted at {}", home.display()));
        assert_eq!(mount.host, project.copy(profile));
        assert!(!mount.read_only);
    }
}

#[test]
fn a_link_planted_in_the_copy_is_never_written_through() {
    let project = Project::new();
    let home = project.state().join("profiles/build");
    fs::create_dir_all(home.join("memory")).expect("memory");
    fs::write(home.join("memory/note.md"), "kept\n").expect("note");
    fs::write(home.join("plain.md"), "plain\n").expect("plain");
    project.prepared(Vec::new()).expect("the first copy");

    // Code in the container plants links in the writable copy: to a host file, in place of a
    // folder, and where the profile has a file the copy does not have yet.
    let host_file = project.dir.path().join("host-file");
    fs::write(&host_file, "the host's\n").expect("a host file");
    let host_dir = project.dir.path().join("host-dir");
    fs::create_dir_all(&host_dir).expect("a host folder");
    let copy = project.copy("build");
    fs::remove_file(copy.join("settings.json")).expect("the copy's settings");
    symlink(&host_file, copy.join("settings.json")).expect("a link to a host file");
    fs::remove_dir_all(copy.join("memory")).expect("the copy's memory");
    symlink(&host_dir, copy.join("memory")).expect("a link to a host folder");
    fs::write(home.join("added.md"), "added\n").expect("a new file in the profile");
    symlink(&host_file, copy.join("added.md")).expect("a link ahead of the new file");
    fs::remove_file(copy.join("plain.md")).expect("a plain file");
    fs::create_dir(copy.join("plain.md")).expect("a folder where a file goes");

    project
        .prepared(Vec::new())
        .expect("the copy is brought up to date");

    assert_eq!(
        fs::read_to_string(&host_file).expect("host"),
        "the host's\n"
    );
    assert_eq!(fs::read_dir(&host_dir).expect("host dir").count(), 0);
    for (name, text) in [
        ("settings.json", "{}"),
        ("memory/note.md", "kept\n"),
        ("added.md", "added\n"),
        ("plain.md", "plain\n"),
    ] {
        let path = copy.join(name);
        assert!(!path.is_symlink(), "{name}");
        assert_eq!(fs::read_to_string(&path).expect(name), text);
    }
    assert!(!copy.join("memory").is_symlink());
}

#[test]
fn every_bind_source_exists_once_the_spec_is_prepared() {
    let project = Project::new();
    fs::remove_dir(project.state().join("ci")).expect("no ci folder");
    fs::remove_dir(project.state().join("workspaces")).expect("no workspaces folder");

    let spec = project.prepared(Vec::new()).expect("prepared");

    for mount in &spec.mounts {
        assert!(mount.host.exists(), "{mount:?}");
    }
    assert!(project.state().join("ci").is_dir());
    assert!(project.state().join("workspaces").is_dir());
    // The broker's folder is there before the broker serves in it.
    assert!(project.state().join("broker").is_dir());
    let again = project.prepared(Vec::new()).expect("prepared again");
    assert_eq!(again, spec);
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
    assert!(hosts.contains(&state.join("broker").as_path()));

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
