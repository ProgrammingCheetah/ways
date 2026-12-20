use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use super::*;
use crate::app::begin::{Completion, EndSteps, complete_phase_checked};
use crate::app::release::Phase;
use crate::app::releases::{
    NewRelease, ReleaseFile, new_release, read_release_file, write_release_file,
};
use crate::fakes::{FakeBoard, FakeVcs};

const MANIFEST: &str = concat!(
    "[project]\nname = \"bookshelf\"\n\n",
    "[board]\nkind = \"github-issues\"\nrepo = \"example/b\"\n\n",
    "[release]\ntag = \"v{version}\"\n",
);

fn manifest() -> Manifest {
    MANIFEST.parse().expect("the manifest loads")
}

fn releases(root: &Path) -> Releases {
    let vcs = FakeVcs::default();
    Releases::read(root, &manifest(), &root.join("state"), Some(&vcs), None)
}

/// A New Release made in the project at `root`: its key.
fn made(root: &Path) -> ReleaseVersion {
    let at = UNIX_EPOCH + Duration::from_millis(1_800_000_000_000);
    match new_release(root, &manifest(), &releases(root), at, [7; 10]).expect("made") {
        NewRelease::Made(key) => key,
        NewRelease::There(key) => panic!("{key} was there already"),
    }
}

fn folder(root: &Path, key: &str) -> ReleaseFolder {
    ReleaseFolder::of(root, &manifest(), key)
}

/// An Understanding with `line` under its title, when given.
fn understanding(line: Option<&str>) -> String {
    let mut text = "# Release understanding: steadier builds\n\n".to_owned();
    if let Some(line) = line {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(concat!(
        "2026-12-19 · Interview: Claude with the Engineer\n\n",
        "<!-- Label: Not this one, a comment -->\n\n",
        "## What I understood\nx\n\n",
        "## Deliverables\n- **DL1.** One.\n",
    ));
    text
}

/// What ending the Understanding's phase came to.
struct Ended {
    done: Completion,
    asked: Vec<String>,
    labelled: bool,
}

/// Writes `text` as the Understanding of `key` and ends its phase, the Engineer answering
/// `answer`, with the end step's label step wired as zaf wires it.
fn end(root: &Path, key: &ReleaseVersion, text: &str, answer: &str) -> Ended {
    let folder = folder(root, key.as_str());
    folder.ensure().expect("its folder");
    let path = folder.understanding_document();
    fs::write(&path, text).expect("the Understanding");
    let asked = RefCell::new(Vec::new());
    let labelled = Cell::new(false);
    let label = || {
        labelled.set(true);
        // Never before the signature: the document is signed when the step runs.
        let now = fs::read_to_string(&path).expect("the Understanding");
        assert!(
            matches!(DocumentSignature::read(&now), SignatureState::Signed { .. }),
            "the label step ran before the signature"
        );
        apply_suggested_label(root, &manifest(), &releases(root), key)
    };
    let steps = EndSteps {
        refusal: &|| None,
        label: &label,
    };
    let ask = |prompt: &str| {
        asked.borrow_mut().push(prompt.to_owned());
        Ok(answer.to_owned())
    };
    let done = complete_phase_checked(
        &FakeBoard::default(),
        &folder,
        key.as_str(),
        Phase::Understanding,
        UNIX_EPOCH,
        &steps,
        &ask,
    )
    .expect("completes");
    Ended {
        done,
        asked: asked.into_inner(),
        labelled: labelled.get(),
    }
}

fn document(root: &Path, key: &ReleaseVersion) -> PathBuf {
    folder(root, key.as_str()).understanding_document()
}

/// The label `release.toml` of `key` holds.
fn label_of(root: &Path, key: &ReleaseVersion) -> Option<String> {
    read_release_file(folder(root, key.as_str()).path())
        .expect("it reads")
        .and_then(|file| file.label)
        .map(|label| label.as_str().to_owned())
}

fn label(text: &str) -> Label {
    Label::parse(text).expect("a label")
}

fn signed(root: &Path, key: &ReleaseVersion) -> bool {
    let text = fs::read_to_string(document(root, key)).expect("the Understanding");
    matches!(
        DocumentSignature::read(&text),
        SignatureState::Signed { .. }
    )
}

#[test]
fn signing_the_understanding_gives_new_release_its_suggested_label() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path();
    let key = made(root);
    let before = read_release_file(folder(root, key.as_str()).path()).expect("it reads");

    let ended = end(
        root,
        &key,
        &understanding(Some("Label:   Steadier build  ")),
        "y\n",
    );

    assert_eq!(ended.asked.len(), 1, "the signature is asked once");
    assert_eq!(
        ended.done,
        Completion::Signed(
            document(root, &key),
            Some(Suggested::Given(label("Steadier build")))
        )
    );
    assert!(signed(root, &key));
    // Only the label changed, in `release.toml`.
    assert_eq!(
        read_release_file(folder(root, key.as_str()).path()),
        Ok(Some(ReleaseFile {
            label: Some(label("Steadier build")),
            ..before.expect("a file")
        }))
    );
    let named = releases(root);
    let found = named.resolve("steadier build").expect("found by its label");
    assert_eq!(found.key, key);
    // The line read is the one under the title of the text signed, never one in a comment.
    let text = fs::read_to_string(document(root, &key)).expect("the Understanding");
    assert_eq!(suggested_label(&text), Some("Steadier build"));
}

#[test]
fn declined_understanding_leaves_new_release() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path();
    let key = made(root);

    let ended = end(
        root,
        &key,
        &understanding(Some("Label: Steadier build")),
        "n\n",
    );

    assert_eq!(ended.done, Completion::NotSigned(document(root, &key)));
    assert!(!ended.labelled, "no label step on a declined signature");
    assert!(!signed(root, &key));
    assert_eq!(label_of(root, &key).as_deref(), Some(PLACEHOLDER_LABEL));
}

