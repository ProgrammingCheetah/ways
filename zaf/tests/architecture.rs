//! The layers keep their direction: the domain knows nothing outside itself, the ports know
//! only the domain and the manifest, and no adapter or fake reaches into the app or the CLI.
//! And one function decides who may start a phase: the tick and `zaf spawn phase` both pass
//! `may_start`, which asks the core's `schedule::place`, and nothing else derives where a ticket
//! sits.
//!
//! Read from the source on every run, so a new import that breaks a layer fails here rather
//! than in review. Test files (`tests.rs`, the submodules in a `tests/` folder, and the `support.rs` helpers only tests compile) and
//! comments are passed by: a test may wire any layer, and a doc link is not a dependency.

use std::path::{Path, PathBuf};

/// Each layer and the `crate::` modules it may name.
const LAYERS: &[(&str, &[&str])] = &[
    ("domain", &["domain", "newtype"]),
    ("ports", &["domain", "manifest", "newtype", "ports"]),
    ("manifest", &["domain", "manifest", "newtype"]),
    (
        "adapters",
        &["adapters", "domain", "manifest", "newtype", "ports"],
    ),
    (
        "fakes",
        &["domain", "fakes", "manifest", "newtype", "ports"],
    ),
];

fn source_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every non-test `.rs` file of a layer: its root file and everything under its folder.
fn layer_files(layer: &str) -> Vec<PathBuf> {
    let root = source_root();
    let mut files = Vec::new();
    let root_file = root.join(format!("{layer}.rs"));
    if root_file.is_file() {
        files.push(root_file);
    }
    let mut folders = vec![root.join(layer)];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                // A `tests/` folder holds the submodules of a `tests.rs`: test code too.
                if path.file_name().is_none_or(|name| name != "tests") {
                    folders.push(path);
                }
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && path.file_name().is_some_and(|name| name != "tests.rs")
            {
                files.push(path);
            }
        }
    }
    files
}

/// The `crate::<module>` names a line of code uses, comments dropped.
fn crate_modules(line: &str) -> Vec<String> {
    let code = line.split("//").next().unwrap_or_default();
    code.match_indices("crate::")
        .map(|(at, prefix)| {
            code[at + prefix.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect()
        })
        .collect()
}

#[test]
fn every_layer_names_only_the_layers_it_may() {
    let mut breaks = Vec::new();
    for (layer, allowed) in LAYERS {
        let files = layer_files(layer);
        assert!(!files.is_empty(), "the {layer} layer has no source files");
        for file in files {
            let text = std::fs::read_to_string(&file).expect("a source file reads");
            for (number, line) in text.lines().enumerate() {
                for module in crate_modules(line) {
                    if !allowed.contains(&module.as_str()) {
                        let shown = file.strip_prefix(source_root()).unwrap_or(&file);
                        breaks.push(format!(
                            "src/{}:{}: the {layer} layer names crate::{module}",
                            shown.display(),
                            number + 1
                        ));
                    }
                }
            }
        }
    }
    assert!(breaks.is_empty(), "layer breaks:\n{}", breaks.join("\n"));
}

#[test]
fn a_comment_is_not_an_import() {
    assert!(crate_modules("/// See [`X`](crate::adapters::X).").is_empty());
    assert_eq!(
        crate_modules("use crate::ports::Board; // crate::app"),
        ["ports"]
    );
}

/// Every non-test `.rs` file under `src`, as its path from `src` and its text.
fn source_files() -> Vec<(String, String)> {
    let root = source_root();
    let mut files = Vec::new();
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder)
            .expect("a source folder reads")
            .flatten()
        {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && path
                    .file_name()
                    .is_some_and(|name| name != "tests.rs" && name != "support.rs")
            {
                let shown = path.strip_prefix(&root).expect("under src");
                let text = std::fs::read_to_string(&path).expect("a source file reads");
                files.push((shown.display().to_string(), text));
            }
        }
    }
    files.sort();
    files
}

