//! zaf's Vocabulary memory note (`zaf/memory/domain/vocabulary.md`) defines the terms of the plan
//! graph and the four words for how its nodes relate, and names each concept 0.6.1 adds.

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

    fn note() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("memory/domain/vocabulary.md");
        fs::read_to_string(&path).expect("the Vocabulary note")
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
