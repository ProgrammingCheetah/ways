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
    /// the design names only the section). A setting a later release adds is one more entry:
    /// 0.6.2's `[bookkeeper]` keys and the `[roles.bookkeeper]` its `enabled` needs (D22).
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
        "[bookkeeper] enabled",
        "[bookkeeper] start_at",
        "[bookkeeper] quiet_seconds",
        "[bookkeeper] longest_wait_minutes",
        "[bookkeeper] timeout_minutes",
        "[bookkeeper] notes",
        "[roles.bookkeeper]",
        // 0.6.3 (E14): strategies, Pretty, the gate's toolchain and slot, the local file.
        "[strategies]",
        "[phases]",
        "[versions.",
        "[pretty] page",
        "[roles.pretty]",
        "[roles.fast]",
        "[roles.<name>] disallowed_tools",
        "[gate] toolchain",
        "[gate] slot",
        ".zaf/local.toml",
        "<state>/cache/gate-passes.jsonl",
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

/// The actions page describes the Bookkeeper where it describes the tick, the orchestrator's
/// rulings and the MCP's policy (0.6.2 D2, D3, D15, D17).
mod docs_bookkeeper {
    use std::fs;
    use std::path::Path;

    /// The part of `page` from the line `heading` to the next heading of level two or three.
    fn section<'a>(page: &'a str, heading: &str) -> &'a str {
        let start = page
            .find(&format!("\n{heading}\n"))
            .map(|at| at + 1)
            .unwrap_or_else(|| panic!("the actions page has no heading {heading}"));
        let rest = &page[start..];
        let body = &rest[heading.len()..];
        let end = ["\n### ", "\n## "]
            .iter()
            .filter_map(|next| body.find(next))
            .min()
            .map_or(rest.len(), |at| heading.len() + at + 1);
        &rest[..end]
    }

    #[test]
    fn docs_name_the_bookkeepers_tick_step_and_policy_rows() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/zaf-actions.md");
        let page = fs::read_to_string(&path).expect("the actions page is readable");
        for (heading, needles) in [
            (
                "### 5.1 The phase scheduler",
                &[
                    "**The Bookkeeper's step",
                    "before the model start",
                    "only under a running broker",
                    "holds no slot",
                    "the batch's deadline",
                ][..],
            ),
            (
                "### 5.3 The orchestrator's build",
                &["the orchestrator's session records no ruling"][..],
            ),
            (
                "### 5.4 The MCP",
                &[
                    "The Bookkeeper rules or escalates through `bookkeeper file`.",
                    "Only the Bookkeeper files an answer set; rule with `board ruling` in your own terminal, or in zaf's chair.",
                    "The Bookkeeper rules; an escalated question is yours: answer it in zaf's chair.",
                ][..],
            ),
        ] {
            let text = section(&page, heading);
            for needle in needles {
                assert!(
                    text.contains(needle),
                    "{heading} of docs/zaf-actions.md does not say {needle:?}"
                );
            }
        }
    }
}

/// The actions page describes zaf's own login (0.6.3 D56 to D58) and the scheduler's tick record,
/// failed ticks, epic holds, detached planning and the Bookkeeper's resume (D1 to D10, D52).
mod docs_login_and_scheduler {
    use std::fs;
    use std::path::Path;

    /// The text under the line `heading`, to the next heading of level two or three.
    fn section(heading: &str) -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/zaf-actions.md");
        let page = fs::read_to_string(&path).expect("the actions page is readable");
        let (_, body) = page
            .split_once(&format!("\n{heading}\n"))
            .unwrap_or_else(|| panic!("the actions page has no heading {heading}"));
        let end = ["\n### ", "\n## "]
            .iter()
            .filter_map(|next| body.find(next))
            .min()
            .unwrap_or(body.len());
        body[..end].to_owned()
    }

    fn assert_says(heading: &str, text: &str, needles: &[&str]) {
        for needle in needles {
            assert!(
                text.contains(needle),
                "{heading} of docs/zaf-actions.md does not say {needle:?}"
            );
        }
    }

    /// Whether `word` could be a token: a `claude setup-token` one, or any long run with digits.
    fn looks_secret(word: &str) -> bool {
        let long = word.len() >= 32 && word.chars().any(|c| c.is_ascii_digit());
        long || word.starts_with("sk-ant")
    }

    #[test]
    fn docs_describe_zafs_login() {
        let heading = "### 5.6 zaf's login";
        let text = section(heading);
        assert_says(
            heading,
            &text,
            &[
                "`claude setup-token`",
                "`zaf login save`",
                "`zaf login status`",
                "<zaf home>/login/token",
                "`CLAUDE_CODE_OAUTH_TOKEN`",
                "`CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1`",
                "`ANTHROPIC_API_KEY`",
                "`ANTHROPIC_AUTH_TOKEN`",
            ],
        );
        let secrets: Vec<&str> = text
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .filter(|word| looks_secret(word))
            .collect();
        assert!(secrets.is_empty(), "{heading} names a secret");
    }

    #[test]
    fn docs_describe_the_scheduler() {
        let heading = "### 5.1 The phase scheduler";
        assert_says(
            heading,
            &section(heading),
            &[
                "**The tick's record",
                "**A failed tick",
                "**A held epic",
                "**Detached planning",
                "**Resuming the Bookkeeper",
                "`zaf plan again <epic> [<note>]`",
                "`zaf bookkeeper resume`",
            ],
        );
    }
}

