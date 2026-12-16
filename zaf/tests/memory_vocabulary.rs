//! zaf's Vocabulary memory note (`zaf/memory/domain/vocabulary.md`) defines the terms of the plan
//! graph and the four words for how its nodes relate, and names each concept 0.6.1, 0.6.2 and 0.6.3
//! add; the MCP note (`zaf/memory/domain/the-mcp.md`) names 0.6.2's two policy rows.

mod memory_vocabulary {
    use std::fs;
    use std::path::Path;

    const TERMS: [&str; 14] = [
        "Plan",
        "Node",
        "Behaviour",
        "Name",
        "Area",
        "Interface task",
        "Turn",
        "Kept wait",
        "Chain",
        "Width",
        "Critical path",
        "Plan record",
        "Filing mark",
        "Re-plan",
    ];

    const RELATION_WORDS: [&str; 4] = ["needs", "implements", "turn", "waits on"];

    /// The concepts 0.6.1 adds (its design's E9), each with the design page it comes from.
    const ISOLATED_TERMS: [(&str, &str); 7] = [
        ("Isolated mode", "0.6.1 D1"),
        ("Board on disk", "0.6.1 D4"),
        ("Local forge", "0.6.1 D5"),
        ("Local CI", "0.6.1 D6"),
        ("Broker", "0.6.1 D10"),
        ("Stopped build", "0.6.1 D14"),
        ("zaf clean", "0.6.1 D15"),
    ];

    /// The concepts 0.6.2 adds (its design's E6 part 2), each with the design page it comes from.
    const BOOKKEEPER_TERMS: [(&str, &str); 4] = [
        ("Bookkeeper", "0.6.2 D1"),
        ("Batch", "0.6.2 D2"),
        ("Answer set", "0.6.2 D6"),
        ("Escalation", "0.6.2 D13"),
    ];

    /// The terms 0.6.3 adds (its design's E14), each with the design page it comes from.
    const STRATEGY_TERMS: [(&str, &str); 7] = [
        ("Strategy", "0.6.3 D60"),
        ("Work", "0.6.3 D61"),
        ("Pretty", "0.6.3 D62"),
        ("Fast", "0.6.3 D64"),
        ("publish", "0.6.3 D61"),
        ("Gate pass", "0.6.3 D76"),
        ("zaf's login", "0.6.3 D56"),
    ];

    /// The terms 0.6.4 adds (its design's E5 part 3), each with the design page it comes from.
    const UNDERSTANDING_TERMS: [(&str, &str); 5] = [
        ("Understanding", "0.6.4 D1"),
        ("Deliverable", "0.6.4 D8"),
        ("DL<n>", "0.6.4 D8"),
        ("Flag line", "0.6.4 D13"),
        ("Stale document", "0.6.4 D14"),
    ];

    #[test]
    fn vocabulary_note_names_understanding_and_deliverable() {
        let note = note();
        for (term, source) in UNDERSTANDING_TERMS {
            let line = defined(&note, term);
            assert!(
                line.contains(source),
                "the term `{term}` does not name where it comes from (`{source}`): {line}"
            );
        }
        let deliverable = defined(&note, "Deliverable");
        assert!(
            deliverable.contains("Not the `deliver` action"),
            "the Deliverable is not told apart from the `deliver` action: {deliverable}"
        );
        let flag = defined(&note, "Flag line");
        assert!(
            flag.contains("`Unclear: DL<n>: <why>`"),
            "the flag line's shape is not given: {flag}"
        );
    }

    fn note() -> String {
        memory_note("domain/vocabulary.md")
    }

    fn memory_note(name: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("memory")
            .join(name);
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("the memory note {name}: {e}"))
    }

    #[test]
    fn memory_vocabulary_names_the_bookkeeper() {
        let note = note();
        for (term, source) in BOOKKEEPER_TERMS {
            let line = defined(&note, term);
            assert!(
                line.contains(source),
                "the term `{term}` does not name where it comes from (`{source}`): {line}"
            );
        }
        let answer_set = defined(&note, "Answer set");
        assert!(
            answer_set.contains("not the keeper's answer"),
            "the answer set is not told apart from the keeper's answer: {answer_set}"
        );
        let engineer = defined(&note, "Engineer");
        assert!(
            engineer.contains("Signs epics and rules what the Bookkeeper escalates"),
            "the Engineer's row does not say they rule what the Bookkeeper escalates: {engineer}"
        );

        let mcp = memory_note("domain/the-mcp.md");
        for row in [
            "The Bookkeeper rules or escalates through `bookkeeper file`.",
            "Only the Bookkeeper files an answer set; rule with `board ruling` in your own terminal, or in zaf's chair.",
        ] {
            assert!(
                mcp.contains(row),
                "the MCP note does not name the policy row refusing with: {row}"
            );
        }
    }

    fn defined<'a>(note: &'a str, term: &str) -> &'a str {
        let row = format!("| **{term}** | ");
        let line = note
            .lines()
            .find(|l| l.starts_with(&row))
            .unwrap_or_else(|| panic!("no table row defines the term `{term}`"));
        assert!(
            line.len() > row.len() + 20,
            "the term `{term}` has no real definition: {line}"
        );
        line
    }

    #[test]
    fn memory_vocabulary_names_isolated_mode() {
        let note = note();
        for (term, source) in ISOLATED_TERMS {
            let line = defined(&note, term);
            assert!(
                line.contains(source),
                "the term `{term}` does not name where it comes from (`{source}`): {line}"
            );
        }
    }

    #[test]
    fn memory_vocabulary_names_strategy_pretty_and_gate_pass() {
        let note = note();
        for (term, source) in STRATEGY_TERMS {
            let line = defined(&note, term);
            assert!(
                line.contains(source),
                "the term `{term}` does not name where it comes from (`{source}`): {line}"
            );
        }
    }

    #[test]
    fn vocabulary_note_names_the_version_states() {
        let note = note();
        for (term, words) in [
            ("Active", vec!["0.6.5 D27"]),
            ("Archived", vec!["versions.toml", "0.6.5 D27", "D29"]),
            ("Current version", vec!["current-version", "lowest active"]),
            ("Behaviour wait", vec!["Needs behaviour:", "0.6.5 D10"]),
            ("Ready to Sign", vec!["Waiting on You", "0.6.5 D49"]),
        ] {
            let line = defined(&note, term);
            for w in words {
                assert!(
                    line.contains(w),
                    "the term `{term}` does not say `{w}`: {line}"
                );
            }
        }
    }

    #[test]
    fn vocabulary_names_every_plan_term() {
        let note = note();

        for term in TERMS {
            defined(&note, term);
        }
        for word in RELATION_WORDS {
            let row = format!("| **{word}** | ");
            assert!(
                note.lines().any(|l| l.starts_with(&row)),
                "no table row defines the relationship word `{word}`"
            );
        }
    }
}
