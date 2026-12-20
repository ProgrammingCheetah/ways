//! The records say what a release is (0.6.6 D43): the actions page, the agents, the interface
//! page, zaf's notes and the skills name a release's key, label and number, and the chair's keys.

use std::fs;
use std::path::{Path, PathBuf};

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(relative: &str) -> String {
    let path = crate_dir().join(relative);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{} reads: {error}", path.display()))
}

fn names_all(text: &str, page: &str, words: &[&str]) {
    for word in words {
        assert!(text.contains(word), "{page} does not name `{word}`");
    }
}

/// The actions page's section 5.9, "What a release is": the words are looked for there, not
/// anywhere on the page.
fn actions_page() -> String {
    let page = read("../docs/zaf-actions.md");
    let (_, rest) = page
        .split_once("### 5.9 What a release is")
        .expect("the actions page has its section 5.9");
    let (section, _) = rest
        .split_once("\n## ")
        .expect("section 5.9 ends at the next");
    section.to_owned()
}

fn agents() -> Vec<(String, String)> {
    let dir = crate_dir().join("../plugins/teams/agents");
    let mut found = Vec::new();
    for role in ["designer", "planning", "challenger", "release", "team"] {
        let path: &Path = &dir.join(format!("{role}.md"));
        found.push((
            role.to_string(),
            fs::read_to_string(path).expect("the agent reads"),
        ));
    }
    found
}

#[test]
fn actions_page_names_the_release_verb_and_its_subcommands() {
    names_all(
        &actions_page(),
        "the actions page",
        &[
            "`release` verb",
            "zaf release new",
            "zaf release label",
            "zaf release number",
            "zaf release to-label",
            "refused inside an instance",
        ],
    );
}

#[test]
fn actions_page_names_zaf_release_and_its_label() {
    names_all(
        &actions_page(),
        "the actions page",
        &[
            "`ZAF_RELEASE`, the key",
            "`ZAF_RELEASE_LABEL`, the label",
            "`ZAF_RELEASE_DIR`, the key's folder",
            "`ZAF_VERSION` is the number and is set only once the release has one",
            "`--version` of `begin`, `epic file`, `spawn`, `bookkeeper` and `check base` takes a number, an ID or a label",
            "`slice drop` takes the number",
        ],
    );
}

#[test]
fn actions_page_describes_release_toml() {
    names_all(
        &actions_page(),
        "the actions page",
        &[
            "`release.toml`",
            "with `label` and, once given, `number`",
            "also holds `was`, its old number",
            "A release numbered before labels needs no file",
        ],
    );
}

#[test]
fn actions_page_names_the_release_env_pattern() {
    names_all(
        &actions_page(),
        "the actions page",
        &[
            "`{version}` is the number and `{release}` is the key",
            "is left unset for a release with no number",
        ],
    );
}

#[test]
fn actions_page_names_the_chairs_release_keys() {
    names_all(
        &actions_page(),
        "the actions page",
        &[
            "`V` opens Releases",
            "`N` makes a New Release",
            "`R` renames",
        ],
    );
}

#[test]
fn every_agent_that_files_epics_names_the_release_key() {
    let mut filers = 0;
    for (role, text) in agents() {
        if !text.contains("`args` `[\"file\", \"--version\"") {
            continue;
        }
        filers += 1;
        assert!(
            text.contains("`ZAF_RELEASE`"),
            "{role} does not name `ZAF_RELEASE`"
        );
        assert!(
            text.contains("[\"file\", \"--version\", \"<key>\""),
            "{role} files epics with a `--version` that is not the key"
        );
        assert!(
            !text.contains("[\"file\", \"--version\", \"<v>\""),
            "{role} still files epics with `--version <v>`"
        );
    }
    assert!(filers > 0, "no agent files epics: the test reads nothing");
}

#[test]
fn interface_page_says_zaf_version_is_the_number() {
    // The page wraps its lines, so read it with its words on one line.
    let page = read("assets/interface.md")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    names_all(
        &page,
        "the interface page",
        &[
            "`ZAF_VERSION`: the release's number",
            "set only once the release has a number",
            "`ZAF_RELEASE`: the release's key",
            "`ZAF_RELEASE_LABEL` its label",
            "`ZAF_RELEASE_DIR` the key's folder",
            "`begin`, `epic file`, `spawn`, `bookkeeper` and `check base` take any of a release's names in `--version`",
            "`slice drop` takes the number",
        ],
    );
}

