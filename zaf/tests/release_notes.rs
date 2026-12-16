//! The 0.6.5 release notes (`.teams/releases/0.6.5/release-notes.md`) name `zaf profile init` as
//! what ends the last faulty update, the one 0.6.4's code runs (0.6.5 design, By hand 4; D19, D52).

mod release_notes {
    use std::fs;
    use std::path::Path;

    #[test]
    fn release_notes_name_profile_init_for_the_last_update() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../.teams/releases/0.6.5/release-notes.md");
        let notes =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("the 0.6.5 release notes: {e}"));
        for words in ["from 0.6.4", "old error", "`zaf profile init`"] {
            assert!(
                notes.contains(words),
                "the release notes do not say `{words}`"
            );
        }
    }
}
