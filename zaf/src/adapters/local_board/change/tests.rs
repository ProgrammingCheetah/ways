use std::time::{Duration, UNIX_EPOCH};

use super::*;

/// 2026-11-26T10:00:00Z.
fn noon_ish() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_795_687_200)
}

fn instance() -> Instance {
    "programmer instance 3 on #12".parse().expect("an instance")
}

fn change(kind: ChangeKind, body: &str) -> Change {
    Change {
        authored: Authored {
            login: Login::from("zuri"),
            instance: Some(InstanceName::from("programmer instance 3 on #12")),
        },
        at: noon_ish(),
        kind,
        body: body.to_owned(),
    }
}

#[test]
fn every_kind_reads_back_as_it_was_written() {
    let kinds = [
        ChangeKind::Open {
            kind: Some(TicketType::task()),
            title: TicketTitle::from("A \"quoted\" title"),
            epic: Some(TicketNumber::from(4)),
            labels: vec![Label::from("ready"), Label::from("group:store")],
        },
        ChangeKind::Open {
            kind: None,
            title: TicketTitle::from("No type, no epic, no labels"),
            epic: None,
            labels: Vec::new(),
        },
        ChangeKind::Label {
            add: vec![Label::from("claimed")],
            remove: vec![Label::from("ready")],
        },
        ChangeKind::Edit { title: None },
        ChangeKind::Edit {
            title: Some(TicketTitle::from("A new title")),
        },
        ChangeKind::Comment,
        ChangeKind::Report {
            reporter: instance(),
        },
        ChangeKind::Claim { holder: instance() },
        ChangeKind::Heartbeat { holder: instance() },
        ChangeKind::Release { holder: instance() },
        ChangeKind::Close {
            reason: CloseReason::NotPlanned,
        },
        ChangeKind::Ruling,
        ChangeKind::Sign,
    ];
    for kind in kinds {
        let written = change(kind, "a body\n+++\nwith a fence line in it\n");
        let text = written.render();
        assert_eq!(
            Change::parse(written.kind.name(), &text),
            Ok(written.clone()),
            "{text}"
        );
    }
}

#[test]
fn a_change_with_no_instance_writes_none() {
    let mut written = change(ChangeKind::Comment, "hello");
    written.authored.instance = None;
    let text = written.render();
    assert_eq!(
        text,
        "+++\nauthor = \"zuri\"\nat = 2026-11-26T10:00:00Z\n+++\nhello"
    );
    assert_eq!(Change::parse("comment", &text), Ok(written));
}

#[test]
fn a_time_with_an_offset_reads_as_its_moment() {
    let ahead = "+++\nauthor = \"zuri\"\nat = 2026-11-26T11:30:00+01:30\n+++\n";
    let behind = "+++\nauthor = \"zuri\"\nat = 2026-11-26T05:00:00-05:00\n+++\n";
    for text in [ahead, behind] {
        assert_eq!(
            Change::parse("comment", text).map(|change| change.at),
            Ok(noon_ish()),
            "{text}"
        );
    }
}

#[test]
fn a_header_that_is_not_its_kinds_is_refused() {
    let refused = [
        ("comment", "no header", ChangeError::NoHeader),
        ("comment", "+++\nauthor = \"zuri\"\n", ChangeError::Unclosed),
        (
            "rename",
            "+++\nauthor = \"zuri\"\nat = 2026-11-26T10:00:00Z\n+++\n",
            ChangeError::UnknownKind("rename".to_owned()),
        ),
    ];
    for (kind, text, error) in refused {
        assert_eq!(Change::parse(kind, text), Err(error), "{text}");
    }
    let header =
        |kind: &str, text: &str| matches!(Change::parse(kind, text), Err(ChangeError::Header(_)));
    // A key its kind does not carry.
    assert!(header(
        "comment",
        "+++\nauthor = \"zuri\"\nat = 2026-11-26T10:00:00Z\ntitle = \"x\"\n+++\n"
    ));
    assert!(header(
        "close",
        "+++\nauthor = \"zuri\"\nat = 2026-11-26T10:00:00Z\nreason = \"done\"\nextra = 1\n+++\n"
    ));
    // No author, an author that is not text, a holder that names no instance.
    assert!(header("comment", "+++\nat = 2026-11-26T10:00:00Z\n+++\n"));
    assert!(header(
        "comment",
        "+++\nauthor = 7\nat = 2026-11-26T10:00:00Z\n+++\n"
    ));
    assert!(header(
        "claim",
        "+++\nauthor = \"zuri\"\nat = 2026-11-26T10:00:00Z\nholder = \"someone\"\n+++\n"
    ));
    assert!(header(
        "close",
        "+++\nauthor = \"zuri\"\nat = 2026-11-26T10:00:00Z\nreason = \"abandoned\"\n+++\n"
    ));
    // A time with no offset, or a date alone, names no one moment.
    for at in [
        "2026-11-26T10:00:00",
        "2026-11-26",
        "\"2026-11-26T10:00:00Z\"",
    ] {
        let text = format!("+++\nauthor = \"zuri\"\nat = {at}\n+++\n");
        assert!(
            matches!(Change::parse("comment", &text), Err(ChangeError::At(_))),
            "{at}"
        );
    }
}

#[test]
fn crlf_lines_read_as_lines() {
    let text = "+++\r\nauthor = \"zuri\"\r\nat = 2026-11-26T10:00:00Z\r\n+++\r\nbody\r\n";
    let read = Change::parse("comment", text).expect("a change");
    assert_eq!(read.body, "body\r\n");
    assert_eq!(read.at, noon_ish());
}
