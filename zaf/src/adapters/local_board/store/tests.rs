use std::collections::BTreeSet;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::*;
use crate::adapters::local_board::author::Authored;
use crate::domain::{InstanceName, Login, TicketTitle, TicketType};

/// 2026-11-26T10:00:00Z.
fn at() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_795_687_200)
}

fn by(instance: Option<&str>) -> Authored {
    Authored {
        login: Login::from("zuri"),
        instance: instance.map(InstanceName::from),
    }
}

fn open(title: &str) -> Change {
    Change {
        authored: by(None),
        at: at(),
        kind: ChangeKind::Open {
            kind: Some(TicketType::task()),
            title: TicketTitle::from(title),
            epic: Some(TicketNumber::from(1)),
            labels: vec![Label::from("ready")],
        },
        body: format!("The body of {title}.\n"),
    }
}

fn comment(body: &str) -> Change {
    Change {
        authored: by(Some("programmer instance 3 on #12")),
        at: at(),
        kind: ChangeKind::Comment,
        body: body.to_owned(),
    }
}

#[test]
fn local_board_two_writers_lose_nothing() {
    const WRITERS: usize = 4;
    const EACH: usize = 25;
    let dir = tempfile::tempdir().expect("a folder");
    let shared = TicketStore::open(dir.path())
        .and_then(|store| store.open_ticket(&open("shared")))
        .expect("the shared ticket");
    let start = Arc::new(Barrier::new(WRITERS));
    let writers: Vec<_> = (0..WRITERS)
        .map(|writer| {
            let root = dir.path().to_owned();
            let start = Arc::clone(&start);
            thread::spawn(move || {
                // Each writer is a store of its own, as two processes would be.
                let store = TicketStore::open(&root).expect("the store");
                start.wait();
                let mut opened = Vec::new();
                for each in 0..EACH {
                    opened.push(
                        store
                            .open_ticket(&open(&format!("ticket {writer}.{each}")))
                            .expect("a ticket"),
                    );
                    store
                        .add(shared, &comment(&format!("comment {writer}.{each}")))
                        .expect("a comment");
                }
                opened
            })
        })
        .collect();
    let opened: Vec<TicketNumber> = writers
        .into_iter()
        .flat_map(|writer| writer.join().expect("a writer"))
        .collect();

    let store = TicketStore::open(dir.path()).expect("the store");
    // Every ticket got a number of its own, and each holds its own `open`.
    let numbers: BTreeSet<_> = opened.iter().copied().collect();
    assert_eq!(numbers.len(), WRITERS * EACH, "a number was given twice");
    assert!(!numbers.contains(&shared));
    for number in &opened {
        let changes = store.replay(*number).expect("a ticket");
        assert_eq!(changes.len(), 1, "ticket {number}");
        assert!(matches!(changes[0].kind, ChangeKind::Open { .. }));
    }
    let titles: BTreeSet<_> = opened
        .iter()
        .map(
            |number| match &store.replay(*number).expect("a ticket")[0].kind {
                ChangeKind::Open { title, .. } => title.as_str().to_owned(),
                _ => unreachable!(),
            },
        )
        .collect();
    assert_eq!(titles.len(), WRITERS * EACH, "a ticket was lost");

    // The shared ticket holds its `open` then every comment, once, in number order.
    let changes = store.replay(shared).expect("the shared ticket");
    assert_eq!(changes.len(), 1 + WRITERS * EACH);
    assert!(matches!(changes[0].kind, ChangeKind::Open { .. }));
    let bodies: BTreeSet<_> = changes[1..]
        .iter()
        .map(|change| change.body.clone())
        .collect();
    assert_eq!(bodies.len(), WRITERS * EACH, "a comment was lost");
    // Each writer's own comments replay in the order it wrote them.
    for writer in 0..WRITERS {
        let own: Vec<_> = changes[1..]
            .iter()
            .filter_map(|change| change.body.strip_prefix(&format!("comment {writer}.")))
            .map(|each| each.parse::<usize>().expect("a count"))
            .collect();
        assert_eq!(own, (0..EACH).collect::<Vec<_>>(), "writer {writer}");
    }
    // No draft was left behind, and the numbers run from 1 with no gap.
    let names: Vec<String> = fs::read_dir(dir.path().join("tickets").join(shared.to_string()))
        .expect("the folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .into_string()
                .expect("a name")
        })
        .collect();
    assert!(
        names.iter().all(|name| !name.starts_with(".draft")),
        "{names:?}"
    );
    let numbers: BTreeSet<u32> = names
        .iter()
        .filter(|name| !name.starts_with('.'))
        .map(|name| name[..4].parse().expect("a number"))
        .collect();
    assert_eq!(numbers, (1..=(1 + WRITERS * EACH) as u32).collect());
}