/// zaf/BUGS.md keeps only what is not yet fixed.
mod docs_bugs {
    use std::fs;
    use std::path::Path;

    /// The `BUGS <n>` entries that release 0.6.3's design cites and the release has fixed
    /// (ruling #2265). Entries 1, 4, 7, 8, 10 and 12 each still had a part unbuilt, so they
    /// are not here.
    const FIXED: &[u32] = &[2, 3, 5, 6, 9, 11];

    #[test]
    fn bugs_file_has_no_entry_this_release_fixed() {
        let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("BUGS.md");
        let text = fs::read_to_string(&page).expect("the bugs file is readable");
        for number in FIXED {
            let heading = format!("### {number}. ");
            assert!(
                !text.lines().any(|line| line.starts_with(&heading)),
                "zaf/BUGS.md still has entry {number}, which 0.6.3 fixed"
            );
        }
    }
}

/// The interface page gives a row to each of the `bookkeeper` verb's four subcommands (0.6.2
/// I5, D19, D20), each with `json`; `file` is the Bookkeeper's alone.
mod interface_bookkeeper {
    use std::fs;
    use std::path::Path;

    #[test]
    fn interface_page_lists_the_bookkeeper_verb() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/interface.md");
        let page = fs::read_to_string(&path).expect("the interface page reads");
        for (start, says) in [
            (
                "| `bookkeeper` `[\"file\"]`, the answer set in `stdin` |",
                "the Bookkeeper's alone",
            ),
            (
                "| `bookkeeper` `[\"check\", \"--run\", \"<instance>\"]`, `--run` optional, the answer set in `stdin` |",
                "file nothing",
            ),
            ("| `bookkeeper` `[\"escalations\"]` |", "recommended answer"),
            (
                "| `bookkeeper` `[\"report\", \"--version\", \"<v>\"]` |",
                "its batch",
            ),
        ] {
            let row = page
                .lines()
                .find(|line| line.starts_with(start))
                .unwrap_or_else(|| panic!("the interface page has no row starting {start}"));
            for needle in [says, "with `json`"] {
                assert!(
                    row.contains(needle),
                    "the row {start} does not say {needle:?}"
                );
            }
        }
    }
}

/// The interface page gives a row to each verb 0.6.3 adds (I3, D7, D10, D12, D23, D24, D56, D79).
mod interface_new_verbs {
    use std::fs;
    use std::path::Path;

    #[test]
    fn interface_page_lists_the_new_verbs() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/interface.md");
        let page = fs::read_to_string(&path).expect("the interface page reads");
        for (start, says) in [
            ("| `plan` `[\"again\", \"<epic>\"", "past the cap"),
            (
                "| `bookkeeper` `[\"resume\"]`",
                "switch the Bookkeeper back on",
            ),
            ("| `check` `[\"base\"]`", "passed trees"),
            ("| `check` `[\"tree\", \"<commit>\"]", "passed at <tree>"),
            (
                "| `board` `[\"drop\", \"<task>\", \"<reason>\"]`",
                "not planned",
            ),
            ("| `board` `[\"review\", \"<task>\", \"--phase\"", "stdin"),
            (
                "| `slice` `[\"drop\", \"<task>\", \"--version\"",
                "workspace",
            ),
            ("| `login` `[\"save\"]`", "never from an argument"),
            ("| `login` `[\"status\"]`", "when it ends"),
        ] {
            let row = page
                .lines()
                .find(|line| line.starts_with(start))
                .unwrap_or_else(|| panic!("the interface page has no row starting {start}"));
            assert!(row.contains(says), "the row {start} does not say {says:?}");
        }
    }
}

