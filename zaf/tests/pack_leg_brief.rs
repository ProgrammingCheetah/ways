//! A leg's brief (`zaf/assets/spawn/leg-brief.md`, D46) has the session work one ticket at a time
//! and stop rather than go on: after a question, after a `board` wait, and when its ticket ends.

use zaf::app::brief::LEG_BRIEF;

#[test]
fn leg_brief_says_one_ticket_at_a_time_and_how_to_stop() {
    let brief = LEG_BRIEF.split_whitespace().collect::<Vec<_>>().join(" ");
    for needle in [
        "**one ticket at a time**",
        "**raise the question, then stop**",
        r#"call the `board` tool, `args` `["wait", "<task>", "--on", "<name>"]`, **then stop**"#,
        "**Never start the next ticket**",
        "zaf commits and checks",
    ] {
        assert!(brief.contains(needle), "the leg's brief lacks: {needle}");
    }
}
