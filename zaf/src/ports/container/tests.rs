use std::path::PathBuf;

use super::*;
use crate::domain::{ContainerName, ImageRef, Mount, VolumeName};
use crate::fakes::{ContainerCall, FakeContainerRuntime};

fn spec() -> ContainerSpec {
    ContainerSpec {
        name: ContainerName::from("zaf-ways-0.6.1"),
        image: ImageRef::from("example/build:1"),
        mounts: vec![Mount {
            host: PathBuf::from("/work/.zaf/workspaces"),
            read_only: false,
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
        host: PathBuf::from("/work/.zaf"),
        read_only: false,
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
