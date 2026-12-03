//! The docs pages say what zaf does.

/// The actions page (docs/zaf-actions.md) explains how an epic is planned as a graph.
mod docs_plan {
    use std::fs;
    use std::path::Path;

    #[test]
    fn actions_doc_explains_the_plan() {
        let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/zaf-actions.md");
        let text = fs::read_to_string(&page).expect("the actions page is readable");
        for word in [
            "plan check",
            "plan file",
            "plan show",
            "plan verify",
            "Provides",
            "Needs",
            "Drop:",
        ] {
            assert!(
                text.contains(word),
                "docs/zaf-actions.md does not name `{word}`"
            );
        }
    }
}

/// The manifest section of the actions page describes every setting 0.6.1 adds; `[container]`'s
/// keys have a list and a test of their own (ruling #1550).
mod docs_manifest_settings {
    use std::fs;
    use std::path::Path;

    /// The settings 0.6.1's design names, each as `[section] key` (or the section alone where
    /// the design names only the section). A setting a later release adds is one more entry.
    /// `[forge] pr_body` is here by ruling #1549; no `[container]` key is, by ruling #1550.
    const SETTINGS: &[&str] = &[
        "[state] root",
        "[state] home",
        "[board] kind = \"local\"",
        "[board] login",
        "[board] trusted_logins",
        "[forge] kind = \"local\"",
        "[forge] workflows",
        "[forge] pr_title",
        "[forge] pr_body",
        "[forge] no_check",
        "[forge] keep",
        "[forge] ci_slots",
        "[isolated] source",
        "[isolated] base",
        "[isolated] branch",
        "[isolated] carry",
        "[branches]",
        "[vcs] program",
        "[vcs] retries",
        "[vcs] retry_wait_seconds",
        "[gate] full",
        "[gate] tests",
        "[environment.gate]",
        "[environment.actions]",
        "[environment.instances]",
        "[environment.instances] clean",
        "[environment.instances] keep",
        "[environment.instances] unset",
        "[environment.instances] set",
        "[profiles] home",
        "[profiles] home_links",
        "[profiles] deny",
        "[isolation] kind",
    ];

    /// The page's manifest section: from its `## <n>. The manifest` heading to the next
    /// top-level heading.
    fn manifest_section(page: &str) -> &str {
        let start = page
            .match_indices("\n## ")
            .find(|(at, _)| {
                page[at + 1..]
                    .lines()
                    .next()
                    .is_some_and(|line| line.ends_with("The manifest"))
            })
            .map(|(at, _)| at + 1)
            .expect("the actions page has a manifest section");
        let rest = &page[start..];
        let end = rest[1..].find("\n## ").map_or(rest.len(), |at| at + 1);
        &rest[..end]
    }

    #[test]
    fn docs_list_every_manifest_setting() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/zaf-actions.md");
        let page = fs::read_to_string(&path).expect("the actions page is readable");
        let section = manifest_section(&page);
        let missing: Vec<&str> = SETTINGS
            .iter()
            .copied()
            .filter(|setting| !section.contains(&format!("`{setting}")))
            .collect();
        assert!(
            missing.is_empty(),
            "the manifest section of docs/zaf-actions.md does not describe {missing:?}"
        );
        assert!(SETTINGS.contains(&"[forge] pr_body"));
        assert!(
            !SETTINGS
                .iter()
                .any(|setting| setting.starts_with("[container]"))
        );
    }

    /// The `[container]` keys D13 names, kept apart from [`SETTINGS`] so the check above holds
    /// whether or not containers are built (ruling #1550).
    const CONTAINER_SETTINGS: &[&str] = &[
        "[container] runtime",
        "[container] image",
        "[container] caches",
    ];

    /// The review of 0.6.1 moved what is left of container mode to 0.6.3 (#1848): where the page
    /// describes `[container]`, it says the sentence doctor warns with.
    #[test]
    fn docs_say_container_mode_is_not_ready() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/zaf-actions.md");
        let page = fs::read_to_string(&path).expect("the actions page is readable");
        let section = manifest_section(&page);
        let container = section
            .find("`[container]` runs one container per build")
            .expect("the manifest section describes [container]");
        let sentence = zaf::app::doctor::container::NOT_READY;
        assert!(
            section[container..].contains(sentence),
            "the [container] part of docs/zaf-actions.md does not say: {sentence}"
        );
    }

    #[test]
    fn docs_list_the_container_settings() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/zaf-actions.md");
        let page = fs::read_to_string(&path).expect("the actions page is readable");
        let section = manifest_section(&page);
        let missing: Vec<&str> = CONTAINER_SETTINGS
            .iter()
            .copied()
            .filter(|setting| !section.contains(&format!("`{setting}")))
            .collect();
        assert!(
            missing.is_empty(),
            "the manifest section of docs/zaf-actions.md does not describe {missing:?}"
        );
    }
}
