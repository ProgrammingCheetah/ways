//! zaf's login spike note (`zaf/memory/decisions/login-spike.md`) holds one entry for each of the
//! four checks of 0.6.3's D55, each with its answer, and no token.

mod memory_decisions {
    use std::fs;
    use std::path::Path;

    fn note() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("memory/decisions/login-spike.md");
        fs::read_to_string(&path).expect("the login spike note")
    }

    #[test]
    fn memory_decisions_records_the_login_spike() {
        let note = note();
        let entries: Vec<&str> = note.lines().filter(|l| l.starts_with("- **")).collect();
        assert_eq!(entries.len(), 4, "the note has not one entry per check");

        for (lead, words) in [
            (
                "- **Does `claude -p` run",
                &["token", "`.credentials.json`"][..],
            ),
            (
                "- **Does the scrub keep",
                &["Bash", "hook", "MCP server"][..],
            ),
            (
                "- **Does the run write",
                &["wrote no `.credentials.json`"][..],
            ),
            (
                "- **Is `~/.claude/.credentials.json` unchanged",
                &["hash"][..],
            ),
        ] {
            let entry = entries
                .iter()
                .find(|l| l.starts_with(lead))
                .unwrap_or_else(|| panic!("the note has no entry `{lead}`"));
            assert!(entry.contains("** Yes"), "no answer: {entry}");
            for word in words {
                assert!(entry.contains(word), "the entry misses `{word}`: {entry}");
            }
        }

        // The prefix every Claude token starts with.
        assert!(!note.contains("sk-ant-"), "the note holds a token");
    }
}
