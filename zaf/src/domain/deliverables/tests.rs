use super::*;

const UNDERSTANDING: &str = r#"# Understanding

## What I understood

- **DL9.** Not a Deliverable: outside the section.

## Deliverables

- **DL1.** A release begins with what you want.
- **DL2.**   The objectives come from it.
Some prose between them.
- **DL3.** A screen that shows the flags. (dropped)
- **DLx.** Not an id.

## Changes

- **DL4.** Not a Deliverable either.
"#;

fn ids(found: &[Deliverable]) -> Vec<&str> {
    found.iter().map(|d| d.id.as_str()).collect()
}

#[test]
fn deliverables_reads_each_id_and_its_words() {
    let found = deliverables(UNDERSTANDING);
    assert_eq!(ids(&found), ["DL1", "DL2", "DL3"]);
    assert_eq!(found[0].words, "A release begins with what you want.");
    assert_eq!(found[1].words, "The objectives come from it.");
    assert!(!found[0].dropped && !found[1].dropped);
}

#[test]
fn deliverables_reads_a_dropped_one() {
    let found = deliverables(UNDERSTANDING);
    assert_eq!(found[2].id.as_str(), "DL3");
    assert!(found[2].dropped);
    assert_eq!(found[2].words, "A screen that shows the flags.");

    let leading = deliverables("## Deliverables\n- **DL7.** (dropped) Gone.\n");
    assert!(leading[0].dropped);
    assert_eq!(leading[0].words, "Gone.");
}

#[test]
fn deliverables_reads_none_without_the_section() {
    assert!(deliverables("# Understanding\n\n- **DL1.** Loose.\n").is_empty());
}

#[test]
fn unclear_lines_reads_each_flag_with_its_deliverable() {
    let design = r#"# Design

Unclear: DL2: whether "from it" means every objective.
  Unclear: DL10:   which screen.
Not a flag: Unclear: DL3: mid-line.
Unclear: DLx: not an id.
Unclear DL4: no colon.
"#;
    let flags = unclear_lines(design);
    let flags: Vec<(&str, &str)> = flags
        .iter()
        .map(|(id, why)| (id.as_str(), why.as_str()))
        .collect();
    assert_eq!(
        flags,
        [
            ("DL2", r#"whether "from it" means every objective."#),
            ("DL10", "which screen."),
        ]
    );
}

#[test]
fn shape_faults_names_a_deliverable_line_written_another_way() {
    let understanding = "## Deliverables\n\n- **DL1.** See the build.\n- **DL2**: stop it.\n* **DL3.** Start it.\n\nDL1 came first.\n";
    assert_eq!(
        shape_faults(understanding),
        [
            "the line of DL2 is not written `- **DL2.** <words>`",
            "the line of DL3 is not written `- **DL3.** <words>`",
        ]
    );
}

#[test]
fn trace_faults_leaves_the_rows_of_earlier_rounds_unread() {
    let held = deliverables("## Deliverables\n\n- **DL1.** See the build.\n");
    let objectives = "## Objectives\n\n| O1 | See it | DL1 |\n\n## Earlier rounds\n\n### Round 1 (signed 2026-11-01)\n\n| O1 | See it |\n| O2 | Gone | DL9 |\n";
    assert!(trace_faults(&held, objectives, RowKind::Objective).is_empty());
}
