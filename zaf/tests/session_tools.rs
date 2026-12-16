//! The tools of a planning session answer from outside its box (0.6.5 D39): the process that
//! opened the session serves them, and a `zaf` typed in the session's shell is a thin client
//! that forwards to it. Through the built binary, with this test's process as the opener.

mod common;

use std::sync::Arc;

use common::{Project, outcome};
use zaf::app::begin::tools::{SESSION_BROKER_VAR, SESSION_KEY_VAR, serve_session};
use zaf::domain::ReleaseVersion;

const MANIFEST: &str = "[project]\nname = \"example\"\n\n\
    [board]\nkind = \"github-issues\"\nrepo = \"example/tracker\"\n";

#[test]
fn zaf_typed_in_the_sessions_shell_answers_from_outside() {
    let project = Project::new(MANIFEST);
    let composition = zaf::composition::Composition::load_with_home(&project.root, None)
        .expect("the project loads");
    zaf::app::mcp::install_checker(Arc::new(zaf::cli::mcp::Catalog::new(
        <zaf::cli::Cli as clap::CommandFactory>::command(),
    )));
    let tools = serve_session(&composition, &ReleaseVersion::from("0.6.5"), None)
        .expect("the session's tools are served");
    let vars = tools.vars();

    // The session's shell: the socket and key in its environment, and nothing else of zaf's.
    let mut typed = project.command_in(&project.root, &["board", "claim", "1"]);
    for (name, value) in &vars {
        typed.env(name, value);
    }
    let (code, stdout, stderr) = outcome(&typed.output().expect("zaf runs"));
    // The refusal is the served policy's: a client that ran the verb itself would not say it.
    assert_eq!(code, 1, "{stdout}{stderr}");
    assert!(
        stderr.contains("A planning session reads, files its own version's epic"),
        "{stderr}"
    );

    // A key the opener never gave is no session's.
    let mut forged = project.command_in(&project.root, &["board", "claim", "1"]);
    forged.env(SESSION_BROKER_VAR, tools.socket());
    forged.env(SESSION_KEY_VAR, "0".repeat(64));
    let (code, _, stderr) = outcome(&forged.output().expect("zaf runs"));
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("launch key is unknown"), "{stderr}");

    // Once the tools are dropped nothing answers: the client says so and runs nothing.
    let socket = tools.socket().to_path_buf();
    drop(tools);
    assert!(!socket.exists(), "the socket goes with the session");
    let mut after = project.command_in(&project.root, &["board", "claim", "1"]);
    for (name, value) in &vars {
        after.env(name, value);
    }
    let (code, stdout, stderr) = outcome(&after.output().expect("zaf runs"));
    assert_eq!(code, 2, "{stdout}{stderr}");
    assert!(stderr.contains("did not answer"), "{stderr}");
}
