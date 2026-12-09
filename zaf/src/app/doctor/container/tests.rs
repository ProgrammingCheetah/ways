use std::path::Path;
use std::time::SystemTime;

use super::*;
use crate::app::doctor::fake::FakeCommands;
use crate::app::doctor::{Report, doctor};
use crate::domain::ImageRef;
use crate::fakes::{FakeContainerRuntime, Inside};
use crate::manifest::Manifest;

const IMAGE: &str = "example/build:1";

const HEAD: &str =
    "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";

fn manifest_with(extra: &str) -> Manifest {
    format!("{HEAD}{extra}").parse().expect("a valid manifest")
}

fn with_container() -> Manifest {
    manifest_with(&format!("[container]\nimage = \"{IMAGE}\"\n"))
}

/// The report doctor makes in `root`, with the container lines filled as `zaf doctor` fills
/// them: through `probe`, on a host whose OS is `os`, with a saved login.
fn report(root: &Path, manifest: &Manifest, probe: &dyn ContainerProbe, os: &str) -> Report {
    let mut report = doctor(root, None, manifest, &FakeCommands::new());
    report.container = manifest.container.as_ref().map(|section| {
        let login = ModelLogin {
            saved_at: SystemTime::UNIX_EPOCH,
        };
        check(section, probe, os, Ok(Some(login)))
    });
    report
}

#[test]
fn doctor_fails_container_mode_without_zafs_login() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = with_container();
    let section = manifest.container.as_ref().expect("a container section");
    let runtime = FakeContainerRuntime::default();
    runtime.add_image(&ImageRef::from(IMAGE), Inside::BOTH);
    let line = "container login: zaf has no login of its own: run `zaf login save`";

    for os in ["linux", MACOS] {
        let mut without = doctor(dir.path(), None, &manifest, &FakeCommands::new());
        without.container = Some(check(section, &runtime, os, Ok(None)));
        assert!(!without.passed(), "{os}");
        assert!(
            without.lines().iter().any(|found| found == line),
            "{os}: {:?}",
            without.lines()
        );
    }

    let locked = PortError::Unavailable("locked".to_owned());
    assert!(!check(section, &runtime, "linux", Err(locked)).passed());

    // With a saved login, or with no [container], doctor is as it was.
    let with = report(dir.path(), &manifest, &runtime, "linux");
    let base = doctor(dir.path(), None, &manifest, &FakeCommands::new());
    assert_eq!(with.passed(), base.passed());
    let plain = report(dir.path(), &manifest_with(""), &runtime, "linux");
    for found in [with, plain] {
        assert!(
            !found.lines().iter().any(|l| l.contains("zaf login save")),
            "{:?}",
            found.lines()
        );
    }
}

/// The report's container lines.
fn container_lines(report: &Report) -> Vec<String> {
    report
        .lines()
        .into_iter()
        .filter(|line| line.starts_with("container"))
        .collect()
}

/// With what is left of container mode built (D75), doctor no longer warns that it is not
/// ready, on any host.
#[test]
fn doctor_drops_the_not_ready_warning() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = with_container();
    let runtime = FakeContainerRuntime::default();
    runtime.add_image(&ImageRef::from(IMAGE), Inside::BOTH);

    for os in ["linux", MACOS] {
        let lines = report(dir.path(), &manifest, &runtime, os).lines();
        assert!(
            !lines
                .iter()
                .any(|line| line.contains("not ready") || line.starts_with("container mode:")),
            "{os}: {lines:?}"
        );
    }
}

