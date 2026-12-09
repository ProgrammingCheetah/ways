use std::cell::RefCell;
use std::time::{Duration, SystemTime};

use clap::Parser;

use super::*;

const PATH: &str = "login save";

fn seat(claude_code: bool, stdin_terminal: bool) -> Seat {
    Seat {
        claude_code,
        stdin_terminal,
    }
}

/// `save` at `seat` with `typed` waiting on the terminal: the exit code, whether the terminal was
/// read, and what was kept.
fn saving(seat: Seat, typed: &str) -> (u8, bool, Vec<String>) {
    let read = RefCell::new(false);
    let kept = RefCell::new(Vec::new());
    let keeper = || {
        Ok(|token: &str| {
            kept.borrow_mut().push(token.to_owned());
            Ok(ModelLogin {
                saved_at: SystemTime::UNIX_EPOCH,
            })
        })
    };
    let code = save(PATH, false, seat, keeper, || {
        *read.borrow_mut() = true;
        token_from(&mut typed.as_bytes(), || false)
    });
    (code, read.into_inner(), kept.into_inner())
}

#[test]
fn login_save_reads_the_token_from_a_terminal() {
    let (code, _, kept) = saving(seat(false, true), "  sk-ant-oat01-abc_DEF \n");
    assert_eq!(code, OK);
    assert_eq!(kept, ["sk-ant-oat01-abc_DEF"]);

    // A pipe is no terminal: refused, and not read.
    assert_eq!(
        saving(seat(false, false), "sk-piped\n"),
        (REFUSED, false, Vec::new())
    );
    // Never an argument.
    assert!(Cli::try_parse_from(["zaf", "login", "save"]).is_ok());
    assert!(Cli::try_parse_from(["zaf", "login", "save", "sk-argument"]).is_err());
    // What is no one token is not kept.
    for typed in ["", "\n", "two words\n", "sk-\u{1b}[200~abc\n"] {
        assert_eq!(
            saving(seat(false, true), typed),
            (REFUSED, true, Vec::new()),
            "{typed:?}"
        );
    }
    // A token pasted over two lines is not kept as its first half.
    assert_eq!(
        token_from(&mut "sk-first\n".as_bytes(), || true),
        Err(NoToken::NotOne)
    );
}

#[test]
fn login_status_says_when_saved_and_when_it_ends() {
    // 2026-12-07T10:00:00Z; it ends 365 days later.
    let held = Some(ModelLogin {
        saved_at: SystemTime::UNIX_EPOCH + Duration::from_secs(1_796_637_600),
    });
    let status = Status::of(held);
    assert_eq!(
        status.says(),
        "saved 2026-12-07T10:00:00Z, ends about 2027-12-07T10:00:00Z"
    );
    assert_eq!(
        serde_json::to_value(&status).expect("serialises"),
        serde_json::json!({
            "saved_at": "2026-12-07T10:00:00Z",
            "ends_at": "2027-12-07T10:00:00Z",
        })
    );
    let none = Status::of(None);
    assert_eq!(none.says(), "no login: run `zaf login save`");
    assert_eq!(
        serde_json::to_value(&none).expect("serialises"),
        serde_json::json!({ "saved_at": null, "ends_at": null })
    );
    assert!(Cli::try_parse_from(["zaf", "login", "status"]).is_ok());
}

#[test]
fn login_save_refused_inside_claude_code() {
    for inside in [seat(true, true), seat(true, false)] {
        assert_eq!(
            saving(inside, "sk-ant\n"),
            (REFUSED, false, Vec::new()),
            "{inside:?}"
        );
    }
}
