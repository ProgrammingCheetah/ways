use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tempfile::TempDir;

use super::*;

fn key(kind: PassKind, tree: &str) -> GateKey {
    GateKey {
        kind,
        tree: TreeId::from(tree),
        inputs: InputsDigest::from("inputs"),
    }
}

fn text_of(state: &Path) -> String {
    fs::read_to_string(file_of(state)).expect("the record reads")
}

#[test]
fn gate_pass_record_reads_back() {
    let state = TempDir::new().expect("state");
    let gate = key(PassKind::Gate, "t1");
    let forge = key(PassKind::Forge, "t2");
    record_pass(state.path(), &gate).expect("record");
    record_pass(state.path(), &forge).expect("record");

    assert!(passed(state.path(), &gate));
    assert!(passed(state.path(), &forge));

    let text = text_of(state.path());
    let mut rows = text.lines();
    assert_eq!(rows.next(), Some(r#"{"shape":1}"#));
    let lines: Vec<serde_json::Value> = rows
        .map(|row| serde_json::from_str(row).expect("a line is JSON"))
        .collect();
    assert_eq!(lines.len(), 2, "{text}");
    for (line, (kind, tree)) in lines.iter().zip([("gate", "t1"), ("forge", "t2")]) {
        let mut fields: Vec<&String> = line.as_object().expect("an object").keys().collect();
        fields.sort();
        assert_eq!(fields, ["at", "hash", "inputs", "kind", "tree"]);
        assert_eq!(line["kind"], kind);
        assert_eq!(line["tree"], tree);
        assert_eq!(line["inputs"], "inputs");
    }
}

#[test]
fn gate_pass_record_drops_a_bad_line_whole() {
    let state = TempDir::new().expect("state");
    let first = key(PassKind::Gate, "t1");
    record_pass(state.path(), &first).expect("record");
    record_pass(state.path(), &key(PassKind::Gate, "t2")).expect("record");
    let whole = text_of(state.path());
    let bad = [
        // A line whose hash fails.
        whole.replacen(r#""t2""#, r#""t3""#, 1),
        // A line cut short.
        whole[..whole.len() - 10].to_owned(),
        // A header of another shape.
        whole.replacen(r#"{"shape":1}"#, r#"{"shape":2}"#, 1),
    ];

    for text in bad {
        fs::write(file_of(state.path()), &text).expect("write");
        assert!(!passed(state.path(), &first), "{text}");
        assert!(
            !passed_tree(state.path(), PassKind::Gate, &first.tree),
            "{text}"
        );
    }

    // The next pass heals the file: nothing of the bad one is carried over.
    let next = key(PassKind::Gate, "t4");
    record_pass(state.path(), &next).expect("record");
    assert!(passed(state.path(), &next));
    assert!(!passed(state.path(), &first));
    assert_eq!(text_of(state.path()).lines().count(), 2);
}

#[test]
fn gate_pass_record_written_whole() {
    let state = TempDir::new().expect("state");
    record_pass(state.path(), &key(PassKind::Gate, "t1")).expect("record");
    let folder = state.path().join(CACHE_DIR);

    // A second name for the old file: a write in place would change what it holds.
    let old = folder.join("old");
    fs::hard_link(file_of(state.path()), &old).expect("link");
    let before = text_of(state.path());
    record_pass(state.path(), &key(PassKind::Gate, "t2")).expect("record");
    assert_eq!(fs::read_to_string(&old).expect("old"), before);
    assert_ne!(text_of(state.path()), before);

    // No temporary file is left beside the record.
    let mut names: Vec<_> = fs::read_dir(&folder)
        .expect("folder")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    names.sort();
    assert_eq!(names, [FILE, LOCK, "old"]);

    // A writer waits for whoever holds the lock.
    let lock = OpenOptions::new()
        .write(true)
        .open(folder.join(LOCK))
        .expect("the lock");
    lock.lock().expect("lock");
    let held = text_of(state.path());
    let (done, finished) = mpsc::channel();
    let path = state.path().to_owned();
    let writer = thread::spawn(move || {
        record_pass(&path, &key(PassKind::Gate, "t3")).expect("record");
        done.send(()).expect("send");
    });
    assert!(finished.recv_timeout(Duration::from_millis(200)).is_err());
    assert_eq!(text_of(state.path()), held);
    lock.unlock().expect("unlock");
    writer.join().expect("the writer");
    assert!(passed(state.path(), &key(PassKind::Gate, "t3")));
}