/// The code of `text`, each line's comment dropped.
fn code_of(text: &str) -> String {
    text.lines()
        .map(|line| line.split("//").next().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether `code` calls the function `name`: `name(` as a word of its own or at the end of a
/// path, never a method (`.name(`) and never its own definition (`fn name(`).
fn calls(code: &str, name: &str) -> bool {
    let call = format!("{name}(");
    code.match_indices(&call).any(|(at, _)| {
        let before = &code[..at];
        let word = before
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
        !word && !before.ends_with("fn ")
    })
}

/// The body of the function `name` in `code`: from `fn name(` to the first line that closes it.
fn body_of<'a>(code: &'a str, name: &str) -> &'a str {
    let start = code
        .find(&format!("fn {name}("))
        .unwrap_or_else(|| panic!("no fn {name}"));
    let end = code[start..]
        .find("\n}")
        .map_or(code.len(), |end| start + end);
    &code[start..end]
}

#[test]
fn the_tick_and_spawn_phase_start_through_the_one_gate() {
    let files = source_files();
    let code = |path: &str| {
        let (_, text) = files
            .iter()
            .find(|(shown, _)| shown == path)
            .unwrap_or_else(|| panic!("no src/{path}"));
        code_of(text)
    };
    let tick = code("app/schedule/tick.rs");
    // The gate asks the core where the ticket sits.
    assert!(
        calls(body_of(&tick, "may_start"), "place"),
        "may_start asks place"
    );
    // The tick sorts its lane through the gate, and `zaf spawn phase` starts through it.
    assert!(calls(body_of(&tick, "sort_lane"), "may_start"));
    assert!(calls(body_of(&tick, "tick"), "sort_lane"));
    assert!(calls(&code("app/spawn/phase.rs"), "may_start"));
}

#[test]
fn nothing_but_the_core_and_the_gate_derives_where_a_ticket_sits() {
    // The core places; the gate (`tick.rs`) and the placement's JSON (`shadow.rs`) ask it.
    let askers = ["app/schedule/tick.rs", "app/schedule/shadow.rs"];
    let deriving = ["place", "Placement::of", "current_phase", "phase_status"];
    // The old path's names, gone with it.
    let gone = [
        "derive_standing",
        "gather_standing_facts",
        "check_current",
        "EpicGate",
        "TaskStanding",
        "TickTask",
        "PhaseTask",
    ];
    let mut breaks = Vec::new();
    for (path, text) in source_files() {
        if path.starts_with("domain/") || path == "domain.rs" {
            continue;
        }
        let code = code_of(&text);
        if !askers.contains(&path.as_str()) {
            for name in deriving {
                if calls(&code, name) {
                    breaks.push(format!("src/{path} calls {name}"));
                }
            }
            if path != "app/schedule/tick.rs" && calls(&code, "gets_nowhere") {
                breaks.push(format!("src/{path} calls gets_nowhere"));
            }
        }
        for name in gone {
            if code.contains(name) {
                breaks.push(format!("src/{path} names {name}"));
            }
        }
    }
    assert!(
        breaks.is_empty(),
        "standings derived beside the core:\n{}",
        breaks.join("\n")
    );
}

/// The terminal crates: only the chair's adapter, under `src/cli/chair/`, may name them.
const TERMINAL_CRATES: [&str; 5] = ["ratatui", "crossterm", "portable_pty", "tui_term", "vt100"];

/// Whether `code` names the crate `name`: the name as a word of its own, so `ratatui::` and
/// `use crossterm` count and `my_ratatui_helper` does not.
fn names_crate(code: &str, name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices(name).any(|(at, _)| {
        let before = code[..at].chars().next_back();
        let after = code[at + name.len()..].chars().next();
        !before.is_some_and(word) && !after.is_some_and(word)
    })
}

#[test]
fn no_terminal_crate_is_named_outside_the_chair() {
    // The layer test reads only `crate::` names, so a crate the chair's adapter brings in could
    // spread into the app unseen: the terminal stays an adapter.
    let mut breaks = Vec::new();
    for (path, text) in source_files() {
        if path.starts_with("cli/chair/") {
            continue;
        }
        let code = code_of(&text);
        for name in TERMINAL_CRATES {
            if names_crate(&code, name) {
                breaks.push(format!("src/{path} names {name}"));
            }
        }
    }
    assert!(
        breaks.is_empty(),
        "a terminal crate outside src/cli/chair/:\n{}",
        breaks.join("\n")
    );
}

#[test]
fn a_crate_is_told_from_a_longer_word() {
    assert!(names_crate("use ratatui::text::Line;", "ratatui"));
    assert!(names_crate("crossterm::execute!(out)", "crossterm"));
    assert!(!names_crate("let my_ratatui_like = 1;", "ratatui"));
    assert!(!names_crate("vt1000", "vt100"));
}