/// The interface page lists the two begin forms 0.6.4 adds, with the note that they are terminal
/// only (I4, E5).
mod interface_begin_forms {
    use std::fs;
    use std::path::Path;

    #[test]
    fn interface_page_lists_the_new_begin_forms() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/interface.md");
        let page = fs::read_to_string(&path).expect("the interface page reads");
        for (start, says) in [
            (
                "| `begin` `[\"--version\", \"<v>\", \"--phase\", \"understanding\"",
                "`--deliverable`",
            ),
            ("| `begin` `[\"window\", \"<record>\"]`", "window record"),
        ] {
            let row = page
                .lines()
                .find(|line| line.starts_with(start))
                .unwrap_or_else(|| panic!("the interface page has no row starting {start}"));
            assert!(row.contains(says), "the row {start} does not say {says:?}");
            assert!(
                row.contains("in a terminal") && row.contains("not called as a tool"),
                "the row {start} lacks the terminal-only note"
            );
        }
    }
}

/// The phases section of the actions page names the strategies and their four actions, Pretty's
/// review among them (0.6.3 D60 to D67).
mod docs_strategies {
    use std::fs;
    use std::path::Path;

    #[test]
    fn docs_name_the_strategies_and_the_pretty_phase() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/zaf-actions.md");
        let page = fs::read_to_string(&path).expect("the actions page is readable");
        let (_, rest) = page
            .split_once("\n**Strategies (0.6.3 D60 to D67).**")
            .expect("the actions page has a strategies paragraph");
        let text = rest.split("\n**Kind, ends and on-fail.**").next().unwrap();
        for needle in [
            "`[strategies]`",
            "`build` runs `work`, `pretty`, `publish`, `ci`, `review` and `merge`",
            "`build-fast` runs `work`, `pretty`, `fast`, `publish`",
            "`work` (model",
            "`pretty` (model",
            "`fast` (model",
            "`publish` (zaf",
            "`zaf brief --phase pretty`",
            "`zaf board review <task> --phase pretty`",
            "`<run>/review.md`",
            "`No finding.`",
            "`[pretty] page`",
            "`Pretty: #<task>.`",
            "`[versions.\"<v>\".phases]`",
        ] {
            assert!(
                text.contains(needle),
                "the strategies paragraph of docs/zaf-actions.md does not say {needle:?}"
            );
        }
    }
}

/// The actions page describes the release's stages as 0.6.4 runs them: Understanding first, the
/// flag line, the chain of stale documents, and the outside window with its fallback to the pane
/// (0.6.4 E5 part 1, D1 to D23).
mod docs_release_stages {
    use std::fs;
    use std::path::Path;

    const HEADING: &str = "### 5.7 The release's stages (0.6.4)";

    /// The text under §5.7, to the next heading of level two or three.
    fn stages_section() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/zaf-actions.md");
        let page = fs::read_to_string(&path).expect("the actions page is readable");
        let (_, body) = page
            .split_once(&format!("\n{HEADING}\n"))
            .unwrap_or_else(|| panic!("the actions page has no heading {HEADING}"));
        let end = ["\n### ", "\n## "]
            .iter()
            .filter_map(|next| body.find(next))
            .min()
            .unwrap_or(body.len());
        body[..end].to_owned()
    }

    fn assert_says(text: &str, needles: &[&str]) {
        for needle in needles {
            assert!(
                text.contains(needle),
                "{HEADING} of docs/zaf-actions.md does not say {needle:?}"
            );
        }
    }

    #[test]
    fn actions_page_describes_the_understanding_stage() {
        let text = stages_section();
        assert_says(
            &text,
            &[
                // The five stages.
                "Understanding, Objectives, Design, Epics, Build",
                "`\"understanding\"`",
                // The Understanding stage and its document.
                "`understanding` action",
                "`understanding.md`",
                "`- **DL<n>.** <the Engineer's words>`",
                "\"(dropped)\"",
                "`## Deliverables`",
                "`begin --phase understanding`",
                // The objectives take it as their input.
                "`ZAF_PHASE_INPUT` is `understanding.md`",
                "`## Out of scope`",
                // The flag line (ruling #2632).
                "`Unclear: DL<n>: <why>`",
                "`zaf begin --version <v> --phase understanding --deliverable DL<n>`",
                "`ZAF_DELIVERABLE`",
                // The chain of stale documents (ruling #2632).
                "**The chain of stale documents",
                "objectives signed before the Understanding was signed are due again",
                "a design signed before the objectives were is due again",
                "`spawn start` refuses on a stale document",
            ],
        );
    }

    #[test]
    fn actions_page_describes_the_outside_window() {
        let text = stages_section();
        assert_says(
            &text,
            &[
                "**The outside window",
                "`<state>/begin/<v>/<phase>.<handle>.window`",
                "mode 600",
                "`window-open <zaf> begin window <record>`",
                "never on a command line",
                "`zaf begin window <record>`",
                "signs nothing",
                "`Sign <path>? [Y/n]`",
                // The fallback to the pane.
                "**The fallback to the pane",
                "exits 3",
                "within ten seconds",
                "zaf's chair took this session back",
                // Quitting the chair.
                "`setsid`",
                "quitting the chair leaves the session running",
                // The action a machine may replace.
                "machine-tier pack action",
            ],
        );
    }
}

