//! zaf's chair memory note (`zaf/memory/domain/chair.md`) records that phase sessions run in their
//! own window from 0.6.4, as a named reversal of 0.5.3's goal (0.6.4 objectives Q1), with the pane
//! as the fallback.

mod memory_chair {
    use std::fs;
    use std::path::Path;

    fn note() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("memory/domain/chair.md");
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("the chair memory note: {e}"))
    }

    #[test]
    fn chair_note_records_the_outside_window() {
        let note = note();
        let section = note
            .split("## The outside window (0.6.4)")
            .nth(1)
            .expect("the chair note has no section on the outside window")
            .split("\n## ")
            .next()
            .unwrap_or_default();
        for words in [
            "their own terminal window",
            "named reversal of 0.5.3's goal",
            "objectives Q1",
            "The pane is the fallback",
            "says why",
            "`window-open`",
        ] {
            assert!(
                section.contains(words),
                "the chair note's outside-window section does not say `{words}`"
            );
        }
    }
}
