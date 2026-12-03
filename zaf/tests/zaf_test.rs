//! `zaf test <name>` (release 0.6.1, D11): the built binary runs the one test the `[gate] tests`
//! line names, in the caller's directory, with the gate's environment, so no token reaches it.

mod common;

use std::fs;

use common::{Project, outcome};

/// A project whose board and forge read their tokens from `BOARD_TOKEN` and `FORGE_TOKEN`, and
/// whose `[gate] tests` line prints the name, where it ran and the tokens it sees, then fails
/// for the name `failing`.
const MANIFEST: &str = r#"[project]
name = "bookshelf"

[board]
kind = "github-issues"
repo = "example/b"
token_env = "BOARD_TOKEN"

[forge]
kind = "github"
repo = "example/b"
token_env = "FORGE_TOKEN"

[gate]
full = "true"
tests = 'echo "ran {name} in $(pwd) board=${BOARD_TOKEN-none} forge=${FORGE_TOKEN-none}"; test {name} != failing'
"#;

/// A project whose verbs have made the zaf home already, so no notice reaches a run.
fn project(manifest: &str) -> Project {
    let project = Project::new(manifest);
    let (code, stdout, stderr) = outcome(&project.zaf(&["do"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    project
}

#[test]
fn zaf_test_runs_one_named_test() {
    let bookshelf = project(MANIFEST);
    let workspace = bookshelf.root.join("workspace");
    fs::create_dir_all(&workspace).expect("workspace");
    let workspace = workspace.canonicalize().expect("canonical");

    // It passes: its output is printed, and it ran in the caller's directory.
    let (code, stdout, stderr) = outcome(&bookshelf.zaf_in(&workspace, &["test", "passing"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(
        stdout.starts_with(&format!("ran passing in {} ", workspace.display())),
        "{stdout}"
    );

    // It fails: exit 1, its output still printed.
    let (code, stdout, stderr) = outcome(&bookshelf.zaf_in(&workspace, &["test", "failing"]));
    assert_eq!(code, 1, "{stdout}{stderr}");
    assert!(stdout.starts_with("ran failing in "), "{stdout}");
    assert!(stderr.contains("failing failed"), "{stderr}");

    // The name is one shell word, single-quoted (the line's echo prints the quotes, being inside
    // double quotes): nothing in it runs.
    let (code, stdout, stderr) =
        outcome(&bookshelf.zaf_in(&workspace, &["test", "x; touch pwned"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.starts_with("ran 'x; touch pwned' in "), "{stdout}");
    assert!(
        !workspace.join("pwned").exists(),
        "the name ran as a command"
    );

    // An empty name, and one holding a line break, are refused and run nothing.
    for name in ["", "one\ntwo"] {
        let (code, stdout, stderr) = outcome(&bookshelf.zaf_in(&workspace, &["test", name]));
        assert_eq!(code, 1, "{name:?}: {stdout}{stderr}");
        assert_eq!(stdout, "", "{name:?}");
        assert!(
            stderr.contains("zaf test: rejected: a test's name"),
            "{stderr}"
        );
    }

    // A project with no `[gate] tests` line is refused, saying why.
    let bare = project(
        "[project]\nname = \"bookshelf\"\n\
         [board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n\
         [gate]\nfull = \"true\"\n",
    );
    let (code, stdout, stderr) = outcome(&bare.zaf(&["test", "passing"]));
    assert_eq!(code, 1, "{stdout}{stderr}");
    assert_eq!(stdout, "");
    assert!(
        stderr.contains("the project declares no `[gate] tests` line"),
        "{stderr}"
    );
}

#[test]
fn zaf_test_env_holds_no_token() {
    let mut project = project(MANIFEST);
    project.env("BOARD_TOKEN", "board-secret");
    project.env("FORGE_TOKEN", "forge-secret");
    let (code, stdout, stderr) = outcome(&project.zaf(&["test", "passing"]));
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(
        stdout.trim_end().ends_with("board=none forge=none"),
        "a token reached the test: {stdout}"
    );
    assert!(!stdout.contains("secret"), "{stdout}");

    // Neither `[env]` nor `[environment.gate]` brings one back.
    for extra in [
        "[env]\nBOARD_TOKEN = \"again\"\n",
        "[environment.gate]\nclean = true\nkeep = [\"PATH\", \"BOARD_TOKEN\"]\n\
         set = { FORGE_TOKEN = \"again\" }\n",
    ] {
        fs::write(project.root.join(".zaf.toml"), format!("{MANIFEST}{extra}")).expect("manifest");
        let (code, stdout, stderr) = outcome(&project.zaf(&["test", "passing"]));
        assert_eq!(code, 0, "{extra}: {stdout}{stderr}");
        assert!(
            stdout.trim_end().ends_with("board=none forge=none"),
            "a token reached the test with {extra:?}: {stdout}"
        );
    }
}