#[test]
fn suggested_label_in_use_leaves_new_release_and_says_why() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path();
    let held = folder(root, "0.6.6");
    held.ensure().expect("a folder");
    let file = ReleaseFile {
        label: Some(label("Labels before numbers")),
        ..ReleaseFile::default()
    };
    write_release_file(held.path(), &file).expect("its file");
    let key = made(root);

    let ended = end(
        root,
        &key,
        &understanding(Some("Label: LABELS before numbers")),
        "y\n",
    );

    let why = "its suggested label LABELS before numbers is refused: another release is \
               labelled Labels before numbers";
    let kept = Suggested::Kept(why.to_owned());
    assert_eq!(
        ended.done,
        Completion::Signed(document(root, &key), Some(kept.clone()))
    );
    assert_eq!(ended.asked.len(), 1, "the signature is asked as usual");
    assert!(signed(root, &key));
    assert_eq!(label_of(root, &key).as_deref(), Some(PLACEHOLDER_LABEL));
    assert_eq!(kept.said(), Some(format!("it stays New Release: {why}")));

    // One D6 refuses keeps it too, and says which rule; what a terminal acts on is not echoed.
    let ended = end(
        root,
        &key,
        &understanding(Some("Label: Steady\u{1b}[2Jbuild")),
        "y\n",
    );
    let Completion::Signed(_, Some(Suggested::Kept(why))) = ended.done else {
        panic!("not kept: {:?}", ended.done);
    };
    assert!(!why.contains('\u{1b}'), "{why:?}");
    assert!(why.ends_with("a character it may not, U+001B"), "{why}");
    assert_eq!(label_of(root, &key).as_deref(), Some(PLACEHOLDER_LABEL));
    // Nor what draws nothing and changes how the reason reads: a bidi override, an isolate, a
    // zero-width or tag character.
    let hidden = "Label: Steady\u{202E}dliub\u{2066}\u{200B}\u{E0041}";
    let ended = end(root, &key, &understanding(Some(hidden)), "y\n");
    let Completion::Signed(_, Some(Suggested::Kept(why))) = ended.done else {
        panic!("not kept: {:?}", ended.done);
    };
    for unseen in ['\u{202E}', '\u{2066}', '\u{200B}', '\u{E0041}'] {
        assert!(!why.contains(unseen), "{why:?}");
    }
    assert!(
        why.starts_with("its suggested label Steadydliub is refused: "),
        "{why}"
    );
    assert!(why.ends_with("a character it may not, U+202E"), "{why}");
    // A long one is cut short where a label would end.
    let long = format!("Label: {}", "a".repeat(10_000));
    let ended = end(root, &key, &understanding(Some(&long)), "y\n");
    let Completion::Signed(_, Some(Suggested::Kept(why))) = ended.done else {
        panic!("not kept: {:?}", ended.done);
    };
    let cut = format!("its suggested label {}… is refused: ", "a".repeat(48));
    assert!(why.starts_with(&cut), "{why}");
    assert!(why.chars().count() < 200, "{why}");
    assert_eq!(label_of(root, &key).as_deref(), Some(PLACEHOLDER_LABEL));
    let ended = end(root, &key, &understanding(Some("Label: 0.7.0")), "y\n");
    let Completion::Signed(_, Some(Suggested::Kept(why))) = ended.done else {
        panic!("not kept: {:?}", ended.done);
    };
    assert!(why.ends_with("a label starts with a letter"), "{why}");
    assert_eq!(label_of(root, &key).as_deref(), Some(PLACEHOLDER_LABEL));
}

#[test]
fn missing_label_line_leaves_new_release_and_asks_the_signature() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path();
    let key = made(root);
    let no_line =
        Suggested::Kept("its Understanding has no Label: line under its title".to_owned());

    let ended = end(root, &key, &understanding(None), "y\n");

    assert_eq!(ended.asked.len(), 1);
    assert!(ended.asked[0].ends_with("? [Y/n] "), "{:?}", ended.asked);
    assert_eq!(
        ended.done,
        Completion::Signed(document(root, &key), Some(no_line.clone()))
    );
    assert!(signed(root, &key));
    assert_eq!(label_of(root, &key).as_deref(), Some(PLACEHOLDER_LABEL));

    // A line below the title's part, or one with nothing after it, is no line either.
    let below = understanding(None).replace(
        "## What I understood\n",
        "## What I understood\nLabel: Steadier build\n",
    );
    let empty = understanding(Some("Label:   "));
    for text in [below, empty] {
        let ended = end(root, &key, &text, "y\n");
        assert_eq!(
            ended.done,
            Completion::Signed(document(root, &key), Some(no_line.clone())),
            "{text}"
        );
        assert_eq!(label_of(root, &key).as_deref(), Some(PLACEHOLDER_LABEL));
    }
}

#[test]
fn later_understanding_leaves_a_given_label() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path();
    let key = made(root);
    let first = end(
        root,
        &key,
        &understanding(Some("Label: Steadier build")),
        "y\n",
    );
    assert!(matches!(
        first.done,
        Completion::Signed(_, Some(Suggested::Given(_)))
    ));

    // A reopened Understanding, signed again with another line.
    let later = end(
        root,
        &key,
        &understanding(Some("Label: Through the night")),
        "y\n",
    );

    assert_eq!(
        later.done,
        Completion::Signed(document(root, &key), Some(Suggested::NotAsked))
    );
    assert!(signed(root, &key));
    assert_eq!(label_of(root, &key).as_deref(), Some("Steadier build"));
    assert_eq!(Suggested::NotAsked.said(), None);
}
