//! `zaf check tree <commit> [--kind gate|forge]` (0.6.3 D79, #2182): says whether the commit's tree
//! has a recorded pass, through the record of passed trees alone.

mod common;

use std::path::Path;
use std::process::Command;

use common::{Project, outcome};
use zaf::app::local_ci::{forge_key, gate_key, record_pass};
use zaf::composition::Composition;
use zaf::ports::TreeId;

const MANIFEST: &str = "[project]\nname = \"example\"\n\n\
    [board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n\n\
    [forge]\nkind = \"github\"\nrepo = \"example/tracker\"\n\n\
    [vcs]\nkind = \"git\"\n\n\
    [gate]\nfull = \"true\"\nlight = \"true\"\n\n\
    # A clean gate environment: the key made here and the one `zaf` makes see the same one.\n\
    [environment.gate]\nclean = true\n\n\
    [phases]\nTask = [\"implement\", \"review\"]\n";

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=zaf test",
            "-c",
            "user.email=test@zaf.invalid",
        ])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A project that is a git repository with one commit; its commit's tree.
fn project() -> (Project, String) {
    let project = Project::new(MANIFEST);
    git(&project.root, &["init", "-q"]);
    git(&project.root, &["add", "-A"]);
    git(&project.root, &["commit", "-q", "-m", "one"]);
    let tree = git(&project.root, &["rev-parse", "HEAD^{tree}"]);
    (project, tree)
}

#[test]
fn check_tree_says_passed_at_tree() {
    let (project, tree) = project();
    let head = git(&project.root, &["rev-parse", "HEAD"]);
    let composition = Composition::load(&project.root).expect("loads");
    let state = composition.state_dir();
    let ask = |extra: &[&str]| {
        let mut args = vec!["check", "tree", head.as_str()];
        args.extend_from_slice(extra);
        outcome(&project.zaf(&args))
    };

    // Nothing recorded: exit 1, nothing printed, and not because the commit was unknown.
    let (code, stdout, stderr) = ask(&[]);
    assert_eq!((code, stdout.as_str()), (1, ""));
    assert!(!stderr.contains("not found"), "{stderr}");

    // A gate pass is the default kind, and a forge pass is not a gate pass.
    let key = gate_key(&composition, "", &TreeId::from(tree.as_str())).expect("key");
    record_pass(&state, &key).expect("recorded");
    let (code, stdout, stderr) = ask(&[]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(stdout.trim(), format!("passed at {tree}"));
    assert_eq!(ask(&["--kind", "gate"]).0, 0);
    assert_eq!(ask(&["--kind", "forge"]).0, 1);

    record_pass(&state, &forge_key(&TreeId::from(tree.as_str()), &[])).expect("recorded");
    let (code, stdout, _) = ask(&["--kind", "forge"]);
    assert_eq!(code, 0);
    assert_eq!(stdout.trim(), format!("passed at {tree}"));
}
