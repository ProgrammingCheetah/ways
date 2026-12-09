//! Fast's brief (`zaf/assets/spawn/fast-brief.md`, 0.6.3 D64) asks for one measure first, with
//! numbers before and after, keeps behaviour unchanged, and has its findings tagged `[fast]` and
//! posted with `--phase fast`; the `fast` action posts them that way.

use std::path::Path;

fn flat(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn fast_brief_asks_for_a_measure() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let brief = flat(&crate_dir.join("assets/spawn/fast-brief.md"));
    for needle in [
        "Pick **one measure** before you change anything",
        "a benchmark or a timing",
        "the **number before**",
        "the **number after**",
        "A change with no number before and after is not a finding.",
        "Behaviour must not change",
        "The task's tests pass after your change",
        "tagged `[fast]`",
        "`--phase fast`",
    ] {
        assert!(brief.contains(needle), "Fast's brief lacks: {needle}");
    }

    let pack = crate_dir.join("../plugins/teams/actions/fast");
    if !pack.is_file() {
        return;
    }
    let action = flat(&pack);
    assert!(
        action.contains("zaf board review \"$task\" --phase fast"),
        "the fast action posts its review with --phase fast"
    );
    assert!(
        action.contains("zaf launch fast --dir"),
        "the fast action starts the `fast` role through zaf's launcher"
    );
}
