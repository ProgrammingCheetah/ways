//! `[isolated]` (0.6.1 D2, D3, D7, I1): its defaults, and what zaf cannot honour.

use std::path::{Path, PathBuf};

use super::{load, with};
use crate::domain::RepoPath;
use crate::manifest::{
    BranchPattern, CheckoutPath, DEFAULT_RELEASE_FOLDER, ISOLATED_RELEASE_FOLDER, RefName,
};

/// A folder that holds a `.git`, as a git checkout does.
pub(super) fn checkout() -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("temp dir");
    std::fs::create_dir(temp.path().join(".git")).expect(".git");
    temp
}

/// The project and the ports of isolated mode, as setup writes them: the board on disk and the
/// local forge.
const LOCAL_PORTS: &str =
    "[project]\nname = \"bookshelf\"\n\n[board]\nkind = \"local\"\n\n[forge]\nkind = \"local\"\n";

/// An isolated manifest whose `[isolated]` names `source` and holds `keys`.
fn isolated(source: &Path, keys: &str) -> String {
    isolated_with(source, keys, "")
}

/// [`isolated`] with `forge_keys` added to its `[forge]`.
pub(super) fn isolated_with(source: &Path, keys: &str, forge_keys: &str) -> String {
    format!(
        "{LOCAL_PORTS}{forge_keys}\n[isolated]\nsource = \"{}\"\n{keys}",
        source.display()
    )
}

/// Isolated mode is the board on disk and the local forge (D2): any other board or forge, or
/// none, would reach past zaf's place, so it is refused at load, naming the key (O2).
#[test]
fn isolated_mode_refuses_a_board_or_forge_that_is_not_local() {
    let source = checkout();
    let section = format!("[isolated]\nsource = \"{}\"\n", source.path().display());
    let project = "[project]\nname = \"bookshelf\"\n";
    let local_board = "[board]\nkind = \"local\"\n";
    let local_forge = "[forge]\nkind = \"local\"\n";
    let cases = [
        (
            "board",
            format!(
                "{project}[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n{local_forge}{section}"
            ),
        ),
        (
            "forge",
            format!(
                "{project}{local_board}[forge]\nkind = \"github\"\nrepo = \"example/b\"\n{section}"
            ),
        ),
        ("forge", format!("{project}{local_board}{section}")),
    ];
    for (port, text) in cases {
        let message = load(&text).expect_err(port).to_string();
        assert!(
            message.contains(&format!("[{port}] `kind`")),
            "the refusal names [{port}] kind: {message}"
        );
    }
    load(&isolated(source.path(), "")).expect("the local board and forge load");
}

/// The local forge is isolated mode's: its store is the one `zaf setup --isolated` makes, and a
/// build outside isolated mode pushes to the project's own remote, which the local forge never
/// reads. So a local forge with no `[isolated]` is refused at load, naming the key.
#[test]
fn a_local_forge_is_refused_outside_isolated_mode() {
    let message = load(&with("[forge]\nkind = \"local\"\n"))
        .expect_err("a local forge outside isolated mode")
        .to_string();
    assert!(
        message.contains("[forge] `kind`") && message.contains("[isolated]"),
        "the refusal names the key and the section it needs: {message}"
    );
}

#[test]
fn isolated_section_parses_with_its_defaults() {
    let source = checkout();
    let manifest = load(&isolated(source.path(), "")).expect("an isolated manifest loads");
    let section = manifest.isolated.expect("the section is read");
    assert_eq!(
        section.source,
        CheckoutPath::new(source.path().to_path_buf())
    );
    assert_eq!(
        section.base, None,
        "an absent base is none: store-sync picks"
    );
    assert_eq!(section.branch, BranchPattern::from("feature/{version}"));
    assert!(section.carry.is_empty());

    let set = isolated(
        source.path(),
        "base = \"upstream/trunk\"\nbranch = \"zaf/{version}\"\ncarry = [\".zaf/actions/gate\"]\n",
    );
    let section = load(&set).expect("set keys load").isolated.expect("read");
    assert_eq!(section.base, Some(RefName::from("upstream/trunk")));
    assert_eq!(section.branch, BranchPattern::from("zaf/{version}"));
    assert_eq!(section.carry, [RepoPath::from(".zaf/actions/gate")]);

    let plain = load(&with("")).expect("a plain manifest loads");
    assert_eq!(plain.isolated, None, "no section, no isolated mode");
}

#[test]
fn isolated_section_refuses_an_unknown_key() {
    let source = checkout();
    let unknown = load(&isolated(source.path(), "remote = \"origin\"\n"))
        .expect_err("an unknown key is refused");
    assert!(
        unknown.to_string().contains("remote"),
        "the refusal names the key: {unknown}"
    );

    let missing = load(&with("[isolated]\nbranch = \"x\"\n")).expect_err("no source");
    assert!(missing.to_string().contains("source"), "{missing}");

    let cases: [(&str, String); 6] = [
        ("source", isolated(Path::new("relative/checkout"), "")),
        ("source", isolated(&source.path().join("nowhere"), "")),
        ("base", isolated(source.path(), "base = \"\"\n")),
        ("branch", isolated(source.path(), "branch = \" \"\n")),
        (
            "carry",
            isolated(source.path(), "carry = [\"../outside\"]\n"),
        ),
        (
            "carry",
            isolated(source.path(), "carry = [\"/etc/passwd\"]\n"),
        ),
    ];
    for (key, text) in cases {
        let message = load(&text).expect_err(key).to_string();
        assert!(
            message.contains(&format!("[isolated] `{key}`")),
            "the refusal names `{key}`: {message}"
        );
    }
}

#[test]
fn isolated_release_folder_defaults_under_dot_zaf() {
    let source = checkout();
    let manifest = load(&isolated(source.path(), "")).expect("loads");
    assert_eq!(
        manifest.release.folder,
        PathBuf::from(ISOLATED_RELEASE_FOLDER)
    );
    assert_eq!(ISOLATED_RELEASE_FOLDER, ".zaf/releases/{version}");

    let named = format!(
        "{}\n[release]\nfolder = \"papers/{{version}}\"\n",
        isolated(source.path(), "")
    );
    let manifest = load(&named).expect("loads");
    assert_eq!(
        manifest.release.folder,
        PathBuf::from("papers/{version}"),
        "a folder the manifest names wins"
    );

    let plain = load(&with("")).expect("loads");
    assert_eq!(plain.release.folder, PathBuf::from(DEFAULT_RELEASE_FOLDER));
}