#[test]
fn a_call_is_told_from_a_method_and_a_definition() {
    assert!(calls("match place(facts, now) {", "place"));
    assert!(calls("schedule::place(facts, now)", "place"));
    assert!(!calls("self.vcs.place(slice, dir)", "place"));
    assert!(!calls("pub fn place(&self) {", "place"));
    assert!(!calls("let x = replace(a);", "place"));
}

/// Whether `path` is within the module `module`: its file, or a file in its folder.
fn within(path: &str, module: &str) -> bool {
    path == format!("{module}.rs") || path.starts_with(&format!("{module}/"))
}

/// Every source file that names the crate `name`, outside the module `home`.
fn naming_outside(name: &str, home: &str) -> Vec<String> {
    source_files()
        .into_iter()
        .filter(|(path, _)| !within(path, home))
        .filter(|(_, text)| names_crate(&code_of(text), name))
        .map(|(path, _)| format!("src/{path} names {name}"))
        .collect()
}

#[test]
fn the_yaml_reader_is_named_only_in_the_ci_filter_adapter() {
    // Parsing a file format belongs in an adapter (ruling #467): the domain gets parsed filters.
    let home = "adapters/ci_filter";
    assert!(
        source_files()
            .iter()
            .any(|(path, text)| within(path, home) && names_crate(&code_of(text), "serde_norway")),
        "the CI filter adapter no longer reads YAML"
    );
    let breaks = naming_outside("serde_norway", home);
    assert!(
        breaks.is_empty(),
        "the YAML crate outside {home}:\n{}",
        breaks.join("\n")
    );
}

/// The protocol and async crates: only the server's adapter may name them, never the domain or
/// the app layer.
const SERVER_CRATES: [&str; 2] = ["rmcp", "tokio"];

#[test]
fn domain_and_app_name_no_rmcp_or_tokio() {
    let mut breaks = Vec::new();
    for (path, text) in source_files() {
        if !(within(&path, "domain") || within(&path, "app")) {
            continue;
        }
        let code = code_of(&text);
        for name in SERVER_CRATES {
            if names_crate(&code, name) {
                breaks.push(format!("src/{path} names {name}"));
            }
        }
    }
    assert!(
        breaks.is_empty(),
        "rmcp or tokio in the domain or the app layer:\n{}",
        breaks.join("\n")
    );
}

#[test]
fn the_glob_matcher_is_named_only_in_the_ci_rule() {
    let breaks = naming_outside("globset", "domain/ci");
    assert!(
        breaks.is_empty(),
        "the glob crate outside domain/ci.rs:\n{}",
        breaks.join("\n")
    );
}

/// Every `src/<path> names <name>` for a file of `files` that `allowed` does not pass and that
/// names one of `names` as a crate, a path or a word of its own.
fn names_unallowed(
    files: &[(String, String)],
    names: &[&str],
    allowed: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut breaks = Vec::new();
    for (path, text) in files {
        if allowed(path) {
            continue;
        }
        let code = code_of(text);
        for name in names {
            if names_crate(&code, name) {
                breaks.push(format!("src/{path} names {name}"));
            }
        }
    }
    breaks
}

/// The graph crates: only `domain/plan/graph.rs` (the `Dag`) may name them.
const GRAPH_CRATES: [&str; 2] = ["petgraph", "rustworkx_core"];
const GRAPH_HOME: &str = "domain/plan/graph";

/// Names the plan never uses: a random or a parallel run would make the plan differ between
/// runs, and the longest path is `Dag`'s own to write.
const BANNED: [&str; 3] = ["longest_path", "rand", "rayon"];

/// The hash collections, whose iteration order is not fixed: the plan module uses ordered ones.
const HASH_COLLECTIONS: [&str; 2] = ["HashMap", "HashSet"];

fn sample(path: &str, text: &str) -> Vec<(String, String)> {
    vec![(path.to_string(), text.to_string())]
}

