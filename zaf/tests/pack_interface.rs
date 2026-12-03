//! The interface page gives a row to every verb of the `plan` tool (I9), and its `board file`
//! row says the verb is refused under an epic with a plan. It gives a row to every verb 0.6.1
//! adds (I7). The page is pasted unchanged into the
//! six role files (`pack_briefs.rs` holds that). Its line on the environment names the refusal
//! of a session with `ZAF_INSTANCE` and no launch key (#1704).

use std::path::Path;

fn page() -> String {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(crate_dir.join("assets/interface.md"))
        .expect("the interface page reads")
}

fn row<'a>(page: &'a str, start: &str) -> &'a str {
    page.lines()
        .find(|line| line.starts_with(start))
        .unwrap_or_else(|| panic!("the page has no row starting {start}"))
}

#[test]
fn interface_page_lists_every_plan_verb() {
    let page = page();
    for (verb, needle) in [
        ("check", "`plan` `[\"check\", \"<epic>\"]`"),
        ("file", "`plan` `[\"file\", \"<epic>\"]`"),
        ("show", "`plan` `[\"show\", \"<epic>\"]`"),
        ("verify", "`plan` `[\"verify\", \"<epic>\"]`"),
    ] {
        let line = row(&page, &format!("| {needle}"));
        assert!(!line.is_empty(), "plan {verb} has no row");
    }
    assert!(
        row(&page, "| `plan` `[\"file\"").contains("empty `stdin` finishes an interrupted filing"),
        "the plan file row must say empty stdin finishes an interrupted filing"
    );
    assert!(
        row(&page, "| `plan` `[\"show\"").contains("`--before`"),
        "the plan show row must name --before"
    );
    assert!(
        row(&page, "| `board` `[\"file\"").contains("refused under an epic with a plan"),
        "the board file row must say it is refused under an epic with a plan"
    );
}

/// One row for each new verb of 0.6.1's I7, and none for `spawn start`, which is not new
/// (#1603). A verb refused to instances says so in its row, naming whose it is.
#[test]
fn interface_page_lists_the_0_6_1_verbs() {
    let page = page();
    for (needle, whose) in [
        (
            "`spawn` `[\"stop\"]`,",
            Some("refused to instances; the Engineer's"),
        ),
        (
            "`setup` `[\"--isolated\", \"<checkout>\"",
            Some("refused to instances; the Engineer's"),
        ),
        (
            "`launch` `[\"<role>\", \"--dir\", \"<path>\", \"--prompt\", \"<text>\"]`",
            Some("refused to instances; zaf's own"),
        ),
        (
            "`clean` `[\"<task>\"]`",
            Some("refused to instances; zaf's own"),
        ),
        ("`test` `[\"<name>\"]`", None),
    ] {
        let line = row(&page, &format!("| {needle}"));
        match whose {
            Some(whose) => assert!(line.contains(whose), "the row of {needle} must say {whose}"),
            None => assert!(
                !line.contains("refused to instances"),
                "the row of {needle} must not say it is refused"
            ),
        }
    }
    assert!(
        !page
            .lines()
            .any(|line| line.starts_with("| `spawn` `[\"start\"")),
        "spawn start is not new and has no row"
    );
}

/// The page's line on the environment tells a session by hand to leave `ZAF_INSTANCE` unset,
/// since `zaf mcp` refuses every call of one with `ZAF_INSTANCE` and no launch key (#1704).
#[test]
fn interface_page_names_the_keyless_refusal() {
    let page = page();
    let line = page
        .split("\n\n")
        .find(|paragraph| paragraph.starts_with("The environment the tools read"))
        .expect("the page has its paragraph on the environment")
        .replace('\n', " ");
    for needle in [
        "leave `ZAF_INSTANCE` unset",
        "`ZAF_INSTANCE` and no launch key is refused every call",
    ] {
        assert!(
            line.contains(needle),
            "the environment's line lacks {needle}"
        );
    }
    assert!(
        !line.contains("set them yourself"),
        "the page must not tell a session by hand to set ZAF_INSTANCE"
    );
}
