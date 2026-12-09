use std::fs;

use super::*;

fn composition(root: &std::path::Path) -> Composition {
    let text = "[project]\nname = \"bookshelf\"\n[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n";
    fs::write(root.join(".zaf.toml"), text).expect("manifest");
    Composition::load_with_home(root, None).expect("loads")
}

fn slots(n: u32) -> LocalSetting {
    LocalSetting::Slots(NonZeroU32::new(n).expect("nonzero"))
}

#[test]
fn local_layer_write_keeps_its_other_tables() {
    let dir = tempfile::tempdir().expect("tempdir");
    let composition = composition(dir.path());
    fs::create_dir_all(dir.path().join(".zaf")).expect("dir");
    let before = "# my machine\n[budget]\nweekly_usd = 100 # cap\n\n[spawn]\nslots = 2 # old\n";
    fs::write(dir.path().join(LOCAL_FILE), before).expect("local");

    set_local(&composition, slots(5)).expect("write");
    set_local(&composition, LocalSetting::BookkeeperEnabled(true)).expect("write");

    let after = fs::read_to_string(dir.path().join(LOCAL_FILE)).expect("read");
    assert_eq!(
        after,
        "# my machine\n[budget]\nweekly_usd = 100 # cap\n\n[spawn]\nslots = 5 # old\n\n[bookkeeper]\nenabled = true\n"
    );
}

#[test]
fn a_missing_local_file_is_created() {
    let dir = tempfile::tempdir().expect("tempdir");
    let composition = composition(dir.path());
    set_local(&composition, slots(3)).expect("write");
    let after = fs::read_to_string(dir.path().join(LOCAL_FILE)).expect("read");
    assert_eq!(after, "[spawn]\nslots = 3\n");
}