fn label(name: &str) -> Change {
    Change {
        authored: by(None),
        at: at(),
        kind: ChangeKind::Label {
            add: vec![Label::from(name)],
            remove: Vec::new(),
        },
        body: String::new(),
    }
}

/// A change file is exclusive by its whole name, `NNNN-<kind>.md`, so two writers of different
/// kinds (the tick's label and a phase's comment) must still never share a number.
#[test]
fn local_board_two_writers_of_two_kinds_share_no_number() {
    const WRITERS: usize = 4;
    const EACH: usize = 25;
    let dir = tempfile::tempdir().expect("a folder");
    let shared = TicketStore::open(dir.path())
        .and_then(|store| store.open_ticket(&open("shared")))
        .expect("the shared ticket");
    let start = Arc::new(Barrier::new(WRITERS));
    let writers: Vec<_> = (0..WRITERS)
        .map(|writer| {
            let root = dir.path().to_owned();
            let start = Arc::clone(&start);
            thread::spawn(move || {
                let store = TicketStore::open(&root).expect("the store");
                start.wait();
                for each in 0..EACH {
                    let change = if writer % 2 == 0 {
                        comment(&format!("comment {writer}.{each}"))
                    } else {
                        label(&format!("label{}", "x".repeat(each % 3 + 1)))
                    };
                    store.add(shared, &change).expect("a change");
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().expect("a writer");
    }

    let store = TicketStore::open(dir.path()).expect("the store");
    let changes = store.replay(shared).expect("the shared ticket replays");
    assert_eq!(changes.len(), 1 + WRITERS * EACH, "a change was lost");
    let names: Vec<String> = fs::read_dir(dir.path().join("tickets").join(shared.to_string()))
        .expect("the folder")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .into_string()
                .expect("a name")
        })
        .filter(|name| !name.starts_with('.'))
        .collect();
    let numbers: BTreeSet<u32> = names
        .iter()
        .map(|name| name[..4].parse().expect("a number"))
        .collect();
    assert_eq!(names.len(), numbers.len(), "two changes share a number");
    assert_eq!(numbers, (1..=(1 + WRITERS * EACH) as u32).collect());
}

#[test]
fn local_ticket_reads_as_plain_text() {
    let dir = tempfile::tempdir().expect("a folder");
    let store = TicketStore::open(dir.path()).expect("the store");
    let ticket = store.open_ticket(&open("Store files")).expect("a ticket");
    assert_eq!(ticket, TicketNumber::from(1));
    let claim = Change {
        authored: by(Some("programmer instance 3 on #12")),
        at: at(),
        kind: ChangeKind::Claim {
            holder: "programmer instance 3 on #12".parse().expect("an instance"),
        },
        body: String::new(),
    };
    assert_eq!(store.add(ticket, &claim), Ok(ChangeNumber::from(2)));

    // What zaf wrote is plain text a person reads.
    let folder = dir.path().join("tickets/1");
    assert_eq!(
        fs::read_to_string(folder.join("0001-open.md")).expect("the open"),
        "+++\n\
         author = \"zuri\"\n\
         at = 2026-11-26T10:00:00Z\n\
         type = \"Task\"\n\
         title = \"Store files\"\n\
         epic = 1\n\
         labels = [\"ready\"]\n\
         +++\n\
         The body of Store files.\n"
    );
    assert_eq!(
        fs::read_to_string(folder.join("0002-claim.md")).expect("the claim"),
        "+++\n\
         author = \"zuri\"\n\
         instance = \"programmer instance 3 on #12\"\n\
         at = 2026-11-26T10:00:00Z\n\
         holder = \"programmer instance 3 on #12\"\n\
         +++\n"
    );

    // What a person writes by hand is read back, after what was there.
    fs::write(
        folder.join("0003-close.md"),
        "+++\nauthor = \"zuri\"\nat = 2026-11-26T11:00:00+01:00\nreason = \"done\"\n+++\nShipped.\n",
    )
    .expect("a hand-written change");
    // A file that is not a change is passed over.
    fs::write(folder.join("notes.txt"), "not a change").expect("a stray file");
    let changes = store.replay(ticket).expect("the ticket");
    assert_eq!(changes.len(), 3);
    assert_eq!(changes[0], open("Store files"));
    assert_eq!(changes[1], claim);
    assert_eq!(
        changes[2],
        Change {
            authored: by(None),
            at: at(),
            kind: ChangeKind::Close {
                reason: CloseReason::Done,
            },
            body: "Shipped.\n".to_owned(),
        }
    );
    // The next change follows the hand-written one.
    assert_eq!(
        store.add(ticket, &comment("after")),
        Ok(ChangeNumber::from(4))
    );
}

#[test]
fn replay_goes_by_number_not_by_name() {
    let dir = tempfile::tempdir().expect("a folder");
    let store = TicketStore::open(dir.path()).expect("the store");
    let ticket = store.open_ticket(&open("many")).expect("a ticket");
    let folder = dir.path().join("tickets/1");
    // Past 9999 the number takes a fifth digit, which sorts before `9999` by name.
    let line =
        |body: &str| format!("+++\nauthor = \"zuri\"\nat = 2026-11-26T10:00:00Z\n+++\n{body}");
    fs::write(folder.join("10000-comment.md"), line("last")).expect("a change");
    fs::write(folder.join("9999-comment.md"), line("first")).expect("a change");
    let bodies: Vec<_> = store
        .replay(ticket)
        .expect("the ticket")
        .into_iter()
        .map(|change| change.body)
        .collect();
    assert_eq!(bodies[1..], ["first", "last"]);
    assert_eq!(
        store.add(ticket, &comment("next")),
        Ok(ChangeNumber::from(10_001))
    );
}

#[test]
fn a_ticket_that_does_not_read_is_refused() {
    let dir = tempfile::tempdir().expect("a folder");
    let store = TicketStore::open(dir.path()).expect("the store");
    let ticket = store.open_ticket(&open("bad")).expect("a ticket");
    let folder = dir.path().join("tickets/1");

    // A kind that is none of the eleven.
    fs::write(folder.join("0002-rename.md"), "+++\n+++\n").expect("a change");
    assert!(matches!(store.replay(ticket), Err(PortError::Backend(_))));
    fs::remove_file(folder.join("0002-rename.md")).expect("removed");

    // Two changes of one number.
    fs::write(
        folder.join("00001-comment.md"),
        "+++\nauthor = \"zuri\"\nat = 2026-11-26T10:00:00Z\n+++\n",
    )
    .expect("a change");
    assert!(matches!(store.replay(ticket), Err(PortError::Backend(_))));
}

#[test]
fn a_change_goes_only_where_it_belongs() {
    let dir = tempfile::tempdir().expect("a folder");
    let store = TicketStore::open(dir.path()).expect("the store");
    // A ticket opens with an `open`, and only once.
    assert!(matches!(
        store.open_ticket(&comment("first")),
        Err(PortError::Rejected(_))
    ));
    let ticket = store.open_ticket(&open("one")).expect("a ticket");
    assert!(matches!(
        store.add(ticket, &open("again")),
        Err(PortError::Rejected(_))
    ));
    // A ticket that is not there takes nothing and replays nothing.
    let missing = TicketNumber::from(9);
    assert!(matches!(
        store.add(missing, &comment("lost")),
        Err(PortError::NotFound(_))
    ));
    assert!(matches!(store.replay(missing), Err(PortError::NotFound(_))));
    // Nothing was made for it.
    assert!(!dir.path().join("tickets/9").exists());
}

#[cfg(unix)]
#[test]
fn a_link_in_a_ticket_is_not_followed() {
    let dir = tempfile::tempdir().expect("a folder");
    let store = TicketStore::open(dir.path()).expect("the store");
    let ticket = store.open_ticket(&open("linked")).expect("a ticket");
    let outside = dir.path().join("outside.md");
    fs::write(
        &outside,
        "+++\nauthor = \"someone\"\nat = 2026-11-26T10:00:00Z\n+++\nsecret\n",
    )
    .expect("a file outside");
    std::os::unix::fs::symlink(&outside, dir.path().join("tickets/1/0002-comment.md"))
        .expect("a link");
    assert_eq!(store.replay(ticket).map(|changes| changes.len()), Ok(1));
}
