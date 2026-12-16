//! The strict CI (0.6.5 D43, D44): a test that passes only on a retry fails the run, and the
//! test runner's version is pinned in the workflow.

use std::fs;
use std::path::PathBuf;

fn repo_file(path: &str) -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn ci_fails_on_a_test_that_passes_only_on_a_retry() {
    let settings = repo_file("zaf/.config/nextest.toml");
    let active: Vec<&str> = settings
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .collect();
    assert!(
        active.contains(&r#"flaky-result = "fail""#),
        "a pass on a retry must fail the run"
    );
    assert!(
        active
            .iter()
            .any(|l| l.starts_with("retries") && !l.ends_with("= 0")),
        "the retries stay, so the run can name the flaky test"
    );
    assert!(
        !settings.contains("does not fail the gate"),
        "the wrong comment, that a flaky pass does not fail, is gone"
    );
}

#[test]
fn ci_pins_the_test_runner() {
    let workflow = repo_file(".github/workflows/zaf.yml");
    let pinned = workflow.lines().any(|l| {
        l.trim().strip_prefix("NEXTEST_VERSION:").is_some_and(|v| {
            let parts: Vec<&str> = v.trim().split('.').collect();
            parts.len() == 3 && parts.iter().all(|p| p.parse::<u32>().is_ok())
        })
    });
    assert!(pinned, "the workflow names an exact nextest version");
    assert!(
        workflow.contains("tool: nextest@${{ env.NEXTEST_VERSION }}"),
        "the install step uses the pinned version"
    );
}