#[test]
fn graph_crates_fenced() {
    let at_home = |path: &str| within(path, GRAPH_HOME);
    let breaks = names_unallowed(&source_files(), &GRAPH_CRATES, at_home);
    assert!(
        breaks.is_empty(),
        "a graph crate outside domain/plan/graph.rs:\n{}",
        breaks.join("\n")
    );

    let fence =
        |path: &str, text: &str| names_unallowed(&sample(path, text), &GRAPH_CRATES, at_home);
    // The home may name them; a second file may not.
    assert!(fence("domain/plan/graph.rs", "use petgraph::graph::DiGraph;").is_empty());
    assert!(fence("domain/plan/graph.rs", "use rustworkx_core::dag_algo;").is_empty());
    assert_eq!(
        fence("domain/plan/other.rs", "let g = petgraph::Graph::new();"),
        ["src/domain/plan/other.rs names petgraph"]
    );
    assert_eq!(
        fence(
            "app/plan.rs",
            "use rustworkx_core::dag_algo::topological_order;"
        ),
        ["src/app/plan.rs names rustworkx_core"]
    );
    // A word inside another word, or a comment, is not a hit.
    assert!(fence("app/plan.rs", "let my_petgraph_like = 1;").is_empty());
    assert!(fence("app/plan.rs", "let x = 1; // petgraph::Graph").is_empty());
}

#[test]
fn banned_crates_absent() {
    let nowhere = |_: &str| false;
    let breaks = names_unallowed(&source_files(), &BANNED, nowhere);
    assert!(
        breaks.is_empty(),
        "a banned crate or function named:\n{}",
        breaks.join("\n")
    );

    let banned = |text: &str| names_unallowed(&sample("app/x.rs", text), &BANNED, nowhere);
    assert_eq!(banned("use rand::Rng;"), ["src/app/x.rs names rand"]);
    assert_eq!(
        banned("let n = rand::random::<u8>();"),
        ["src/app/x.rs names rand"]
    );
    assert_eq!(
        banned("use rayon::prelude::*;"),
        ["src/app/x.rs names rayon"]
    );
    assert_eq!(
        banned("rustworkx_core::dag_algo::longest_path(&g, f)"),
        ["src/app/x.rs names longest_path"]
    );
    // No file is exempt, the graph's home included.
    assert!(
        !names_unallowed(
            &sample("domain/plan/graph.rs", "use rand::Rng;"),
            &BANNED,
            nowhere
        )
        .is_empty()
    );
    // A word inside another word, or a comment, is not a hit.
    assert!(banned("let operand = 1;").is_empty());
    assert!(banned("let brand = grand + rands;").is_empty());
    assert!(banned("let x = 1; // use rand::Rng;").is_empty());
}

#[test]
fn plan_module_has_no_hash_collections() {
    let outside_plan = |path: &str| !within(path, "domain/plan");
    let breaks = names_unallowed(&source_files(), &HASH_COLLECTIONS, outside_plan);
    assert!(
        breaks.is_empty(),
        "a hash collection under src/domain/plan:\n{}",
        breaks.join("\n")
    );

    let plan = |path: &str, text: &str| {
        names_unallowed(&sample(path, text), &HASH_COLLECTIONS, outside_plan)
    };
    assert_eq!(
        plan(
            "domain/plan/graph.rs",
            "let s: std::collections::HashSet<u32> = Default::default();"
        ),
        ["src/domain/plan/graph.rs names HashSet"]
    );
    assert_eq!(
        plan("domain/plan.rs", "use std::collections::HashMap;"),
        ["src/domain/plan.rs names HashMap"]
    );
    // Elsewhere they are free; an ordered collection or a longer word is no hit.
    assert!(plan("app/x.rs", "use std::collections::HashMap;").is_empty());
    assert!(plan("domain/plan/graph.rs", "use std::collections::BTreeMap;").is_empty());
    assert!(plan("domain/plan/graph.rs", "let MyHashMapLike = 1;").is_empty());
}

#[test]
fn no_caller_of_ticket_template() {
    // A body is read through `TaskBody` (I7): `Ticket::template` is gone, so a planned ticket is
    // a task to every reader.
    let callers: Vec<String> = source_files()
        .into_iter()
        .filter(|(_, text)| code_of(text).contains(".template()"))
        .map(|(path, _)| path)
        .collect();
    assert!(callers.is_empty(), "calls Ticket::template: {callers:?}");
}

