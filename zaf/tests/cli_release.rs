//! `zaf release new|label|number|to-label` as the built binary runs them, on a project whose
//! board and forge are the fake `gh`.

mod common;

use std::fs;
use std::path::PathBuf;

use common::{Project, outcome};
use zaf::app::spawn::runs;
use zaf::app::spawn::tick::PlannedLaunch;
use zaf::domain::{BodyHash, Instance, InstanceNumber, ReleaseId, RoleName, TicketBody, TicketId};

const MANIFEST: &str = "[project]\nname = \"example\"\n\n\
    [board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n\
    [forge]\nkind = \"github\"\nrepo = \"example/tracker\"\n\n\
    [release]\ntag = \"v{version}\"\n\n\
    [vcs]\nkind = \"git\"\n";

const KEY: &str = "01a3185c-5000-7bab-abab-abababababab";

/// A project whose open epics are `epics` and whose remote has no integration branch.
fn project(epics: &[serde_json::Value]) -> Project {
    let mut project = Project::new(MANIFEST);
    // The released versions are its tags, of which it has none.
    common::run(&project.root, "git", &["init", "-q"]);
    project
        .on_first(
            "issue list --label epic *",
            &serde_json::json!(epics).to_string(),
        )
        .fail_on("api repos/example/tracker/branches/*", "gh: HTTP 404")
        .on("*", "[]");
    project
}

/// A signed epic of the release `key`.
fn signed_epic(key: &str) -> serde_json::Value {
    let body = format!("Release: {key}\n\nAn epic.");
    let hash = BodyHash::of(&TicketBody::from(body.as_str()));
    let comment = format!(
        "<!-- zaf:signature sha256={} at=2026-11-01T00:00:00Z -->\nSigned.",
        hash.as_str()
    );
    serde_json::json!({
        "number": 1,
        "title": "An epic",
        "body": body,
        "labels": [{"name": "epic"}],
        "comments": [{
            "body": comment,
            "createdAt": "2026-11-01T00:00:00Z",
            "author": {"login": common::OWN_LOGIN},
        }],
    })
}

fn releases(project: &Project) -> PathBuf {
    project.root.join(".teams/releases")
}

/// A release folder with a paper, and `file` as its `release.toml` when given.
fn add(project: &Project, key: &str, file: Option<&str>) {
    let folder = releases(project).join(key);
    fs::create_dir_all(&folder).expect("a release folder");
    fs::write(folder.join("design.md"), "a design").expect("a paper");
    if let Some(file) = file {
        fs::write(folder.join("release.toml"), file).expect("the release file");
    }
}

fn names(project: &Project) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(releases(project))
        .expect("the releases")
        .map(|entry| entry.expect("an entry").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn release_file(project: &Project, key: &str) -> String {
    fs::read_to_string(releases(project).join(key).join("release.toml")).expect("the file")
}

/// Runs `zaf release <args>` with a terminal on stdin.
fn release(project: &Project, args: &[&str]) -> (i32, String, String) {
    let mut all = vec!["release"];
    all.extend(args);
    outcome(&project.zaf_with_terminal_stdin(&all))
}

#[test]
fn release_verbs_are_refused_inside_an_instance() {
    let project = project(&[]);
    add(&project, "0.7.0", None);
    // This test's process is a running launch, so every run it starts is inside an instance.
    let me = zaf::adapters::process::holder_of(std::process::id()).expect("this process");
    let launch = PlannedLaunch {
        instance: Instance {
            role: RoleName::from("team"),
            epic: TicketId::from(10_u64),
            number: InstanceNumber::from(3_u32),
        },
    };
    let state = project.root.join(".zaf");
    runs::reserve(&state, &launch, &me, "2026-11-09T08:00:00Z").expect("reserves");

    let calls: [&[&str]; 4] = [
        &["new"],
        &["label", "0.7.0", "Steadier build"],
        &["number", "0.7.0", "0.8.0"],
        &[
            "to-label",
            "0.7.0",
            "Steadier build",
            "--made",
            "2026-11-17T00:00:00Z",
        ],
    ];
    for args in calls {
        let (code, stdout, stderr) = release(&project, args);
        assert_eq!(code, 1, "{args:?}: {stdout}{stderr}");
        assert!(
            stderr.contains("refused inside team instance 3 on #10"),
            "{args:?}: {stderr}"
        );
        assert_eq!(stdout, "", "{args:?}");
    }
    assert_eq!(names(&project), ["0.7.0"]);
    assert!(!releases(&project).join("0.7.0/release.toml").exists());
}

#[test]
fn release_new_prints_the_key_from_a_terminal() {
    let project = project(&[]);

    let (code, stdout, stderr) = release(&project, &["new"]);
    assert_eq!(code, 0, "{stderr}");
    let key = stdout.trim_end().to_owned();
    assert!(ReleaseId::parse(&key).is_some(), "{stdout}");
    assert_eq!(names(&project), [key.as_str()]);

    let (code, again, stderr) = release(&project, &["new"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(again, stdout);
    assert_eq!(names(&project), [key.as_str()]);
}

#[test]
fn release_label_renames_from_a_terminal() {
    let project = project(&[]);
    add(&project, KEY, Some("label = \"Steadier build\"\n"));

    let (code, stdout, stderr) = release(&project, &["label", KEY, "Through the night"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(stdout, "Through the night\n");
    assert_eq!(
        release_file(&project, KEY),
        "label = \"Through the night\"\n"
    );

    let (code, _, stderr) = release(&project, &["label", KEY, "New Release"]);
    assert_eq!(code, 1, "{stderr}");
    let (code, _, stderr) = release(&project, &["label", "Nothing", "A label"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("no release is called Nothing"), "{stderr}");
}

#[test]
fn release_number_gives_the_number_from_a_terminal() {
    let project = project(&[signed_epic(KEY)]);
    add(&project, "0.6.6", None);
    add(&project, KEY, Some("label = \"Steadier build\"\n"));

    let (code, _, stderr) = release(&project, &["number", "Steadier build", "0.6"]);
    assert_eq!(code, 1, "{stderr}");

    // With none typed, the next patch.
    let (code, stdout, stderr) = release(&project, &["number", "Steadier build"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(stdout, "0.6.7 Steadier build\n");
    assert!(release_file(&project, KEY).contains("number = \"0.6.7\""));

    let (code, _, stderr) = release(&project, &["number", KEY, "0.9.0"]);
    assert_eq!(code, 1, "{stderr}");
}

#[test]
fn release_to_label_runs_the_conversion() {
    let project = project(&[]);
    add(&project, "0.7.0", None);

    let made = "2026-11-17T00:00:00Z";
    let args = ["to-label", "0.7.0", "zaf for work", "--made", made];
    let (code, stdout, stderr) = release(&project, &args);
    assert_eq!(code, 0, "{stderr}");
    let key = stdout.trim_end();
    let id = ReleaseId::parse(key).expect("an ID");
    assert_eq!(id.made(), humantime::parse_rfc3339(made).expect("the time"));
    assert_eq!(names(&project), [key]);
    let file = release_file(&project, key);
    assert!(file.contains("label = \"zaf for work\""), "{file}");
    assert!(file.contains("was = \"0.7.0\""), "{file}");
}
