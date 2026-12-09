use std::path::PathBuf;

use super::*;
use crate::domain::{ContainerName, ImageRef, Mount, ProcessGroup, StopSignal, VolumeName};
use crate::fakes::{ContainerCall, FakeContainerRuntime};

fn spec() -> ContainerSpec {
    spec_at(PathBuf::from("/"))
}

/// The spec, mounting `host`, which must be there for the fake to take it.
fn spec_at(host: PathBuf) -> ContainerSpec {
    ContainerSpec {
        name: ContainerName::from("zaf-ways-0.6.1"),
        image: ImageRef::from("example/build:1"),
        mounts: vec![Mount {
            host,
            read_only: false,
            at: None,
        }],
        caches: vec![VolumeName::from("cargo")],
    }
}

#[test]
fn ensure_is_idempotent_by_name_and_replaces_a_mismatch() {
    let fake = FakeContainerRuntime::default();
    let port: &dyn ContainerRuntime = &fake;
    let first = port.ensure(&spec()).expect("ensure");
    assert_eq!(port.ensure(&spec()), Ok(first.clone()));
    assert_eq!(fake.running().len(), 1);

    let mut wider = spec();
    wider.mounts.push(Mount {
        host: PathBuf::from("/tmp"),
        read_only: false,
        at: None,
    });
    let left = fake.leave(&wider);
    fake.end(&first).expect("end");
    let replaced = port.ensure(&spec()).expect("ensure");
    assert_ne!(replaced, left);
    assert_eq!(fake.running(), [(spec(), replaced)]);
}

#[test]
fn exec_runs_with_only_the_given_env_and_end_is_quiet_when_gone() {
    let fake = FakeContainerRuntime::default();
    let port: &dyn ContainerRuntime = &fake;
    let id = port.ensure(&spec()).expect("ensure");
    let folder = tempfile::tempdir().expect("folder");
    let env = [("ZAF_ROLE".to_owned(), "programmer".to_owned())];
    let output = port
        .exec(&id, folder.path(), &env, &["env".to_owned()])
        .env("FORGEJO_TOKEN", "secret")
        .output()
        .expect("exec runs");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "ZAF_ROLE=programmer\n"
    );

    port.end(&id).expect("end");
    port.end(&id).expect("ending it again is quiet");
    assert!(fake.running().is_empty());
    assert_eq!(
        fake.calls(),
        [
            ContainerCall::Ensure(spec()),
            ContainerCall::Exec {
                id: id.clone(),
                dir: folder.path().to_owned(),
                env: env.to_vec(),
                argv: vec!["env".to_owned()],
            },
            ContainerCall::End(id.clone()),
            ContainerCall::End(id),
        ]
    );
}

#[test]
fn fake_exec_passes_secrets_by_name_only() {
    let fake = FakeContainerRuntime::default();
    let port: &dyn ContainerRuntime = &fake;
    let id = port.ensure(&spec()).expect("ensure");
    let folder = tempfile::tempdir().expect("folder");
    let env = [("API_KEY".to_owned(), "s3cret\nvalue".to_owned())];
    let mut command = port.exec(&id, folder.path(), &env, &["env".to_owned()]);
    assert!(
        command
            .get_args()
            .all(|word| !word.to_string_lossy().contains("s3cret")),
        "{command:?}"
    );
    let output = command
        .env("FORGEJO_TOKEN", "token")
        .output()
        .expect("exec runs");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "API_KEY=s3cret\nvalue\n"
    );
}

#[test]
fn fake_runtime_records_a_signal() {
    let fake = FakeContainerRuntime::default();
    let port: &dyn ContainerRuntime = &fake;
    let id = port.ensure(&spec()).expect("ensure");
    port.signal(&id, ProcessGroup(42), StopSignal::Term)
        .expect("signal");
    assert!(matches!(
        port.signal(&id, ProcessGroup(1), StopSignal::Kill),
        Err(PortError::Rejected(_))
    ));
    assert_eq!(
        fake.calls()[1..],
        [ContainerCall::Signal {
            id,
            group: ProcessGroup(42),
            sig: StopSignal::Term,
        }]
    );
}

#[test]
fn fake_runtime_refuses_a_missing_bind_source() {
    let folder = tempfile::tempdir().expect("folder");
    let missing = folder.path().join("not-made");
    let fake = FakeContainerRuntime::default();
    let port: &dyn ContainerRuntime = &fake;

    let refused = port.ensure(&spec_at(missing.clone()));

    assert!(
        matches!(&refused, Err(PortError::Backend(text)) if text.contains(&missing.display().to_string())),
        "{refused:?}"
    );
    assert!(fake.running().is_empty(), "nothing was run");

    std::fs::create_dir(&missing).expect("made");
    assert!(port.ensure(&spec_at(missing)).is_ok(), "there, it is taken");
}
