//! zaf's scheduler memory note (`zaf/memory/domain/scheduler.md`) takes a planned epic's waits from
//! the graph and keeps `Blocked by` lines for an epic with no plan, and says how the tick treats a
//! stopped build, the local CI's runs and the epic sweep.

mod memory_scheduler {
    use std::fs;
    use std::path::Path;

    fn note() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("memory/domain/scheduler.md");
        fs::read_to_string(&path).expect("the scheduler note")
    }

    fn entry<'a>(note: &'a str, lead: &str) -> &'a str {
        note.lines()
            .find(|l| l.starts_with(lead))
            .unwrap_or_else(|| panic!("the note has no entry `{lead}`"))
    }

    #[test]
    fn memory_scheduler_names_stop_local_ci_and_sweep() {
        let note = note();

        let stop = entry(&note, "- **A stopped build:**");
        assert!(
            stop.contains("build.stopped") && stop.contains("no tick runs"),
            "the note does not say no tick runs while the build is stopped: {stop}"
        );
        assert!(
            stop.contains("marked `stopped` does not count"),
            "the note does not say a stopped run does not count: {stop}"
        );

        let ci = entry(&note, "- **The local CI's runs:**");
        assert!(
            ci.contains("starts the gate") && ci.contains("integration branch"),
            "the note does not say the tick starts the local CI's gate runs: {ci}"
        );
        assert!(
            ci.contains("never starts twice for one head"),
            "the note does not say a run starts once per head: {ci}"
        );

        let sweep = entry(&note, "- **The epic sweep:**");
        assert!(
            sweep.contains("epic done") && sweep.contains("`zaf clean`"),
            "the note does not say a done epic's tasks are cleaned: {sweep}"
        );
        assert!(
            sweep.contains("never removes one"),
            "the note does not say an unrecorded folder is never removed: {sweep}"
        );
    }

    #[test]
    fn memory_scheduler_records_the_gate_reversal() {
        let note = note();

        let gate = entry(&note, "- **What lets a task merge");
        assert!(
            gate.contains("CI is the only gate") && gate.contains("reversed"),
            "the note does not name the CI-only gate's reversal: {gate}"
        );
        assert!(
            gate.contains("The reason:") && gate.contains("Pretty"),
            "the note does not give the reversal's reason: {gate}"
        );

        let planning = entry(&note, "- **Planning does not hold the tick");
        assert!(
            planning.contains("does not wait for planners") && planning.contains("detached"),
            "the note does not say the tick does not wait for planners: {planning}"
        );
    }

    #[test]
    fn scheduler_note_takes_waits_from_the_graph() {
        let note = note();

        let line = note
            .lines()
            .find(|l| l.starts_with("4. **Waiting on a ticket:**"))
            .expect("the note's Waiting on a ticket line");

        assert!(
            line.contains("plan record") && line.contains("graph"),
            "the note does not name the graph as the wait source of a planned epic: {line}"
        );
        assert!(
            line.contains("kept waits"),
            "the note does not say the graph's kept waits are the waits: {line}"
        );
        assert!(
            line.contains("no plan record keeps its `Blocked by` lines"),
            "the note does not keep `Blocked by` lines for an epic with no plan: {line}"
        );
    }
}
