use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::*;
use crate::domain::{ContainerName, ImageRef, Mount, VolumeName};

/// A fake runtime program in a scene folder: it keeps each container it runs as the JSON
/// `container inspect` would print, under `containers/<name>`, and logs every call to `calls`.
/// Its `exec` runs the in-container words on the host, in the asked folder.
const FAKE: &str = r#"#!/bin/sh
scene='@SCENE@'
printf '%s\n' "$*" >> "$scene/calls"
mount_json() {
  set -f
  type=; src=; dst=; rw=true
  old=$IFS; IFS=,; set -- $1; IFS=$old
  for kv; do
    case $kv in
      type=*) type=${kv#type=} ;;
      src=*) src=${kv#src=} ;;
      dst=*) dst=${kv#dst=} ;;
      readonly) rw=false ;;
    esac
  done
  if [ "$type" = volume ]; then
    printf '{"Type":"volume","Name":"%s","Source":"/volumes/%s","Destination":"%s","RW":%s}' "$src" "$src" "$dst" "$rw"
  else
    printf '{"Type":"bind","Source":"%s","Destination":"%s","RW":%s}' "$src" "$dst" "$rw"
  fi
}
case $1 in
  container)
    if [ -f "$scene/containers/$3" ]; then cat "$scene/containers/$3"; exit 0; fi
    echo "Error: no such container $3" >&2; exit 125 ;;
  run)
    shift; name=; image=; mounts=; sep=
    while [ $# -gt 0 ]; do
      case $1 in
        --detach) shift ;;
        --name) name=$2; shift 2 ;;
        --label) image=${2#zaf.image=}; shift 2 ;;
        --entrypoint) shift 2 ;;
        --mount) mounts="$mounts$sep$(mount_json "$2")"; sep=,; shift 2 ;;
        *) break ;;
      esac
    done
    count=$(cat "$scene/count" 2>/dev/null || echo 0); count=$((count + 1))
    echo "$count" > "$scene/count"
    id="id$count"
    printf '[{"Id":"%s","Name":"%s","State":{"Running":true},"Config":{"Image":"resolved/%s","Labels":{"zaf.image":"%s"}},"Mounts":[%s]}]\n' \
      "$id" "$name" "$image" "$image" "$mounts" > "$scene/containers/$name"
    echo "$id"; exit 0 ;;
  rm)
    for file in "$scene"/containers/*; do
      if [ -f "$file" ] && grep -q "\"Id\":\"$3\"" "$file"; then rm "$file"; exit 0; fi
    done
    echo "Error: no container with name or ID \"$3\" found: no such container" >&2; exit 1 ;;
  exec)
    shift 3; dir=$1; shift
    while [ "$1" = --env ]; do shift 2; done; shift
    cd "$dir" && exec "$@" ;;
esac
echo "unknown call: $*" >&2; exit 2
"#;

/// A scene: the fake program and the folder it keeps its containers in.
struct Scene {
    folder: tempfile::TempDir,
}

impl Scene {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("scene folder");
        fs::create_dir(folder.path().join("containers")).expect("containers folder");
        let scene = folder.path().display().to_string();
        let program = folder.path().join("podman");
        fs::write(&program, FAKE.replace("@SCENE@", &scene)).expect("fake program");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("executable");
        Self { folder }
    }

    fn runtime(&self) -> CliRuntime {
        CliRuntime::with_program(&self.folder.path().join("podman"))
    }

    /// Every call the program got, its words joined by spaces.
    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.folder.path().join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The calls whose first word is `verb`.
    fn calls_of(&self, verb: &str) -> Vec<String> {
        let prefix = format!("{verb} ");
        self.calls()
            .into_iter()
            .filter(|call| call.starts_with(&prefix))
            .collect()
    }

    /// The names of the containers the program holds.
    fn containers(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.folder.path().join("containers"))
            .expect("containers folder")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    /// Puts a container named `name` in the program's hands as `json` reports it.
    fn leave(&self, name: &str, json: &str) {
        fs::write(self.folder.path().join("containers").join(name), json).expect("container");
    }
}

fn spec() -> ContainerSpec {
    ContainerSpec {
        name: ContainerName::from("zaf-ways-0.6.1"),
        image: ImageRef::from("example/build:1"),
        mounts: vec![
            Mount {
                host: PathBuf::from("/work/.zaf/workspaces"),
                read_only: false,
                at: None,
            },
            Mount {
                host: PathBuf::from("/work/.git/hooks"),
                read_only: true,
                at: None,
            },
        ],
        caches: vec![VolumeName::from("cargo")],
    }
}

#[test]
fn container_ensure_is_idempotent_by_name() {
    let scene = Scene::new();
    let runtime = scene.runtime();
    let first = runtime.ensure(&spec()).expect("first ensure");
    let second = runtime.ensure(&spec()).expect("second ensure");
    assert_eq!(first, second);
    assert_eq!(scene.calls_of("run").len(), 1, "{:?}", scene.calls());
    assert!(scene.calls_of("rm").is_empty());
    assert_eq!(scene.containers(), ["zaf-ways-0.6.1"]);
    let run = &scene.calls_of("run")[0];
    assert!(run.contains("--name zaf-ways-0.6.1"), "{run}");
    assert!(run.contains("type=bind,src=/work/.git/hooks,dst=/work/.git/hooks,readonly"));
    assert!(run.contains("type=bind,src=/work/.zaf/workspaces,dst=/work/.zaf/workspaces "));
    assert!(
        run.contains("type=volume,src=cargo,dst=/caches/cargo"),
        "{run}"
    );
}

#[test]
fn container_ensure_replaces_a_mismatched_container() {
    let scene = Scene::new();
    let runtime = scene.runtime();
    let first = runtime.ensure(&spec()).expect("first ensure");

    // A crashed build left a container mounting more, and writable.
    let mut wider = spec();
    wider.mounts.push(Mount {
        host: PathBuf::from("/work/.zaf"),
        read_only: false,
        at: None,
    });
    wider.mounts[1].read_only = false;
    let left = runtime.ensure(&wider).expect("the wider container");
    assert_ne!(left, first);

    let replaced = runtime.ensure(&spec()).expect("ensure replaces it");
    assert_ne!(replaced, left);
    assert_eq!(scene.calls_of("rm").len(), 2, "{:?}", scene.calls());
    assert!(scene.calls_of("rm")[1].ends_with(left.as_str()));
    assert_eq!(scene.containers(), ["zaf-ways-0.6.1"]);
    assert_eq!(runtime.ensure(&spec()).expect("then it is kept"), replaced);

    // Another image is replaced too.
    let mut other = spec();
    other.image = ImageRef::from("example/build:2");
    let newer = runtime.ensure(&other).expect("another image");
    assert_ne!(newer, replaced);
}

#[test]
fn a_profile_copy_is_bound_at_the_profiles_path_and_nothing_else_serves_there() {
    let scene = Scene::new();
    let runtime = scene.runtime();
    let mut with_copy = spec();
    with_copy.mounts.push(Mount {
        host: PathBuf::from("/work/.zaf/container/profiles/build"),
        read_only: false,
        at: Some(PathBuf::from("/work/.zaf/profiles/build")),
    });
    let first = runtime.ensure(&with_copy).expect("ensure");
    let run = &scene.calls_of("run")[0];
    assert!(
        run.contains(
            "type=bind,src=/work/.zaf/container/profiles/build,dst=/work/.zaf/profiles/build "
        ),
        "{run}"
    );
    assert_eq!(runtime.ensure(&with_copy).expect("kept"), first);

    // A container an older build left binds the real profile folder at the same place: where it
    // sits matches, what it mounts does not, so it is replaced.
    scene.leave(
        "zaf-ways-0.6.1",
        r#"[{"Id":"real","State":{"Running":true},"Config":{"Labels":{"zaf.image":"example/build:1"}},"Mounts":[
            {"Type":"bind","Source":"/work/.zaf/workspaces","Destination":"/work/.zaf/workspaces","RW":true},
            {"Type":"bind","Source":"/work/.git/hooks","Destination":"/work/.git/hooks","RW":false},
            {"Type":"bind","Source":"/work/.zaf/profiles/build","Destination":"/work/.zaf/profiles/build","RW":true},
            {"Type":"volume","Name":"cargo","Destination":"/caches/cargo","RW":true}]}]"#,
    );
    let replaced = runtime.ensure(&with_copy).expect("ensure replaces it");
    assert_ne!(replaced.as_str(), "real");
    assert_eq!(scene.calls_of("rm"), ["rm --force real"]);
}

#[test]
fn container_ensure_replaces_a_stopped_container() {
    let scene = Scene::new();
    scene.leave(
        "zaf-ways-0.6.1",
        r#"[{"Id":"old","State":{"Running":false},"Config":{"Labels":{"zaf.image":"example/build:1"}},"Mounts":[
            {"Type":"bind","Destination":"/work/.zaf/workspaces","RW":true},
            {"Type":"bind","Destination":"/work/.git/hooks","RW":false},
            {"Type":"volume","Name":"cargo","Destination":"/caches/cargo","RW":true}]}]"#,
    );
    let id = scene.runtime().ensure(&spec()).expect("ensure");
    assert_ne!(id.as_str(), "old");
    assert_eq!(scene.calls_of("rm"), ["rm --force old"]);
}

#[test]
fn container_ensure_replaces_a_container_it_cannot_read_as_its_own() {
    // Docker prints `null` for no labels and no mounts: such a container is not zaf's and is
    // replaced, never misread.
    let scene = Scene::new();
    scene.leave(
        "zaf-ways-0.6.1",
        r#"[{"Id":"stranger","State":{"Running":true},"Config":{"Labels":null},"Mounts":null}]"#,
    );
    let id = scene.runtime().ensure(&spec()).expect("ensure");
    assert_ne!(id.as_str(), "stranger");
    assert_eq!(scene.calls_of("rm"), ["rm --force stranger"]);
}

#[test]
fn container_ensure_refuses_values_that_would_read_as_options() {
    let scene = Scene::new();
    let runtime = scene.runtime();
    let mut image = spec();
    image.image = ImageRef::from("--privileged");
    let mut name = spec();
    name.name = ContainerName::from("-x");
    let mut comma = spec();
    comma.mounts[0].host = PathBuf::from("/work,dst=/etc");
    let mut relative = spec();
    relative.mounts[0].host = PathBuf::from("work");
    let mut cache = spec();
    cache.caches = vec![VolumeName::from("/etc")];
    for refused in [image, name, comma, relative, cache] {
        assert!(
            matches!(runtime.ensure(&refused), Err(PortError::Rejected(_))),
            "{refused:?}"
        );
    }
    assert!(scene.calls().is_empty());
}

#[test]
fn container_exec_passes_only_the_given_env() {
    let scene = Scene::new();
    let runtime = scene.runtime();
    let id = runtime.ensure(&spec()).expect("ensure");
    let folder = tempfile::tempdir().expect("work folder");
    let env = [
        ("ZAF_ROLE".to_owned(), "programmer".to_owned()),
        ("PATH".to_owned(), "/usr/bin:/bin".to_owned()),
        ("BAD=NAME".to_owned(), "dropped".to_owned()),
    ];
    let argv = [
        "sh".to_owned(),
        "-c".to_owned(),
        "pwd; env | sort".to_owned(),
    ];
    let output = runtime
        .exec(&id, folder.path(), &env, &argv)
        .env("FORGEJO_TOKEN", "secret")
        .output()
        .expect("exec runs");
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut lines = stdout.lines();
    let pwd = lines.next().expect("pwd");
    assert_eq!(
        fs::canonicalize(pwd).expect("pwd"),
        fs::canonicalize(folder.path()).expect("folder")
    );
    // `sh` may add its own PWD, SHLVL and `_`; nothing else of the host's reaches inside.
    let given: Vec<&str> = lines
        .filter(|line| {
            !["PWD=", "SHLVL=", "_="]
                .iter()
                .any(|own| line.starts_with(own))
        })
        .collect();
    assert_eq!(given, ["PATH=/usr/bin:/bin", "ZAF_ROLE=programmer"]);
    let exec = &scene.calls_of("exec")[0];
    assert!(
        exec.starts_with(&format!(
            "exec --interactive --workdir {}",
            folder.path().display()
        )),
        "{exec}"
    );
    assert!(
        exec.contains(&format!(" --env ZAF_ROLE --env PATH {id} /bin/sh -c ")),
        "{exec}"
    );
}

/// The words of `command`'s command line, its program first.
fn words(command: &Command) -> Vec<String> {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|word| word.to_string_lossy().into_owned())
        .collect()
}

#[test]
fn exec_passes_secrets_by_name_only() {
    let env = [
        ("API_KEY".to_owned(), "s3cret-value".to_owned()),
        ("EMPTY".to_owned(), String::new()),
        ("WILD*".to_owned(), "never".to_owned()),
    ];
    let command = CliRuntime::with_program(Path::new("/usr/bin/podman")).exec(
        &ContainerId::from("c1"),
        Path::new("/work"),
        &env,
        &["true".to_owned()],
    );
    let words = words(&command);
    assert!(
        words.iter().all(|word| !word.contains("s3cret-value")),
        "{words:?}"
    );
    assert_eq!(
        words[..10],
        [
            "/usr/bin/podman",
            "exec",
            "--interactive",
            "--workdir",
            "/work",
            "--env",
            "API_KEY",
            "--env",
            "EMPTY",
            "c1",
        ]
    );
    let set: BTreeMap<_, _> = command.get_envs().collect();
    assert_eq!(
        set,
        BTreeMap::from([
            ("API_KEY".as_ref(), Some("s3cret-value".as_ref())),
            ("EMPTY".as_ref(), Some("".as_ref())),
        ])
    );
}

#[test]
fn cli_runtime_signal_builds_a_kill_of_the_group() {
    let runtime = CliRuntime::with_program(Path::new("/usr/bin/podman"));
    let id = ContainerId::from("c1");
    for (sig, name) in [(StopSignal::Term, "TERM"), (StopSignal::Kill, "KILL")] {
        let words = words(&runtime.kill_command(&id, ProcessGroup(42), sig));
        assert_eq!(
            words[..6],
            [
                "/usr/bin/podman",
                "exec",
                "--interactive",
                "--workdir",
                "/",
                "c1"
            ]
        );
        let kill = format!("kill -s {name} -- -42");
        assert_eq!(words[words.len() - 3..], ["/bin/sh", "-c", kill.as_str()]);
    }
}

#[test]
fn cli_runtime_signal_is_quiet_when_gone_and_refuses_a_wide_group() {
    let folder = tempfile::tempdir().expect("folder");
    let program = folder.path().join("podman");
    let runtime = CliRuntime::with_program(&program);
    let signal = |group| {
        runtime.signal(
            &ContainerId::from("c1"),
            ProcessGroup(group),
            StopSignal::Term,
        )
    };
    for group in [-5, 0, 1] {
        assert!(matches!(signal(group), Err(PortError::Rejected(_))));
    }
    let answers = |stderr: &str| {
        let script = format!("#!/bin/sh\necho '{stderr}' >&2\nexit 1\n");
        fs::write(&program, script).expect("program");
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("executable");
        signal(42)
    };
    assert_eq!(answers("sh: 1: kill: No such process"), Ok(()));
    assert_eq!(answers("Error: no such container c1"), Ok(()));
    assert!(matches!(
        answers("cannot connect"),
        Err(PortError::Backend(_))
    ));
}

#[test]
fn container_end_is_quiet_when_gone() {
    let scene = Scene::new();
    let runtime = scene.runtime();
    let id = runtime.ensure(&spec()).expect("ensure");
    runtime.end(&id).expect("end");
    assert!(scene.containers().is_empty());
    runtime.end(&id).expect("ending it again is quiet");
    runtime
        .end(&ContainerId::from("never"))
        .expect("a container never made is quiet");
    assert_eq!(scene.calls_of("rm").len(), 3);
}

#[test]
fn a_failing_runtime_is_a_backend_failure_and_a_missing_one_unavailable() {
    let scene = Scene::new();
    let broken = scene.folder.path().join("broken");
    fs::write(&broken, "#!/bin/sh\necho 'cannot connect' >&2\nexit 125\n").expect("program");
    fs::set_permissions(&broken, fs::Permissions::from_mode(0o755)).expect("executable");
    let runtime = CliRuntime::with_program(&broken);
    assert!(matches!(
        runtime.ensure(&spec()),
        Err(PortError::Backend(_))
    ));
    assert!(matches!(
        runtime.end(&ContainerId::from("x")),
        Err(PortError::Backend(_))
    ));
    let missing = CliRuntime::with_program(Path::new("/nonexistent/podman"));
    assert!(matches!(
        missing.ensure(&spec()),
        Err(PortError::Unavailable(_))
    ));
}

#[test]
fn the_kind_names_the_program() {
    assert_eq!(
        CliRuntime::new(RuntimeKind::Podman).program,
        Path::new("podman")
    );
    assert_eq!(
        CliRuntime::new(RuntimeKind::Docker).program,
        Path::new("docker")
    );
}