/// The interface page lists the chair's keys as 0.6.5 has them (0.6.5 E14 part 2; I11, D23, D30,
/// D35, D45).
mod interface_chair_keys {
    use std::fs;
    use std::path::Path;

    #[test]
    fn interface_page_lists_the_chairs_new_keys() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/interface.md");
        let page = fs::read_to_string(&path).expect("the interface page reads");
        let (_, keys) = page
            .split_once("The chair's keys")
            .expect("the interface page has no section on the chair's keys");
        for needle in [
            "- `A` archives",
            "says it is final",
            "- `h` shows or hides the archived",
            "- `c` shows only the current version",
            "- `1` to `9` are gone",
            "palette has no next tab",
            "one box in the middle of the screen",
            "Esc and Ctrl-C dismiss it",
        ] {
            assert!(
                keys.contains(needle),
                "the chair's keys on the interface page do not say {needle:?}"
            );
        }
    }
}

/// The actions page describes what 0.6.5 changed in how zaf runs: the build start, the kinds of
/// wait, the planning session's box, the versions file and the strict CI (0.6.5 E14 part 1).
mod docs_release_0_6_5 {
    use std::fs;
    use std::path::Path;

    const HEADING: &str = "### 5.8 How zaf runs, as 0.6.5 changed it";

    fn section() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/zaf-actions.md");
        let page = fs::read_to_string(&path).expect("the actions page is readable");
        let (_, body) = page
            .split_once(&format!("\n{HEADING}\n"))
            .unwrap_or_else(|| panic!("the actions page has no heading {HEADING}"));
        let end = ["\n### ", "\n## "]
            .iter()
            .filter_map(|next| body.find(next))
            .min()
            .unwrap_or(body.len());
        body[..end].to_owned()
    }

    fn assert_says(needles: &[&str]) {
        let text = section();
        for needle in needles {
            assert!(
                text.contains(needle),
                "{HEADING} of docs/zaf-actions.md does not say {needle:?}"
            );
        }
    }

    #[test]
    fn actions_page_describes_the_build_start() {
        assert_says(&[
            "as a process of its own",
            "opens the version's branch, checks the base, and puts the signed papers on the branch",
            "`<state>/start.json`",
            "reads as \"the start died while <step>\"",
            "A red base refuses the start",
            "names of the failing tests",
            "the file that holds the output",
            "`zaf begin` and `zaf epic sign`",
            "**The three kinds of wait",
            "on a name, on a behaviour, or on a turn",
            "`Needs behaviour: <name>`",
            "never on the interface ticket",
            "keeps its form",
        ]);
    }

    #[test]
    fn actions_page_describes_the_planning_lock() {
        assert_says(&[
            "**The planning session's box",
            "`bubblewrap`",
            "read-only except this version's release folder",
            "a `/tmp` of the session's own",
            "the push and board keys",
            "over a socket with a key of its own",
            "an allow-list",
            "`epic file --replace <id>`",
            "an unsigned epic of the session's own version",
            "a signed epic, a closed one and one of another version are refused",
            "says what to install",
            "the files are not locked",
        ]);
    }

    #[test]
    fn actions_page_describes_the_versions_file() {
        assert_says(&[
            "`.teams/releases/versions.toml`",
            "`state = \"archived\"`",
            "`active` or `archived`",
            "released means archived by its release",
            "makes the version read as unknown",
            "nothing starts for it",
            "does not write over a file it cannot read",
            "`papers-commit`",
            "**A release archives its version",
            "the merged pull request from its integration branch",
            "refuse it by name",
            "**The strict CI",
            "passes only on a retry fails the CI",
        ]);
    }
}
