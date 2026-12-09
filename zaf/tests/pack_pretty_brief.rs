//! Pretty's brief (`zaf/assets/spawn/pretty-brief.md`, 0.6.3 D62) tells Pretty what it reads, to
//! write `review.md` in the review format, to fix and commit, and to run `test`; `zaf brief
//! --phase pretty` puts the diff, the division page and the papers in its pack.

use std::path::Path;

fn flat(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn pretty_brief_carries_the_diff_the_division_page_and_the_papers() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let brief = flat(&crate_dir.join("assets/spawn/pretty-brief.md"));
    for needle in [
        "`## Diff` section names",
        "`## Division page` section",
        "`## Release papers`",
        "to the file the prompt names: `.zaf/review.md` in the workspace",
        "never commit it",
        "- [<principle>] <file>:<line>: <what is wrong> — fixed",
        "— asked #<question>",
        "commit it",
        "`test` tool",
    ] {
        assert!(brief.contains(needle), "Pretty's brief lacks: {needle}");
    }
}
