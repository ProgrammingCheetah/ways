//! The planning instance's standing brief has the planner hand its whole plan to the `plan`
//! tool: `check` until zaf no longer refuses it, then `file` (design D1, D2, D17, D28, D29).

use zaf::app::spawn::PLANNING_BRIEF;

#[test]
fn planning_brief_plans_through_the_plan_tool() {
    for needle in [
        r#"`["check", "<epic>"]`"#,
        r#"`["file", "<epic>"]`"#,
        "Task:",
        "Node:",
        "Writes",
        "Provides",
        "Needs",
        "New names:",
        "Drop:",
        "vocabulary",
    ] {
        assert!(
            PLANNING_BRIEF.contains(needle),
            "the planning brief lacks {needle}"
        );
    }
}

#[test]
fn planning_brief_names_no_blocked_by() {
    for needle in ["Blocked by", "--blocked", "board file", "gh issue close"] {
        assert!(
            !PLANNING_BRIEF.contains(needle),
            "the planning brief still holds {needle}"
        );
    }
}

#[test]
fn planning_brief_says_a_stand_in_returns_real_values() {
    let flat = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let agent_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../plugins/teams/agents/planning.md");
    let agent = std::fs::read_to_string(&agent_path).expect("the planning agent page");
    for (page, text) in [("brief", flat(PLANNING_BRIEF)), ("agent", flat(&agent))] {
        for needle in [
            "Lift only stand-ins",
            "A stand-in returns real values",
            "never write an empty body",
        ] {
            assert!(text.contains(needle), "the planning {page} lacks: {needle}");
        }
        assert!(
            !text.contains("does nothing yet"),
            "the planning {page} still asks for an empty stand-in"
        );
    }
}

#[test]
fn planning_brief_says_when_to_mark_a_behaviour_wait() {
    for needle in [
        "Needs behaviour:",
        "acceptance runs another task's behaviour",
        "not only its stand-in",
    ] {
        assert!(
            PLANNING_BRIEF.contains(needle),
            "the planning brief lacks {needle}"
        );
    }
}