/// `zaf status` has no `--version`: no record says it takes a release's name.
#[test]
fn records_do_not_say_status_takes_a_release_name() {
    let interface = read("assets/interface.md")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut records = vec![
        ("the actions page".to_owned(), actions_page()),
        ("the interface page".to_owned(), interface),
    ];
    for role in [
        "programmer",
        "challenger",
        "release",
        "team",
        "planning",
        "keeper",
    ] {
        let brief = read(&format!("../plugins/teams/agents/{role}.md"));
        records.push((
            role.to_owned(),
            brief.split_whitespace().collect::<Vec<_>>().join(" "),
        ));
    }
    for (record, text) in records {
        assert!(
            !text.contains("`spawn`, `status`"),
            "{record} says `status` takes a release's name in `--version`"
        );
        assert!(
            !text.contains("folder. A `begin`"),
            "{record} keeps the stray A before `begin`"
        );
        assert!(
            !text.contains("`check base` and `slice drop` take the number"),
            "{record} says `check base` takes only the number (D8)"
        );
    }
}

#[test]
fn vocabulary_note_names_selected_and_the_current_release() {
    let note = read("memory/domain/vocabulary.md");
    for name in [
        "Key",
        "ID",
        "Label",
        "Number",
        "Selected",
        "Current version",
    ] {
        assert!(
            note.contains(&format!("| **{name}** |")),
            "the vocabulary note has no row for {name}"
        );
    }
    names_all(
        &note,
        "the vocabulary note",
        &[
            "all signed",
            "never stored",
            "current release",
            "shows first",
        ],
    );
}

#[test]
fn chair_note_names_releases_new_release_and_rename() {
    names_all(
        &read("memory/domain/chair.md"),
        "the chair note",
        &[
            "`V` opens Releases",
            "`N` makes a New Release",
            "`R` renames",
            "The number box",
            "New Release",
            "Waiting on You always ends with New Release",
        ],
    );
}

/// The Begin offer and its `begins` are gone (0.6.6 D33): the chair note no longer describes them.
#[test]
fn chair_note_has_no_begin_offer() {
    let note = read("memory/domain/chair.md");
    assert!(!note.contains("`begins`"), "the chair note names `begins`");
    assert!(
        !note.contains("offers to begin the next version"),
        "the chair note describes the Begin offer"
    );
}

/// The `understanding` and `objectives` actions, in the pack and in the project, call
/// `ZAF_RELEASE` the release and `ZAF_VERSION` its number, never `ZAF_VERSION` the release.
#[test]
fn phase_actions_say_zaf_release_is_the_release() {
    for folder in ["../plugins/teams/actions", "../.zaf/actions"] {
        for name in ["understanding", "objectives"] {
            let text = read(&format!("{folder}/{name}"));
            assert!(
                !text.contains("ZAF_VERSION, the release"),
                "{folder}/{name} calls ZAF_VERSION the release"
            );
            assert!(
                !text.contains(&format!("/teams:{name} for ZAF_VERSION;")),
                "{folder}/{name} opens its skill for ZAF_VERSION as the release"
            );
            assert!(
                text.contains("ZAF_RELEASE, the release, and ZAF_VERSION, its number once given"),
                "{folder}/{name}: its usage line"
            );
        }
    }
}

fn skill(name: &str) -> String {
    read(&format!("../plugins/teams/skills/{name}/SKILL.md"))
}

#[test]
fn understanding_skill_writes_a_label_line() {
    let text = skill("understanding");
    names_all(
        &text,
        "the understanding skill",
        &[
            "`Label: <label>`",
            "on a line of its own",
            "under the title",
            "New Release",
        ],
    );
}

#[test]
fn skills_name_zaf_release() {
    for name in ["understanding", "objectives"] {
        let text = skill(name);
        names_all(
            &text,
            &format!("the {name} skill"),
            &["`ZAF_RELEASE`", "`ZAF_RELEASE_DIR`"],
        );
        assert!(
            !text.contains("the version being `ZAF_VERSION`"),
            "the {name} skill still names the version as `ZAF_VERSION`"
        );
        // Step 1 takes the release from the variable in a phase.
        let (_, rest) = text
            .split_once("## 1. The version")
            .expect("the skill has a step 1");
        let (step, _) = rest.split_once("\n## 2.").expect("step 1 ends at step 2");
        assert!(
            step.contains("`ZAF_RELEASE`"),
            "the {name} skill's step 1 does not take the release from `ZAF_RELEASE`"
        );
        assert!(
            !text.contains("<docs>/releases/<version>/objectives.md"),
            "the {name} skill still creates its file under `<docs>/releases/<version>/`"
        );
    }
}