/// The constants that may hold a `.zaf` path, each a decision of its own that is not the state
/// folder: the default state folder's name and the state root's default (both owned by
/// `[state] root`), the machine's zaf home under the user's home, the project's own committed
/// folder and the manifest files in it, and the isolated release folder.
const ZAF_PATH_CONSTANTS: [&str; 7] = [
    "STATE_DIR",
    "DEFAULT_STATE_ROOT",
    "USER_HOME_DIR",
    "PROJECT_DIR",
    "FOLDER_FILE",
    "LOCAL_FILE",
    "ISOLATED_RELEASE_FOLDER",
];

/// The code of `text` that is built into zaf: [`code_of`], cut at the file's inline
/// `#[cfg(test)]` module, which comes last.
fn production_code(text: &str) -> String {
    let mut kept = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if line.trim() == "#[cfg(test)]"
            && lines
                .peek()
                .is_some_and(|next| next.trim_start().starts_with("mod "))
        {
            break;
        }
        kept.push(line);
    }
    code_of(&kept.join("\n"))
}

/// Whether `line` has `before` followed by a literal that is the `.zaf` folder or a path in it
/// (`".zaf"`, `".zaf/…"`), never another name that starts so (`".zaf.toml"`, `".zaf-stamp.json"`).
fn zaf_literal_after(line: &str, before: &str) -> bool {
    [format!("{before}\".zaf\""), format!("{before}\".zaf/")]
        .iter()
        .any(|literal| line.contains(literal.as_str()))
}

/// The lines of `code` in the file `path` that build a path into the state folder by hand: one
/// that names the default state folder's constant (only its definition may), joins or builds a
/// path from a `.zaf` literal, or keeps a `.zaf` path in a constant that is none of
/// [`ZAF_PATH_CONSTANTS`]. The workspaces' default, which `[workspaces] path` owns (0.6.1 D8),
/// is the one literal path left.
fn state_joins(path: &str, code: &str) -> Vec<String> {
    code.lines()
        .filter(|line| {
            let names_state_dir = line.contains("STATE_DIR")
                && !line.contains("DEFAULT_STATE_ROOT")
                && !(path == "composition.rs" && line.contains("pub const STATE_DIR"));
            let joins_literal = [".join(", "Path::new(", "PathBuf::from("]
                .iter()
                .any(|call| zaf_literal_after(line, call))
                && !(path == "manifest/sections.rs"
                    && line.contains("PathBuf::from(\".zaf/workspaces\")"));
            let path_constant = line.contains("const ")
                && zaf_literal_after(line, "= ")
                && !ZAF_PATH_CONSTANTS
                    .iter()
                    .any(|name| line.contains(&format!("const {name}:")));
            names_state_dir || joins_literal || path_constant
        })
        .map(|line| format!("{path}: {}", line.trim()))
        .collect()
}

#[test]
fn no_production_path_joins_the_state_folder_by_hand() {
    // The state folder is `Composition::state_dir` (0.6.1 D8): every run, log, phase, profile and
    // slice record is built from it, so `[state] root` moves them all.
    let mut found = Vec::new();
    for (path, text) in source_files() {
        // A `tests/` folder holds the submodules of a `tests.rs`: test code too.
        if path.split('/').any(|part| part == "tests") {
            continue;
        }
        found.extend(state_joins(&path, &production_code(&text)));
    }
    assert!(
        found.is_empty(),
        "paths joined into the state folder by hand:\n{}",
        found.join("\n")
    );
}

#[test]
fn a_state_join_by_hand_is_told_from_the_owner_and_from_a_test() {
    let joins = |path: &str, code: &str| state_joins(path, code).len();
    assert_eq!(
        joins(
            "app/x.rs",
            "    let dir = root.join(STATE_DIR).join(\"logs\");"
        ),
        1
    );
    assert_eq!(joins("app/x.rs", "    root.join(\".zaf/runs\")"), 1);
    assert_eq!(
        joins("adapters/x.rs", "pub const RUNS_DIR: &str = \".zaf/runs\";"),
        1
    );
    assert_eq!(
        joins("app/x.rs", "    format!(\"{STATE_DIR}/{LOG_FILE}\")"),
        1
    );
    assert_eq!(
        joins(
            "composition.rs",
            "pub const STATE_DIR: &str = DEFAULT_STATE_ROOT;"
        ),
        0
    );
    assert_eq!(
        joins("app/x.rs", "    composition.state_dir().join(LOGS_DIR)"),
        0
    );
    assert_eq!(
        joins(
            "manifest/layers.rs",
            "pub const PROJECT_DIR: &str = \".zaf\";"
        ),
        0
    );
    assert_eq!(
        joins(
            "app/x.rs",
            "pub const STAMP_FILE: &str = \".zaf-stamp.json\";"
        ),
        0
    );
    assert_eq!(joins("app/x.rs", "    root.join(\".zaf.toml\")"), 0);
    assert_eq!(joins("app/x.rs", "    let dir = root.join(\".zaf\");"), 1);
    assert_eq!(
        joins(
            "manifest/sections.rs",
            "            path: PathBuf::from(\".zaf/workspaces\"),"
        ),
        0
    );
    let code = production_code(
        "fn f() {}\n#[cfg(test)]\nmod tests {\n    let x = root.join(STATE_DIR);\n}\n",
    );
    assert_eq!(joins("app/x.rs", &code), 0, "{code}");
}

