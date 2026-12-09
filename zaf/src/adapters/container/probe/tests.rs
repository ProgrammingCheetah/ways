use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::*;

/// A fake runtime program in a scene folder. `info` prints the scene's `info` file (and fails
/// without one), `image inspect` finds the images its `images` file lists, and `run` succeeds for
/// the entrypoints its `runs` file lists. Every call is logged to `calls`.
const FAKE: &str = r#"#!/bin/sh
scene='@SCENE@'
printf '%s\n' "$*" >> "$scene/calls"
case $1 in
  info)
    if [ -f "$scene/info" ]; then cat "$scene/info"; exit 0; fi
    echo "Error: cannot connect to the runtime" >&2; exit 125 ;;
  image)
    if grep -qxF "$3" "$scene/images" 2>/dev/null; then echo '[{}]'; exit 0; fi
    echo "Error: no such image $3" >&2; exit 125 ;;
  run)
    while [ $# -gt 0 ]; do
      case $1 in
        --entrypoint) entrypoint=$2; shift 2 ;;
        *) shift ;;
      esac
    done
    if grep -qxF "$entrypoint" "$scene/runs" 2>/dev/null; then echo "1.0.0"; exit 0; fi
    echo "exec: $entrypoint: not found" >&2; exit 127 ;;
esac
echo "unknown call: $*" >&2; exit 2
"#;

const IMAGE: &str = "example/build:1";
const ZAF: &str = "/opt/zaf/bin/zaf";

const PODMAN_ROOTLESS: &str = r#"{"host":{"security":{"rootless":true}}}"#;
const DOCKER_ROOTFUL: &str = r#"{"SecurityOptions":["name=seccomp,profile=builtin"]}"#;
const DOCKER_ROOTLESS: &str =
    r#"{"SecurityOptions":["name=seccomp,profile=builtin","name=rootless"]}"#;

/// A scene: the fake program and what it answers.
struct Scene {
    folder: tempfile::TempDir,
}

impl Scene {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("scene folder");
        let scene = folder.path().display().to_string();
        let program = folder.path().join("podman");
        // Written under a temporary name and renamed into place: a concurrent fork that
        // inherited the write handle then never holds the program itself open, so running it
        // cannot fail with "text file busy".
        let staging = folder.path().join("podman.tmp");
        fs::write(&staging, FAKE.replace("@SCENE@", &scene)).expect("fake program");
        fs::set_permissions(&staging, fs::Permissions::from_mode(0o755)).expect("executable");
        fs::rename(&staging, &program).expect("fake program in place");
        Self { folder }
    }

    fn write(&self, file: &str, text: &str) -> &Self {
        fs::write(self.folder.path().join(file), text).expect("scene file");
        self
    }

    fn program(&self) -> PathBuf {
        self.folder.path().join("podman")
    }

    fn runtime(&self) -> CliRuntime {
        CliRuntime::with_program(&self.program()).probing_zaf(Path::new(ZAF))
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.folder.path().join("calls")).unwrap_or_default()
    }
}

fn image() -> ImageRef {
    ImageRef::from(IMAGE)
}

#[test]
fn container_probe_finds_everything_usable() {
    let scene = Scene::new();
    scene
        .write("info", PODMAN_ROOTLESS)
        .write("images", &format!("{IMAGE}\n"))
        .write("runs", &format!("claude\n{ZAF}\n"));
    let probes = scene.runtime().probe(&image());
    assert_eq!(
        probes,
        Probes {
            runtime: true,
            rootless: Some(true),
            image: true,
            claude: true,
            zaf: true,
        }
    );
    let calls = scene.calls();
    assert!(calls.contains(&format!("image inspect {IMAGE}")), "{calls}");
    assert!(
        calls.contains(&format!(
            "run --rm --network none --mount type=bind,src={ZAF},dst={ZAF},readonly \
             --entrypoint {ZAF} {IMAGE} --version"
        )),
        "{calls}"
    );
    assert!(!calls.contains("pull"), "nothing is pulled: {calls}");
}

#[test]
fn container_probe_reads_docker_rootless_and_rootful() {
    let scene = Scene::new();
    scene.write("info", DOCKER_ROOTFUL);
    assert_eq!(scene.runtime().probe(&image()).rootless, Some(false));
    scene.write("info", DOCKER_ROOTLESS);
    assert_eq!(scene.runtime().probe(&image()).rootless, Some(true));
    scene.write("info", "{}");
    let probes = scene.runtime().probe(&image());
    assert!(probes.runtime);
    assert_eq!(probes.rootless, None, "a runtime that does not say");
}

#[test]
fn container_probe_without_a_runtime_finds_nothing() {
    let missing = CliRuntime::with_program(Path::new("/nonexistent/zaf-no-runtime"));
    assert_eq!(missing.probe(&image()), Probes::default());

    let scene = Scene::new();
    assert_eq!(scene.runtime().probe(&image()), Probes::default());
    assert!(
        !scene.calls().contains("image"),
        "no runtime, no image asked"
    );
}

#[test]
fn container_probe_without_the_image_runs_nothing_inside() {
    let scene = Scene::new();
    scene
        .write("info", PODMAN_ROOTLESS)
        .write("runs", &format!("claude\n{ZAF}\n"));
    let probes = scene.runtime().probe(&image());
    assert!(probes.runtime && !probes.image && !probes.claude && !probes.zaf);
    assert!(!scene.calls().contains("run "), "{}", scene.calls());
}

#[test]
fn container_probe_names_a_failing_tool_inside() {
    let scene = Scene::new();
    scene
        .write("info", PODMAN_ROOTLESS)
        .write("images", &format!("{IMAGE}\n"))
        .write("runs", "claude\n");
    let probes = scene.runtime().probe(&image());
    assert!(probes.claude && !probes.zaf);

    let unmounted = CliRuntime::with_program(&scene.program()).probe(&image());
    assert!(!unmounted.zaf, "no zaf on the image's PATH");
    assert!(scene.calls().contains("--entrypoint zaf"));
}

#[test]
fn container_probe_refuses_values_that_would_read_as_options() {
    let scene = Scene::new();
    scene
        .write("info", PODMAN_ROOTLESS)
        .write("images", "--privileged\n")
        .write("runs", "claude\n/a,b/zaf\n");
    assert!(!scene.runtime().probe(&ImageRef::from("--privileged")).image);
    scene.write("images", &format!("{IMAGE}\n"));
    let comma = CliRuntime::with_program(&scene.program()).probing_zaf(Path::new("/a,b/zaf"));
    assert!(!comma.probe(&image()).zaf);
    assert!(!scene.calls().contains("/a,b/zaf"), "{}", scene.calls());
}
