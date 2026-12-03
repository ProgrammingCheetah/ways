//! `[forge] pr_title` and `pr_body` (0.6.1 D17): templates over five names, read when the manifest
//! loads, and refused when they hold a name zaf cannot fill.

use super::{load, with};

const GITHUB: &str = "[forge]\nkind = \"github\"\nrepo = \"example/b\"\n";

#[test]
fn pr_templates_are_absent_by_default() {
    let forge = load(&with(GITHUB))
        .expect("a forge with no templates loads")
        .forge
        .expect("the section is read");
    assert_eq!((forge.pr_title, forge.pr_body), (None, None));
}

#[test]
fn pr_templates_read_every_known_name() {
    let forge = load(&with(&format!(
        "{GITHUB}pr_title = \"[{{epic}}] {{title}} #{{task}}\"\n\
         pr_body = \"{{body}}\\n\\nJIRA-7, {{version}}\"\n"
    )))
    .expect("templates over the known names load")
    .forge
    .expect("the section is read");
    let title = forge.pr_title.expect("the title template");
    assert_eq!(title.as_str(), "[{epic}] {title} #{task}");
    let body = forge.pr_body.expect("the body template");
    assert_eq!(body.as_str(), "{body}\n\nJIRA-7, {version}");
}

#[test]
fn pr_template_with_an_unknown_name_is_refused() {
    for key in ["pr_title", "pr_body"] {
        let message = load(&with(&format!(
            "{GITHUB}{key} = \"{{title}} {{ticket}}\"\n"
        )))
        .expect_err("an unknown name refuses the manifest")
        .to_string();
        assert!(
            message.contains("{ticket}") && message.contains("{version}"),
            "{key}: the error names the bad name and the ones zaf fills: {message}"
        );
    }
}

#[test]
fn pr_template_keeps_a_lone_brace_as_text() {
    let forge = load(&with(&format!("{GITHUB}pr_title = \"{{title}} {{\"\n")))
        .expect("a `{` with no `}` is text")
        .forge
        .expect("the section is read");
    assert_eq!(forge.pr_title.expect("a title").as_str(), "{title} {");
}
