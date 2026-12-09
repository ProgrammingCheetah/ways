use std::fs;

use super::*;
use crate::composition::MANIFEST_FILE;

const HEAD: &str = r#"[project]
name = "bookshelf"
[board]
kind = "forgejo-issues"
url = "https://forgejo.test"
repo = "example/b"
token_env = "BOARD_TOKEN"
"#;

/// The gate key of a project with `manifest` (after [`HEAD`]) at a fixed tree.
fn key(manifest: &str) -> GateKey {
    keys(manifest, &[&[]]).remove(0)
}

/// The gate keys of one project with `manifest` (after [`HEAD`]) at a fixed tree, one for each
/// inherited environment in `inherited`, each given as name and value pairs.
fn keys(manifest: &str, inherited: &[&[(&str, &str)]]) -> Vec<GateKey> {
    let dir = tempfile::tempdir().expect("a folder");
    let root = dir.path().join("repo");
    fs::create_dir_all(&root).expect("the root");
    fs::write(root.join(MANIFEST_FILE), format!("{HEAD}{manifest}")).expect("the manifest");
    let composition = Composition::load_with_home(&root, None).expect("loads");
    inherited
        .iter()
        .map(|vars| {
            let env = Env::from(
                vars.iter()
                    .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                    .collect::<std::collections::BTreeMap<_, _>>(),
            );
            gate_key_in(&composition, "0.0.0", &env, &TreeId::from("abc123")).expect("a key")
        })
        .collect()
}

/// What one caller inherits: zaf's per-run variables and the shell's bookkeeping, as a phase run,
/// a delivery or `check base` each have their own, `level` deep in a terminal `term`.
fn caller(
    log: &'static str,
    pwd: &'static str,
    level: &'static str,
    term: &'static str,
) -> Vec<(&'static str, &'static str)> {
    vec![
        ("PATH", "/usr/bin"),
        ("RUSTFLAGS", "-D warnings"),
        ("ZAF_ACTION_LOG", log),
        ("ZAF_ACTION_CHAIN", log),
        ("ZAF_RUN", log),
        ("ZAF_INSTANCE", log),
        ("PWD", pwd),
        ("OLDPWD", pwd),
        ("SHLVL", level),
        ("_", pwd),
        ("TERM", term),
    ]
}

#[test]
fn gate_key_is_the_same_for_every_caller() {
    let one = caller("/state/logs/a.log", "/repo", "1", "xterm");
    let other = caller("/state/logs/b.log", "/repo/.zaf/workspaces/s", "3", "dumb");
    for manifest in [
        "[gate]\nfull = \"true\"\n",
        "[gate]\nfull = \"true\"\n[environment.gate]\nkeep = [\"RUSTFLAGS\"]\n",
        // A kept `ZAF_` name or bookkeeping name is still not the gate's result.
        "[gate]\nfull = \"true\"\n[environment.gate]\nclean = true\n\
         keep = [\"PATH\", \"ZAF_RUN\", \"PWD\", \"SHLVL\"]\n",
    ] {
        let found = keys(manifest, &[&one, &other]);
        assert_eq!(found[0], found[1], "{manifest}");
    }
}

#[test]
fn gate_key_changes_with_a_variable_the_manifest_names() {
    let with = |flags: &'static str| {
        let mut vars = caller("/state/logs/a.log", "/repo", "1", "xterm");
        vars.retain(|(name, _)| *name != "RUSTFLAGS");
        vars.push(("RUSTFLAGS", flags));
        vars
    };
    let (one, other) = (with("-D warnings"), with("-C opt-level=3"));
    for table in [
        "keep = [\"RUSTFLAGS\"]\n",
        "clean = true\nkeep = [\"RUSTFLAGS\"]\n",
    ] {
        let manifest = format!("[gate]\nfull = \"true\"\n[environment.gate]\n{table}");
        let found = keys(&manifest, &[&one, &other]);
        assert_ne!(found[0], found[1], "{table}");
    }
    // A variable the manifest does not name is not the gate's key.
    let found = keys("[gate]\nfull = \"true\"\n", &[&one, &other]);
    assert_eq!(found[0], found[1]);
    // `[env]`'s values are.
    let env = |value: &str| {
        key(&format!(
            "[gate]\nfull = \"true\"\n[env]\nMODE = \"{value}\"\n"
        ))
    };
    assert_ne!(env("fast").inputs, env("slow").inputs);
}

#[test]
fn gate_key_changes_with_the_gate_line() {
    let one = key("[gate]\nfull = \"just gate\"\n");
    let other = key("[gate]\nfull = \"just gate --all\"\n");
    assert_ne!(one.inputs, other.inputs);
    assert_eq!(one, key("[gate]\nfull = \"just gate\"\n"));
}

#[test]
fn gate_key_changes_with_the_toolchain_output() {
    let one = key("[gate]\nfull = \"true\"\ntoolchain = \"echo one\"\n");
    let other = key("[gate]\nfull = \"true\"\ntoolchain = \"echo two\"\n");
    let none = key("[gate]\nfull = \"true\"\n");
    assert_ne!(one.inputs, other.inputs);
    assert_ne!(one.inputs, none.inputs);
    // Another line with the same output is the same toolchain.
    assert_eq!(
        one.inputs,
        key("[gate]\nfull = \"true\"\ntoolchain = \"printf 'one\\n'\"\n").inputs
    );
}

#[test]
fn gate_key_changes_with_the_container_image() {
    let gate = "[gate]\nfull = \"true\"\n";
    let one = key(&format!("{gate}[container]\nimage = \"zaf-dev:1\"\n"));
    let other = key(&format!("{gate}[container]\nimage = \"zaf-dev:2\"\n"));
    assert_ne!(one.inputs, other.inputs);
    assert_ne!(one.inputs, key(gate).inputs);
}

#[test]
fn gate_key_holds_no_secret_value() {
    let secret = "s3cr3t-value-for-the-key";
    let with = |value: &str| {
        key(&format!(
            "[gate]\nfull = \"true\"\n[environment.gate]\nset = {{ API_KEY = \"{value}\" }}\n"
        ))
    };
    let one = with(secret);
    assert!(!one.inputs.as_ref().contains(secret));
    assert!(!format!("{one:?}").contains(secret));
    // The value is in the key as its hash: another value is another key.
    assert_ne!(one.inputs, with("another").inputs);
}

#[test]
fn forge_key_is_the_names_of_the_checks_in_any_order() {
    let tree = TreeId::from("abc123");
    let names = |list: &[&str]| list.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        forge_key(&tree, &names(&["a", "b"])),
        forge_key(&tree, &names(&["b", "a"]))
    );
    assert_ne!(
        forge_key(&tree, &names(&["a", "b"])),
        forge_key(&tree, &names(&["a"]))
    );
}