/// The `.rs` files under `tests/` that are not the shared module `tests/common`, with their code
/// (comments dropped), by path under `tests/`.
fn test_files_outside_common() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut files = Vec::new();
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder)
            .expect("a tests folder reads")
            .flatten()
        {
            let path = entry.path();
            if path == root.join("common") {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                let shown = path.strip_prefix(&root).expect("under tests");
                let text = std::fs::read_to_string(&path).expect("a test file reads");
                files.push((shown.display().to_string(), code_of(&text)));
            }
        }
    }
    files.sort();
    files
}

/// The files of `files` that name the built binary's path, which only `tests/common` may.
fn naming_the_binary(files: &[(String, String)]) -> Vec<String> {
    // Joined, so this file does not name it itself.
    let needle = concat!("CARGO_BIN_EXE", "_zaf");
    files
        .iter()
        .filter(|(_, code)| code.contains(needle))
        .map(|(path, _)| path.clone())
        .collect()
}

#[test]
fn a_test_file_naming_the_binary_is_told() {
    let file = |code: &str| vec![("x.rs".to_owned(), code_of(code))];
    // Joined, so this file does not name the binary itself.
    let name = concat!("CARGO_BIN_EXE", "_zaf");
    assert_eq!(
        naming_the_binary(&file(&format!("let bin = env!(\"{name}\");"))).len(),
        1
    );
    assert!(naming_the_binary(&file(&format!("// env!(\"{name}\")\nlet x = 1;"))).is_empty());
    assert!(naming_the_binary(&file("let bin = common::zaf_binary();")).is_empty());
}

mod common;

#[test]
fn every_test_runs_zaf_with_its_own_home() {
    // One helper owns how a test starts zaf: no test file outside `tests/common` names the
    // binary, so none can start it without the helper's homes.
    let found = naming_the_binary(&test_files_outside_common());
    assert!(
        found.is_empty(),
        "tests that name the built binary instead of asking tests/common:\n{}",
        found.join("\n")
    );

    // And every way the helper starts zaf sets a zaf home and a `HOME` inside the folders the
    // test gave it, never the machine's.
    let temp = tempfile::tempdir().expect("temp dir");
    let (zaf_home, user_home) = (temp.path().join("zaf-home"), temp.path().join("home"));
    let project = common::Project::new("[project]\nname = \"example\"\n");
    let copy = temp.path().join("zaf-copy");
    let commands = [
        ("zaf_command", common::zaf_command(&zaf_home, &user_home)),
        (
            "zaf_command_of",
            common::zaf_command_of(&copy, &zaf_home, &user_home),
        ),
        (
            "zaf_command_sealed",
            common::zaf_command_sealed(&zaf_home, &user_home),
        ),
        (
            "Project::command_in",
            project.command_in(&project.root, &[]),
        ),
        (
            "Project::command_of",
            project.command_of(&copy, &project.root, &[]),
        ),
    ];
    for (name, command) in &commands {
        let var = |key: &str| {
            command
                .get_envs()
                .find(|(set, _)| *set == key)
                .and_then(|(_, value)| value.map(Path::new))
        };
        for key in ["ZAF_HOME", "HOME"] {
            let value = var(key).unwrap_or_else(|| panic!("{name} sets no {key}"));
            let inside = value.starts_with(temp.path()) || value.starts_with(project.temp.path());
            assert!(
                inside,
                "{name} sets {key} outside the test's folders: {value:?}"
            );
        }
        assert_ne!(
            var("ZAF_HOME"),
            var("HOME"),
            "{name} gives both homes one folder"
        );
    }
}