#[test]
fn doctor_checks_the_container_image() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = with_container();
    let image = ImageRef::from(IMAGE);
    let runtime = FakeContainerRuntime::default();
    let base = doctor(dir.path(), None, &manifest, &FakeCommands::new());

    // Everything usable: a line each, none failing, and the report as it was without them.
    runtime.add_image(&image, Inside::BOTH);
    let usable = report(dir.path(), &manifest, &runtime, "linux");
    assert_eq!(
        container_lines(&usable),
        [
            "container runtime: ok (podman)",
            "container rootless: ok",
            &format!("container image: ok ({IMAGE})"),
            &format!("container claude: ok ({IMAGE})"),
            &format!("container zaf: ok ({IMAGE})"),
        ]
    );
    assert!(
        usable
            .container
            .as_ref()
            .is_some_and(ContainerCheck::passed)
    );
    assert_eq!(usable.passed(), base.passed());

    // A rootful runtime warns and fails nothing.
    runtime.run_rootful();
    let rootful = report(dir.path(), &manifest, &runtime, "linux");
    assert!(
        container_lines(&rootful).contains(
            &"container rootless: no, the runtime runs rootful (warning): \
              code that escapes the container is root on the host"
                .to_owned()
        ),
        "{:?}",
        rootful.lines()
    );
    assert_eq!(rootful.passed(), base.passed());

    // A tool that fails inside the image fails the report.
    runtime.add_image(
        &image,
        Inside {
            claude: true,
            zaf: false,
        },
    );
    let no_zaf = report(dir.path(), &manifest, &runtime, "linux");
    assert!(
        container_lines(&no_zaf).contains(&format!(
            "container zaf: `zaf --version` failed inside {IMAGE}"
        )),
        "{:?}",
        no_zaf.lines()
    );
    assert!(!no_zaf.passed());
    assert_eq!(
        no_zaf.lines()[0],
        format!("container zaf: `zaf --version` failed inside {IMAGE}"),
        "a failing line comes first"
    );
    runtime.add_image(
        &image,
        Inside {
            claude: false,
            zaf: true,
        },
    );
    let no_claude = report(dir.path(), &manifest, &runtime, "linux");
    assert!(!no_claude.passed());
    assert!(container_lines(&no_claude).contains(&format!(
        "container claude: `claude --version` failed inside {IMAGE}"
    )));

    // A missing image fails, and nothing is run inside it.
    let other = manifest_with("[container]\nruntime = \"docker\"\nimage = \"example/other:2\"\n");
    let missing = report(dir.path(), &other, &runtime, "linux");
    assert_eq!(
        container_lines(&missing),
        [
            "container image not found: example/other:2",
            "container runtime: ok (docker)",
            "container rootless: no, the runtime runs rootful (warning): \
             code that escapes the container is root on the host",
            "container claude: not checked (no image)",
            "container zaf: not checked (no image)",
        ]
    );
    assert!(!missing.passed());

    // A missing runtime fails, and nothing else is asked of it.
    runtime.remove_runtime();
    let no_runtime = report(dir.path(), &manifest, &runtime, "linux");
    assert_eq!(
        container_lines(&no_runtime),
        [
            "container runtime podman: missing or not answering",
            "container rootless: not checked (no runtime)",
            "container image: not checked (no runtime)",
            "container claude: not checked (no runtime)",
            "container zaf: not checked (no runtime)",
        ]
    );
    assert!(!no_runtime.passed());

    // Without [container], no container line.
    let plain = manifest_with("");
    let none = report(dir.path(), &plain, &runtime, "linux");
    assert_eq!(none.container, None);
    assert!(container_lines(&none).is_empty(), "{:?}", none.lines());
}

#[test]
fn doctor_names_macos_unsupported_for_containers() {
    let dir = tempfile::tempdir().expect("temp dir");
    let manifest = with_container();
    let runtime = FakeContainerRuntime::default();
    runtime.add_image(&ImageRef::from(IMAGE), Inside::BOTH);

    let mac = report(dir.path(), &manifest, &runtime, MACOS);
    assert_eq!(
        container_lines(&mac),
        ["container: unsupported on macos for now: the zaf binary mounted inside must be Linux's"]
    );
    assert!(!mac.passed());
    let check = mac.container.expect("a container check");
    assert_eq!(check.probes, None, "a macOS host is not probed");
    assert_eq!(check.unsupported_os.as_deref(), Some(MACOS));

    let linux = report(dir.path(), &manifest, &runtime, "linux");
    assert!(
        !container_lines(&linux)
            .iter()
            .any(|line| line.contains("unsupported"))
    );
}
